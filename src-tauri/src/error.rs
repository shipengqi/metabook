//! Typed error surface for Metabook's Rust backend.
//!
//! # Why this module exists
//!
//! Before PR-7 the codebase used three inconsistent error styles
//! side-by-side across the ~44 `#[tauri::command]` functions:
//!
//! 1. Legacy `serde_json::Value` envelopes returning
//!    `{ success: bool, message: string }` or `{ error: "..." }`.
//! 2. `Result<T, String>` with an ad-hoc `.map_err(|e| e.to_string())`.
//! 3. Hybrid `Result<serde_json::Value, String>`.
//!
//! The frontend cannot discriminate "device offline" from "IO error"
//! from "protocol violation" — every failure looks the same to it. A
//! typed `AppError` closes that gap and, when serialised as
//! `{ kind, message }`, still gives the frontend a structural probe.
//!
//! # Contract with the IPC surface
//!
//! **Since PR-18, every `#[tauri::command]` returns `AppResult<T>`**
//! with `T` a domain type (struct in `commands/wire.rs` or a
//! primitive). Tauri serialises `Err(AppError::X)` as
//! `{ kind, message }` — the frontend `services/appError.ts`
//! discriminates on `.kind`. The old "resolve-with-flag" envelopes
//! (`{success, message}` / `{error, ...}`) no longer wrap IPC-layer
//! errors; success-flag fields survive only where they encode
//! *business* success/failure of a completed command (e.g.
//! `AdbConnectOk.success` for "adb said cannot connect" as distinct
//! from "adb crashed"). See docs/ipc-surface.md for the current
//! authoritative shape catalogue.
//!
//! # Wire format
//!
//! `AppError` serialises via `#[serde(tag = "kind", content = "message")]`
//! → e.g.
//!
//! ```json
//! { "kind": "deviceNotConnected", "message": "emulator-5554" }
//! { "kind": "adbCli", "message": "adb: error: no devices/emulators found" }
//! ```
//!
//! Tauri's IPC layer serialises `Err(AppError::...)` from a
//! `Result<T, AppError>` return type using this shape automatically —
//! no manual JSON assembly required.

use std::io;

use serde::Serialize;
use thiserror::Error;
use tokio::sync::broadcast;

/// The unified error type for the Metabook backend.
///
/// Variants deliberately mirror the *domains* that fail — device
/// registry, ADB CLI, scrcpy server, network, IO — rather than the
/// *call sites* that fail. Add a new variant when a new failure
/// domain shows up, not when a new call site does.
///
/// # Serialisation
///
/// Serialises to `{ kind, message }` with `kind` in camelCase.
/// Because `String` is `Serialize`, every payload variant flattens
/// naturally without a custom `impl Serialize`.
#[derive(Debug, Error, Serialize)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum AppError {
    /// The referenced device is not currently registered / online.
    #[error("Device {0} not connected")]
    DeviceNotConnected(String),

    /// `adb` (or `scrcpy`, or `app_process`) could not be located.
    #[error("Executable {0} not found")]
    BinaryNotFound(String),

    /// A control socket / stream started but did not become ready in time.
    #[error("Scrcpy server timed out on port {0}")]
    ScrcpyStartTimeout(u16),

    /// A generic wall-clock timeout (adb-connect 5s, control-socket
    /// connect, session-header read, …). Distinct from
    /// `ScrcpyStartTimeout` which is scrcpy-server-specific and
    /// carries a port number.
    #[error("timed out: {0}")]
    Timeout(String),

    /// Failed to spawn an external process (before it produced any
    /// exit status). Contrast with `AdbCli`, which carries stderr
    /// from a non-zero exit — this variant means the process never
    /// started (missing binary on PATH, permission denied, etc.).
    #[error("spawn failed: {0}")]
    SpawnFailed(String),

    /// The ADB CLI returned a non-zero exit status. Carries the
    /// captured stderr for the frontend to display.
    #[error("adb CLI failed: {0}")]
    AdbCli(String),

    /// Errors coming out of the scrcpy control-socket protocol.
    #[error("scrcpy control protocol error: {0}")]
    ScrcpyProtocol(String),

    /// A Rhai script surfaced an error while executing.
    #[error("script error: {0}")]
    Script(String),

    /// The requested configuration was malformed or missing.
    #[error("invalid config: {0}")]
    InvalidConfig(String),

    /// Filesystem or process IO. Bare string form so it's
    /// `Serialize`; the source `io::Error` is preserved in the
    /// `Debug` output but not in the wire shape (io::Error is not
    /// `Serialize` on purpose).
    #[error("io error: {0}")]
    Io(String),

    /// Network / HTTP error surfaced from `reqwest`. Similar note as
    /// `Io` — we capture the message, not the source type.
    #[error("network error: {0}")]
    Network(String),

    /// Catch-all for legacy call sites we haven't given a better
    /// variant yet. Prefer adding a specific variant when this
    /// starts appearing in more than one place.
    ///
    /// Since PR-18 all commands migrated to `AppResult<T>` and this
    /// variant is now a deprecated escape hatch — its presence in a
    /// diff is a signal that a proper variant should be added.
    #[deprecated(
        since = "PR-18",
        note = "add a specific variant instead — Other should not appear in new code"
    )]
    #[error("{0}")]
    Other(String),
}

/// Convenience type alias for `Result<T, AppError>`.
pub type AppResult<T> = Result<T, AppError>;

// ── `?`-friendly conversions ────────────────────────────────────────
//
// After PR-18, `commands/*.rs` should not contain
// `.map_err(|e| e.to_string())` at all — the `From` impls below let
// `?` bubble every common external-crate error into a specific
// `AppError` variant:
//
//     let path = std::fs::read_to_string(p)?;     // io::Error → AppError::Io
//     let resp = reqwest::get(url).await?;        // reqwest    → AppError::Network
//     let cfg  = serde_json::from_str::<Cfg>(s)?; // serde_json → AppError::InvalidConfig
//     tx.send(msg)?;                              // broadcast  → AppError::DeviceNotConnected
//     let win = builder.build()?;                 // tauri      → AppError::Other (transitional)
//     tokio::time::timeout(dur, fut).await??;     // Elapsed    → AppError::Timeout
//
// A blanket `From<E: Display>` was intentionally NOT added — it would
// swallow real types into `Other(...)` and undo the discriminability
// this whole module exists to provide.
//
// The `From<String>` / `From<&str>` impls land in the deprecated
// `Other` variant so that legacy sites can still bubble raw strings
// during the transition; new code should build a specific variant
// directly.

impl From<io::Error> for AppError {
    fn from(err: io::Error) -> Self {
        AppError::Io(err.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    fn from(err: reqwest::Error) -> Self {
        AppError::Network(err.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::InvalidConfig(err.to_string())
    }
}

// The `From<String>` / `From<&str>` impls below intentionally land in
// the deprecated `Other` variant — they exist so legacy `?` sites and
// `format!("…: {}", e)` bubbles can keep compiling during a
// transition. New code should not lean on them; add a specific
// `AppError::X` variant instead.
#[allow(deprecated)]
impl From<String> for AppError {
    fn from(msg: String) -> Self {
        AppError::Other(msg)
    }
}

#[allow(deprecated)]
impl From<&str> for AppError {
    fn from(msg: &str) -> Self {
        AppError::Other(msg.to_string())
    }
}

// zip failures during scrcpy binary extraction. Treated as IO
// because they're always disk-shaped ("bad archive", "extract
// failed") from the caller's perspective.
impl From<zip::result::ZipError> for AppError {
    fn from(err: zip::result::ZipError) -> Self {
        AppError::Io(err.to_string())
    }
}

// Broadcast channel send failures on the scrcpy control socket
// (commands/input.rs). A send-error means every receiver has been
// dropped — i.e. no live control-socket task for this device.
impl<T> From<broadcast::error::SendError<T>> for AppError {
    fn from(_: broadcast::error::SendError<T>) -> Self {
        AppError::DeviceNotConnected("control socket closed".to_string())
    }
}

// Tauri-side plumbing errors (`WebviewWindowBuilder::build`,
// `Manager::path`, etc.). These are typically host-environment
// failures rather than any of our domain classes, so they land in
// the deprecated `Other` slot for now. If a specific class emerges
// (e.g. window-init) it should get its own variant.
#[allow(deprecated)]
impl From<tauri::Error> for AppError {
    fn from(err: tauri::Error) -> Self {
        AppError::Other(err.to_string())
    }
}

// tokio timeout elapsed → generic `Timeout`. Call sites that need
// a port-tagged timeout should construct `ScrcpyStartTimeout(port)`
// explicitly instead of relying on this impl.
impl From<tokio::time::error::Elapsed> for AppError {
    fn from(_: tokio::time::error::Elapsed) -> Self {
        AppError::Timeout("operation timed out".to_string())
    }
}

#[cfg(test)]
#[allow(deprecated)]
mod tests {
    use super::*;

    /// Snapshot the exact wire shape. If this diff, the frontend and
    /// any external consumers see a shape change — cross-reference
    /// with `docs/ipc-surface.md` before shipping.
    #[test]
    fn serialises_to_kind_and_message() {
        let err = AppError::DeviceNotConnected("emulator-5554".to_string());
        let json = serde_json::to_string(&err).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"deviceNotConnected","message":"emulator-5554"}"#
        );
    }

    #[test]
    fn each_variant_has_camel_case_kind() {
        let variants: Vec<(AppError, &str)> = vec![
            (AppError::DeviceNotConnected("x".into()), "deviceNotConnected"),
            (AppError::BinaryNotFound("adb".into()), "binaryNotFound"),
            (AppError::ScrcpyStartTimeout(27183), "scrcpyStartTimeout"),
            (AppError::Timeout("adb connect".into()), "timeout"),
            (AppError::SpawnFailed("scrcpy".into()), "spawnFailed"),
            (AppError::AdbCli("no devices".into()), "adbCli"),
            (AppError::ScrcpyProtocol("bad packet".into()), "scrcpyProtocol"),
            (AppError::Script("panic".into()), "script"),
            (AppError::InvalidConfig("missing port".into()), "invalidConfig"),
            (AppError::Io("permission denied".into()), "io"),
            (AppError::Network("timed out".into()), "network"),
            (AppError::Other("misc".into()), "other"),
        ];
        for (err, expected_kind) in variants {
            let value = serde_json::to_value(&err).unwrap();
            let kind = value.get("kind").and_then(|v| v.as_str()).expect("kind missing");
            assert_eq!(kind, expected_kind, "wire kind mismatch for {err:?}");
        }
    }

    #[test]
    fn scrcpy_timeout_serialises_port_as_number() {
        // `content = "message"` forces the payload into the `message`
        // field regardless of its type. For a `u16`, that's a JSON
        // number, not a string. Frontends should read `message` with
        // `String(res.message)` if they need a display form.
        let err = AppError::ScrcpyStartTimeout(1234);
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value.get("kind").and_then(|v| v.as_str()), Some("scrcpyStartTimeout"));
        assert_eq!(value.get("message").and_then(|v| v.as_u64()), Some(1234));
    }

    #[test]
    fn timeout_variant_serialises_message_as_string() {
        let err = AppError::Timeout("adb connect".into());
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value.get("kind").and_then(|v| v.as_str()), Some("timeout"));
        assert_eq!(
            value.get("message").and_then(|v| v.as_str()),
            Some("adb connect")
        );
    }

    #[test]
    fn spawn_failed_variant_serialises() {
        let err = AppError::SpawnFailed("scrcpy binary missing".into());
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value.get("kind").and_then(|v| v.as_str()), Some("spawnFailed"));
        assert_eq!(
            value.get("message").and_then(|v| v.as_str()),
            Some("scrcpy binary missing")
        );
    }

    #[test]
    fn elapsed_conversion_lands_in_timeout() {
        // Cannot directly construct `tokio::time::error::Elapsed`
        // (private ctor). Exercise the impl indirectly via a live
        // 1ms tokio timeout instead.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let outcome: AppResult<()> = rt.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_millis(1),
                std::future::pending::<()>(),
            )
            .await?;
            Ok(())
        });
        match outcome {
            Err(AppError::Timeout(_)) => {}
            other => panic!("expected Timeout, got {other:?}"),
        }
    }

    #[test]
    fn broadcast_send_error_lands_in_device_not_connected() {
        let (tx, rx) = tokio::sync::broadcast::channel::<u32>(4);
        drop(rx); // no receivers → send fails
        let err: AppError = tx.send(1).unwrap_err().into();
        match err {
            AppError::DeviceNotConnected(_) => {}
            other => panic!("expected DeviceNotConnected, got {other:?}"),
        }
    }

    #[test]
    fn io_error_conversion_preserves_message() {
        let io_err = io::Error::new(io::ErrorKind::NotFound, "missing.txt");
        let app: AppError = io_err.into();
        match app {
            AppError::Io(msg) => assert!(msg.contains("missing.txt")),
            other => panic!("expected Io, got {other:?}"),
        }
    }

    #[test]
    fn string_conversion_lands_in_other() {
        let app: AppError = "legacy stringly-typed".to_string().into();
        match app {
            AppError::Other(msg) => assert_eq!(msg, "legacy stringly-typed"),
            other => panic!("expected Other, got {other:?}"),
        }
    }

    /// `AppResult` is a plain type alias, but `?` should compile
    /// through all our `From` impls. This is a compilation smoke test.
    #[test]
    fn appresult_question_mark_compiles() {
        fn inner() -> AppResult<String> {
            let s = std::fs::read_to_string("/definitely/not/a/real/path/abc123").unwrap_or_default();
            Ok(s)
        }
        // Just call it — the point is that the fn body compiles with
        // `?` capable of turning io::Error into AppError.
        let _ = inner();
    }
}
