//! Rhai script launcher — the inner logic behind the `run_script`
//! `#[tauri::command]`.
//!
//! Given a script path + a list of target devices, [`launch`]:
//!
//! 1. Reads the script source once (fail fast if unreadable).
//! 2. Mints a shared `run_id` + a shared `CancellationToken` and
//!    registers them under `ScriptRuns.runs` so `stop_script` can find
//!    them by id.
//! 3. Fans out one `spawn_blocking` task per device. Each task:
//!    - Preflights the control socket via
//!      [`crate::commands::mirror::ensure_control_alive_with_app`]
//!      (idempotent; reuses an existing mirror or headless socket).
//!    - Installs a per-run `RunCtxGuard` so bindings + engine hooks read
//!      the right device / cancel token / run_id via the thread-local.
//!    - Evaluates the script on the shared `Arc<Engine>`.
//!    - Emits `script-log` events for completion, cancellation, or errors.
//!    - Runs the "close headless session for this device" cleanup on the
//!      shared runtime (via `Handle::current().block_on`), then unregisters
//!      the `run_id` from `ScriptRuns.runs`.
//!
//! # Why `spawn_blocking` (not `spawn`)
//!
//! Rhai bindings are synchronous. They call
//! `Handle::current().block_on(...)` internally to bridge to async work
//! (adb, control sockets, reqwest). Running the eval on a tokio *worker*
//! thread would block the runtime; `spawn_blocking` gives us a dedicated
//! blocking thread from the pool where `Handle::current()` still resolves
//! to the shared runtime handle, so bindings' `block_on` works.
//!
//! # Cleanup semantics
//!
//! The per-device cleanup removes `adb forward --remove` + kills the
//! headless scrcpy child, but ONLY when the socket belongs to a
//! *headless* session — a mirror-stream socket for the same device
//! shares the same map key but has `headless=false`; removing it would
//! kill the visible video stream. This is a preserved invariant from the
//! pre-refactor inline code and MUST NOT be simplified without a test.
//!
//! # Layering note
//!
//! PR-14c inverted the last domain→commands back-edge for cleanup:
//! `cleanup_headless_session` now composes
//! `DeviceRegistry::evict_and_shutdown` instead of reaching into
//! `commands::create_command` + raw `ControlState`/`ScrcpyState`. What
//! remains:
//! - `ensure_control_alive_with_app` still lives in `commands::mirror`
//!   (rewritten there to use the registry) — moving it needs untangling
//!   the `start_server_and_connect` chain, deferred.
//! - `ScriptRuns` (PR-14e, was `crate::ScriptState`) lives in
//!   `domain/scripts/state.rs`. Deliberately not part of
//!   `DeviceRegistry` — script lifecycle, not device lifecycle
//!   (see registry.rs top docs and plan §B4).

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use crate::commands::mirror::ensure_control_alive_with_app;
use crate::domain::registry::{CleanupScope, DeviceRegistry};
use crate::domain::scripts::engine::{RunContext, RunCtxGuard};
use crate::domain::scripts::state::ScriptRuns;

/// Launch a script across a set of devices concurrently.
///
/// Returns a `run_id` shared by every device task for this invocation.
/// Callers pass that id back to `stop_script` to cancel all tasks.
///
/// The function itself is `async` only because it awaits
/// `ensure_control_alive_with_app` before fanning out — the actual
/// script evaluation happens on a `spawn_blocking` thread and this
/// function returns as soon as all tasks are dispatched.
pub async fn launch(
    app: &AppHandle,
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
) -> Result<String, String> {
    let source = std::fs::read_to_string(&script_path)
        .map_err(|e| format!("Cannot read script: {}", e))?;

    let run_id = chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
    let cancel = CancellationToken::new();

    let script_runs = app.state::<ScriptRuns>();
    script_runs.runs.lock().insert(run_id.clone(), cancel.clone());

    // Pull the shared Rhai engine once — Arc clones are cheap.
    let engine = app.state::<crate::RhaiEngineState>().engine.clone();

    for device in devices.iter() {
        let device = device.clone();
        let source = source.clone();
        let scripts_dir = scripts_dir.clone();
        let run_id_dev = run_id.clone();
        let cancel_dev = cancel.clone();
        let app = app.clone();
        let engine = engine.clone();

        // Preflight: connect the control socket before spawning the
        // blocking task. Reuses an existing mirror or headless socket
        // when available; avoids the disruptive `adb forward
        // --remove-all` the old inline code used to issue.
        if let Err(e) = ensure_control_alive_with_app(&app, &device).await {
            let _ = app.emit(
                "script-log",
                serde_json::json!({
                    "id": run_id_dev,
                    "line": format!("[{}] 连接设备失败: {}", device, e),
                    "stream": "stderr",
                }),
            );
            continue;
        }

        spawn_device_task(SpawnCtx {
            app,
            device,
            source,
            scripts_dir,
            run_id: run_id_dev,
            cancel: cancel_dev,
            engine,
        });
    }

    Ok(run_id)
}

/// Per-device spawn context. Owned by `spawn_device_task`; every field
/// gets moved into either the blocking closure or the guard.
struct SpawnCtx {
    app: AppHandle,
    device: String,
    source: String,
    scripts_dir: String,
    run_id: String,
    cancel: CancellationToken,
    engine: Arc<rhai::Engine>,
}

/// Spawn one blocking task that runs `engine.eval(source)` under a
/// per-run `RunCtxGuard`, then runs the headless-session cleanup on
/// the shared runtime.
fn spawn_device_task(ctx: SpawnCtx) {
    let SpawnCtx {
        app,
        device,
        source,
        scripts_dir,
        run_id,
        cancel,
        engine,
    } = ctx;

    let app_run = app.clone();
    let device_run = device.clone();
    let run_id_fin = run_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let eval_result = {
            // Install per-run context; guard drops at end of scope → clears.
            let _ctx_guard = RunCtxGuard::enter(Arc::new(RunContext {
                app: app_run.clone(),
                device: device_run.clone(),
                scripts_dir,
                run_id,
                cancel,
            }));
            engine.eval::<rhai::Dynamic>(&source)
        };

        emit_result(&app_run, &device_run, &run_id_fin, eval_result);

        // Cleanup on the shared runtime. `Handle::current()` works because
        // we're on a tokio blocking thread that holds the runtime handle.
        tokio::runtime::Handle::current().block_on(async {
            cleanup_headless_session(&app_run, &device_run).await;
            app_run
                .state::<ScriptRuns>()
                .runs
                .lock()
                .remove(&run_id_fin);
        });
    });
}

/// Emit either a completion or an error `script-log` line.
///
/// "脚本已停止" is the cancellation sentinel produced by the engine's
/// `on_progress` hook; we swallow it silently because the user already
/// clicked Stop.
fn emit_result(
    app: &AppHandle,
    device: &str,
    run_id: &str,
    result: Result<rhai::Dynamic, Box<rhai::EvalAltResult>>,
) {
    match result {
        Err(e) => {
            let msg = e.to_string();
            if !msg.contains("脚本已停止") {
                let _ = app.emit(
                    "script-log",
                    serde_json::json!({
                        "id": run_id,
                        "line": format!("[{}] 脚本执行出错: {}", device, msg),
                        "stream": "stderr",
                    }),
                );
            }
        }
        Ok(_) => {
            let _ = app.emit(
                "script-log",
                serde_json::json!({
                    "id": run_id,
                    "line": format!("[{}] 执行完成", device),
                    "stream": "stdout",
                }),
            );
        }
    }
}

/// Remove the headless-session control socket + kill the headless
/// scrcpy child for `device`, if either belongs to this run.
///
/// **Preserved invariant**: a mirror-stream socket for the same device
/// has `headless=false` — evicting it would kill the visible video
/// stream. `is_headless` guards the CONTROL eviction accordingly. The
/// headless child is a separate slot (`DeviceSlot::headless_server` —
/// was `__headless__<serial>` pre-PR-14) so its teardown is unaffected.
async fn cleanup_headless_session(app: &AppHandle, device: &str) {
    let registry = app.state::<DeviceRegistry>();
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> =
        bridge_state.inner().clone();

    let is_headless = registry
        .with_control(device, |s| s.headless)
        .unwrap_or(false);

    // Compose the scope: always tear the headless child if any is
    // registered for this device (matches pre-PR-14 unconditional
    // `__headless__<serial>` cleanup), plus the control socket only
    // when it's owned by our headless session.
    let mut scope = CleanupScope::HEADLESS_SERVER;
    if is_headless {
        scope |= CleanupScope::CONTROL;
    }
    let _ = registry
        .evict_and_shutdown(&bridge, device, scope)
        .await;
}
