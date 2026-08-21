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
//!   start_app, shell, screen_size, load_json
//! - {@link coord}      — coord(key), scroll_up, scroll_down
//! - {@link input}      — tap / human_tap / swipe / press / type_text /
//!   clear_and_type (all overloads)
//! - {@link screenshot} — screenshot_save, capture_burst
//! - {@link http}       — http (single 4-arg fn)
//!
//! # Layering note (`domain → commands` back-edges — remaining)
//!
//! PR-11a severed the four adb-related back-edges from this module tree:
//!
//! - `bindings/device.rs::start_app` and `::shell` — previously used
//!   `commands::create_std_command("adb"...)` inline; now route through
//!   `AdbBridge::shell_output` via State.
//! - `bindings/screenshot.rs::screenshot_save` and `::capture_burst`
//!   — previously called `commands::adb::screencap_device`; now route
//!   through `AdbBridge::screencap_png` via State.
//! - `util.rs::resolve_coord` (the `getprop ro.product.model` probe)
//!   — now via `AdbBridge::shell_output`.
//! - `control_cleanup.rs::remove_forward` — now via
//!   `AdbBridge::forward_remove` (added by PR-11a as the trait's second
//!   consumer-driven method). Enforced by
//!   `tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`.
//!
//! The **remaining** back-edges are non-adb concerns, intentionally
//! left in place until their own trait seams appear. See
//! [ADR-009](../../../../../docs/adr/ADR-009-bindings-back-edges-by-design.md)
//! for the full rationale and severance plan:
//!
//! - `mirror::ensure_control_alive_with_app` — control-socket
//!   liveness check + on-demand headless server start. PR-12 shipped
//!   `ScrcpyServer::start` in the domain layer, but this back-edge
//!   still exists because "check `DeviceRegistry` first, then call
//!   `start_server_and_connect`" composes state-lookup with a
//!   command-layer helper. Waits on a `ControlChannel` seam (plan
//!   §B3, tentatively PR-13+) before it can be moved into `domain/`.
//! - `input::send_hid_*` — HID events over the scrcpy control socket,
//!   need a `ControlChannel` port (plan §B3) before they can be severed.
//!   Belongs to a future PR-13+.
//! - `script::run_control_op` — a thin indirection composing the two
//!   above; deletable when both have been severed.
//!
//! Do not add new back-edges without either (a) an existing trait seam
//! to route through or (b) filing the equivalent of PR-11a for the new
//! kind of operation.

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
