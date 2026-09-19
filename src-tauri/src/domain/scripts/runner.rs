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

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use crate::commands::mirror::ensure_control_alive_with_app;
use crate::domain::registry::{CleanupScope, DeviceRegistry};
use crate::domain::scripts::engine::{RunContext, RunCtxGuard};
use crate::domain::scripts::state::ScriptRuns;

// ─── AST cache ────────────────────────────────────────────────────────────────
//
// Rhai's `engine.eval(&source)` internally parses the source into an AST
// each call. For a script fanned out across N devices — or the same
// script relaunched in a loop — that's N (or N × runs) redundant parses
// of the same bytes. Cache the compiled AST keyed by absolute path +
// mtime so all devices in one launch share the same `Arc<AST>` and
// subsequent runs skip parsing entirely when the file is unchanged.
//
// Compile errors surface synchronously from `launch` (before spawning any
// device task), which is a small UX win: syntax errors are reported the
// instant the user hits Run rather than after the first `spawn_blocking`
// wakes up. The Tauri command surface is unchanged.
//
// Invalidation is mtime-based. Editing a script + saving reads a fresh
// AST on the next run. The cache has no bound — script directories in
// practice hold tens of files, each compiling to KBs; a full-blown LRU
// would be over-engineering here.

/// Absolute script path → (last-seen mtime, compiled AST). Populated on
/// miss / stale; `Arc<AST>` is shared across every device in a run and
/// across runs.
static AST_CACHE: OnceLock<Mutex<HashMap<PathBuf, (SystemTime, Arc<rhai::AST>)>>> =
    OnceLock::new();

fn ast_cache() -> &'static Mutex<HashMap<PathBuf, (SystemTime, Arc<rhai::AST>)>> {
    AST_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Compile `script_path` or return a cached `Arc<AST>` if unchanged.
///
/// The lock covers both the lookup and the compile. Compile-under-lock
/// is fine here: concurrent launches of *different* scripts hit
/// different map entries only after the check, but even a same-script
/// racing launch just double-compiles harmlessly (last write wins, both
/// `Arc<AST>`s work). Keeping it single-critical-section avoids a
/// double-checked-locking dance that would add lines without a measurable
/// win.
fn compile_or_get_cached(
    engine: &rhai::Engine,
    script_path: &Path,
) -> Result<Arc<rhai::AST>, String> {
    let mtime = std::fs::metadata(script_path)
        .and_then(|m| m.modified())
        .map_err(|e| format!("Cannot stat script: {}", e))?;
    let mut cache = ast_cache().lock();
    if let Some((cached_mtime, ast)) = cache.get(script_path) {
        if *cached_mtime == mtime {
            return Ok(ast.clone());
        }
    }
    let source = std::fs::read_to_string(script_path)
        .map_err(|e| format!("Cannot read script: {}", e))?;
    let ast = engine
        .compile(&source)
        .map_err(|e| format!("Script compile error: {}", e))?;
    let ast_arc = Arc::new(ast);
    cache.insert(script_path.to_path_buf(), (mtime, ast_arc.clone()));
    Ok(ast_arc)
}

/// Launch a script across a set of devices concurrently.
///
/// Returns a `run_id` shared by every device task for this invocation.
/// Callers pass that id back to `stop_script` to cancel all tasks.
///
/// # Return-first, fan-out-later
///
/// The device fan-out (per-device `ensure_control_alive_with_app` +
/// `spawn_device_task`) runs on a `tokio::spawn`ed task, NOT inline.
/// This eliminates a listener/emit race in the frontend where the
/// Rust side, blocked awaiting a fast-failing
/// `ensure_control_alive_with_app`, would `app.emit("script-log", ...)`
/// while the caller's `invoke("run_script")` promise was still
/// in-flight. `useScriptEngine`'s listener gates on
/// `if (prev.id !== id) return prev`, so any event that arrives
/// before `setCurrentRun({id: runId})` runs is silently dropped.
/// Emitting AFTER the runId round-trips to the frontend guarantees
/// `currentRun.id` is set before any `script-log` event arrives.
///
/// Syntax / parse errors still surface synchronously (before the
/// spawn) because they can be reported via the returned `Result`
/// without needing the event channel.
pub async fn launch(
    app: &AppHandle,
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
) -> Result<String, String> {
    // Pull the shared Rhai engine once — Arc clones are cheap.
    let engine = app.state::<crate::RhaiEngineState>().engine.clone();

    // Compile once (or hit the cache) — all devices for this launch
    // share the same `Arc<AST>`. Syntax / parse errors surface here,
    // before any device task is spawned, so they still route through
    // `run_script`'s `Result` return rather than a `script-log` event.
    let script_path_buf = PathBuf::from(&script_path);
    let ast = compile_or_get_cached(&engine, &script_path_buf)?;

    let run_id = chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
    let cancel = CancellationToken::new();

    let script_runs = app.state::<ScriptRuns>();
    script_runs.runs.lock().insert(run_id.clone(), cancel.clone());

    // Move the device fan-out onto a spawned task so `launch` can
    // return `run_id` to the caller (and thus to the frontend, which
    // then sets `currentRun.id`) BEFORE any `script-log` event fires.
    // See the docblock above for the race we're avoiding.
    //
    // Sleep 100 ms at the top of the spawned task to give the
    // frontend a chance to receive `run_id` AND route it into
    // `useScriptEngine.setCurrentRun({id: runId, ...})` on the React
    // render cycle. Without this, a fast-failing
    // `ensure_control_alive_with_app` (e.g. scrcpy-server jar absent
    // in e2e) can `emit("script-log", ...)` while `currentRun` is
    // still `null` in the listener, causing the gating check
    // `if (!prev || prev.id !== id) return prev` to drop the event.
    // 100 ms is imperceptible to the user; the real script run
    // itself takes seconds.
    let app_clone = app.clone();
    let run_id_clone = run_id.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        fan_out_devices(app_clone, devices, ast, scripts_dir, run_id_clone, cancel, engine).await;
    });

    Ok(run_id)
}

/// Iterate devices: preflight control socket, emit failure log lines,
/// and spawn per-device blocking eval tasks. Extracted from `launch`
/// so the outer function can return `run_id` before this runs (see
/// `launch`'s docblock).
async fn fan_out_devices(
    app: AppHandle,
    devices: Vec<String>,
    ast: Arc<rhai::AST>,
    scripts_dir: String,
    run_id: String,
    cancel: CancellationToken,
    engine: Arc<rhai::Engine>,
) {
    for device in devices.iter() {
        let device = device.clone();
        let ast = ast.clone();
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
            ast,
            scripts_dir,
            run_id: run_id_dev,
            cancel: cancel_dev,
            engine,
        });
    }
}

/// Per-device spawn context. Owned by `spawn_device_task`; every field
/// gets moved into either the blocking closure or the guard.
struct SpawnCtx {
    app: AppHandle,
    device: String,
    ast: Arc<rhai::AST>,
    scripts_dir: String,
    run_id: String,
    cancel: CancellationToken,
    engine: Arc<rhai::Engine>,
}

/// Spawn one blocking task that runs `engine.eval_ast(ast)` under a
/// per-run `RunCtxGuard`, then runs the headless-session cleanup on
/// the shared runtime.
fn spawn_device_task(ctx: SpawnCtx) {
    let SpawnCtx {
        app,
        device,
        ast,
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
            engine.eval_ast::<rhai::Dynamic>(&ast)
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
/// Cancellation is silent (the user already clicked Stop). There are TWO
/// shapes we need to recognise as "cancelled, not an error":
///
/// 1. **`EvalAltResult::ErrorTerminated`** — raised by rhai when
///    [`register_all`]'s `on_progress` hook returns `Some(Dynamic::…)`.
///    The Rhai VM triggers this from between-op checks; `Display` renders
///    as `"Script terminated (line …, position …)"` — the payload value
///    ("脚本已停止") is NOT in the string. Matching on the variant is
///    both more robust than string-sniffing and forward-compatible with
///    rhai bumps (the Display format is not API).
///
/// 2. **`EvalAltResult::ErrorRuntime`** carrying the "脚本已停止" sentinel
///    — raised by bindings that check `ctx.cancel` themselves and return
///    `Err("脚本已停止".into())` from inside their own `block_on` (see
///    `bindings/device.rs::sleep`). These bindings can hit the cancel
///    signal *during* a long Rust-side operation, before control ever
///    returns to the Rhai VM for an `on_progress` check.
///
/// Neither shape is a user-facing error; both are swallowed. Anything
/// else is a real script error and gets forwarded to the log pane.
fn emit_result(
    app: &AppHandle,
    device: &str,
    run_id: &str,
    result: Result<rhai::Dynamic, Box<rhai::EvalAltResult>>,
) {
    match result {
        Err(e) => {
            let is_cancel = matches!(&*e, rhai::EvalAltResult::ErrorTerminated(_, _))
                || e.to_string().contains("脚本已停止");
            if !is_cancel {
                let _ = app.emit(
                    "script-log",
                    serde_json::json!({
                        "id": run_id,
                        "line": format!("[{}] 脚本执行出错: {}", device, e),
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
