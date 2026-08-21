//! Touch + swipe + keyboard bindings. The biggest surface — 15+ overloads.
//!
//! Every binding here goes through the scrcpy control socket via
//! `run_control_op` (which handles the "ensure control alive" preflight
//! + Handle::block_on plumbing).
//!
//! The exceptions are the coord-key variants (`tap("key")`,
//! `swipe("k1", "k2")`, …) which must resolve the coord from RunContext
//! BEFORE entering the block_on — so they use
//! `ensure_control_alive_with_app` directly rather than `run_control_op`
//! (which only threads app/device).
//!
//! Overload matrix registered here (each row is a `register_fn` call):
//!
//! | fn         | signatures                                            |
//! |------------|-------------------------------------------------------|
//! | `tap`      | `(x, y)`, `([x, y])`, `(coord_key)`                   |
//! | `human_tap`| `(x, y)`, `([x, y])`  — adds ±3px jitter              |
//! | `swipe`    | `(x1, y1, x2, y2)`, `(…, ms)`, `(from_key, to_key)`,  |
//! |            | `(from_key, to_key, ms)`, `([x1,y1],[x2,y2])`,        |
//! |            | `([x1,y1],[x2,y2], ms)`                               |
//! | `press`    | `(key: &str)`  — legacy scrcpy key name               |
//! | `type_text`      | `(text)` — ASCII → send_text; non-ASCII → clipboard-paste |
//! | `clear_and_type` | `(text)` — Ctrl+A + Backspace, then type_text         |
//!
//! Non-ASCII text bypasses HID `Ctrl+V` because T9/九宫格 IMEs intercept
//! it — instead we set the clipboard with `paste:true` so the scrcpy
//! server calls `performContextMenuAction(paste)` via `InputConnection`.

use rhai::Engine;
use tokio::time::Duration;

use crate::commands::input::{get_control_tx, send_hid_swipe, send_hid_tap, send_key, send_text};
use crate::commands::mirror::ensure_control_alive_with_app;
use crate::commands::script::run_control_op;
use crate::domain::registry::DeviceRegistry;
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::util::{rand_f64, resolve_coord};
use crate::scrcpy::control_msg::ScrcpyControlMsg;

pub fn register(engine: &mut Engine) {
    // ── tap(x, y) ───────────────────────────────────────────────────────
    engine.register_fn(
        "tap",
        move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_tap(&registry, &device, x as i32, y as i32).await
            })
        },
    );

    // ── tap([x, y]) — accepts a coord() result ─────────────────────────
    engine.register_fn(
        "tap",
        move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let (x, y) = xy_from_array(&arr, "tap")?;
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_tap(&registry, &device, x as i32, y as i32).await
            })
        },
    );

    // ── human_tap(x, y) — same as tap with ±3px jitter ─────────────────
    engine.register_fn(
        "human_tap",
        move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&registry, &device, x as i32 + jx, y as i32 + jy).await
            })
        },
    );

    // ── human_tap([x, y]) ──────────────────────────────────────────────
    engine.register_fn(
        "human_tap",
        move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let (x, y) = xy_from_array(&arr, "human_tap")?;
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&registry, &device, x as i32 + jx, y as i32 + jy).await
            })
        },
    );

    // ── tap(coord_key: string) ─────────────────────────────────────────
    // Distinct from the two-i64 / array overloads above: `key` requires
    // reading `scripts_dir` from RunContext, so the coord resolution runs
    // outside `run_control_op` (which only threads app/device).
    engine.register_fn(
        "tap",
        move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| {
                (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone())
            });
            let (x, y) = resolve_coord(&sd, &app, &device, key)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            tokio::runtime::Handle::current()
                .block_on(async move {
                    use tauri::Manager;
                    ensure_control_alive_with_app(&app, &device)
                        .await
                        .map_err(|e| e.to_string())?;
                    let registry = app.state::<DeviceRegistry>();
                    send_hid_tap(&registry, &device, x as i32, y as i32).await
                })
                .map_err(|e| e.into())
        },
    );

    // ── swipe(x1, y1, x2, y2) / swipe(x1, y1, x2, y2, ms) ──────────────
    engine.register_fn(
        "swipe",
        move |x1: i64, y1: i64, x2: i64, y2: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_swipe(&registry, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300)
                    .await
            })
        },
    );
    engine.register_fn(
        "swipe",
        move |x1: i64, y1: i64, x2: i64, y2: i64, ms: i64|
              -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_swipe(
                    &registry,
                    &device,
                    x1 as i32,
                    y1 as i32,
                    x2 as i32,
                    y2 as i32,
                    ms as u32,
                )
                .await
            })
        },
    );

    // ── swipe(from_key, to_key) / swipe(from_key, to_key, ms) ──────────
    // Need `scripts_dir` from RunContext for coord resolution — keep the
    // preamble explicit rather than shoehorn it through `run_control_op`.
    engine.register_fn(
        "swipe",
        move |from_key: &str, to_key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| {
                (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone())
            });
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            tokio::runtime::Handle::current()
                .block_on(async move {
                    use tauri::Manager;
                    ensure_control_alive_with_app(&app, &device)
                        .await
                        .map_err(|e| e.to_string())?;
                    let registry = app.state::<DeviceRegistry>();
                    send_hid_swipe(
                        &registry, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300,
                    )
                    .await
                })
                .map_err(|e| e.into())
        },
    );
    engine.register_fn(
        "swipe",
        move |from_key: &str, to_key: &str, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| {
                (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone())
            });
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            tokio::runtime::Handle::current()
                .block_on(async move {
                    use tauri::Manager;
                    ensure_control_alive_with_app(&app, &device)
                        .await
                        .map_err(|e| e.to_string())?;
                    let registry = app.state::<DeviceRegistry>();
                    send_hid_swipe(
                        &registry,
                        &device,
                        x1 as i32,
                        y1 as i32,
                        x2 as i32,
                        y2 as i32,
                        ms as u32,
                    )
                    .await
                })
                .map_err(|e| e.into())
        },
    );

    // ── swipe([x1,y1], [x2,y2]) / (…, ms) — coord() arrays ─────────────
    engine.register_fn(
        "swipe",
        move |a1: rhai::Array, a2: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let (x1, y1) = xy_from_array(&a1, "swipe: from")?;
            let (x2, y2) = xy_from_array(&a2, "swipe: to")?;
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_swipe(&registry, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300)
                    .await
            })
        },
    );
    engine.register_fn(
        "swipe",
        move |a1: rhai::Array, a2: rhai::Array, ms: i64|
              -> Result<(), Box<rhai::EvalAltResult>> {
            let (x1, y1) = xy_from_array(&a1, "swipe: from")?;
            let (x2, y2) = xy_from_array(&a2, "swipe: to")?;
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                send_hid_swipe(
                    &registry,
                    &device,
                    x1 as i32,
                    y1 as i32,
                    x2 as i32,
                    y2 as i32,
                    ms as u32,
                )
                .await
            })
        },
    );

    // ── press(key) — legacy scrcpy key name ────────────────────────────
    engine.register_fn(
        "press",
        move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let key = key.to_string();
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                // PR-18: `send_key` now returns `AppResult<()>`; the
                // Rhai boundary here still wants `Result<_, String>`
                // (that's what `run_control_op`'s inner `f` returns).
                send_key(registry, device, key).await.map_err(|e| e.to_string())
            })
        },
    );

    // ── type_text(s) ────────────────────────────────────────────────────
    engine.register_fn(
        "type_text",
        move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use tauri::Manager;
                let is_ascii = text.is_ascii();
                let registry = app.state::<DeviceRegistry>();
                if is_ascii {
                    // PR-18: same as `send_key` above.
                    send_text(registry, device, text).await.map_err(|e| e.to_string())
                } else {
                    let (tx, _, _) = get_control_tx(&registry, &device)?;
                    tx.send(ScrcpyControlMsg::SetClipboard {
                        sequence: 0,
                        paste: true,
                        text,
                    })
                    .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Ok(())
                }
            })
        },
    );

    // ── clear_and_type(s) — Ctrl+A, Backspace, then type ───────────────
    engine.register_fn(
        "clear_and_type",
        move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            run_control_op(move |app, device| async move {
                use crate::scrcpy::constant::HID_ID_KEYBOARD;
                use tauri::Manager;
                let registry = app.state::<DeviceRegistry>();
                // Ctrl+A
                let (tx, _, _) = get_control_tx(&registry, &device)?;
                let mut report = [0u8; 8];
                report[0] = 0x01; // LCtrl
                report[2] = 0x04; // A
                tx.send(ScrcpyControlMsg::UhidInput {
                    id: HID_ID_KEYBOARD,
                    data: report.to_vec(),
                })
                .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx2, _, _) = get_control_tx(&registry, &device)?;
                tx2.send(ScrcpyControlMsg::UhidInput {
                    id: HID_ID_KEYBOARD,
                    data: vec![0u8; 8],
                })
                .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Backspace
                let (tx3, _, _) = get_control_tx(&registry, &device)?;
                let mut del = [0u8; 8];
                del[2] = 0x2a;
                tx3.send(ScrcpyControlMsg::UhidInput {
                    id: HID_ID_KEYBOARD,
                    data: del.to_vec(),
                })
                .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx4, _, _) = get_control_tx(&registry, &device)?;
                tx4.send(ScrcpyControlMsg::UhidInput {
                    id: HID_ID_KEYBOARD,
                    data: vec![0u8; 8],
                })
                .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Now type the text
                let is_ascii = text.is_ascii();
                if is_ascii {
                    // PR-18: `send_text` now returns `AppResult<()>`.
                    send_text(registry, device, text).await.map_err(|e| e.to_string())
                } else {
                    let (tx5, _, _) = get_control_tx(&registry, &device)?;
                    tx5.send(ScrcpyControlMsg::SetClipboard {
                        sequence: 0,
                        paste: true,
                        text,
                    })
                    .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Ok(())
                }
            })
        },
    );
}

/// Extract `[x, y]` from a Rhai array. `label` is used for the error
/// message ("tap: array must be [x, y]"). Consolidates the six copies
/// of this pattern that were inlined in each array-taking binding.
fn xy_from_array(arr: &rhai::Array, label: &str) -> Result<(i64, i64), Box<rhai::EvalAltResult>> {
    let msg = || format!("{}: array must be [x, y]", label);
    let x = arr
        .first()
        .and_then(|v| v.as_int().ok())
        .ok_or_else(msg)
        .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
    let y = arr
        .get(1)
        .and_then(|v| v.as_int().ok())
        .ok_or_else(msg)
        .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
    Ok((x, y))
}
