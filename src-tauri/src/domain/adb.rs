//! `AdbBridge` — port trait for `adb` operations, with two adapters.
//!
//! # What this module owns
//!
//! - The [`AdbBridge`] trait: the mockable surface (push, install_apk,
//!   shell, screencap_png, shell_output, connect, disconnect, pair).
//! - [`SystemAdb`]: the production adapter that spawns the real `adb`
//!   binary. Owns a single resolved executable path, the Windows-only
//!   `CREATE_NO_WINDOW` flag, and the CRLF-corruption reversal that
//!   legacy adb.exe applied to `screencap -p` output.
//! - The free function [`fanout`]: a fan-out primitive generic over
//!   any `AdbBridge + Clone + Send + Sync + 'static`. Not on the trait
//!   because it's a concurrency helper, not an adb verb.
//!
//! The mock adapter [`crate::testing::mock_adb::MockAdb`] lives under
//! `src/testing/` so integration tests in `tests/*.rs` can reach it.
//!
//! # Why a trait
//!
//! Before PR-11 this file held a plain struct `AdbClient`. ADR-002
//! parked trait-ification with the rule *"one adapter is a
//! hypothetical seam"* — deferring until a second consumer appeared.
//! PR-11 delivers that second consumer as `MockAdb`, giving script /
//! runner integration tests a way to assert argv and simulate output
//! without spawning `adb`. See docs/adr/ADR-008-adb-bridge-trait.md.
//!
//! # Contract
//!
//! Return types are byte-for-byte identical to the pre-PR-11 inherent
//! methods. `BatchResult` is the frozen IPC-surface type for the four
//! batch verbs (`push`, `install_apk`, `shell`, and any future
//! symmetric op). `shell_output`, `connect`, `disconnect`, `pair`
//! still return the raw `std::process::Output` because their callers
//! (`commands/adb.rs::adb_connect` etc.) parse stderr themselves —
//! normalising those to `BatchResult` would drift the IPC surface.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::process::Command as TokioCommand;
use tokio::time::timeout;

use crate::domain::process_guard;

// F5: `CREATE_NO_WINDOW` now lives in `domain/process_guard.rs` (the
// single source of truth for spawn policy); `cmd()` calls
// `process_guard::configure` below. The duplicate in `commands/mod.rs`
// is removed in the same change.

/// Row returned by the batch fan-out methods. Serialised as-is to
/// the frontend — do NOT rename fields (part of the frozen IPC
/// surface).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct BatchResult {
    pub device: String,
    pub success: bool,
    pub error: Option<String>,
}

// ── Port ────────────────────────────────────────────────────────────

/// Convenience alias for the Tauri State type. Every retrieval site
/// uses `app.state::<AdbState>()` to avoid the "compiles-but-panics"
/// pitfall of a typo'd type parameter on `app.state::<Arc<dyn ...>>()`.
///
/// See `lib.rs::setup` for the `app.manage(...)` registration and
/// `docs/adr/ADR-008-adb-bridge-trait.md` §"Amendment PR-11a".
pub type AdbState = Arc<dyn AdbBridge>;

/// The mockable `adb` surface. Two adapters: [`SystemAdb`]
/// (production) and [`crate::testing::mock_adb::MockAdb`] (tests).
///
/// # Object safety
///
/// All methods take `&self`, have no generic parameters, and do not
/// mention `Self` in return positions — so `dyn AdbBridge` compiles.
/// PR-11 itself uses only generics (`fanout<A: AdbBridge>`), so no
/// `dyn` is exercised in production; the capability is latent for
/// future callers that want to hold an `Arc<dyn AdbBridge>` in
/// Tauri State.
#[async_trait]
pub trait AdbBridge: Send + Sync {
    /// `adb -s <device> push <local> <remote>`.
    async fn push(&self, device: &str, local: &Path, remote: &str) -> BatchResult;

    /// `adb -s <device> install <apk>`.
    async fn install_apk(&self, device: &str, apk: &Path) -> BatchResult;

    /// `adb -s <device> shell <argv...>`. Returns a `BatchResult`
    /// (symmetric with the batch ops). For raw stdout, use
    /// [`Self::shell_output`].
    async fn shell(&self, device: &str, cmd: &str) -> BatchResult;

    /// `adb -s <device> shell <argv...>` returning raw `Output`.
    /// Used by single-device `adb_shell` which parses stdout itself.
    async fn shell_output(
        &self,
        device: &str,
        cmd: &str,
    ) -> std::io::Result<std::process::Output>;

    /// `adb connect <ip>` with a `timeout_secs` overall timeout.
    /// `Ok(None)` on timeout so the caller can distinguish
    /// "adb hung" from "adb rejected".
    async fn connect(
        &self,
        ip: &str,
        timeout_secs: u64,
    ) -> std::io::Result<Option<std::process::Output>>;

    /// `adb disconnect <ip>`.
    async fn disconnect(&self, ip: &str) -> std::io::Result<std::process::Output>;

    /// `adb pair <ip> <code>`.
    async fn pair(&self, ip: &str, code: &str) -> std::io::Result<std::process::Output>;

    /// `adb -s <device> exec-out screencap -p` with a 10 s timeout
    /// and legacy Windows CRLF-corruption reversal. Returns raw PNG
    /// bytes ready for the frontend.
    async fn screencap_png(&self, device: &str) -> Result<Vec<u8>, String>;

    /// `adb -s <device> forward --remove tcp:<host_port>`.
    ///
    /// Added in PR-11a to sever the last `domain/` reach-in on raw
    /// `create_command("adb")` (previously in
    /// `domain/control_cleanup.rs::remove_forward`). Errors from
    /// non-zero exit codes are folded into `Ok(())` because the
    /// pre-refactor contract was "swallow, device may already be
    /// gone" — only spawn-level `io::Error` propagates.
    async fn forward_remove(&self, device: &str, host_port: u16) -> std::io::Result<()>;

    /// `adb -s <device> forward tcp:<host_port> <remote_socket>`.
    ///
    /// Added in PR-11b for `commands/mirror.rs`'s scrcpy-server setup.
    /// Returns the raw `Output` so callers can inspect stderr for the
    /// user-visible error message on non-zero exit.
    async fn forward_tcp(
        &self,
        device: &str,
        host_port: u16,
        remote_socket: &str,
    ) -> std::io::Result<std::process::Output>;

    /// `adb kill-server`. Terminates the adb daemon.
    ///
    /// Added in PR-11b for the adb-side portion of `kill_adb`. The
    /// taskkill/pkill fallback in `commands/adb.rs::kill_adb` is NOT
    /// an adb operation and stays raw.
    async fn kill_server(&self) -> std::io::Result<std::process::Output>;
}

// ── Production adapter ──────────────────────────────────────────────

/// Facade over the real `adb` CLI, sharing a single resolved path.
///
/// `Arc<SystemAdb>` (or a bare `Clone`) is cheap — the struct is one
/// `Arc<str>` and makes no other heap allocations.
#[derive(Debug, Clone)]
pub struct SystemAdb {
    /// Resolved `adb[.exe]` path. `Arc<str>` so cloning the client
    /// is a refcount bump.
    path: Arc<str>,
}

impl SystemAdb {
    /// Construct with an already-resolved binary path. Prefer
    /// building via [`crate::domain::binary::BinaryResolver`] at the
    /// call site so all binary lookup lives in one place.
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
        let mut cmd = TokioCommand::new(&*self.path);
        // F5: `kill_on_drop` + CREATE_NO_WINDOW in one place. Every adb
        // command — short-lived `output()` or long-lived `spawn()` —
        // inherits the same baseline policy.
        crate::domain::process_guard::configure(&mut cmd);
        cmd
    }
}

#[async_trait]
impl AdbBridge for SystemAdb {
    async fn push(&self, device: &str, local: &Path, remote: &str) -> BatchResult {
        let output = self
            .cmd()
            .args(["-s", device, "push"])
            .arg(local.as_os_str())
            .arg(remote)
            .output()
            .await;
        map_output(device, output)
    }

    async fn install_apk(&self, device: &str, apk: &Path) -> BatchResult {
        let output = self
            .cmd()
            .args(["-s", device, "install"])
            .arg(apk.as_os_str())
            .output()
            .await;
        map_output(device, output)
    }

    async fn shell(&self, device: &str, cmd: &str) -> BatchResult {
        let output = self.shell_output(device, cmd).await;
        map_output(device, output)
    }

    async fn shell_output(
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

    async fn connect(
        &self,
        ip: &str,
        timeout_secs: u64,
    ) -> std::io::Result<Option<std::process::Output>> {
        // F5: `process_guard::spawn` sets `kill_on_drop(true)`, so on
        // timeout — when the `wait_with_output` future is dropped — the
        // adb client is killed automatically instead of being leaked.
        // (Previously the command came from bare `cmd().spawn()` with no
        // kill-on-drop, so the timed-out child survived as an orphan.)
        // `wait_with_output` is kept because it correctly drains piped
        // stdout/stderr and reaps the child in one shot; splitting wait
        // from output collection risks losing output if `wait()` closes
        // the pipe handles on some platforms.
        let child = process_guard::spawn(
            self.cmd()
                .arg("connect")
                .arg(ip)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        match timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
            Ok(res) => res.map(Some),
            // kill_on_drop fires here: the dropped child is reaped by
            // tokio's process driver. Caller decides what timeout means.
            Err(_) => Ok(None),
        }
    }

    async fn disconnect(&self, ip: &str) -> std::io::Result<std::process::Output> {
        self.cmd().args(["disconnect", ip]).output().await
    }

    async fn pair(&self, ip: &str, code: &str) -> std::io::Result<std::process::Output> {
        self.cmd().args(["pair", ip, code]).output().await
    }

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
    async fn screencap_png(&self, device: &str) -> Result<Vec<u8>, String> {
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

    async fn forward_remove(&self, device: &str, host_port: u16) -> std::io::Result<()> {
        // `.output()` returns `Err` only on spawn failure. Non-zero
        // exit (device already disconnected, forward already gone) is
        // an `Ok(Output)` with non-zero status — we deliberately
        // discard the status because that's exactly the case the old
        // `let _ = ...` pattern in `remove_forward` was tolerating.
        self.cmd()
            .args([
                "-s",
                device,
                "forward",
                "--remove",
                &format!("tcp:{}", host_port),
            ])
            .output()
            .await
            .map(|_| ())
    }

    async fn forward_tcp(
        &self,
        device: &str,
        host_port: u16,
        remote_socket: &str,
    ) -> std::io::Result<std::process::Output> {
        self.cmd()
            .args([
                "-s",
                device,
                "forward",
                &format!("tcp:{}", host_port),
                remote_socket,
            ])
            .output()
            .await
    }

    async fn kill_server(&self) -> std::io::Result<std::process::Output> {
        self.cmd().arg("kill-server").output().await
    }
}

// ── Additional inherent methods on SystemAdb ───────────────────────
//
// These stay off the trait because their return type (or `Send`
// bounds) don't fit `AdbBridge`'s object-safe / async-boxable
// contract. They're only called from `commands/mirror.rs`, which is
// production-only (no unit tests) — so no mockability is lost.

impl SystemAdb {
    /// `adb -s <device> shell <argv...>` **spawned** (not `output()`).
    /// Returns the live `Child` so the caller can `.kill().await;
    /// .wait().await;` later. Used by `commands/mirror.rs` to launch
    /// the scrcpy-server via `app_process`; the child stays alive for
    /// the duration of the mirror session.
    ///
    /// Deliberately NOT on the `AdbBridge` trait — returning `Child`
    /// through a `Box<dyn ChildLike>` port is the exact "hypothetical
    /// seam" ADR-002 forbids. mirror.rs is production-only; concrete
    /// dispatch is fine.
    pub async fn spawn_shell(
        &self,
        device: &str,
        argv: &[&str],
    ) -> std::io::Result<tokio::process::Child> {
        let mut cmd = self.cmd();
        cmd.args(["-s", device, "shell"]);
        cmd.args(argv);
        // scrcpy-server writes its `[server] INFO/ERROR` lines to
        // STDOUT and Java exception stacks to STDERR (verified against
        // the bundled server 5.0.1). Both pipes MUST be captured and
        // drained continuously: discarding stdout hides every server
        // error, and leaving either pipe unread fills the OS buffer,
        // blocks the child on its next write and hangs the mirror.
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // F5: supervised spawn — `cmd()` already set kill_on_drop;
        // `spawn()` additionally registers the child with the Windows
        // Job Object (and re-applies the idempotent baseline policy).
        let mut child = process_guard::spawn(&mut cmd)?;

        // Drain both streams into the process-wide log sink (installed
        // by lib.rs setup → `scrcpy-log` Tauri event → frontend
        // LogPanel + launching terminal). Spawning the readers here —
        // not at the call site — keeps the two mirror paths (headless
        // control + video) identical and means callers only ever see a
        // plain `Child`.
        let device_tag = device.to_string();
        if let Some(stdout) = child.stdout.take() {
            let tag = device_tag.clone();
            tokio::spawn(async move {
                drain_server_lines(
                    tokio::io::BufReader::new(stdout),
                    &tag,
                    crate::domain::log_sink::emit,
                )
                .await;
            });
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                drain_server_lines(
                    tokio::io::BufReader::new(stderr),
                    &device_tag,
                    crate::domain::log_sink::emit,
                )
                .await;
            });
        }

        Ok(child)
    }
}

/// Drain a scrcpy-server output stream line-by-line, forwarding each
/// line to `emit`.
///
/// Kept as a free function over `AsyncBufRead` (rather than inline in
/// `spawn_shell`) so the drain behaviour can be unit-tested without
/// spawning a real `adb` process. `emit` is a plain `fn` pointer — the
/// production caller passes `crate::domain::log_sink::emit`.
///
/// The caller must run this to completion for the lifetime of the
/// child. If the pipe is left unread, a chatty JVM fills the OS pipe
/// buffer, blocks on its next write, and never emits a video frame —
/// the symptom is `read codec id: early eof` with no log explaining it.
pub(crate) async fn drain_server_lines<R, E>(
    reader: R,
    device_tag: &str,
    emit: E,
) where
    R: tokio::io::AsyncBufRead + Unpin,
    E: Fn(String),
{
    use tokio::io::AsyncBufReadExt;
    let mut lines = reader.lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => emit(format!("[scrcpy-server {}] {}", device_tag, line)),
            Ok(None) => break, // child exited / stream closed
            Err(e) => {
                emit(format!(
                    "[scrcpy-server {}] output read error: {}",
                    device_tag, e
                ));
                break;
            }
        }
    }
}

// ── Fan-out primitive ───────────────────────────────────────────────
//
// Not a trait method: `fanout` is a concurrency helper, not an adb
// verb, and expressing it as `async fn fanout<F: Fn(Self, ...)>` on
// an object-safe trait is awkward. Free function keeps callers
// `dyn`-free while working uniformly against `SystemAdb` and
// `MockAdb`.

/// Fan `op` across `devices` concurrently and collect the per-device
/// `BatchResult`s. Order of results is unspecified — pre-PR-9 code
/// discarded joined-task failures via `if let Ok(r)`, mirrored here.
///
/// `A: Clone` lets each spawned task own a copy of the adapter
/// (`Arc` refcount bump for `SystemAdb`; `Arc<Mutex>` refcount bump
/// for `MockAdb`).
pub async fn fanout<A, F, Fut>(adb: &A, devices: Vec<String>, op: F) -> Vec<BatchResult>
where
    A: AdbBridge + Clone + Send + Sync + 'static,
    F: Fn(A, String) -> Fut + Send + Sync + 'static + Clone,
    Fut: std::future::Future<Output = BatchResult> + Send + 'static,
{
    let mut handles = Vec::with_capacity(devices.len());
    for device in devices {
        let adb = adb.clone();
        let op = op.clone();
        handles.push(tokio::spawn(async move { op(adb, device).await }));
    }
    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }
    results
}

// ── Shared helpers ──────────────────────────────────────────────────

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
/// [`SystemAdb::screencap_png`].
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

/// Compile-time canary: `AdbBridge` stays object-safe.
///
/// If any future addition (a generic method parameter, `Self` in a
/// return type, an `async fn` without `#[async_trait]`) breaks
/// object safety, this line fails to compile.
#[allow(dead_code)]
fn _assert_object_safe(_: &dyn AdbBridge) {}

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
    fn system_adb_records_path() {
        // Doesn't spawn — just confirms the type wiring works.
        let c = SystemAdb::new("/opt/scrcpy/adb");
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
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c
            .push("emulator-5554", Path::new("/tmp/x.apk"), "/sdcard/Download/")
            .await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn install_apk_returns_error_when_adb_missing() {
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c.install_apk("emulator-5554", Path::new("/tmp/x.apk")).await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn shell_returns_error_when_adb_missing() {
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c.shell("emulator-5554", "getprop ro.build.version.sdk").await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    #[tokio::test]
    async fn fanout_over_system_adb_returns_one_result_per_device() {
        // Proves the free `fanout` composes with `SystemAdb`.
        let c = SystemAdb::new("__definitely_not_adb__");
        let devices = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let results = fanout(&c, devices, |client, device| async move {
            client
                .push(&device, Path::new("/tmp/x"), "/sdcard/Download/")
                .await
        })
        .await;
        assert_eq!(results.len(), 3);
        assert!(results.iter().all(|r| !r.success));
    }

    // PR-11 acceptance test: prove trait dispatch works on the real
    // adapter. If someone accidentally re-adds an inherent `push`
    // shadowing the trait method, this call still resolves the trait
    // impl and the behaviour we care about is preserved.
    #[tokio::test]
    async fn system_adb_push_via_trait_fails_on_bad_binary() {
        let c: &dyn AdbBridge = &SystemAdb::new("__definitely_not_adb__");
        let r = c
            .push("emulator-5554", Path::new("/tmp/x.apk"), "/sdcard/Download/")
            .await;
        assert!(!r.success);
        assert!(r.error.is_some());
    }

    // PR-11b: two new trait methods. Spawn-error path verifies the
    // argv is being handed to the underlying `TokioCommand` (same
    // pattern as the existing `push_returns_error_when_adb_missing`).
    #[tokio::test]
    async fn forward_tcp_returns_error_when_adb_missing() {
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c
            .forward_tcp("emulator-5554", 27183, "localabstract:scrcpy_deadbeef")
            .await;
        assert!(r.is_err(), "expected spawn-level Err for missing adb");
    }

    #[tokio::test]
    async fn kill_server_returns_error_when_adb_missing() {
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c.kill_server().await;
        assert!(r.is_err(), "expected spawn-level Err for missing adb");
    }

    // PR-11b: SystemAdb::spawn_shell is inherent (not on trait).
    // Spawn-error is the path this test locks — a resolved-but-nonexistent
    // adb path fails at `.spawn()` before argv even matters.
    #[tokio::test]
    async fn spawn_shell_returns_error_when_adb_missing() {
        let c = SystemAdb::new("__definitely_not_adb__");
        let r = c.spawn_shell("emulator-5554", &["echo", "hi"]).await;
        assert!(r.is_err(), "expected spawn-level Err for missing adb");
    }

    // A: scrcpy-server stdout/stderr must be drained into the log sink
    // — this is the only signal when the JVM dies before writing a
    // codec id (`read codec id: early eof`). Verifies every line
    // arrives, tagged with the device serial, in order, without
    // needing a real device. Server INFO/ERROR goes to stdout, Java
    // stacks to stderr; both use this same drain path.
    #[tokio::test]
    async fn drain_server_lines_forwards_tagged_lines() {
        use super::drain_server_lines;
        use std::sync::{Arc, Mutex};

        let collected = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = collected.clone();
        let bytes = b"[server] INFO: starting\n[server] ERROR: codec init failed\n";
        let reader = tokio::io::BufReader::new(&bytes[..]);

        drain_server_lines(reader, "emulator-5554", move |line| {
            sink.lock().unwrap().push(line);
        })
        .await;

        assert_eq!(
            *collected.lock().unwrap(),
            vec![
                "[scrcpy-server emulator-5554] [server] INFO: starting".to_string(),
                "[scrcpy-server emulator-5554] [server] ERROR: codec init failed".to_string(),
            ]
        );
    }
}
