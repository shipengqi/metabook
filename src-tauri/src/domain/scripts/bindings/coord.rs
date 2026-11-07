//! `coord()` binding + scroll helpers.
//!
//! Coord lookup is centralised here because it's used by every binding
//! that takes a key name (which live in `input.rs`) — those go via
//! `util::resolve_coord` directly rather than routing through
//! `coord()`. This file registers only the surface Rhai callers see.
//!
//! Bindings registered here:
//! - `coord(key)` → \[x, y\]  — read the resolved coord as a Rhai array
//!   for scripts that want to inspect/log/perturb it before use.
//! - `scroll_up(distance)`   — swipe from screen centre upward by `distance`
//! - `scroll_down(distance)` — swipe from screen centre downward by `distance`

use rhai::{Dynamic, Engine};

use crate::commands::input::send_hid_swipe;
use crate::domain::scripts::bindings::runtime::run_control_op;
use crate::domain::registry::DeviceRegistry;
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::util::resolve_coord;

pub fn register(engine: &mut Engine) {
    // ── coord(key) → [x, y] ────────────────────────────────────────────
    engine.register_fn(
        "coord",
        |key: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            let (x, y) = with_run_ctx(|ctx| {
                resolve_coord(&ctx.scripts_dir, &ctx.app, &ctx.device, key)
            })
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Ok(vec![Dynamic::from(x), Dynamic::from(y)])
        },
    );

    // ── scroll_down / scroll_up ─────────────────────────────────────────
    // Scroll from the screen centre (falls back to 540×1200 when the
    // device dimensions aren't known yet). PR-14c/d migrated both the
    // centre lookup and the swipe emit through `DeviceRegistry`.
    engine.register_fn(
        "scroll_down",
        move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                let (cx, cy) = registry
                    .with_control(&device, |s| (s.width as i32 / 2, s.height as i32 / 2))
                    .unwrap_or((540, 1200));
                send_hid_swipe(&registry, &device, cx, cy, cx, cy - dist as i32, 400).await
            })
        },
    );
    engine.register_fn(
        "scroll_up",
        move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                let (cx, cy) = registry
                    .with_control(&device, |s| (s.width as i32 / 2, s.height as i32 / 2))
                    .unwrap_or((540, 1200));
                send_hid_swipe(&registry, &device, cx, cy, cx, cy + dist as i32, 400).await
            })
        },
    );
}
