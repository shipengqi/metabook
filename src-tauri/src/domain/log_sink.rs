//! Process-wide log sink for long-lived child processes.
//!
//! # Why this exists
//!
//! `SystemAdb::spawn_shell` launches `scrcpy-server` in the background
//! and needs to surface whatever that JVM writes to stderr (codec
//! failures, encoder errors, version mismatches, …). The domain layer
//! must not depend on `tauri::AppHandle` (see `domain/mod.rs`), so it
//! emits lines through this function-pointer sink instead. The command
//! layer installs the real sink in `lib.rs::setup` — a closure that
//! forwards each line to the `scrcpy-log` Tauri event consumed by the
//! frontend's `useLogs` hook.
//!
//! # Fallback
//!
//! Before installation (unit tests, tools that don't boot Tauri) [`emit`]
//! writes to the process stderr so diagnostics are never lost.
//!
//! # Idempotence
//!
//! [`install`] is intentionally first-wins via `OnceLock` — a second
//! call is a silent no-op. This matches the `RESOLVER` pattern in
//! `commands/mod.rs` and makes it safe to call from setup code that
//! may itself run more than once in tests.

use std::sync::OnceLock;

type SinkFn = dyn Fn(String) + Send + Sync + 'static;

static SINK: OnceLock<Box<SinkFn>> = OnceLock::new();

/// Install the process-wide sink. First call wins; later calls are
/// ignored (the previous sink stays installed).
pub fn install(sink: impl Fn(String) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(sink));
}

/// Emit one log line. Falls back to the process stderr when no sink
/// has been installed yet.
pub fn emit(line: String) {
    match SINK.get() {
        Some(sink) => sink(line),
        None => eprintln!("{}", line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emit_without_sink_does_not_panic() {
        // In a bare unit-test run setup() never installs a sink; emit
        // must fall back to stderr rather than dropping the line.
        emit("[scrcpy-server test] fallback".to_string());
    }
}
