mod commands;
mod scrcpy;
// PR-7: typed error surface. Added but not yet consumed by legacy
// commands — each command migrates individually while preserving the
// existing wire envelopes. See src/error.rs.
#[allow(dead_code)]
pub mod error;
// PR-8: pure-Rust domain layer for logic that doesn't need Tauri
// state. `commands/` are the thin adapters on top.
pub mod domain;
use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::Mutex;
use tauri::Manager;
use tokio::process::Child;
use tokio_util::sync::CancellationToken;
use crate::domain::registry::DeviceRegistry;
use crate::scrcpy::control_socket::ControlSocket;
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;

pub struct ScrcpyState {
    pub processes: Mutex<HashMap<String, Child>>,
}

pub struct ControlState {
    pub sockets: Arc<Mutex<HashMap<String, ControlSocket>>>,
}

pub struct ScriptState {
    pub runs: Mutex<HashMap<String, CancellationToken>>,
}

/// Per-device stream registration.
///
/// - `token` cancels the read/decode loop.
/// - `notify_preempted` is a one-shot callback the new stream fires just
///   before it takes over, so the old consumer (e.g. a card preview) knows
///   it lost the stream and can render a "in use elsewhere" placeholder.
///   Type-erased so this crate root doesn't need to know about `FramePayload`.
pub struct MirrorStreamEntry {
    pub token: CancellationToken,
    pub notify_preempted: Option<Box<dyn FnOnce() + Send + 'static>>,
}

pub struct MirrorState {
    pub streams: Mutex<HashMap<String, MirrorStreamEntry>>,
}

/// Shared Rhai engine — built once at startup, reused for every script run.
/// See commands::build_rhai_engine + commands::RunContext (§2.3).
pub struct RhaiEngineState {
    pub engine: Arc<rhai::Engine>,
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
            app.manage(ScrcpyState {
                processes: Mutex::new(HashMap::new()),
            });
            app.manage(ControlState {
                sockets: Arc::new(Mutex::new(HashMap::new())),
            });
            app.manage(ScriptState {
                runs: Mutex::new(HashMap::new()),
            });
            app.manage(MirrorState {
                streams: Mutex::new(HashMap::new()),
            });
            // PR-14b: register `DeviceRegistry` alongside the four legacy
            // states. It stays EMPTY throughout PR-14b — nothing writes
            // to it yet. The `on_window_event` shadow drain below asserts
            // this in debug builds. Commands migrate to it in PR-14c..e.
            app.manage(DeviceRegistry::new());
            // Build the Rhai engine ONCE at startup (§2.3) — every script
            // run reuses this Arc<Engine>, no re-registration per run.
            app.manage(RhaiEngineState {
                engine: Arc::new(commands::build_rhai_engine()),
            });
            // Cache resource dir so get_binary_path() can find bundled binaries
            if let Ok(resource_dir) = app.path().resource_dir() {
                commands::init_resource_dir(resource_dir);
            }
            // Subscribe to adb device change events (§3.2) — replaces
            // the frontend's 15s polling loop with push notifications.
            commands::spawn_adb_device_tracker(app.handle().clone());
            // Show splashscreen instantly
            if let Some(splash_window) = app.get_webview_window("splashscreen") {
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
            commands::download_scrcpy,
            commands::list_scrcpy_options,
            commands::get_render_drivers,
            commands::get_videos_dir,
            commands::save_report,
            commands::get_scrcpy_bin_dir,
            commands::run_terminal_command,
            commands::check_scrcpy_update,
            commands::validate_api_key,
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
                    let state = app.state::<ScrcpyState>();
                    let mut procs = state.processes.lock();
                    for (_, mut child) in procs.drain() {
                        let _ = child.start_kill();
                    }
                    // PR-14b shadow drain: assert `DeviceRegistry` is
                    // still empty at teardown. In PR-14b nothing has
                    // migrated yet, so this MUST be empty. In PR-14c
                    // (mirror.rs migrated) it may hold children; then
                    // this call replaces the ScrcpyState drain above.
                    let registry = app.state::<DeviceRegistry>();
                    let mut extra = registry.drain_all_children_sync();
                    debug_assert!(
                        extra.is_empty(),
                        "PR-14b: DeviceRegistry unexpectedly non-empty ({} extra children) — a migrated call site is writing to it before PR-14c",
                        extra.len(),
                    );
                    for child in &mut extra {
                        let _ = child.start_kill();
                    }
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
