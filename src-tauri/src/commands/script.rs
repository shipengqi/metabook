use tauri::State;
use crate::domain::scripts::bindings::runtime::{self, PreflightFuture};
use crate::domain::scripts::module_resolver::ScriptsDirResolver;
use crate::domain::scripts::state::ScriptRuns;
use crate::error::{AppError, AppResult};

/// Adapter for the control-socket preflight, injected into the domain
/// layer at engine build time.
///
/// `ensure_control_alive_with_app` owns the headless scrcpy startup chain
/// and still lives in `commands::mirror`. Registering it here (commands
/// layer) instead of importing it from `bindings/*` keeps the dependency
/// direction `commands -> domain`. See ADR-009 and
/// `domain/scripts/bindings/runtime.rs` — `run_control_op` now lives there.
fn mirror_preflight(app: &tauri::AppHandle, device: &str) -> PreflightFuture {
    let app = app.clone();
    let device = device.to_string();
    Box::pin(async move {
        crate::commands::mirror::ensure_control_alive_with_app(&app, &device)
            .await
            .map_err(|e| e.to_string())
    })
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
/// `domain::scripts::bindings::register_all`. It also installs:
/// - the commands-layer control preflight into `bindings::runtime` — the
///   one piece of wiring that must happen on this side of the
///   `commands -> domain` boundary;
/// - a *generic* `ScriptsDirResolver` so Rhai `import` statements resolve
///   against the selected scripts dir at evaluation time. The engine gains
///   no livesrv / Task binding: module contents remain Script code.
pub fn build_rhai_engine(
    credential_store: std::sync::Arc<dyn crate::domain::api_key::CredentialStore>,
    client_id: std::sync::Arc<String>,
) -> rhai::Engine {
    // Inject the commands-layer preflight before any binding can run.
    runtime::set_control_preflight(mirror_preflight);
    let mut engine = rhai::Engine::new();
    // Generic module resolution only: `automation/lib/livesrv.rhai` and any
    // other script module are loaded from the run's scripts directory. The
    // engine does not know about livesrv, Tasks or credentials.
    engine.set_module_resolver(ScriptsDirResolver::new());
    crate::domain::scripts::bindings::register_all(&mut engine, credential_store, client_id);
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


