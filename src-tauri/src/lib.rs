mod commands;
// `pub` so `src-tauri/tests/scrcpy_control_wire.rs` can import
// `ScrcpyControlMsg` + `constant::MotionEvent*` for byte-for-byte
// wire assertions. The crate is `rlib` + `staticlib` + `cdylib` and
// isn't linked as a normal dependency by any external crate, so this
// only widens visibility for the in-repo test target. See
// docs/adr/ADR-010 §"Fake-scrcpy control socket is not planned" for
// why the wire layer is tested here rather than through e2e.
pub mod scrcpy;
// PR-7: typed error surface. PR-18 completed the full command-layer
// migration — every `#[tauri::command]` now returns `AppResult<T>`
// with `Err` serialising to `{kind, message}`. See src/error.rs and
// docs/adr/ADR-005 (with PR-18 Amendment).
pub mod error;
// PR-8: pure-Rust domain layer for logic that doesn't need Tauri
// state. `commands/` are the thin adapters on top.
pub mod domain;
// PR-11: test-only adapters (currently `MockAdb`). Compiled
// unconditionally so integration tests under `tests/*.rs` can reach
// them — `#[cfg(test)]` items are invisible across the crate seam.
// Production code MUST NOT import from here. See docs/adr/ADR-008.
pub mod testing;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use crate::domain::adb::{AdbState, SystemAdb};
use crate::domain::registry::DeviceRegistry;
use crate::domain::scripts::state::ScriptRuns;
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;

/// Shared Rhai engine — built once at startup, reused for every script run.
/// See commands::build_rhai_engine + commands::RunContext (§2.3).
pub struct RhaiEngineState {
    pub engine: Arc<rhai::Engine>,
}
/// Stable client ID used to bind a livesrv API Key to this client.
pub struct ClientIdState {
    pub id: Arc<String>,
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Fix for white screen on Linux (Wayland/NVIDIA)
    #[cfg(target_os = "linux")]
    {
        if std::env::var("WEBKIT_DISABLE_COMPOSITING_MODE").is_err() {
            std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
        }

        // Workaround for AppImage blank UI on Fedora/Wayland
        // Preload the host's libwayland-client.so.0 to prevent conflicts with bundled version
        // Checking whether it is an AppImage or not by checking APPDIR environment variable
        if std::env::var("APPDIR").is_ok() && std::env::var("WAYLAND_DISPLAY").is_ok() {
            let preload = std::env::var("LD_PRELOAD").unwrap_or_default();
            if !preload.contains("libwayland-client.so.0") {
                // checking host native libwayland-client.so.0 is loaded or not by checking LD_PRELOAD environment variable
                let paths = [
                    "/usr/lib64/libwayland-client.so.0",
                    "/usr/lib/x86_64-linux-gnu/libwayland-client.so.0",
                    "/usr/lib/libwayland-client.so.0",
                ];
                for path in paths {
                    // if host native libwayland-client.so.0 is found it will be loaded instead of bundled version
                    if std::path::Path::new(path).exists() {
                        let mut new_preload = preload;
                        if !new_preload.is_empty() {
                            new_preload.push(':');
                        }
                        new_preload.push_str(path);
                        std::env::set_var("LD_PRELOAD", &new_preload);

                        let current_exe = std::env::current_exe().unwrap_or_else(|_| {
                            std::path::PathBuf::from(std::env::args().next().unwrap())
                        });
                        let mut cmd = std::process::Command::new(current_exe);
                        cmd.args(std::env::args().skip(1));
                        let _ = cmd.exec();
                        break;
                    }
                }
            }
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Forward long-lived child stderr (scrcpy-server) to the
            // frontend LogPanel. The domain layer emits through
            // `log_sink::emit` so it never depends on AppHandle; this
            // is the single place that bridge is installed.
            let log_app = app.handle().clone();
            domain::log_sink::install(move |line| {
                // Mirror to the launching terminal as well: if the
                // frontend hasn't subscribed to `scrcpy-log` yet (or
                // the LogPanel tab is closed), the line is still
                // recoverable from the console that started the app.
                eprintln!("{}", line);
                let _ = log_app.emit("scrcpy-log", line);
            });
            // PR-14e: `ScriptRuns` (renamed from `ScriptState`) lives in
            // `domain/scripts/state.rs` alongside its consumers.
            app.manage(ScriptRuns::default());
            // PR-14c/d: `DeviceRegistry` is now authoritative for control
            // sockets, scrcpy children (mirror + headless), and stream
            // slots. `ScrcpyState`/`ControlState`/`MirrorState` deleted.
            app.manage(DeviceRegistry::new());
            // Stable client ID. All phones driven by this app send the same
            // X-Client-Id and share its API Key. Validation reports this ID to
            // livesrv; only the Save flow binds. The native credential store is
            // authoritative so uninstalling with "delete app data" keeps the ID;
            // the app config dir holds a fallback cache. A fixed placeholder
            // would make unrelated installs share one identity, so failure to
            // persist anywhere must fail startup instead.
            let client_id_path = app
                .path()
                .app_config_dir()
                .map(|dir| dir.join("client_id"))
                .unwrap_or_else(|_| std::env::temp_dir().join("metabook-client-id"));
            let client_id_store = domain::client_id::KeyringClientIdStore::production();
            let client_id = Arc::new(domain::client_id::load_or_create_persistent(
                &client_id_store,
                &client_id_path,
            )?);
            app.manage(ClientIdState {
                id: client_id.clone(),
            });
            // One credential store instance is shared by the validation service
            // and the script engine's read-only `api_key()` binding, so scripts
            // reuse the key the user already saved/validated in the UI.
            let credential_store: Arc<dyn domain::api_key::CredentialStore> =
                Arc::new(domain::api_key::KeyringStore::production());
            app.manage(domain::api_key::ApiKeyService::new(
                credential_store.clone(),
                Arc::new(
                    domain::api_key::HttpKeyValidator::production()
                        .with_client_id(client_id.clone()),
                ),
            ));
            // Build the Rhai engine ONCE at startup (§2.3) — every script
            // run reuses this Arc<Engine>, no re-registration per run.
            app.manage(RhaiEngineState {
                engine: Arc::new(commands::build_rhai_engine(credential_store.clone(), client_id)),
            });
            // Cache resource dir so get_binary_path() can find bundled binaries
            if let Ok(resource_dir) = app.path().resource_dir() {
                commands::init_resource_dir(resource_dir);
            }
            // PR-11a: register the default-path `AdbBridge` for
            // domain-layer consumers (bindings/*, util::resolve_coord,
            // registry::evict_and_shutdown). All of those already pass
            // `None` for `custom_path`, so a single startup-time bridge
            // is behaviour-equivalent. Non-batch `commands/adb.rs`
            // handlers that honour `custom_path` continue to construct
            // a per-call `SystemAdb` (see ADR-008 Amendment). Must be
            // after `init_resource_dir` so `get_binary_path` sees the
            // primed resolver.
            let adb_path = commands::get_binary_path("adb", None);
            let adb: AdbState = Arc::new(SystemAdb::new(adb_path));
            app.manage(adb);
            // Subscribe to adb device change events (§3.2) — replaces
            // the frontend's 15s polling loop with push notifications.
            commands::spawn_adb_device_tracker(app.handle().clone());
            // Show splashscreen instantly — production path.
            //
            // # E2E override
            //
            // Under `METABOOK_E2E=1` we skip the splash and reveal the
            // main window directly. Rationale: `msedgedriver` (used by
            // `tauri-driver` on Windows) attaches to the first webview
            // it finds after the app starts. With Metabook's default
            // config (main hidden, splash on top, main revealed after
            // ~500 ms by `close_splashscreen`), WebDriver races the
            // reveal — it attached to the main context BEFORE
            // `dismissSplash()` had run, so `browsingContext.getTree`
            // returned `url: "about:blank"` and every spec's
            // `waitForDisplayed()` timed out (see the CI failures
            // circa 2026-09-18). Skipping the splash in e2e mode is
            // the minimum-risk fix and keeps the production boot
            // path untouched.
            //
            // Guarded by the same env var as the fake-binary shim in
            // `commands/mod.rs::get_binary_path`; release binaries
            // never take this branch. See ADR-010.
            let e2e_mode = std::env::var_os("METABOOK_E2E").is_some();

            // Diagnostic: e2e CI runs are hard to introspect (no
            // interactive shell, msedgedriver hides the child's
            // stdout). Dump a boot snapshot to a well-known file so
            // the wdio harness can surface it via a spec assertion
            // or an artifact upload.
            //
            // Kept in production, guarded by the same env var — the
            // file is only written when e2e mode is on, so a real
            // user's Metabook is untouched.
            if e2e_mode {
                let temp_dir = std::env::temp_dir();
                let log_path = temp_dir.join("metabook-e2e-boot.log");
                let argv: Vec<String> = std::env::args().collect();
                let bin_dir = std::env::var("METABOOK_E2E_BIN_DIR")
                    .unwrap_or_else(|_| "<unset>".to_string());
                let main_url = app
                    .get_webview_window("main")
                    .and_then(|w| w.url().ok())
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "<no main window>".to_string());
                let splash_url = app
                    .get_webview_window("splashscreen")
                    .and_then(|w| w.url().ok())
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "<no splash window>".to_string());
                let snapshot = format!(
                    "METABOOK_E2E=1\nMETABOOK_E2E_BIN_DIR={bin_dir}\nargv={argv:?}\nmain_url={main_url}\nsplash_url={splash_url}\ncwd={:?}\n",
                    std::env::current_dir()
                );
                let _ = std::fs::write(&log_path, &snapshot);
                eprintln!("[metabook e2e boot]\n{}", snapshot);
            }

            if e2e_mode {
                if let Some(main_window) = app.get_webview_window("main") {
                    let _ = main_window.show();
                }
                if let Some(splash_window) = app.get_webview_window("splashscreen") {
                    let _ = splash_window.close();
                }
            } else if let Some(splash_window) = app.get_webview_window("splashscreen") {
                splash_window.show().unwrap();
            }

            // Kill all child processes on app exit so scrcpy-server instances
            // don't become orphans on the device.

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::greet,
            commands::check_scrcpy,
            commands::get_devices,
            commands::adb_connect,
            commands::adb_disconnect,
            commands::get_mdns_devices,
            commands::adb_pair,
            commands::adb_shell,
            commands::push_file,
            commands::install_apk,
            commands::kill_adb,
            commands::list_scrcpy_options,
            commands::get_render_drivers,
            commands::get_videos_dir,
            commands::save_report,
            commands::get_scrcpy_bin_dir,
            commands::run_terminal_command,
            commands::get_client_id,
            commands::validate_api_key,
            commands::validate_api_key_candidate,
            commands::get_api_key_status,
            commands::set_api_key,
            commands::delete_api_key,
            commands::screencap_device,
            commands::batch_push_file,
            commands::batch_install_apk,
            commands::batch_adb_command,
            commands::disconnect_control,
            commands::send_touch,
            commands::send_swipe,
            commands::send_text,
            commands::send_key,
            commands::run_script,
            commands::stop_script,
            commands::list_scripts,
            commands::check_runtime,
            commands::open_in_finder,
            commands::start_mirror_stream,
            commands::stop_mirror_stream,
            commands::stop_device_stream,
            commands::broadcast_input,
            commands::ensure_control_socket,
            commands::open_device_window,
            commands::get_stream_size,
            commands::reset_device_video,
            close_splashscreen,
            get_app_version
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                let app = window.app_handle();
                if app.webview_windows().is_empty() {
                    // PR-14c/d: `DeviceRegistry::drain_all_children_sync`
                    // is now the sole drain path — the pre-refactor
                    // `ScrcpyState.processes.lock().drain()` is deleted.
                    let registry = app.state::<DeviceRegistry>();
                    let mut children = registry.drain_all_children_sync();
                    for child in &mut children {
                        // F5: this handler is sync (cannot `.await`), and
                        // tokio's `Child` exposes no `into_std()`. Killing
                        // here is best-effort: every child was spawned via
                        // `process_guard::spawn` with `kill_on_drop(true)`,
                        // so dropping the drained `Child` immediately
                        // after `start_kill` finishes the job, and on
                        // Windows the Job Object (P0-3) is the stronger
                        // OS-level fallback that survives any exit path.
                        // Note: `start_kill()` alone does not reap, but the
                        // process is exiting, so the OS/init reaps orphans.
                        let _ = child.start_kill();
                    }
                    // `children` drops here → kill_on_drop fires for any
                    // child that had not yet exited.
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[tauri::command]
fn get_app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn close_splashscreen(app: tauri::AppHandle) {
    if let Some(splash_window) = app.get_webview_window("splashscreen") {
        let _ = splash_window.close();
    }
    if let Some(main_window) = app.get_webview_window("main") {
        let _ = main_window.show();
    }
}
