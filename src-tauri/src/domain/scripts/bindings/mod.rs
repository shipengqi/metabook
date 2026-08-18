//! Rhai bindings organised by semantic group.
//!
//! Each submodule owns a coherent set of `register_fn` calls; the top-level
//! [`register_all`] wires them onto a freshly-built engine + installs the
//! per-run hooks (`on_progress` / `on_print` / `on_debug`) that turn Rhai
//! script output into `script-log` events.
//!
//! # Groups
//!
//! - {@link device}     — device_serial, scripts_dir, sleep, rand_float,
//!                        start_app, shell, screen_size, load_json
//! - {@link coord}      — coord(key), scroll_up, scroll_down
//! - {@link input}      — tap / human_tap / swipe / press / type_text /
//!                        clear_and_type (all overloads)
//! - {@link screenshot} — screenshot_save, capture_burst
//! - {@link http}       — http (single 4-arg fn)
//!
//! # ⚠ Layering note (domain → commands back-edge, deliberate)
//!
//! These bindings live under `domain::scripts::` but reach into
//! `crate::commands::{input, mirror, adb, script}` for the actual scrcpy
//! control-socket / adb operations. That's a domain → commands back-edge,
//! which the rest of the codebase avoids.
//!
//! Two reasons we accept it here:
//!
//! 1. **The alternative is a hypothetical seam.** Every binding would
//!    need `send_tap`, `send_swipe`, `send_key`, `send_text`, `ensure_control_alive`,
//!    `screencap_device`, and a `ControlState` accessor threaded through
//!    as trait objects — 7+ ports, zero of them with a second implementation
//!    on the horizon. ADR-002 (§"one adapter is a hypothetical seam") is
//!    explicit that this is worse than the coupling.
//! 2. **PR-14 (`DeviceRegistry`, ADR-004) will invert the direction
//!    naturally** when it lands. At that point the command layer becomes
//!    a thin adapter over the domain — but until then, the command layer
//!    IS the abstraction, and pretending otherwise buys nothing.
//!
//! The direction is documented; do not add more back-edges to different
//! parts of `commands::*` from here without checking whether the DeviceRegistry
//! interface would cover it instead.

pub mod coord;
pub mod device;
pub mod http;
pub mod input;
pub mod screenshot;

use rhai::{Dynamic, Engine};
use tauri::Emitter;

use crate::domain::scripts::engine::with_run_ctx;

/// Register every binding + the three run-scoped hooks onto `engine`.
///
/// Called once from `build_rhai_engine` at app startup — the resulting
/// engine is shared as `Arc<Engine>` across all script runs. All hooks
/// resolve per-run state (device serial, cancel token, run id) from
/// the thread-local `RunContext`; nothing per-run is captured here.
pub fn register_all(engine: &mut Engine) {
    // ── Cancellation hook: fires on every Rhai op (≈each VM instruction).
    // Returning `Some(err_msg)` aborts the current eval.
    engine.on_progress(|_ops| {
        with_run_ctx(|ctx| {
            if ctx.cancel.is_cancelled() {
                Some(Dynamic::from("脚本已停止"))
            } else {
                None
            }
        })
    });

    // ── print / debug → script-log events (both stdout stream).
    engine.on_print(|msg| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit(
                "script-log",
                serde_json::json!({
                    "id": ctx.run_id, "line": msg, "stream": "stdout"
                }),
            );
        });
    });
    engine.on_debug(|msg, _, _| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit(
                "script-log",
                serde_json::json!({
                    "id": ctx.run_id, "line": msg, "stream": "stdout"
                }),
            );
        });
    });

    // ── Fan out to the semantic groups.
    device::register(engine);
    coord::register(engine);
    input::register(engine);
    screenshot::register(engine);
    http::register(engine);
}
