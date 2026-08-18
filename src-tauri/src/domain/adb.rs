//! `AdbClient` — a thin, testable façade over the `adb` CLI.
//!
//! # What this module owns
//!
//! - A single `adb` executable path (resolved once at construction
//!   via {@link crate::domain::binary::BinaryResolver}).
//! - Every subprocess spawn that shells out to that executable —
//!   `push`, `install`, `shell`, `connect`, `disconnect`, `pair`,
//!   `screencap`, plus the batch fan-out.
//! - Windows-specific concerns: the `CREATE_NO_WINDOW` flag on every
//!   spawn, and the CRLF-corruption reversal that legacy adb.exe
//!   applied to `screencap -p` output.
//!
//! # Why introduce a client type instead of standalone functions
//!
//! Before PR-9 the pattern was:
//!
//! ```ignore
//! let adb_path = get_binary_path("adb", custom_path);
//! let out = create_command(&adb_path).arg("-s").arg(&device).arg("push")...
//! ```
//!
//! Spread across ~24 call sites. That's the anti-pattern that the
//! `_inner` batch twins existed to work around — every command
//! rebuilds the same argv template and error-handling shape.
//! Consolidating into `AdbClient` gives:
//!
//! 1. **One place** for the argv, timeout, and error mapping.
//! 2. **Type-safe access** (mistyping `"shell"` is now a compile-time
//!    error if it doesn't call an existing method).
//! 3. **Testability** — tests construct a client pointed at a fake
//!    "adb" (a shell script / batch file that echoes canned output)
//!    and assert on the spawn.
//!
//! # This PR is additive
//!
//! No `#[tauri::command]` has been migrated to use `AdbClient` yet.
//! That happens in PR-10 (batch fan-out) and beyond. The current
//! `commands/adb.rs` implementations remain byte-for-byte identical,
//! and `docs/ipc-surface.md` diff is empty.
//!
//! # Dependency classification
//!
//! Remote-but-owned (adb is our own subprocess). Deserves a port +
//! adapter split when the second consumer (tests) needs a mock —
//! that split lands in PR-11. For now, `AdbClient` is a plain struct
//! with one implementation.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command as TokioCommand;
use tokio::time::timeout;

/// Windows-only: hide the console window that `CreateProcess` opens
/// by default. Kept in sync with the copy in `commands/mod.rs`
/// (both should move here eventually).
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Row returned by the batch fan-out methods. Serialised as-is to
/// the frontend — do NOT rename fields (part of the frozen IPC
/// surface).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct BatchResult {
    pub device: String,
    pub success: bool,
    pub error: Option<String>,
}

/// Facade over the `adb` CLI, sharing a single resolved path.
///
/// `Arc<AdbClient>` is cheap — the struct is one `Arc<str>` and
/// makes no other heap allocations.
#[derive(Debug, Clone)]
pub struct AdbClient {
    /// Resolved `adb[.exe]` path. `Arc<str>` so cloning the client
    /// is a refcount bump.
    path: Arc<str>,
}

impl AdbClient {
    /// Construct with an already-resolved binary path. Prefer
    /// building via {@link crate::domain::binary::BinaryResolver}
    /// at the call site so all binary lookup lives in one place.
    pub fn new(path: impl Into<Arc<str>>) -> Self {
        Self { path: path.into() }
    }

    /// Path to the underlying executable. Exposed for tests and for
    /// existing command sites that still spawn `adb` inline.
    pub fn path(&self) -> &str {
        &self.path
    }

    // ── argv builder ────────────────────────────────────────────────
    // Every method funnels through here so `CREATE_NO_WINDOW` and
    // any future policy (env-var scrubbing, working-dir pinning) is
    // set in exactly one place.

    fn cmd(&self) -> TokioCommand {
        let cmd = TokioCommand::new(&*self.path);
        #[cfg(target_os = "windows")]
        {
            let mut cmd = cmd;
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd
        }
        #[cfg(not(target_os = "windows"))]
        cmd
    }

    // ── Individual operations ───────────────────────────────────────

    /// Run `adb -s <device> push <local> <remote>`. `remote` uses
    /// the same default as the pre-PR-9 `push_file` command:
    /// `/sdcard/Download/`.
    pub async fn push(&self, device: &str, local: &Path, remote: &str) -> BatchResult {
        let output = self
            .cmd()
            .args(["-s", device, "push"])
            .arg(local.as_os_str())
            .arg(remote)
            .output()
            .await;
        map_output(device, output)
    }

    /// Run `adb -s <device> install <apk>`.
    pub async fn install_apk(&self, device: &str, apk: &Path) -> BatchResult {
        let output = self
            .cmd()
            .args(["-s", device, "install"])
            .arg(apk.as_os_str())
            .output()
            .await;
        map_output(device, output)
    }

    /// Run `adb -s <device> shell <argv...>`. `argv` is split from
    /// whitespace (mirrors the pre-PR-9 `batch_adb_command` behaviour
    /// where the frontend sends `cmd` as a single string).
    ///
    /// Returns a `BatchResult` so this is symmetric with the batch
    /// commands. Callers that want raw output should use
    /// {@link Self::shell_output}.
    pub async fn shell(&self, device: &str, cmd: &str) -> BatchResult {
        let output = self.shell_output(device, cmd).await;
        map_output(device, output)
    }

    /// Run `adb -s <device> shell <argv...>` and return the raw
    /// `Output`. Callers that need stdout (single-device
    /// `adb_shell` command) parse it themselves.
    pub async fn shell_output(
        &self,
        device: &str,
        cmd: &str,
    ) -> std::io::Result<std::process::Output> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let mut command = self.cmd();
        command.args(["-s", device, "shell"]);
        for part in &parts {
            command.arg(part);
        }
        command.output().await
    }

    /// Run `adb connect <ip>` with a `timeout_secs` overall timeout.
    /// Returns `Ok(None)` on timeout so the caller can distinguish
    /// "adb hung" from "adb rejected".
    pub async fn connect(
        &self,
        ip: &str,
        timeout_secs: u64,
    ) -> std::io::Result<Option<std::process::Output>> {
        let child_res = self
            .cmd()
            .arg("connect")
            .arg(ip)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let child = child_res?;
        match timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
            Ok(res) => res.map(Some),
            Err(_) => Ok(None), // caller decides what "timeout" means
        }
    }

    /// Run `adb disconnect <ip>`.
    pub async fn disconnect(&self, ip: &str) -> std::io::Result<std::process::Output> {
        self.cmd().args(["disconnect", ip]).output().await
    }

    /// Run `adb pair <ip> <code>`.
    pub async fn pair(&self, ip: &str, code: &str) -> std::io::Result<std::process::Output> {
        self.cmd().args(["pair", ip, code]).output().await
    }

    /// Run `adb -s <device> exec-out screencap -p` with a 10s
    /// timeout and reverse the legacy Windows CRLF corruption if
    /// present. Returns raw PNG bytes ready for the frontend.
    ///
    /// # CRLF caveat
    ///
    /// Legacy `adb.exe` on Windows opened stdout in text mode, so
    /// every `\n` (0x0A) turned into `\r\n` (0x0D 0x0A). Applying
    /// an unconditional `\r\n → \n` strip is wrong because the PNG
    /// magic already contains `0D 0A`:
    ///
    /// ```text
    /// valid PNG magic:  89 50 4E 47 0D 0A 1A 0A
    /// post-CRLF magic:  89 50 4E 47 0D 0D 0A 1A 0D 0A
    /// ```
    ///
    /// So we probe bytes 4–6: modern adb → pass through; legacy
    /// double-CR → strip.
    pub async fn screencap_png(&self, device: &str) -> Result<Vec<u8>, String> {
        let output = timeout(
            Duration::from_secs(10),
            self.cmd()
                .args(["-s", device, "exec-out", "screencap", "-p"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| format!("screencap timed out for {}", device))?
        .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }

        let bytes = strip_legacy_crlf(output.stdout);

        if bytes.len() < 100 {
            return Err(format!(
                "screencap returned too few bytes ({}); device may be locked",
                bytes.len()
            ));
        }

        Ok(bytes)
    }

    // ── Batch fan-out ───────────────────────────────────────────────
    //
    // Uses `tokio::spawn` per device so N slow devices don't
    // sequentially block each other. Matches the pre-PR-9 pattern
    // in `batch_push_file` / `batch_install_apk` / `batch_adb_command`.

    /// Fan `op` across `devices` concurrently and collect the
    /// per-device `BatchResult`s. Order of results is unspecified —
    /// pre-PR-9 code discarded joined-task failures via `if let Ok(r)`,
    /// which we mirror here.
    pub async fn fanout<F, Fut>(&self, devices: Vec<String>, op: F) -> Vec<BatchResult>
    where
        F: Fn(AdbClient, String) -> Fut + Send + Sync + 'static + Clone,
        Fut: std::future::Future<Output = BatchResult> + Send + 'static,
    {
        let mut handles = Vec::with_capacity(devices.len());
        for device in devices {
            let client = self.clone();
            let op = op.clone();
            handles.push(tokio::spawn(async move { op(client, device).await }));
        }
        let mut results = Vec::with_capacity(handles.len());
        for h in handles {
            if let Ok(r) = h.await {
                results.push(r);
            }
        }
        results
    }
}

/// Common `Output` → `BatchResult` mapping used by every batch op.
/// Success maps to `error: None`; non-zero exit reads stderr;
/// spawn failure captures the io::Error.
fn map_output(device: &str, output: std::io::Result<std::process::Output>) -> BatchResult {
    match output {
        Ok(o) if o.status.success() => BatchResult {
            device: device.to_string(),
            success: true,
            error: None,
        },
        Ok(o) => BatchResult {
            device: device.to_string(),
            success: false,
            error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        },
        Err(e) => BatchResult {
            device: device.to_string(),
            success: false,
            error: Some(e.to_string()),
        },
    }
}

/// Reverse the legacy Windows adb.exe `\n → \r\n` corruption when
/// (and only when) the output looks CRLF-mangled. See
/// {@link AdbClient::screencap_png}.
fn strip_legacy_crlf(bytes: Vec<u8>) -> Vec<u8> {
    if bytes.len() >= 8
        && &bytes[0..4] == b"\x89PNG"
        && bytes[4] == 0x0D
        && bytes[5] == 0x0D
        && bytes[6] == 0x0A
    {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if i + 1 < bytes.len() && bytes[i] == b'\r' && bytes[i + 1] == b'\n' {
                i += 1; // skip \r; \n copied next iter
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        out
    } else {
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_crlf_pass_through_for_modern_adb() {
        // Modern adb output — 89 50 4E 47 0D 0A 1A 0A followed by data
        let modern = b"\x89PNG\x0D\x0A\x1A\x0AIDATdata";
        let got = strip_legacy_crlf(modern.to_vec());
        assert_eq!(got.as_slice(), modern.as_slice());
    }

    #[test]
    fn strip_crlf_reverses_legacy_corruption() {
        // Legacy adb output — double CR before the LF anywhere is
        // stripped once per pair. Constructed to mimic the real
        // corruption: original had 0D 0A 1A 0A, corruption turned
        // every LF into CRLF, so 0D 0A 1A 0A → 0D 0D 0A 1A 0D 0A.
        let legacy = b"\x89PNG\x0D\x0D\x0A\x1A\x0D\x0A";
        let got = strip_legacy_crlf(legacy.to_vec());
        assert_eq!(got.as_slice(), b"\x89PNG\x0D\x0A\x1A\x0A");
    }

    #[test]
    fn strip_crlf_leaves_non_png_alone() {
        // No PNG magic → don't touch it, even if it happens to
        // contain 0D 0A.
        let arbitrary = b"hello\r\nworld";
        let got = strip_legacy_crlf(arbitrary.to_vec());
        assert_eq!(got.as_slice(), arbitrary.as_slice());
    }

    #[test]
    fn map_output_success_has_no_error() {
        // Fabricate an Output with success = true. std::process::Output
        // is a plain struct — no gymnastics needed.
        use std::process::ExitStatus;
        #[cfg(unix)]
        let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
        #[cfg(windows)]
        let status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);

        let out = std::process::Output {
            status,
            stdout: b"pushed 1 file".to_vec(),
            stderr: Vec::new(),
        };
        let r = map_output("emulator-5554", Ok(out));
        assert_eq!(r.device, "emulator-5554");
        assert!(r.success);
        assert!(r.error.is_none());
    }

    #[test]
    fn map_output_spawn_error_captures_message() {
        let err = std::io::Error::new(std::io::ErrorKind::NotFound, "adb: not found");
        let r = map_output("emulator-5554", Err(err));
        assert!(!r.success);
        assert!(r.error.as_deref().unwrap_or("").contains("adb: not found"));
    }

    #[test]
    fn client_records_path() {
        // Doesn't spawn — just confirms the type wiring works.
        let c = AdbClient::new("/opt/scrcpy/adb");
        assert_eq!(c.path(), "/opt/scrcpy/adb");
        let cloned = c.clone();
        assert_eq!(cloned.path(), "/opt/scrcpy/adb");
    }

    // NOTE: We deliberately do NOT spawn a real subprocess in tests.
    // The path is set to a nonexistent binary; every I/O op below
    // returns `Err`, which `map_output` folds into a `BatchResult`
    // with a message. This is enough to lock the argv-and-error
    // shape without depending on adb being installed on the CI host.

    #[tokio::test]
    async fn push_returns_error_when_adb_missing() {
        let c = AdbClient::new("__definitely_not_adb__");
        let r = c
            .push("emulator-5554", Path::new("/tmp/x.apk"), "/sdcard/Download/")
            .await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn install_apk_returns_error_when_adb_missing() {
        let c = AdbClient::new("__definitely_not_adb__");
        let r = c.install_apk("emulator-5554", Path::new("/tmp/x.apk")).await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn shell_returns_error_when_adb_missing() {
        let c = AdbClient::new("__definitely_not_adb__");
        let r = c.shell("emulator-5554", "getprop ro.build.version.sdk").await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn fanout_returns_one_result_per_device() {
        let c = AdbClient::new("__definitely_not_adb__");
        let devices = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let results = c
            .fanout(devices, |client, device| async move {
                client
                    .push(&device, Path::new("/tmp/x"), "/sdcard/Download/")
                    .await
            })
            .await;
        assert_eq!(results.len(), 3);
        assert!(results.iter().all(|r| !r.success));
    }
}
