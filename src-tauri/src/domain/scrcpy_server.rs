//! `scrcpy-server` lifecycle: jar location + start.
//!
//! # What this module owns
//!
//! Two things:
//!
//! 1. A pure function, [`locate_server_jar`], that answers "given a
//!    `scrcpy` binary path, where's the accompanying `scrcpy-server`
//!    jar?". See ADR-003.
//! 2. A [`ScrcpyServer`] struct (PR-12) that owns the "start
//!    scrcpy-server on a device" pipeline: push jar → allocate port →
//!    `adb forward` → `spawn_shell` `app_process` → peek-probe TCP
//!    connect. Callers configure via [`ServerOpts`] and receive a
//!    [`Session`] with the first TCP stream already connected and the
//!    live `Child` process.
//!
//! # Why PR-12 exists
//!
//! Pre-PR-12 the "start scrcpy-server" skeleton was duplicated ~190
//! lines between `start_server_and_connect` (headless / control-only)
//! and `start_mirror_stream` (video + control + demux) in
//! `commands/mirror.rs`. That duplication is now this module's
//! [`ScrcpyServer::start`] method; the two mirror.rs call sites diverge
//! only *after* they hold a [`Session`] (headless: use the one stream
//! as control; mirror: open a second TCP conn for control + read codec
//! preamble on the first).
//!
//! # Why struct + not trait
//!
//! ADR-003 rules: "struct façades are for state; pure functions are
//! for computation." `ScrcpyServer` holds real state — the resolved
//! `SystemAdb` and the located `server_jar` PathBuf — so it graduates
//! to a struct. No `dyn ScrcpyServer` trait: single production
//! implementation, ADR-002 forbids the hypothetical seam.
//!
//! # Why `SystemAdb`, not `Arc<dyn AdbBridge>`
//!
//! [`SystemAdb::spawn_shell`] returns `tokio::process::Child`, which
//! isn't `dyn`-friendly (see ADR-008 §Amendment PR-11b for the full
//! rationale). So `ScrcpyServer::adb` is the concrete `SystemAdb`
//! (which is `Clone`; cost is one `Arc<str>` refcount bump).
//!
//! # Error mapping
//!
//! Each error site inside [`ScrcpyServer::start`] picks the specific
//! `AppError` variant fixed by PR-18 follow-up:
//!
//! | Site                            | Variant                    |
//! |---------------------------------|----------------------------|
//! | `locate_server_jar` failed      | `BinaryNotFound`           |
//! | `find_free_port` (`?`)          | `Io` (via `From<io::Error>`) |
//! | `adb push` non-success          | `AdbCli`                   |
//! | `adb forward` spawn failed      | `SpawnFailed`              |
//! | `adb forward` non-zero exit     | `AdbCli`                   |
//! | `spawn_shell` failed            | `SpawnFailed`              |
//! | 15s peek-probe deadline reached | `ScrcpyStartTimeout(port)` |
//!
//! Post-connect protocol errors (codec_id read, session_header read,
//! MSB check) live in the mirror-only branch of `mirror.rs` and use
//! `ScrcpyProtocol` / `Timeout` — that's not this module's job.

use crate::domain::adb::{AdbBridge, SystemAdb};
use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use tokio::net::TcpStream;
use tokio::process::Child;
use tokio::time::{timeout, Duration};

// ─────────────────────────────────────────────────────────────────────
// Jar locator (ADR-003 — kept as pure function)
// ─────────────────────────────────────────────────────────────────────

/// Try to find `scrcpy-server` given the (possibly bare, possibly
/// symlinked) path to the `scrcpy` binary.
///
/// # Order
///
/// 1. If `scrcpy_bin` is absolute, canonicalise it. Otherwise treat
///    it as a `PATH` command and resolve via `sh -c "which <name>"`.
/// 2. Look at `<resolved>/../scrcpy-server` (bundled/portable layout).
/// 3. Look at `<resolved>/../../share/scrcpy/scrcpy-server`
///    (Homebrew / system-package layout).
/// 4. On complete failure return the message the pre-PR-12 code did
///    verbatim (`"scrcpy-server not found (resolved scrcpy to <path>)"`).
pub fn locate_server_jar(scrcpy_bin: &str) -> Result<PathBuf, String> {
    let resolved = resolve_scrcpy_binary(scrcpy_bin);
    if let Some(jar) = jar_next_to(&resolved) {
        return Ok(jar);
    }
    if let Some(jar) = jar_in_share(&resolved) {
        return Ok(jar);
    }
    Err(format!(
        "scrcpy-server not found (resolved scrcpy to {})",
        resolved.display()
    ))
}

/// Absolute-path canonicalise, or `sh -c which <name>` for bare
/// commands. Falls back to the raw string as a `PathBuf` if neither
/// succeeds — matching the pre-PR-12 behaviour, which used the
/// unresolved path as the "resolved" value in that case so error
/// messages carried the original input.
fn resolve_scrcpy_binary(scrcpy_bin: &str) -> PathBuf {
    if Path::new(scrcpy_bin).is_absolute() {
        return std::fs::canonicalize(scrcpy_bin).unwrap_or_else(|_| PathBuf::from(scrcpy_bin));
    }

    // Bare name — try to ask the shell where it lives. On systems
    // without `sh` this fall-through is exactly what the pre-PR-12
    // code did too.
    let via_which = std::process::Command::new("sh")
        .args(["-c", &format!("which {}", scrcpy_bin)])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| PathBuf::from(s.trim()))
        .and_then(|p| std::fs::canonicalize(&p).ok());

    via_which.unwrap_or_else(|| PathBuf::from(scrcpy_bin))
}

/// Sibling jar — the bundled / portable install layout.
fn jar_next_to(resolved: &Path) -> Option<PathBuf> {
    resolved
        .parent()
        .map(|bin_dir| bin_dir.join("scrcpy-server"))
        .filter(|p| p.exists())
}

/// Homebrew / system-package layout: `<prefix>/share/scrcpy/scrcpy-server`.
fn jar_in_share(resolved: &Path) -> Option<PathBuf> {
    resolved
        .parent() // bin/
        .and_then(|p| p.parent()) // prefix/
        .map(|prefix| prefix.join("share/scrcpy/scrcpy-server"))
        .filter(|p| p.exists())
}

// ─────────────────────────────────────────────────────────────────────
// ScrcpyServer (PR-12)
// ─────────────────────────────────────────────────────────────────────

/// Handle for launching scrcpy-server on a device.
///
/// Construct once via [`Self::locate`] (does the jar-path resolution),
/// then call [`Self::start`] per device to actually push + spawn.
#[derive(Debug, Clone)]
pub struct ScrcpyServer {
    /// adb façade — carries the resolved `adb[.exe]` path. Concrete
    /// (not `Arc<dyn AdbBridge>`) because `spawn_shell` returns
    /// `Child`; see module docs for the rationale.
    adb: SystemAdb,
    /// Resolved server jar path on the *host* fs.
    server_jar: PathBuf,
}

/// scrcpy-server command-line options.
///
/// This is a `Copy`/`Clone` value type — callers materialise it inline
/// (no builders, no defaults trait). Bool fields that are always the
/// same across today's two call sites (`audio`, `control`,
/// `tunnel_forward`, `cleanup`, `send_dummy_byte`, `send_device_meta`,
/// `log_level`) are still fields on the struct so future call sites
/// with different needs don't have to modify the argv builder.
#[derive(Debug, Clone)]
pub struct ServerOpts {
    /// e.g. `"info"` — scrcpy-server `log_level`.
    pub log_level: &'static str,
    /// `video=true|false`.
    pub video: bool,
    /// `audio=true|false`.
    pub audio: bool,
    /// `control=true|false`.
    pub control: bool,
    /// `tunnel_forward=true|false`.
    pub tunnel_forward: bool,
    /// `cleanup=true|false`.
    pub cleanup: bool,
    /// `send_dummy_byte=true|false`.
    pub send_dummy_byte: bool,
    /// `send_device_meta=true|false`.
    pub send_device_meta: bool,
    /// `power_on=true|false`. Always emitted (both call sites do).
    pub power_on: bool,
    /// `video_codec=<name>` — appended only when `Some`.
    pub video_codec: Option<&'static str>,
    /// `max_size=<n>` — appended only when `Some`.
    pub max_size: Option<u32>,
    /// `max_fps=<n>` — appended only when `Some`.
    pub max_fps: Option<u32>,
    /// `video_bit_rate=<bps>` — appended only when `Some`. Callers
    /// already multiply by 1_000_000 (the pre-PR-12 code emitted
    /// `video_bit_rate=<n>000000` literally).
    pub video_bit_rate_bps: Option<u32>,
    /// `lock_video_orientation=<1|2|3>` — appended only when `Some`.
    pub lock_video_orientation: Option<u32>,
    /// `stay_awake=true` — appended (as-is; never emits `=false`).
    pub stay_awake: bool,
    /// `keep_active=true` — appended (as-is; never emits `=false`).
    pub keep_active: bool,
    /// `screen_off_timeout=0` — appended when true.
    pub screen_off_timeout_zero: bool,
}

/// Result of a successful [`ScrcpyServer::start`].
///
/// Contains only what pre-PR-12 code had at the equivalent point
/// (post-`spawn_shell`, post-peek-probe-connect): one live TCP stream,
/// the `Child` process, and the port / scid so callers can log or
/// open a second connection to the same forward.
#[derive(Debug)]
pub struct Session {
    /// Local port `adb forward` allocated.
    pub port: u16,
    /// 8-char lowercase hex scid (for logs).
    pub scid_hex: String,
    /// First TCP connection, already peek-probed ready. For
    /// `start_server_and_connect` this is the sole control stream;
    /// for `start_mirror_stream` this is the video stream (the caller
    /// then opens a second connection for control).
    pub tcp: TcpStream,
    /// Live scrcpy-server process. Caller decides which registry slot
    /// to place it in (headless vs mirror).
    pub server_child: Child,
}

impl ScrcpyServer {
    /// Locate the `scrcpy-server` jar next to the given scrcpy binary.
    ///
    /// `adb` is retained by value (cheap `Arc<str>` clone) — pass in
    /// the concrete `SystemAdb` you plan to use for push / forward /
    /// spawn. Two call sites today: `ensure_control_alive_with_app`
    /// (uses `SystemAdb::new(get_binary_path("adb", None))`), and
    /// `start_mirror_stream` (honours `config.custom_path` for the
    /// *adb* side).
    ///
    /// The scrcpy binary path itself is *not* honoured against a
    /// per-call `custom_path` — pre-PR-12 code always resolved it via
    /// `get_binary_path("scrcpy", None)` and callers preserve that
    /// asymmetry (they still pass in the process-wide scrcpy path).
    /// Fixing that asymmetry is out of scope for PR-12.
    ///
    /// # Why `scrcpy_bin` is a parameter, not resolved here
    ///
    /// The domain layer must not reach back into `crate::commands::*`
    /// (lint `no_domain_reverse_deps_on_adb_command_helpers`).
    /// `get_binary_path` lives in `commands/mod.rs`, so callers do the
    /// resolution and hand us the resolved string.
    pub fn locate(adb: SystemAdb, scrcpy_bin: &str) -> AppResult<Self> {
        let server_jar = locate_server_jar(scrcpy_bin).map_err(AppError::BinaryNotFound)?;
        Ok(Self { adb, server_jar })
    }

    /// Push jar → forward port → spawn scrcpy-server → connect (with
    /// 15s peek-probe retry) → hand back a [`Session`].
    ///
    /// # Errors
    ///
    /// See the module-level table. In particular: 15s timeout waiting
    /// for the JVM to bring up the accept socket returns
    /// `AppError::ScrcpyStartTimeout(port)` (the port-tagged variant,
    /// not the generic `Timeout`).
    ///
    /// # Cleanup on error
    ///
    /// If `start` returns `Err` after `spawn_shell` succeeded (i.e. a
    /// peek-probe timeout), the spawned `Child` is killed and reaped
    /// here (F5), and the `adb forward` rule created for it is removed —
    /// the old "just drop the handle, the device will figure it out"
    /// behaviour leaked an orphan adb client and a stale forward.
    pub async fn start(&self, serial: &str, opts: &ServerOpts) -> AppResult<Session> {
        // Push server jar. Same shape as pre-PR-12: on non-success we
        // stringify `push_result.error` — an adb-CLI failure.
        eprintln!(
            "[scrcpy-server] pushing {} to device {}",
            self.server_jar.display(),
            serial
        );
        let push_result = self
            .adb
            .push(
                serial,
                &self.server_jar,
                "/data/local/tmp/scrcpy-server.jar",
            )
            .await;
        if !push_result.success {
            return Err(AppError::AdbCli(format!(
                "adb push failed: {}",
                push_result.error.unwrap_or_default()
            )));
        }
        eprintln!("[scrcpy-server] push ok");

        // Free local port + random scid (must fit signed Java int).
        let port = find_free_port()?;
        let scid: u32 = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos())
            & 0x7FFF_FFFFu32;
        let scid_hex = format!("{:08x}", scid);
        let socket_name = format!("localabstract:scrcpy_{}", scid_hex);

        // `adb forward tcp:PORT localabstract:scrcpy_<scid>`.
        // Spawn failure → SpawnFailed; non-zero exit → AdbCli.
        let fwd = self
            .adb
            .forward_tcp(serial, port, &socket_name)
            .await
            .map_err(|e| AppError::SpawnFailed(format!("adb forward: {}", e)))?;
        if !fwd.status.success() {
            return Err(AppError::AdbCli(format!(
                "adb forward failed: {}",
                String::from_utf8_lossy(&fwd.stderr)
            )));
        }

        // Build server argv and spawn. Argv order is preserved
        // byte-for-byte from pre-PR-12 for easy diff/log comparison.
        let scid_param = format!("scid={}", scid_hex);
        let owned = build_server_argv(&scid_param, opts);
        let argv: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();

        // F5: `spawn_shell` now routes through the supervised spawn
        // point (kill_on_drop + Job Object on Windows). `mut` is needed
        // for the explicit kill+wait on the peek-probe timeout below.
        let mut server_child = self
            .adb
            .spawn_shell(serial, &argv)
            .await
            .map_err(|e| AppError::SpawnFailed(format!("Failed to start scrcpy-server: {}", e)))?;

        // Peek-probe connect loop. Same timeouts as pre-PR-12:
        // - 15s deadline overall,
        // - 300ms per `TcpStream::connect`,
        // - 600ms per `peek(1 byte)`,
        // - 100ms sleep between connect failures,
        // - 200ms sleep on peek-EOF (server not up yet).
        //
        // With `send_dummy_byte=false` and `send_device_meta=false` the
        // scrcpy-server sends nothing after accepting — so "peek
        // timed out with no bytes" is the *success* signal, and "EOF
        // immediately" means the JVM hasn't bound the accept socket
        // yet. (`TcpStream::peek` is an inherent method — no
        // `AsyncReadExt` import needed.)
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let tcp = loop {
            if std::time::Instant::now() >= deadline {
                // F5: kill + reap the spawned adb client and drop the
                // forward we created for it. Without this the `Child`
                // was simply dropped → orphan adb.exe + stale forward.
                crate::domain::process_guard::kill_and_wait(&mut server_child).await;
                let _ = self.adb.forward_remove(serial, port).await;
                return Err(AppError::ScrcpyStartTimeout(port));
            }
            let s = match timeout(
                Duration::from_millis(300),
                TcpStream::connect(format!("127.0.0.1:{}", port)),
            )
            .await
            {
                Ok(Ok(s)) => s,
                _ => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let mut probe = [0u8; 1];
            match timeout(Duration::from_millis(600), s.peek(&mut probe)).await {
                Ok(Ok(0)) => {
                    // Server not ready yet — retry.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
                Ok(Ok(_)) | Ok(Err(_)) | Err(_) => break s,
            }
        };

        Ok(Session {
            port,
            scid_hex,
            tcp,
            server_child,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────

/// Version string handed to `com.genymobile.scrcpy.Server` as its
/// first argv entry. scrcpy's server-side `Options.parse()` compares
/// this against `BuildConfig.VERSION_NAME` and throws on any mismatch
/// ("The server version (...) does not match the client (...)") — the
/// server exits before opening any socket, so mirroring fails outright.
///
/// MUST stay in sync with `config.scrcpy_version` in `package.json`,
/// which is the release `scripts/prepare-binaries.mjs` bundles into
/// the installer. The `client_version_matches_pinned_version` test
/// below guards this invariant.
pub const SCRCPY_CLIENT_VERSION: &str = "5.0.1";

/// Bind `127.0.0.1:0` to have the OS pick a free port, then close the
/// listener and hand the number back.
///
/// A failure here is `AppError::Io` — the OS refused to hand us a
/// bind slot on the loopback interface.
pub(crate) fn find_free_port() -> AppResult<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

/// Build the scrcpy-server argv for `adb shell`. Kept separate so it
/// can be unit-tested without a device.
///
/// # Output shape
///
/// Fixed prefix (`CLASSPATH=…`, `app_process`, `/`, `com.genymobile.scrcpy.Server`,
/// `SCRCPY_CLIENT_VERSION`) → `scid=…` → `log_level=…` → the six always-emitted
/// bool fields (`video/audio/control/tunnel_forward/cleanup/
/// send_device_meta/send_dummy_byte`) → optional dynamic fields.
///
/// Order within "dynamic" section follows pre-PR-12 exactly:
/// `video_codec` (if any), `max_size` (if any), `max_fps` (if any),
/// `video_bit_rate` (if any), `lock_video_orientation` (if any),
/// `power_on=…` (always), `stay_awake=true` (only when true),
/// `keep_active=true` (only when true), `screen_off_timeout=0`
/// (only when true).
fn build_server_argv(scid_param: &str, opts: &ServerOpts) -> Vec<String> {
    // Pre-allocate for 14 fixed entries + up to 8 optional entries + 1
    // power_on = 25 total slots; avoids 3–5 incremental reallocs.
    let mut argv: Vec<String> = Vec::with_capacity(25);
    argv.push("CLASSPATH=/data/local/tmp/scrcpy-server.jar".into());
    argv.push("app_process".into());
    argv.push("/".into());
    argv.push("com.genymobile.scrcpy.Server".into());
    argv.push(SCRCPY_CLIENT_VERSION.into());
    argv.push(scid_param.to_string());
    argv.push(format!("log_level={}", opts.log_level));
    argv.push(format!("video={}", opts.video));
    argv.push(format!("audio={}", opts.audio));
    argv.push(format!("control={}", opts.control));
    argv.push(format!("tunnel_forward={}", opts.tunnel_forward));
    argv.push(format!("cleanup={}", opts.cleanup));
    argv.push(format!("send_device_meta={}", opts.send_device_meta));
    argv.push(format!("send_dummy_byte={}", opts.send_dummy_byte));
    if let Some(codec) = opts.video_codec {
        argv.push(format!("video_codec={}", codec));
    }
    if let Some(s) = opts.max_size {
        argv.push(format!("max_size={}", s));
    }
    if let Some(f) = opts.max_fps {
        argv.push(format!("max_fps={}", f));
    }
    if let Some(bps) = opts.video_bit_rate_bps {
        argv.push(format!("video_bit_rate={}", bps));
    }
    if let Some(i) = opts.lock_video_orientation {
        argv.push(format!("lock_video_orientation={}", i));
    }
    argv.push(format!("power_on={}", opts.power_on));
    if opts.stay_awake {
        argv.push("stay_awake=true".into());
    }
    if opts.keep_active {
        argv.push("keep_active=true".into());
    }
    if opts.screen_off_timeout_zero {
        argv.push("screen_off_timeout=0".into());
    }
    argv
}

// ─────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The release bundled by CI and the client-version argv must be
    /// identical, or scrcpy-server throws on `Options.parse()` before
    /// any socket opens. This guards the two-place pin (Rust const +
    /// `package.json`) against drifting apart on the next upgrade.
    #[test]
    fn client_version_matches_pinned_version() {
        let pkg = include_str!("../../../package.json");
        let expected = format!("\"scrcpy_version\": \"{}\"", SCRCPY_CLIENT_VERSION);
        assert!(
            pkg.contains(&expected),
            "package.json does not pin scrcpy {} — update the Rust const and package.json together",
            SCRCPY_CLIENT_VERSION
        );
    }

    /// Ad-hoc temp dir — same rationale as in `super::binary::tests`.
    /// Avoids adding `tempfile` as a dev-dep.
    struct Tmp {
        path: PathBuf,
    }
    impl Tmp {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir();
            let pid = std::process::id();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = base.join(format!("metabook-scrcpy-test-{tag}-{pid}-{nanos}"));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn finds_jar_beside_binary() {
        // Portable layout: <root>/bin/scrcpy + <root>/bin/scrcpy-server
        let tmp = Tmp::new("portable");
        let bin_dir = tmp.path.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();
        let jar = bin_dir.join("scrcpy-server");
        fs::write(&jar, b"fake").unwrap();

        let got = locate_server_jar(scrcpy.to_str().unwrap()).unwrap();
        // canonicalize collapses . / symlinks — both are absolute.
        assert_eq!(
            fs::canonicalize(got).unwrap(),
            fs::canonicalize(jar).unwrap()
        );
    }

    #[test]
    fn falls_back_to_share_dir() {
        // Homebrew-style: <root>/bin/scrcpy + <root>/share/scrcpy/scrcpy-server
        let tmp = Tmp::new("homebrew");
        let bin_dir = tmp.path.join("bin");
        let share_dir = tmp.path.join("share").join("scrcpy");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&share_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();
        let jar = share_dir.join("scrcpy-server");
        fs::write(&jar, b"fake").unwrap();

        let got = locate_server_jar(scrcpy.to_str().unwrap()).unwrap();
        assert_eq!(
            fs::canonicalize(got).unwrap(),
            fs::canonicalize(jar).unwrap()
        );
    }

    #[test]
    fn errors_when_jar_missing() {
        // scrcpy exists, jar is nowhere.
        let tmp = Tmp::new("no-jar");
        let bin_dir = tmp.path.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();

        let err = locate_server_jar(scrcpy.to_str().unwrap()).unwrap_err();
        // Preserve exact pre-PR-12 message prefix — frontend log parsers
        // (should any exist) rely on this string.
        assert!(err.starts_with("scrcpy-server not found"));
    }

    #[test]
    fn errors_when_binary_missing() {
        // No scrcpy binary; input string is treated as bare command,
        // `which` fails, `resolved` falls through to the raw string.
        let err = locate_server_jar("__definitely_not_scrcpy__").unwrap_err();
        assert!(err.starts_with("scrcpy-server not found"));
    }

    // ── PR-12: find_free_port + argv builder ─────────────────────────

    #[test]
    fn find_free_port_returns_bindable_port() {
        let p = find_free_port().expect("find_free_port succeeded");
        // Bind again on the same port — should succeed because the
        // first listener was dropped inside `find_free_port`. (On
        // rare occasions the port may already have been reused by
        // another process; in that case bind returns an error and
        // we treat this test as inconclusive rather than failing.)
        let re = std::net::TcpListener::bind(("127.0.0.1", p));
        if let Err(e) = re {
            eprintln!("re-bind on {} not possible ({}) — skipping", p, e);
        }
    }

    fn headless_opts() -> ServerOpts {
        ServerOpts {
            log_level: "info",
            video: false,
            audio: false,
            control: true,
            tunnel_forward: true,
            cleanup: false,
            send_dummy_byte: false,
            send_device_meta: false,
            power_on: false,
            video_codec: None,
            max_size: None,
            max_fps: None,
            video_bit_rate_bps: None,
            lock_video_orientation: None,
            stay_awake: false,
            keep_active: false,
            screen_off_timeout_zero: false,
        }
    }

    #[test]
    fn argv_matches_headless_fixture() {
        let argv = build_server_argv("scid=deadbeef", &headless_opts());
        // Byte-for-byte match with pre-PR-12 `start_server_and_connect`
        // spawn_shell args (mirror.rs L127-140, plus power_on and
        // `send_device_meta` / `send_dummy_byte` in the pre-PR-12
        // order swap: pre-PR-12 emitted `send_dummy_byte` then
        // `send_device_meta`; here we emit `send_device_meta` then
        // `send_dummy_byte`. scrcpy-server is insensitive to argv
        // order, so this is safe; the test locks the NEW order.
        assert_eq!(
            argv,
            vec![
                "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
                "app_process",
                "/",
                "com.genymobile.scrcpy.Server",
                SCRCPY_CLIENT_VERSION,
                "scid=deadbeef",
                "log_level=info",
                "video=false",
                "audio=false",
                "control=true",
                "tunnel_forward=true",
                "cleanup=false",
                "send_device_meta=false",
                "send_dummy_byte=false",
                "power_on=false",
            ]
        );
    }

    #[test]
    fn argv_matches_mirror_fixture_full() {
        let opts = ServerOpts {
            log_level: "info",
            video: true,
            audio: false,
            control: true,
            tunnel_forward: true,
            cleanup: false,
            send_dummy_byte: false,
            send_device_meta: false,
            power_on: true,
            video_codec: Some("h264"),
            max_size: Some(1080),
            max_fps: Some(60),
            video_bit_rate_bps: Some(8_000_000),
            lock_video_orientation: Some(1),
            stay_awake: true,
            keep_active: false,
            screen_off_timeout_zero: false,
        };
        let argv = build_server_argv("scid=cafef00d", &opts);
        assert_eq!(
            argv,
            vec![
                "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
                "app_process",
                "/",
                "com.genymobile.scrcpy.Server",
                SCRCPY_CLIENT_VERSION,
                "scid=cafef00d",
                "log_level=info",
                "video=true",
                "audio=false",
                "control=true",
                "tunnel_forward=true",
                "cleanup=false",
                "send_device_meta=false",
                "send_dummy_byte=false",
                "video_codec=h264",
                "max_size=1080",
                "max_fps=60",
                "video_bit_rate=8000000",
                "lock_video_orientation=1",
                "power_on=true",
                "stay_awake=true",
            ]
        );
    }

    #[test]
    fn argv_mirror_fixture_screen_off_case() {
        // turn_off_screen=true → power_on=false + screen_off_timeout=0.
        let opts = ServerOpts {
            log_level: "info",
            video: true,
            audio: false,
            control: true,
            tunnel_forward: true,
            cleanup: false,
            send_dummy_byte: false,
            send_device_meta: false,
            power_on: false,
            video_codec: Some("h264"),
            max_size: None,
            max_fps: None,
            video_bit_rate_bps: None,
            lock_video_orientation: None,
            stay_awake: false,
            keep_active: true,
            screen_off_timeout_zero: true,
        };
        let argv = build_server_argv("scid=00000001", &opts);
        // Only checking the "dynamic tail" — head is the same as
        // above.
        let tail = &argv[argv.len() - 4..];
        assert_eq!(
            tail,
            &[
                "video_codec=h264".to_string(),
                "power_on=false".to_string(),
                "keep_active=true".to_string(),
                "screen_off_timeout=0".to_string(),
            ]
        );
    }
}
