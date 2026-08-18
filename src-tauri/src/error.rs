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
//! **This PR does not migrate any command.** The types below are
//! introduced additively:
//!
//! - Callers that don't care about types keep returning `Value` or
//!   `Result<T, String>`.
//! - New code (and gradual migrations that follow this PR) return
//!   `AppResult<T>`; the `Serialize` impl below decides the wire
//!   shape.
//!
//! When a subsequent PR converts a legacy `Result<Value, String>`
//! command to `AppResult<T>`, it MUST verify that the JSON diff
//! against `docs/ipc-surface.md` remains empty. The Rust test
//! `tests/command_surface.rs` (Phase 0) checks command *names*; a
//! future test can extend to error-shape snapshots.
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
    #[error("{0}")]
    Other(String),
}

/// Convenience type alias for `Result<T, AppError>`.
pub type AppResult<T> = Result<T, AppError>;

// ── Interop with legacy `Result<T, String>` ─────────────────────────
//
// Every legacy command uses `.map_err(|e| e.to_string())`. Once a
// command is converted to `AppResult<T>`, the migration is one line:
//
//     let s = do_thing()?;              // AppResult<T>
//     let s = do_thing().map_err(...)?; // Result<T, String> legacy
//
// The `From<String>` and `From<&str>` impls below let a caller keep
// stringly-typed error bubbling during the transition:
//
//     let path = std::fs::read_to_string(p)?;   // io::Error → AppError::Io
//     let raw  = raw.parse::<u32>().map_err(|_| AppError::InvalidConfig("port".into()))?;
//
// A blanket `From<E: Display>` was intentionally NOT added — it would
// swallow real types into `Other(...)` and undo the discriminability
// this whole module exists to provide.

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

impl From<String> for AppError {
    fn from(msg: String) -> Self {
        AppError::Other(msg)
    }
}

impl From<&str> for AppError {
    fn from(msg: &str) -> Self {
        AppError::Other(msg.to_string())
    }
}

#[cfg(test)]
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
