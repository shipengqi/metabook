use tauri::State;
use crate::domain::scripts::state::ScriptRuns;
use crate::error::{AppError, AppResult};

// ─── Rhai per-run context (§2.3) ──────────────────────────────────────────────
//
// `RunContext` / `RunCtxGuard` / `with_run_ctx` live in
// `crate::domain::scripts::engine` (PR-B).
//
// `run_control_op` stays in this file — it bridges into
// `commands::mirror::ensure_control_alive_with_app`, which would
// introduce a domain → commands back-edge if moved. See engine.rs docs.

use crate::domain::scripts::engine::with_run_ctx;

/// Run an async control-socket operation from inside a Rhai binding.
///
/// Every Rhai input binding (tap / swipe / press / type_text / …) needs
/// the same six-line preamble:
///
/// 1. Read `(app, device)` out of the thread-local `RunContext`.
/// 2. `Handle::current().block_on(async move { ... })` — Rhai bindings
///    are synchronous but we live inside `spawn_blocking`, so we need a
///    `Handle` from the Tokio runtime to reach adb / control sockets.
/// 3. `ensure_control_alive_with_app(&app, &device).await?` — start a
///    headless scrcpy server if no control socket exists yet.
/// 4. Run the caller's work.
/// 5. Map `String` errors into `Box<rhai::EvalAltResult>` so the Rhai
///    engine surfaces them.
///
/// This helper collapses all of that into one call. The caller's closure
/// receives the resolved `(app, device)` and returns `Result<T, String>`;
/// this function handles the plumbing.
///
/// # Why a helper function and not a macro
///
/// Every binding has a different Rhai signature (`|x: i64, y: i64|`,
/// `|arr: rhai::Array|`, `|key: &str, ms: i64|`, …). A `bind_control_op!`
/// macro would need to reproduce that variance, whereas a plain generic
/// helper leaves the outer `register_fn` closures readable and lets
/// rustc infer types the usual way.
pub fn run_control_op<F, Fut, T>(f: F) -> Result<T, Box<rhai::EvalAltResult>>
where
    F: FnOnce(tauri::AppHandle, String) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
    tokio::runtime::Handle::current()
        .block_on(async move {
            // `ensure_control_alive_with_app` now returns
            // `AppResult<()>` (PR-18 follow-up). Stringify at this
            // Rhai boundary — `Box<rhai::EvalAltResult>: From<String>`.
            crate::commands::mirror::ensure_control_alive_with_app(&app, &device)
                .await
                .map_err(|e| e.to_string())?;
            f(app, device).await
        })
        .map_err(|e| e.into())
}
#[tauri::command]
pub async fn check_runtime() -> AppResult<String> {
    Ok("Rhai built-in".to_string())
}

/// List .rhai files in the scripts directory, recursing into subdirectories.
/// Skips lib/, __pycache__, configs/, and hidden directories.
/// Returns paths relative to scripts_dir, e.g. "dy/full_comment.rhai".
#[tauri::command]
pub async fn list_scripts(scripts_dir: String) -> AppResult<Vec<String>> {
    let root = std::path::Path::new(&scripts_dir);
    if !root.exists() {
        // `?` uses `From<io::Error> for AppError` (→ AppError::Io).
        std::fs::create_dir_all(root)?;
        return Ok(vec![]);
    }
    let mut scripts = vec![];
    collect_scripts(root, root, &mut scripts);
    scripts.sort();
    Ok(scripts)
}

fn collect_scripts(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let dir_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if dir_name == "lib" || dir_name == "configs" || dir_name.starts_with('.') || dir_name == "__pycache__" {
                continue;
            }
            collect_scripts(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rhai") {
            if let Ok(rel) = path.strip_prefix(root) {
                if let Some(s) = rel.to_str() {
                    out.push(s.replace('\\', "/"));
                }
            }
        }
    }
}

/// Build the Rhai engine. Called ONCE at app startup — the resulting
/// engine is registered as a shared `Arc<Engine>` via `RhaiEngineState`
/// and reused for every script run.
///
/// All bindings and hooks read per-run state (device, cancel, run_id, …)
/// from the thread-local RunContext (`domain::scripts::engine`), so the
/// engine itself carries none. Registration is delegated to
/// `domain::scripts::bindings::register_all` — this function is a 3-line
/// adapter kept here because it's what `lib.rs` calls at startup.
pub fn build_rhai_engine() -> rhai::Engine {
    let mut engine = rhai::Engine::new();
    crate::domain::scripts::bindings::register_all(&mut engine);
    engine
}

// `rhai_to_json` / `json_to_rhai` / `rand_f64` moved to
// `crate::domain::scripts::util` (PR-C). See imports at top of file.

/// Launch a Rhai script, running one instance per selected device concurrently.
/// Returns a run_id shared by all device tasks for this invocation.
///
/// Thin Tauri adapter — the actual fan-out logic lives in
/// `crate::domain::scripts::runner::launch`.
#[tauri::command]
pub async fn run_script(
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
    app_handle: tauri::AppHandle,
) -> AppResult<String> {
    // `runner::launch` returns `Result<String, String>`. Anything it
    // failed with was authored as a script-engine error message, so
    // route those through `AppError::Script` (not the deprecated
    // `Other`).
    crate::domain::scripts::runner::launch(&app_handle, script_path, devices, scripts_dir)
        .await
        .map_err(AppError::Script)
}

/// Stop all device tasks for a run_id by cancelling the shared token.
#[tauri::command]
pub async fn stop_script(
    script_runs: State<'_, ScriptRuns>,
    script_id: String,
) -> AppResult<()> {
    // Clone the token out and drop the lock before calling `.cancel()`.
    // `CancellationToken` is a cheap `Arc` under the hood, so this is
    // effectively free. Two reasons to clone-then-cancel rather than
    // cancel-under-guard:
    //   1. Rust's temporary-lifetime rules keep the MutexGuard alive
    //      for the whole if-let block; holding a `parking_lot::Mutex`
    //      guard across arbitrary logic is the exact shape that caused
    //      the `resolve_coord` model-cache deadlock (see
    //      `domain/scripts/util.rs::resolve_coord`).
    //   2. `token.cancel()` may wake awaiters that themselves want to
    //      touch `script_runs` (e.g. via `spawn_device_task`'s cleanup).
    //      Dropping the guard first keeps the lock scope minimal.
    let token = script_runs.runs.lock().get(&script_id).cloned();
    if let Some(token) = token {
        token.cancel();
    }
    Ok(())
}


#[tauri::command]
pub async fn open_in_finder(path: String) -> AppResult<()> {
    // Spawning the OS "reveal in file manager" tool. A failure here
    // is process-spawn territory, not io-read-a-file.
    let spawn_err = |e: std::io::Error| AppError::SpawnFailed(e.to_string());
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(spawn_err)?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(spawn_err)?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(spawn_err)?;
    }
    Ok(())
}


