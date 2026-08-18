use tauri::{State, Manager, Emitter};
use std::sync::Arc;
use crate::{ControlState, ScrcpyState, ScriptState};
use super::create_command;
use crate::commands::mirror::ensure_control_alive_with_app;

// ─── Rhai per-run context (§2.3) ──────────────────────────────────────────────
//
// `RunContext` / `RunCtxGuard` / `with_run_ctx` moved to
// `crate::domain::scripts::engine` (PR-B of the ScriptRuntime split).
// Re-exported here so the many binding call sites below keep their
// terse names.
//
// `run_control_op` stays in this file — it bridges to
// `commands::mirror::ensure_control_alive_with_app`, which would
// introduce a domain → commands back-edge if moved. See engine.rs docs.

pub use crate::domain::scripts::engine::{RunContext, RunCtxGuard};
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
            crate::commands::mirror::ensure_control_alive_with_app(&app, &device).await?;
            f(app, device).await
        })
        .map_err(|e| e.into())
}
#[tauri::command]
pub async fn check_runtime() -> Result<String, String> {
    Ok("Rhai built-in".to_string())
}

/// List .rhai files in the scripts directory, recursing into subdirectories.
/// Skips lib/, __pycache__, configs/, and hidden directories.
/// Returns paths relative to scripts_dir, e.g. "dy/full_comment.rhai".
#[tauri::command]
pub async fn list_scripts(scripts_dir: String) -> Result<Vec<String>, String> {
    let root = std::path::Path::new(&scripts_dir);
    if !root.exists() {
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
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
#[tauri::command]
pub async fn run_script(
    script_state: State<'_, ScriptState>,
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    let source = std::fs::read_to_string(&script_path)
        .map_err(|e| format!("Cannot read script: {}", e))?;

    let run_id = format!("{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"));
    let cancel = tokio_util::sync::CancellationToken::new();

    script_state.runs.lock().insert(run_id.clone(), cancel.clone());

    // Pull the shared Rhai engine once. Arc clones are cheap.
    let engine = app_handle.state::<crate::RhaiEngineState>().engine.clone();

    for device in devices.iter() {
        let device = device.clone();
        let source = source.clone();
        let scripts_dir = scripts_dir.clone();
        let run_id_dev = run_id.clone();
        let cancel_dev = cancel.clone();
        let app = app_handle.clone();
        let engine = engine.clone();

        // Connect control socket before running the script. Uses the shared
        // ensure_control_alive_with_app helper — idempotent (reuses an existing
        // mirror or headless socket) and avoids the disruptive `adb forward
        // --remove-all` that the old inline code used to issue.
        let connect_result = ensure_control_alive_with_app(&app, &device).await;

        if let Err(e) = connect_result {
            let _ = app.emit("script-log", serde_json::json!({
                "id": run_id_dev, "line": format!("[{}] 连接设备失败: {}", device, e), "stream": "stderr"
            }));
            continue;
        }

        let app_run = app.clone();
        let device_run = device.clone();
        let run_id_fin = run_id_dev.clone();
        let devices_fin = vec![device.clone()];

        // Run the Rhai script on the app's shared tokio runtime via
        // spawn_blocking. `spawn_blocking` gives us a dedicated blocking
        // thread (not a worker), on which:
        //   * `Handle::current()` returns the shared runtime's handle,
        //     so Rhai bindings' `Handle::current().block_on(...)` work.
        //   * `reqwest::blocking` is safe (not on a worker thread).
        //   * The thread is pooled — no per-run 2-worker Runtime::new().
        //
        // Before: N devices × new 2-worker multi_thread runtime + fresh Engine.
        // After:  N devices × spawn_blocking on the shared pool + shared Arc<Engine>.
        tauri::async_runtime::spawn_blocking(move || {
            let eval_result = {
                // Set per-run context so Rhai hooks (on_progress / on_print /
                // on_debug) and all bindings can read app/device/etc.
                // Guard drops at end of scope → thread-local cleared.
                let _ctx_guard = RunCtxGuard::enter(Arc::new(RunContext {
                    app: app_run.clone(),
                    device: device_run.clone(),
                    scripts_dir,
                    run_id: run_id_dev,
                    cancel: cancel_dev,
                }));
                // Uses the shared startup-built Rhai engine (§2.3 step 3).
                engine.eval::<rhai::Dynamic>(&source)
            };

            match eval_result {
                Err(e) => {
                    let msg = e.to_string();
                    if !msg.contains("脚本已停止") {
                        let _ = app_run.emit("script-log", serde_json::json!({
                            "id": run_id_fin, "line": format!("[{}] 脚本执行出错: {}", device_run, msg), "stream": "stderr"
                        }));
                    }
                }
                Ok(_) => {
                    let _ = app_run.emit("script-log", serde_json::json!({
                        "id": run_id_fin, "line": format!("[{}] 执行完成", device_run), "stream": "stdout"
                    }));
                }
            }

            // Async cleanup on the shared runtime — Handle::current() works
            // because we're on a tokio blocking thread that holds the handle.
            tokio::runtime::Handle::current().block_on(async {
                let scrcpy_state = app_run.state::<ScrcpyState>();
                let control_state = app_run.state::<ControlState>();
                for dev in &devices_fin {
                    // Only remove the socket if it belongs to this headless session.
                    // A mirror stream for the same device uses the same map key but
                    // has headless=false — removing it would kill the visible video stream.
                    let is_headless = control_state.sockets.lock()
                        .get(dev).map(|s| s.headless).unwrap_or(false);
                    if is_headless {
                        let socket = control_state.sockets.lock().remove(dev);
                        if let Some(s) = socket {
                            let _ = create_command(&s.adb_path)
                                .args(["-s", dev, "forward", "--remove", &format!("tcp:{}", s.forward_port)])
                                .output().await;
                        }
                    }
                    let key = format!("__headless__{}", dev);
                    let child = scrcpy_state.processes.lock().remove(&key);
                    if let Some(mut c) = child {
                        let _ = c.kill().await;
                        let _ = c.wait().await;
                    }
                }
                let script_state = app_run.state::<ScriptState>();
                script_state.runs.lock().remove(&run_id_fin);
            });
        });
    }

    Ok(run_id)
}

/// Stop all device tasks for a run_id by cancelling the shared token.
#[tauri::command]
pub async fn stop_script(
    script_state: State<'_, ScriptState>,
    script_id: String,
) -> Result<(), String> {
    if let Some(token) = script_state.runs.lock().get(&script_id) {
        token.cancel();
    }
    Ok(())
}


#[tauri::command]
pub async fn open_in_finder(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}


