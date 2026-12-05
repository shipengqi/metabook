//! `ScriptRuns` — per-run cancellation tokens for the Rhai runtime.
//!
//! # Why this lives outside `DeviceRegistry`
//!
//! A script run is **not** a per-device concept: `run_script` fans one
//! `run_id` out to N devices concurrently. Its cancel token is shared
//! across all of them so `stop_script` can atomically cancel every task
//! in the fan-out with a single `.cancel()` call. Folding this into a
//! per-device `DeviceSlot` would either duplicate the token N ways
//! (defeats the shared-cancel semantics) or introduce a cross-slot
//! reference (defeats the ownership model). See plan §B4.
//!
//! # Renamed from `ScriptState`
//!
//! PR-14e renamed `crate::ScriptState` → `ScriptRuns` and moved the
//! type into `domain/scripts/` alongside its consumers (`runner.rs`
//! and `commands/script.rs::stop_script`). The value shape is
//! byte-identical: `Mutex<HashMap<run_id, CancellationToken>>`.
//!
//! Registered via `app.manage(ScriptRuns::default())` in `lib.rs`.
//!
//! # Ownership of deregistration
//!
//! `register` happens once per run in `runner::launch`; `deregister`
//! happens exactly once in the per-run supervisor *after* all device
//! tasks have settled. Per-device tasks must never call `deregister` —
//! doing so is what made `stop_script` a silent no-op as soon as the
//! fastest device finished. The methods below are deliberately free of
//! `AppHandle` / thread-local state so the lifecycle can be unit-tested
//! in `cargo test --lib` without a Tauri mock app.

use std::collections::{HashMap, HashSet};

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

/// Live script runs, keyed by `run_id`. The value is the run's shared
/// cancel token — cloned into every per-device task fanned out from the
/// same `run_script` invocation, so a single `.cancel()` stops them all.
#[derive(Default)]
pub struct ScriptRuns {
    pub runs: Mutex<HashMap<String, CancellationToken>>,
    /// Device serial → run ids currently using its headless session.
    /// Two concurrent runs may target the same device; the last one to
    /// finish owns the teardown. Kept here (not in `DeviceRegistry`) so
    /// the lifecycle stays unit-testable without a Tauri app.
    device_runs: Mutex<HashMap<String, HashSet<String>>>,
}

impl ScriptRuns {
    /// Register a new run and return its shared cancel token.
    pub fn register(&self, id: &str) -> CancellationToken {
        let token = CancellationToken::new();
        self.runs.lock().insert(id.to_string(), token.clone());
        token
    }

    /// Remove a run. Returns `true` iff an entry was actually removed.
    /// The boolean makes "deregistered exactly once" assertable in tests.
    /// Also drops any device claims the run leaked (safety net for a
    /// device task that panicked before its cleanup guard ran).
    pub fn deregister(&self, id: &str) -> bool {
        let removed = self.runs.lock().remove(id).is_some();
        let mut claims = self.device_runs.lock();
        claims.retain(|_, runs| {
            runs.remove(id);
            !runs.is_empty()
        });
        removed
    }

    /// Record that `run_id` is using `device`'s headless session.
    pub fn claim(&self, run_id: &str, device: &str) {
        self.device_runs
            .lock()
            .entry(device.to_string())
            .or_default()
            .insert(run_id.to_string());
    }

    /// Drop one claim. Returns `true` when no run still needs this
    /// device's headless session, i.e. the caller may tear it down.
    pub fn release(&self, run_id: &str, device: &str) -> bool {
        let mut claims = self.device_runs.lock();
        let Some(runs) = claims.get_mut(device) else {
            return true; // no claim recorded — preserve legacy cleanup
        };
        runs.remove(run_id);
        let last = runs.is_empty();
        if last {
            claims.remove(device);
        }
        last
    }

    pub fn contains(&self, id: &str) -> bool {
        self.runs.lock().contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.runs.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.lock().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_cancel_deregister_is_exactly_once() {
        let runs = ScriptRuns::default();
        let token = runs.register("r1");
        assert!(runs.contains("r1"));
        assert_eq!(runs.len(), 1);
        assert!(!token.is_cancelled());

        // Mirror what `stop_script` does: clone the token out of the
        // map, drop the lock, then cancel.
        let found = runs.runs.lock().get("r1").cloned();
        if let Some(t) = found {
            t.cancel();
        }
        assert!(token.is_cancelled());
        assert!(runs.contains("r1"), "cancel must not deregister the run");

        assert!(runs.deregister("r1"));
        assert!(!runs.contains("r1"));
        assert!(!runs.deregister("r1"), "second deregister must be a no-op");
        assert!(runs.is_empty());
    }

    #[test]
    fn unknown_id_is_idempotent() {
        let runs = ScriptRuns::default();
        assert!(!runs.deregister("missing"));
        assert!(runs.is_empty());
    }

    #[test]
    fn separate_runs_have_independent_tokens() {
        let runs = ScriptRuns::default();
        let a = runs.register("a");
        let b = runs.register("b");
        a.cancel();
        assert!(a.is_cancelled());
        assert!(!b.is_cancelled());
        assert_eq!(runs.len(), 2);
    }

    /// Two runs on the same device: only the last one to finish may tear
    /// down the shared headless session.
    #[test]
    fn device_claims_only_teardown_on_last_release() {
        let runs = ScriptRuns::default();
        runs.register("a");
        runs.register("b");
        runs.claim("a", "dev-1");
        runs.claim("b", "dev-1");

        assert!(!runs.release("a", "dev-1"), "b still needs the session");
        assert!(runs.release("b", "dev-1"), "last claim owns teardown");
        assert!(runs.release("b", "dev-1"), "repeated release stays a no-op");
    }

    /// A run that never released its claim (panicking device task) must
    /// not strand the device when the run is deregistered.
    #[test]
    fn deregister_clears_leaked_device_claims() {
        let runs = ScriptRuns::default();
        runs.register("a");
        runs.claim("a", "dev-1");
        assert!(runs.deregister("a"));
        assert!(runs.release("stale", "dev-1"), "claim was cleared");
    }
}
