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

use std::collections::HashMap;

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

/// Live script runs, keyed by `run_id`. The value is the run's shared
/// cancel token — cloned into every per-device task fanned out from the
/// same `run_script` invocation, so a single `.cancel()` stops them all.
#[derive(Default)]
pub struct ScriptRuns {
    pub runs: Mutex<HashMap<String, CancellationToken>>,
}
