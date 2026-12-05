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
//!    - Drops its per-device [`CleanupGuard`], closing the headless
//!      session for that device on the shared runtime.
//! 4. Awaits **all** device tasks in a per-run supervisor, then
//!    deregisters the `run_id` exactly once and emits `script-stopped`.
//!
//! # Two-layer lifecycle (MUST NOT be merged)
//!
//! - **per-device** — [`CleanupGuard`] owns the headless session teardown
//!   (`adb forward --remove` + kill child). Created once per
//!   `spawn_blocking` task, it knows only `(AppHandle, device)`.
//! - **per-run** — the supervisor in [`launch`] owns the single
//!   `ScriptRuns::deregister` and the `script-stopped` confirmation
//!   event. It runs only after every device task has settled.
//!
//! Before this split, each device task removed the shared `run_id` from
//! `ScriptRuns`, so the fastest device made `stop_script` a silent no-op
//! for every remaining device ("Stop looks successful but the script
//! keeps running"). The `run_id` is deliberately NOT part of
//! `CleanupGuard` for exactly that reason.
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
//! # Panic / release boundary
//!
//! `CleanupGuard::drop` and `RunCtxGuard::drop` only run when a panic
//! *unwinds* (debug and `cargo test` builds). The release profile sets
//! `panic = "abort"` (`src-tauri/Cargo.toml`), which terminates the
//! process without running any destructor — **no RAII can make cleanup
//! panic-safe in release builds**. Release correctness therefore rests
//! on:
//!
//! 1. Removing script-reachable panic sources: `sleep` now rejects
//!    non-finite / oversized seconds, and the `http` binding now has an
//!    explicit connect + total timeout.
//! 2. The per-run supervisor ignoring `JoinError`, so an unwind in one
//!    device task cannot strand the `run_id`.
//!
//! Remaining panic sources (`engine.rs::with_run_ctx().expect`,
//! `load_json` reading an arbitrary path, `AdbBridge::shell_output`
//! without a timeout) are known and out of scope for this change;
//! under `panic = "abort"` they still terminate the process.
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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use crate::domain::scripts::bindings::runtime::ensure_control;
use crate::domain::registry::{CleanupScope, DeviceRegistry};
use crate::domain::scripts::engine::{RunContext, RunCtxGuard};
use crate::domain::scripts::state::ScriptRuns;
use crate::domain::scripts::supervisor::settle_all;

/// Disambiguates two runs started within the same millisecond. The
/// `run_id` is a map key *and* the event correlation id: a collision
/// would let one run's `stop_script` cancel (or deregister) the other.
static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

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

// Split into aliases so `clippy::type_complexity` (denied in CI via
// `-D warnings`) doesn't fire on the static / accessor signatures.
type CachedAst = (SystemTime, Arc<rhai::AST>);
type AstCacheMap = HashMap<PathBuf, CachedAst>;
type AstCache = Mutex<AstCacheMap>;

/// Script paths are user-supplied and can accumulate across sessions.
/// Clearing on overflow costs one recompile, never changes behavior.
const MAX_AST_CACHE: usize = 128;

/// Absolute script path → (last-seen mtime, compiled AST). Populated on
/// miss / stale; `Arc<AST>` is shared across every device in a run and
/// across runs.
static AST_CACHE: OnceLock<AstCache> = OnceLock::new();

fn ast_cache() -> &'static AstCache {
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
    let source =
        std::fs::read_to_string(script_path).map_err(|e| format!("Cannot read script: {}", e))?;
    let ast = engine
        .compile(&source)
        .map_err(|e| format!("Script compile error: {}", e))?;
    let ast_arc = Arc::new(ast);
    if cache.len() >= MAX_AST_CACHE { cache.clear(); }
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

    // Timestamp alone is millisecond-resolution: two launches in the
    // same millisecond would collide and one would overwrite the
    // other's cancel token. A process-local sequence suffix makes the
    // key unique without pulling in a UUID dependency.
    let run_id = format!(
        "{}-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S%3f"),
        RUN_SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let cancel = app.state::<ScriptRuns>().register(&run_id);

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

        // `fan_out_devices` awaits every device task before returning.
        fan_out_devices(
            app_clone.clone(),
            devices,
            ast,
            scripts_dir,
            run_id_clone.clone(),
            cancel,
            engine,
        )
        .await;

        // ── per-run supervisor: the ONLY owner of deregistration ──
        // Every device task (including its CleanupGuard) has settled.
        // Keep the MutexGuard in a tiny synchronous scope: it must not
        // straddle an `.await` (clippy `await_holding_lock`, denied in
        // CI via `-D warnings`).
        {
            let script_runs = app_clone.state::<ScriptRuns>();
            let _ = script_runs.deregister(&run_id_clone);
        }

        // Terminal confirmation — emitted for BOTH cancellation and
        // natural completion. The frontend moves `running`/`stopping`
        // to `stopped` only on receipt of this event. Deregistering
        // first means a re-run can never observe a stale token for
        // this id once the confirmation has been delivered.
        let _ = app_clone.emit("script-stopped", serde_json::json!({ "id": run_id_clone }));
    });

    Ok(run_id)
}

/// Iterate devices: preflight control socket, emit failure log lines,
/// spawn per-device blocking eval tasks, then await all of them.
/// Extracted from `launch` so the outer function can return `run_id`
/// before this runs (see `launch`'s docblock).
async fn fan_out_devices(
    app: AppHandle,
    devices: Vec<String>,
    ast: Arc<rhai::AST>,
    scripts_dir: String,
    run_id: String,
    cancel: CancellationToken,
    engine: Arc<rhai::Engine>,
) {
    // Only *successfully spawned* tasks are collected. A preflight
    // failure `continue`s without pushing, so the barrier below never
    // waits on a task that doesn't exist. This is why a per-device
    // reference count is unnecessary.
    let mut handles = Vec::new();

    // Preflight all devices concurrently. A cold headless start pushes a
    // jar, allocates an adb forward and can spend 15 s in the peek-probe
    // loop; doing that serially made the last device in a 10-device run
    // wait minutes before its script even began. Results are re-sorted by
    // the original index so log lines still arrive in a stable order.
    let mut preflight_handles = Vec::with_capacity(devices.len());
    for (idx, device) in devices.iter().enumerate() {
        let device = device.clone();
        let app = app.clone();
        preflight_handles.push(tokio::spawn(async move {
            let result = ensure_control(&app, &device).await;
            (idx, device, result)
        }));
    }

    let mut preflight_results = Vec::with_capacity(preflight_handles.len());
    for (idx, handle) in preflight_handles.into_iter().enumerate() {
        match handle.await {
            Ok(result) => preflight_results.push(result),
            Err(_) => preflight_results.push((
                idx,
                devices[idx].clone(),
                Err("设备预检任务异常退出".to_string()),
            )),
        }
    }
    preflight_results.sort_by_key(|(idx, _, _)| *idx);

    for (_, device, preflight) in preflight_results {
        let ast = ast.clone();
        let scripts_dir = scripts_dir.clone();
        let run_id_dev = run_id.clone();
        let cancel_dev = cancel.clone();
        let app = app.clone();
        let engine = engine.clone();

        if let Err(e) = preflight {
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

        // Record this run's claim before the task starts. A second run
        // targeting the same device must not have its headless session
        // torn down by the first one's CleanupGuard.
        app.state::<ScriptRuns>().claim(&run_id_dev, &device);

        handles.push(spawn_device_task(SpawnCtx {
            app,
            device,
            ast,
            scripts_dir,
            run_id: run_id_dev,
            cancel: cancel_dev,
            engine,
        }));
    }

    // The tasks are already running concurrently on the blocking pool;
    // awaiting the handles in order is just a barrier. A panicking
    // (unwind) task yields `Err(JoinError)`, which `settle_all`
    // deliberately ignores so the run_id can never be stranded.
    settle_all(handles).await;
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

/// RAII owner of the **per-device** headless-session cleanup.
///
/// Deliberately holds no `run_id`: deregistration is a per-run concern
/// owned by the supervisor in `launch`. Putting it here would make N
/// devices remove the shared key N times — the exact bug this module
/// was restructured to fix.
///
/// Only effective when a panic unwinds (debug / test). See the module
/// docblock's "Panic / release boundary" for what release builds do.
struct CleanupGuard {
    app: AppHandle,
    device: String,
    run_id: String,
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        // `spawn_blocking` threads carry the shared runtime handle
        // (the old inline `Handle::current().block_on(...)` relied on
        // exactly this). Use `try_current` rather than `current`: a
        // panic inside Drop while unwinding would abort the process.
        // The Drop body must be panic-free for the same reason.
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.block_on(cleanup_headless_session(
                &self.app,
                &self.device,
                &self.run_id,
            ));
        }
    }
}

/// Spawn one blocking task that runs `engine.eval_ast(ast)` under a
/// per-run `RunCtxGuard` and cleans up its headless session on scope
/// exit. Returns the handle so the per-run supervisor can await it.
fn spawn_device_task(ctx: SpawnCtx) -> tauri::async_runtime::JoinHandle<()> {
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
    let run_id_cleanup = run_id.clone();

    tauri::async_runtime::spawn_blocking(move || {
        // Scope covers eval + emit_result; dropping the guard at the
        // end of this closure performs the per-device cleanup even if
        // `eval_ast` or `emit_result` unwinds.
        let _cleanup = CleanupGuard {
            app: app_run.clone(),
            device: device_run.clone(),
            run_id: run_id_cleanup,
        };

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
        // `_cleanup` drops here. No `ScriptRuns::remove` in this task.
    })
}

/// Emit either a completion or an error `script-log` line.
///
/// Cancellation is silent (the user already clicked Stop). There are TWO
/// shapes we need to recognise as "cancelled, not an error":
///
/// 1. **`EvalAltResult::ErrorTerminated`** — raised by rhai when
///    [`crate::domain::scripts::bindings::register_all`]'s `on_progress`
///    hook returns `Some(Dynamic::…)`. The Rhai VM triggers this from
///    between-op checks; `Display` renders as `"Script terminated (line
///    …, position …)"` — the payload value ("脚本已停止") is NOT in the
///    string. Matching on the variant is both more robust than
///    string-sniffing and forward-compatible with rhai bumps (the
///    Display format is not API).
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
async fn cleanup_headless_session(app: &AppHandle, device: &str, run_id: &str) {
    // If another run is still using this device's headless session,
    // leave it alone — tearing it down would break that run silently.
    // The per-run supervisor's `deregister` clears leaked claims as a
    // safety net if a device task panics before its guard runs.
    if !app.state::<ScriptRuns>().release(run_id, device) {
        return;
    }

    let registry = app.state::<DeviceRegistry>();
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> = bridge_state.inner().clone();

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
    let _ = registry.evict_and_shutdown(&bridge, device, scope).await;
}
