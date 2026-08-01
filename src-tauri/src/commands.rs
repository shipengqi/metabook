use tauri::{State, Window, Emitter, Manager};
use std::process::{Command as StdCommand, Stdio};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use serde_json::json;
use crate::ScrcpyState;
use crate::ControlState;
use crate::ScriptState;
use crate::MirrorState;
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use crate::scrcpy::control_socket::ControlSocket;
use crate::scrcpy::constant::{MotionEventAction, MotionEventButtons, Keycode, KeyEventAction, MetaState};
use tokio::process::Command as TokioCommand;
use tokio::io::{BufReader, AsyncBufReadExt};
use tokio::net::TcpStream;
use tokio::time::{timeout, Duration};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use serde::{Deserialize, Serialize};
use flate2::read::GzDecoder;
use tar::Archive;

const AUDIO_FALLBACK_CHAIN: &[&str] = &["aac", "flac", "raw"];

static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_resource_dir(path: PathBuf) {
    // Tauri on Windows returns a \\?\ extended-length prefix via Rust's path
    // canonicalization. POSIX-style C programs (scrcpy) call stat() via MSVC
    // CRT which does not recognize \\?\ and reports ENOENT. Strip it here.
    #[cfg(target_os = "windows")]
    let path = {
        let s = path.to_string_lossy();
        if s.starts_with(r"\\?\") {
            PathBuf::from(s[4..].to_string())
        } else {
            path
        }
    };
    let _ = RESOURCE_DIR.set(path);
}

fn is_audio_codec_error(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("could not create default audio encoder")
        || lower.contains("failed to initialize audio")
    {
        return true;
    }
    let mentions_codec = lower.contains("audio encoder") || lower.contains("audio codec");
    let mentions_failure = lower.contains("fail")
        || lower.contains("error")
        || lower.contains("could not")
        || lower.contains("not available")
        || lower.contains("not supported");
    mentions_codec && mentions_failure
}

#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

fn get_binary_path(binary_name: &str, custom_folder: Option<String>) -> String {
    let exe_ext = std::env::consts::EXE_EXTENSION;
    let binary_filename = if exe_ext.is_empty() {
        binary_name.to_string()
    } else {
        format!("{}.{}", binary_name, exe_ext)
    };

    // 1. Check custom folder if provided
    if let Some(folder) = custom_folder {
        if !folder.trim().is_empty() {
            let full_path = Path::new(&folder).join(&binary_filename);
            if full_path.exists() && full_path.is_file() {
                return full_path.to_string_lossy().to_string();
            }
        }
    }

    // 2. Check bundled resources (Windows installer / portable package)
    if let Some(resource_dir) = RESOURCE_DIR.get() {
        let bundled = resource_dir.join("scrcpy-bin").join(&binary_filename);
        if bundled.exists() && bundled.is_file() {
            return bundled.to_string_lossy().to_string();
        }
    }

    // 3. Check local scrcpy-bin folder (relative to executable for portable/production)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
             let local_bin = exe_dir.join("scrcpy-bin").join(&binary_filename);
             if local_bin.exists() && local_bin.is_file() {
                 return local_bin.to_string_lossy().to_string();
             }
        }
    }

    // 4. Fallback to current working directory scrcpy-bin
    if let Ok(current_dir) = std::env::current_dir() {
        let local_bin = current_dir.join("scrcpy-bin").join(&binary_filename);
        if local_bin.exists() && local_bin.is_file() {
            return local_bin.to_string_lossy().to_string();
        }
    }

    // 5. Return simple name to rely on system PATH
    binary_name.to_string()
}

fn copy_dir_all(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<()> {
    let src_ref = src.as_ref();
    let dst_ref = dst.as_ref();
    
    // Canonicalize dst path if it exists to get absolute base path
    let canonical_dst = if dst_ref.exists() {
        dst_ref.canonicalize()?
    } else {
        std::fs::create_dir_all(dst_ref)?;
        dst_ref.canonicalize()?
    };
    
    for entry in std::fs::read_dir(src_ref)? {
        let entry = entry?;
        let entry_path = entry.path();
        let file_name = entry.file_name();
        
        // Prevent directory traversal elements in entry name
        let file_name_str = file_name.to_string_lossy();
        if file_name_str.contains("..") || file_name_str.contains('/') || file_name_str.contains('\\') {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Directory entry contains directory traversal components",
            ));
        }
        
        let target_path = dst_ref.join(&file_name);
        
        // Ensure destination path is strictly within the target base directory
        if let Some(parent_dir) = target_path.parent() {
            if parent_dir.exists() {
                let canonical_parent = parent_dir.canonicalize()?;
                if !canonical_parent.starts_with(&canonical_dst) && canonical_parent != canonical_dst {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "Path traversal attempt detected during directory copy",
                    ));
                }
            }
        }
        
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry_path, &target_path)?;
        } else {
            std::fs::copy(&entry_path, &target_path)?;
        }
    }
    Ok(())
}



#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn create_command<S: AsRef<std::ffi::OsStr>>(program: S) -> TokioCommand {
    let cmd = TokioCommand::new(program);
    #[cfg(target_os = "windows")]
    {
        let mut cmd = cmd;
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    cmd
}

#[tauri::command]
pub async fn check_scrcpy(custom_path: Option<String>) -> serde_json::Value {
    let exe_path = get_binary_path("scrcpy", custom_path);
    
    // Check version to verify it exists and is runnable
    let output = create_command(&exe_path)
        .arg("--version")
        .output()
        .await;

    match output {
        Ok(o) if o.status.success() => {
             json!({ "found": true, "message": "Scrcpy Ready" })
        },
        Ok(_) => {
             json!({ "found": false, "message": "Failed to start scrcpy (Exit Code != 0)" })
        },
        Err(_) => {
             json!({ "found": false, "message": "Scrcpy not found" })
        }
    }
}

#[tauri::command]
pub async fn get_devices(custom_path: Option<String>) -> serde_json::Value {
    let adb_path = get_binary_path("adb", custom_path);

    let output = create_command(&adb_path)
        .arg("devices")
        .output()
        .await;

    match output {
        Ok(o) => {
             if o.status.success() {
                 let out_str = String::from_utf8_lossy(&o.stdout);
                 let devices: Vec<String> = out_str.lines()
                    .skip(1)
                    .filter(|l| l.contains("\tdevice"))
                    .map(|l| l.split('\t').next().unwrap_or("").trim().to_string())
                    .filter(|s| !s.is_empty() && !s.contains("._tcp") && !s.contains("._udp"))
                    .collect();
                 let offline_devices: Vec<String> = out_str.lines()
                    .skip(1)
                    .filter(|l| l.contains("\toffline"))
                    .map(|l| l.split('\t').next().unwrap_or("").trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                 json!({ "error": false, "devices": devices, "offline_devices": offline_devices })
             } else {
                 json!({ "error": true, "message": "ADB returned error" })
             }
        },
        Err(e) => {
             json!({ "error": true, "message": e.to_string() })
         }
    }
}

#[tauri::command]
pub async fn get_mdns_devices(custom_path: Option<String>) -> serde_json::Value {
    let adb_path = get_binary_path("adb", custom_path);
    
    let output = create_command(&adb_path)
        .arg("mdns")
        .arg("services")
        .output()
        .await;

    match output {
        Ok(o) => {
            if o.status.success() {
                let out_str = String::from_utf8_lossy(&o.stdout);
                let mut services = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for line in out_str.lines().skip(1) {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 3 {
                        let name = parts[0].trim();
                        let service = parts[1].trim();
                        let address = parts[2].trim();
                        let key = format!("{}|{}|{}", name, service, address);
                        if !seen.contains(&key) {
                            services.push(json!({
                                "name": name,
                                "service": service,
                                "address": address
                            }));
                            seen.insert(key);
                        }
                    }
                }
                json!({ "error": false, "services": services })
            } else {
                json!({ "error": true, "message": "ADB mdns returned error" })
            }
        },
        Err(e) => {
            json!({ "error": true, "message": e.to_string() })
        }
    }
}

#[tauri::command]
pub async fn adb_disconnect(ip: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let output = create_command(&adb_path)
        .args(["disconnect", &ip])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(json!({ "success": true, "message": stdout }))
}

#[tauri::command]
pub async fn adb_connect(window: Window, ip: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Attempting wireless connection to {}...", ip));
    
    let child = create_command(&adb_path)
        .arg("connect")
        .arg(&ip)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start adb connect: {}", e))?;

    // Implement 5s timeout
    let output_res = timeout(Duration::from_secs(5), child.wait_with_output()).await;

    match output_res {
        Ok(Ok(output)) => {
            let out_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();
            
            // Log everything to terminal for visibility
            if !out_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB] {}", out_text)); }
            if !err_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB ERROR] {}", err_text)); }

            let success = output.status.success() && !out_text.contains("cannot connect") && !out_text.contains("failed");
            Ok(json!({ "success": success, "message": if out_text.is_empty() { err_text } else { out_text } }))
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => {
            let _ = window.emit("scrcpy-log", format!("[SYSTEM] Connection to {} timed out after 5s.", ip));
            Ok(json!({ "success": false, "message": "connection timed out" }))
        }
    }
}

#[tauri::command]
pub async fn adb_pair(window: Window, ip: String, code: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Pairing with {}...", ip));

    let output = create_command(&adb_path)
        .arg("pair")
        .arg(&ip)
        .arg(&code)
        .output()
        .await
        .map_err(|e| e.to_string())?;

    let out_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !out_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB] {}", out_text)); }
    if !err_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB ERROR] {}", err_text)); }

    let success = output.status.success() && (out_text.contains("Successfully paired") || err_text.contains("Successfully paired"));

    Ok(json!({ "success": success, "message": if out_text.is_empty() { err_text } else { out_text } }))
}

#[tauri::command]
pub async fn adb_shell(device: String, command: String, custom_path: Option<String>) -> serde_json::Value {
    let adb_path = get_binary_path("adb", custom_path);
    
    let output = create_command(&adb_path)
        .arg("-s")
        .arg(&device)
        .arg("shell")
        .arg(&command)
        .output()
        .await;

    match output {
        Ok(o) => {
             json!({ "success": o.status.success(), "output": String::from_utf8_lossy(&o.stdout).to_string() })
        },
        Err(e) => json!({ "success": false, "message": e.to_string() })
    }
}

#[tauri::command]
pub async fn run_terminal_command(device: Option<String>, cmd: String, custom_path: Option<String>) -> serde_json::Value {
    let mut parts = split_args(&cmd).unwrap_or_else(|_| cmd.split_whitespace().map(|s| s.to_string()).collect());
    if parts.is_empty() { return json!({ "success": false, "message": "No command provided" }); }

    let first_part = parts[0].to_lowercase();
    let is_scrcpy = first_part == "scrcpy";
    let is_adb = first_part == "adb";

    let binary_name = if is_scrcpy { "scrcpy" } else { "adb" };
    let exe_path = get_binary_path(binary_name, custom_path);

    // If they explicitly typed "adb" or "scrcpy", remove it from arguments
    if is_adb || is_scrcpy {
        parts.remove(0);
    }

    let mut args = Vec::new();
    
    // Auto-inject device ID for ADB/Scrcpy commands if a device is active and not already specified
    let has_serial_flag = parts.contains(&"-s".to_string()) || parts.contains(&"--serial".to_string());
    
    if !has_serial_flag {
        if let Some(ref d) = device {
            if !d.is_empty() {
                // For ADB, don't inject for certain global commands
                let is_global_adb = binary_name == "adb" && !parts.is_empty() && (parts[0] == "devices" || parts[0] == "connect" || parts[0] == "pair");
                
                if !is_global_adb {
                    args.push("-s".to_string());
                    args.push(d.clone());
                }
            }
        }
    }

    for part in parts {
        args.push(part);
    }

    let output = create_command(&exe_path)
        .args(&args)
        .output()
        .await;

    match output {
        Ok(o) => {
             json!({ 
                 "success": o.status.success(), 
                 "binary": binary_name,
                 "stdout": String::from_utf8_lossy(&o.stdout).to_string(),
                 "stderr": String::from_utf8_lossy(&o.stderr).to_string()
             })
        },
        Err(e) => json!({ "success": false, "message": e.to_string() })
    }
}

fn split_args(s: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let chars = s.chars();

    for c in chars {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                args.push(current.clone());
                current.clear();
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    if in_quotes {
        return Err("Unclosed quotes".to_string());
    }
    Ok(args)
}

#[tauri::command]
pub async fn push_file(device: String, file_path: String, custom_path: Option<String>) -> serde_json::Value {
    let adb_path = get_binary_path("adb", custom_path);
    
    let output = create_command(&adb_path)
        .arg("-s")
        .arg(&device)
        .arg("push")
        .arg(&file_path)
        .arg("/sdcard/Download/")
        .output()
        .await;

    match output {
         Ok(o) => {
             if o.status.success() {
                 json!({ "success": true, "message": "File pushed to Downloads" })
             } else {
                 json!({ "success": false, "message": "Transfer failed" })
             }
         },
         Err(e) => json!({ "success": false, "message": e.to_string() })
    }
}

#[tauri::command]
pub async fn install_apk(device: String, file_path: String, custom_path: Option<String>) -> serde_json::Value {
    let adb_path = get_binary_path("adb", custom_path);
    
    let output = create_command(&adb_path)
        .arg("-s")
        .arg(&device)
        .arg("install")
        .arg(&file_path)
        .output()
        .await;

     match output {
        Ok(o) => {
             let out_text = String::from_utf8_lossy(&o.stdout);
             let err_text = String::from_utf8_lossy(&o.stderr);
             
             if o.status.success() {
                 json!({ "success": true, "message": out_text.trim() })
             } else {
                 json!({ "success": false, "message": err_text.trim() })
             }
        },
        Err(e) => json!({ "success": false, "message": e.to_string() })
    }
}

#[tauri::command]
pub async fn kill_adb(window: Window, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let _ = window.emit("scrcpy-log", "[SYSTEM] Terminating ADB stack...".to_string());
    
    let mut child = create_command(&adb_path)
        .arg("kill-server")
        .spawn()
        .map_err(|e| e.to_string())?;
        
    let _ = child.wait().await;

    // Force kill adb process via OS specifics
    #[cfg(target_os = "windows")]
    {
        let _ = TokioCommand::new("taskkill")
            .args(&["/F", "/IM", "adb.exe", "/T"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await;
    }

    #[cfg(not(target_os = "windows"))]
    {
         let _ = TokioCommand::new("pkill")
            .arg("adb")
            .output()
            .await;
    }

    let _ = window.emit("scrcpy-log", "[SYSTEM] ADB Stack Terminated.".to_string());
    Ok(json!({ "success": true, "message": "ADB Stack Terminated" }))
}

#[tauri::command]
pub async fn list_scrcpy_options(device: String, arg: String, custom_path: Option<String>) -> serde_json::Value {
    let exe_path = get_binary_path("scrcpy", custom_path);
    
    let mut command = create_command(&exe_path);
    command.arg("-s").arg(&device).arg(&arg);
    
    let output = command.output().await;

    match output {
        Ok(o) => {
             let out_text = String::from_utf8_lossy(&o.stdout);
             let err_text = String::from_utf8_lossy(&o.stderr); // scrcpy often prints lists to stderr
             let combined = format!("{}{}", out_text, err_text);
             json!({ "success": o.status.success(), "output": combined })
        },
        Err(e) => json!({ "success": false, "message": e.to_string() })
    }
}

fn detect_host_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

fn render_driver_label(driver: &str) -> &'static str {
    match driver {
        "direct3d" => "D3D11 (Direct3D)",
        "opengl" => "OpenGL",
        "opengles2" => "OpenGL ES 2",
        "opengles" => "OpenGL ES",
        "metal" => "Metal",
        "software" => "Software",
        "vulkan" => "Vulkan",
        _ => "Custom",
    }
}

fn is_driver_allowed_on_os(driver: &str, host_os: &str) -> bool {
    match host_os {
        "windows" => driver != "metal",
        "macos" => driver != "direct3d",
        "linux" => driver != "direct3d" && driver != "metal",
        _ => true,
    }
}

fn detect_render_drivers_from_help(help_output: &str) -> Vec<String> {
    let known = [
        "direct3d",
        "opengl",
        "opengles2",
        "opengles",
        "metal",
        "software",
        "vulkan",
    ];

    let lower = help_output.to_lowercase();
    let render_context = if let Some(start) = lower.find("--render-driver") {
        let end = (start + 1600).min(lower.len());
        lower[start..end].to_string()
    } else {
        String::new()
    };

    known
        .iter()
        .filter(|driver| {
            render_context.contains(&format!("\"{}\"", driver))
                || render_context.contains(&format!("'{}'", driver))
                || render_context.contains(*driver)
        })
        .map(|driver| (*driver).to_string())
        .collect()
}

#[tauri::command]
pub async fn get_render_drivers(custom_path: Option<String>) -> serde_json::Value {
    let exe_path = get_binary_path("scrcpy", custom_path);
    let host_os = detect_host_os();

    let output = create_command(&exe_path).arg("--help").output().await;

    match output {
        Ok(o) => {
            let out_text = String::from_utf8_lossy(&o.stdout);
            let err_text = String::from_utf8_lossy(&o.stderr);
            let combined = format!("{}{}", out_text, err_text);
            let lower = combined.to_lowercase();

            let supports_render_driver = lower.contains("--render-driver");
            if !supports_render_driver {
                return json!({
                    "success": true,
                    "hostOs": host_os,
                    "supportsRenderDriver": false,
                    "detectedDrivers": [],
                    "supportedDrivers": [],
                    "diagnostics": "scrcpy does not advertise --render-driver in --help output"
                });
            }

            let detected_drivers = detect_render_drivers_from_help(&combined);
            let supported_drivers: Vec<serde_json::Value> = detected_drivers
                .iter()
                .filter(|driver| is_driver_allowed_on_os(driver, host_os))
                .map(|driver| {
                    json!({
                        "id": driver,
                        "label": render_driver_label(driver)
                    })
                })
                .collect();

            json!({
                "success": o.status.success(),
                "hostOs": host_os,
                "supportsRenderDriver": true,
                "detectedDrivers": detected_drivers,
                "supportedDrivers": supported_drivers,
                "diagnostics": "render drivers parsed from scrcpy --help"
            })
        }
        Err(e) => json!({
            "success": false,
            "hostOs": host_os,
            "supportsRenderDriver": false,
            "detectedDrivers": [],
            "supportedDrivers": [],
            "message": e.to_string()
        }),
    }
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScrcpyConfig {
    device: String,
    session_mode: String,
    // ... other fields matching JS ...
    bitrate: Option<u32>,
    fps: Option<u32>,
    stay_awake: Option<bool>,
    turn_off: Option<bool>,
    audio_enabled: Option<bool>,
    audio_codec: Option<String>,
    always_on_top: Option<bool>,
    fullscreen: Option<bool>,
    borderless: Option<bool>,
    record: Option<bool>,
    record_path: Option<String>,
    scrcpy_path: Option<String>,
    otg_pure: Option<bool>,
    camera_facing: Option<String>,
    camera_id: Option<String>,
    codec: Option<String>,
    camera_ar: Option<String>,
    camera_high_speed: Option<bool>,
    vd_width: Option<u32>,
    vd_height: Option<u32>,
    vd_dpi: Option<u32>,
    rotation: Option<String>,
    res: Option<String>,
    hid_keyboard: Option<bool>,
    hid_mouse: Option<bool>,
    render_driver: Option<String>,
    // v4 features
    flex_display: Option<bool>,
    camera_torch: Option<bool>,
    camera_zoom: Option<f32>,
    background_color: Option<String>,
    keep_active: Option<bool>,
    /// Force SDL renderer VSync on/off (anti-tearing). scrcpy 4.0 (SDL3)
    /// disables renderer VSync by default; this re-asserts it via the SDL hint.
    vsync: Option<bool>,
}

fn resolve_audio_codec_flag<'a>(config: &'a ScrcpyConfig, audio_codec_override: Option<&'a str>) -> Option<&'a str> {
    if let Some(c) = audio_codec_override {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    config.audio_codec.as_deref().and_then(|c| {
        let trimmed = c.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(trimmed)
        }
    })
}

fn build_scrcpy_args(config: &ScrcpyConfig, video_dir_fallback: Option<String>, audio_codec_override: Option<&str>) -> Vec<String> {
    let mut args = Vec::new();
    
    // Construct arguments based on config
    if !config.device.is_empty() {
        args.push("-s".to_string());
        args.push(config.device.clone());
    }

    let codec = config.codec.as_deref().unwrap_or("h264");
    args.push(format!("--video-codec={}", codec));

    let otg_pure = config.otg_pure.unwrap_or(false);
    let hid_keyboard = config.hid_keyboard.unwrap_or(false);
    let hid_mouse = config.hid_mouse.unwrap_or(false);

    if config.session_mode == "mirror" && (hid_keyboard || hid_mouse) && otg_pure {
        if config.device.contains('.') || config.device.contains(':') {
             args.push("--no-video".to_string());
             args.push("--no-audio".to_string());
             args.push("--keyboard=uhid".to_string());
             args.push("--mouse=uhid".to_string());
        } else {
             args.push("--otg".to_string());
        }
    } else {
        if hid_keyboard {
            args.push("--keyboard=uhid".to_string());
        }
        if hid_mouse {
            args.push("--mouse=uhid".to_string());
        }

        if let Some(render_driver) = &config.render_driver {
            let selected_driver = render_driver.trim();
            if !selected_driver.is_empty() && selected_driver != "auto" {
                args.push("--render-driver".to_string());
                args.push(selected_driver.to_string());
            }
        }

        if let Some(bitrate) = config.bitrate {
            args.push("--video-bit-rate".to_string());
            args.push(format!("{}M", bitrate));
        }
        
        let audio_enabled = config.audio_enabled.unwrap_or(true);
        if !audio_enabled { args.push("--no-audio".to_string()); }
        if audio_enabled {
            if let Some(codec) = resolve_audio_codec_flag(config, audio_codec_override) {
                args.push(format!("--audio-codec={}", codec));
            }
        }
        if let Some(aot) = config.always_on_top { if aot { args.push("--always-on-top".to_string()); } }
        if let Some(fs) = config.fullscreen { if fs { args.push("--fullscreen".to_string()); } }
        if let Some(bl) = config.borderless { if bl { args.push("--window-borderless".to_string()); } }
        
        if let Some(rot) = &config.rotation {
            if rot != "0" {
                args.push("--orientation".to_string());
                args.push(rot.clone());
            }
        }

        let can_control = config.session_mode != "camera";
        if can_control {
             if let Some(sa) = config.stay_awake { if sa { args.push("--stay-awake".to_string()); } }
             if let Some(ka) = config.keep_active { if ka { args.push("--keep-active".to_string()); } }
             if let Some(to) = config.turn_off { if to { args.push("--turn-screen-off".to_string()); args.push("--no-power-on".to_string()); } }
        }

        if config.session_mode == "camera" {
            args.push("--video-source=camera".to_string());
            if let Some(cid) = &config.camera_id {
                if !cid.is_empty() { args.push(format!("--camera-id={}", cid)); }
                else if let Some(facing) = &config.camera_facing { args.push(format!("--camera-facing={}", facing)); }
            } else if let Some(facing) = &config.camera_facing { args.push(format!("--camera-facing={}", facing)); }
            
            // Resolution logic: Map res (e.g., "1920") to standard camera sizes (e.g., "1920x1080")
            if let Some(res) = &config.res {
                if res != "0" {
                    let camera_size = match res.as_str() {
                        "3840" => "3840x2160",
                        "2560" => "2560x1440",
                        "1920" => "1920x1080",
                        "1600" => "1600x900",
                        "1280" => "1280x720",
                        "1024" => "1024x576",
                        "800" => "800x480",
                        _ => "1920x1080",
                    };
                    args.push(format!("--camera-size={}", camera_size));
                } else {
                    // Safe fallback default to avoid camera configuration error on non-standard sensor photo sizes (e.g. 4080x3060)
                    args.push("--camera-size=1920x1080".to_string());
                }
            } else {
                args.push("--camera-size=1920x1080".to_string());
            }

            if let Some(ar) = &config.camera_ar { if ar != "0" { args.push(format!("--camera-ar={}", ar)); } }
            if let Some(chs) = config.camera_high_speed { if chs { args.push("--camera-high-speed".to_string()); } }
            // v4: camera torch and zoom
            if let Some(true) = config.camera_torch { args.push("--camera-torch".to_string()); }
            if let Some(zoom) = config.camera_zoom {
                if zoom > 1.005 { // avoid floating point noise at 1.0
                    args.push(format!("--camera-zoom={:.1}", zoom));
                }
            }
             // fps handled generically below
        } else if config.session_mode == "desktop" {
             let w = config.vd_width.unwrap_or(1920);
             let h = config.vd_height.unwrap_or(1080);
             let dpi = config.vd_dpi.unwrap_or(420);
             args.push(format!("--new-display={}x{}/{}", w, h, dpi));
             args.push("--video-buffer=100".to_string());
             // v4: flex display (resize virtual display with window)
             if let Some(true) = config.flex_display { args.push("--flex-display".to_string()); }
        }
        
        if let Some(fps) = config.fps {
            if fps > 0 {
                if config.session_mode == "camera" {
                    args.push("--camera-fps".to_string());
                } else {
                    args.push("--max-fps".to_string());
                }
                args.push(fps.to_string());
            }
        } else if config.session_mode == "camera" && config.camera_high_speed.unwrap_or(false) {
            args.push("--camera-fps".to_string());
            args.push("60".to_string());
        }

        // Shared resolution logic (applies to mirror and desktop)
        if config.session_mode != "camera" {
            if let Some(res) = &config.res { 
                if res != "0" { 
                    args.push("--max-size".to_string()); 
                    args.push(res.clone()); 
                } 
            }
        }
        
        if let Some(rec) = config.record {
             if rec {
                 let mut path = config.record_path.clone().unwrap_or_default();
                 
                 // If path is empty, try to get Video dir fallback
                 if path.trim().is_empty() {
                    path = video_dir_fallback.unwrap_or_else(|| ".".to_string());
                 }

                 let filename = format!("scrcpy_{}_{}.mkv", config.device.replace(":", "-"), chrono::Local::now().format("%Y%m%d_%H%M%S"));
                 let full_path = std::path::Path::new(&path).join(filename);
                 args.push(format!("--record={}", full_path.to_string_lossy()));
             }
        }

        // v4: background color (all modes)
        if let Some(ref color) = config.background_color {
            let trimmed = color.trim();
            if !trimmed.is_empty() {
                args.push(format!("--background-color={}", trimmed));
            }
        }
    }

    // Always use adb forward so Rust can discover and connect to the control socket.
    // Without this flag, scrcpy 4.x uses a direct socket connection that bypasses adb forward.
    args.push("--force-adb-forward".to_string());

    args
}

async fn spawn_scrcpy_streams(
    window: &Window,
    exe_path: &str,
    adb_exe_path: &str,
    server_path: Option<&str>,
    args: &[String],
    vsync: bool,
) -> Result<(tokio::process::Child, Arc<AtomicBool>), String> {
    let command_str = format!("> scrcpy {}", args.join(" "));
    let _ = window.emit("scrcpy-log", command_str);

    let mut command = create_command(exe_path);
    command.args(args);
    command.env("ADB", adb_exe_path);
    if let Some(sp) = server_path {
        if Path::new(sp).exists() {
            command.env("SCRCPY_SERVER_PATH", sp);
        }
    }
    // scrcpy 4.0 migrated from SDL2 to SDL3, which leaves the renderer's VSync
    // disabled by default and reintroduced screen tearing for users who had
    // none on scrcpy 3.x (SDL2). Re-assert VSync through SDL's hint env var so
    // the renderer syncs to the display refresh; "0" lets the user opt out
    // (slightly lower input latency) via the in-app toggle.
    command.env("SDL_RENDER_VSYNC", if vsync { "1" } else { "0" });
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|e| e.to_string())?;

    let stdout = child.stdout.take().expect("Failed to capture stdout");
    let stderr = child.stderr.take().expect("Failed to capture stderr");

    let audio_error_flag = Arc::new(AtomicBool::new(false));

    let window_stdout = window.clone();
    tokio::spawn(async move {
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        let mut buffer = Vec::new();
        let mut interval = tokio::time::interval(Duration::from_millis(100));

        loop {
            tokio::select! {
                line_res = lines.next_line() => {
                    match line_res {
                        Ok(Some(line)) => buffer.push(line),
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
                _ = interval.tick() => {
                    if !buffer.is_empty() {
                        let combined = buffer.join("\n");
                        let _ = window_stdout.emit("scrcpy-log", combined);
                        buffer.clear();
                    }
                }
            }
        }
        if !buffer.is_empty() {
            let _ = window_stdout.emit("scrcpy-log", buffer.join("\n"));
        }
    });

    let window_stderr = window.clone();
    let flag_clone = audio_error_flag.clone();
    tokio::spawn(async move {
        let reader = BufReader::new(stderr);
        let mut lines = reader.lines();
        let mut buffer = Vec::new();
        let mut interval = tokio::time::interval(Duration::from_millis(100));

        loop {
            tokio::select! {
                line_res = lines.next_line() => {
                    match line_res {
                        Ok(Some(line)) => {
                            if is_audio_codec_error(&line) {
                                flag_clone.store(true, Ordering::SeqCst);
                            }
                            buffer.push(line);
                        }
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
                _ = interval.tick() => {
                    if !buffer.is_empty() {
                        let combined = buffer.join("\n");
                        let _ = window_stderr.emit("scrcpy-log", combined);
                        buffer.clear();
                    }
                }
            }
        }
        if !buffer.is_empty() {
            let _ = window_stderr.emit("scrcpy-log", buffer.join("\n"));
        }
    });

    Ok((child, audio_error_flag))
}

enum AttemptOutcome {
    Exited(String),
    WaitError(String),
    UserStopped,
}

#[tauri::command]
pub async fn run_scrcpy(window: Window, state: State<'_, ScrcpyState>, config: ScrcpyConfig, app_handle: tauri::AppHandle) -> Result<(), String> {

    let video_dir = app_handle.path().video_dir().ok().map(|p| p.to_string_lossy().to_string());

    let exe_path = get_binary_path("scrcpy", config.scrcpy_path.clone());

    // Log the session details for the user
    let mode_label = match config.session_mode.as_str() {
        "camera" => "Camera Mode",
        "desktop" => "Desktop Mode",
        _ => "Screen Mirroring",
    };

    let res_label = config.res.as_ref().map(|r| if r == "0" { "Original" } else { r }).unwrap_or("Original");
    let bitrate_label = format!("{}Mbps", config.bitrate.unwrap_or(8));
    let fps_label = format!("{}fps", config.fps.unwrap_or(60));

    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Starting {} session...", mode_label));
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Target: {} | Config: {} @ {}, {}", config.device, res_label, bitrate_label, fps_label));

    if config.record.unwrap_or(false) {
        let path = config.record_path.as_ref().map(|p| if p.is_empty() { "Videos" } else { p }).unwrap_or("Videos");
        let _ = window.emit("scrcpy-log", format!("[SYSTEM] Recording enabled -> output to {}", path));
    }

    let adb_exe_path = get_binary_path("adb", config.scrcpy_path.clone());
    let server_path = if !exe_path.is_empty() && exe_path != "scrcpy" {
        Path::new(&exe_path).parent().map(|p| p.join("scrcpy-server").to_string_lossy().to_string())
    } else {
        None
    };

    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Using scrcpy: {}", exe_path));
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Using adb: {}", adb_exe_path));

    // Clear any stale adb forwards for this device BEFORE spawning scrcpy, so the
    // auto-connect task can reliably identify the fresh forward scrcpy creates.
    let _ = create_command(&adb_exe_path)
        .args(["-s", &config.device, "forward", "--remove-all"])
        .output().await;

    // Decide whether automatic audio codec fallback should kick in on errors.
    let audio_enabled = config.audio_enabled.unwrap_or(true);
    let audio_codec_mode = config.audio_codec.as_deref().unwrap_or("auto").trim();
    let should_auto_fallback = audio_enabled
        && (audio_codec_mode.is_empty() || audio_codec_mode.eq_ignore_ascii_case("auto"));

    // First attempt: honour the user's audio codec choice. In "auto" mode this
    // launches without --audio-codec, matching the previous default behaviour.
    let initial_args = build_scrcpy_args(&config, video_dir.clone(), None);

    let (child, audio_error_flag) = spawn_scrcpy_streams(
        &window,
        &exe_path,
        &adb_exe_path,
        server_path.as_deref(),
        &initial_args,
        config.vsync.unwrap_or(true),
    ).await?;

    state.processes.lock().unwrap().insert(config.device.clone(), child);
    // Save config so it can be restored if a script suspends this mirror session
    if let Ok(cfg_json) = serde_json::to_value(&config) {
        state.suspended.lock().unwrap().insert(format!("__config__{}", config.device), cfg_json);
    }
    let _ = window.emit("scrcpy-status", json!({ "device": config.device, "running": true }));

    // Monitor for exit (and orchestrate the audio codec fallback chain)
    let device_mon = config.device.clone();
    let window_mon = window.clone();
    let app_handle_mon = window.app_handle().clone();
    let video_dir_mon = video_dir;
    let exe_path_mon = exe_path;
    let adb_exe_path_mon = adb_exe_path;
    let server_path_mon = server_path;
    let config_mon = config.clone();

    tokio::spawn(async move {
        let mut current_audio_flag = audio_error_flag;
        let mut chain_index: usize = 0;

        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;

            let outcome = {
                let state_mon = app_handle_mon.state::<ScrcpyState>();
                let mut processes = state_mon.processes.lock().unwrap();
                match processes.get_mut(&device_mon) {
                    Some(child) => match child.try_wait() {
                        Ok(Some(status)) => {
                            processes.remove(&device_mon);
                            Some(AttemptOutcome::Exited(status.to_string()))
                        }
                        Ok(None) => None,
                        Err(e) => {
                            processes.remove(&device_mon);
                            Some(AttemptOutcome::WaitError(e.to_string()))
                        }
                    },
                    None => Some(AttemptOutcome::UserStopped),
                }
            };

            let outcome = match outcome {
                Some(o) => o,
                None => continue,
            };

            match outcome {
                AttemptOutcome::WaitError(e) => {
                    let _ = window_mon.emit("scrcpy-log", format!("[SYSTEM] Error waiting for scrcpy: {}", e));
                    let _ = window_mon.emit("scrcpy-status", json!({ "device": device_mon, "running": false }));
                    break;
                }
                AttemptOutcome::UserStopped => {
                    let _ = window_mon.emit("scrcpy-status", json!({ "device": device_mon, "running": false }));
                    break;
                }
                AttemptOutcome::Exited(status) => {
                    let _ = window_mon.emit("scrcpy-log", format!("[SYSTEM] Scrcpy process exited with status: {}", status));

                    // Give stream reader tasks a moment to flush remaining stderr
                    // lines (the audio error pattern may still be in flight).
                    tokio::time::sleep(Duration::from_millis(250)).await;

                    let audio_failed = current_audio_flag.load(Ordering::SeqCst);

                    if should_auto_fallback && audio_failed && chain_index < AUDIO_FALLBACK_CHAIN.len() {
                        let next_codec = AUDIO_FALLBACK_CHAIN[chain_index];
                        let _ = window_mon.emit(
                            "scrcpy-log",
                            format!("[SYSTEM] Default audio codec failed, retrying with {}...", next_codec.to_uppercase()),
                        );

                        let new_args = build_scrcpy_args(&config_mon, video_dir_mon.clone(), Some(next_codec));

                        match spawn_scrcpy_streams(
                            &window_mon,
                            &exe_path_mon,
                            &adb_exe_path_mon,
                            server_path_mon.as_deref(),
                            &new_args,
                            config_mon.vsync.unwrap_or(true),
                        ).await {
                            Ok((new_child, new_flag)) => {
                                let state_mon = app_handle_mon.state::<ScrcpyState>();
                                state_mon.processes.lock().unwrap().insert(device_mon.clone(), new_child);
                                current_audio_flag = new_flag;
                                chain_index += 1;
                                continue;
                            }
                            Err(e) => {
                                let _ = window_mon.emit("scrcpy-log", format!("[SYSTEM] Failed to spawn retry: {}", e));
                                let _ = window_mon.emit("scrcpy-status", json!({ "device": device_mon, "running": false }));
                                break;
                            }
                        }
                    } else if should_auto_fallback && audio_failed {
                        let _ = window_mon.emit(
                            "scrcpy-log",
                            "[SYSTEM] No compatible audio codec found. Consider disabling audio forwarding.".to_string(),
                        );
                        let _ = window_mon.emit("scrcpy-status", json!({ "device": device_mon, "running": false }));
                        break;
                    } else {
                        let _ = window_mon.emit("scrcpy-status", json!({ "device": device_mon, "running": false }));
                        break;
                    }
                }
            }
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_config(session_mode: &str) -> ScrcpyConfig {
        ScrcpyConfig {
            device: "device1".to_string(),
            session_mode: session_mode.to_string(),
            bitrate: None,
            fps: None,
            stay_awake: None,
            turn_off: None,
            audio_enabled: None,
            audio_codec: None,
            always_on_top: None,
            fullscreen: None,
            borderless: None,
            record: None,
            record_path: None,
            scrcpy_path: None,
            otg_pure: None,
            camera_facing: None,
            camera_id: None,
            codec: None,
            camera_ar: None,
            camera_high_speed: None,
            vd_width: None,
            vd_height: None,
            vd_dpi: None,
            rotation: None,
            res: None,
            hid_keyboard: None,
            hid_mouse: None,
            render_driver: None,
            flex_display: None,
            camera_torch: None,
            camera_zoom: None,
            background_color: None,
            keep_active: None,
            vsync: None,
        }
    }

    #[test]
    fn test_build_scrcpy_args_mirror_defaults() {
        let config = base_config("mirror");
        let args = build_scrcpy_args(&config, None, None);
        assert!(args.contains(&"-s".to_string()));
        assert!(args.contains(&"device1".to_string()));
        assert!(args.contains(&"--video-codec=h264".to_string()));
    }

    #[test]
    fn test_build_scrcpy_args_camera_mode() {
        let mut config = base_config("camera");
        config.fps = Some(30);
        config.camera_facing = Some("front".to_string());

        let args = build_scrcpy_args(&config, None, None);
        assert!(args.contains(&"--video-source=camera".to_string()));
        assert!(args.contains(&"--camera-facing=front".to_string()));
        assert!(args.contains(&"--camera-fps".to_string()));
        assert!(args.contains(&"30".to_string()));
    }

    #[test]
    fn test_build_scrcpy_args_bitrate_and_fps() {
        let mut config = base_config("mirror");
        config.bitrate = Some(8);
        config.fps = Some(60);

        let args = build_scrcpy_args(&config, None, None);
        assert!(args.contains(&"--video-bit-rate".to_string()));
        assert!(args.contains(&"8M".to_string()));
        assert!(args.contains(&"--max-fps".to_string()));
        assert!(args.contains(&"60".to_string()));
    }

    #[test]
    fn test_audio_codec_auto_adds_no_flag() {
        let mut config = base_config("mirror");
        config.audio_codec = Some("auto".to_string());

        let args = build_scrcpy_args(&config, None, None);
        assert!(!args.iter().any(|a| a.starts_with("--audio-codec")));
    }

    #[test]
    fn test_audio_codec_manual_adds_flag() {
        let mut config = base_config("mirror");
        config.audio_codec = Some("aac".to_string());

        let args = build_scrcpy_args(&config, None, None);
        assert!(args.contains(&"--audio-codec=aac".to_string()));
    }

    #[test]
    fn test_audio_codec_override_takes_precedence() {
        let mut config = base_config("mirror");
        config.audio_codec = Some("auto".to_string());

        let args = build_scrcpy_args(&config, None, Some("flac"));
        assert!(args.contains(&"--audio-codec=flac".to_string()));
    }

    #[test]
    fn test_audio_codec_skipped_when_audio_disabled() {
        let mut config = base_config("mirror");
        config.audio_enabled = Some(false);
        config.audio_codec = Some("aac".to_string());

        let args = build_scrcpy_args(&config, None, None);
        assert!(args.contains(&"--no-audio".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("--audio-codec")));
    }

    #[test]
    fn test_is_audio_codec_error_matches_known_patterns() {
        assert!(is_audio_codec_error(
            "ERROR: Could not create default audio encoder for opus"
        ));
        assert!(is_audio_codec_error("Failed to initialize audio/opus"));
        assert!(is_audio_codec_error("audio codec not supported on device"));
        assert!(is_audio_codec_error("audio encoder failed to start"));
    }

    #[test]
    fn test_is_audio_codec_error_ignores_unrelated() {
        assert!(!is_audio_codec_error("ADB disconnected"));
        assert!(!is_audio_codec_error("device offline"));
        assert!(!is_audio_codec_error("video encoder error"));
        assert!(!is_audio_codec_error("permission issue"));
        assert!(!is_audio_codec_error("INFO Audio codec selected: opus"));
    }
}

#[tauri::command]
pub async fn stop_scrcpy(state: State<'_, ScrcpyState>, device: String, app_handle: tauri::AppHandle) -> Result<(), String> {
    // Clean up the control socket before killing the process
    {
        let control_state = app_handle.state::<ControlState>();
        control_state.sockets.lock().unwrap().remove(&device);
    }
    // Remove saved config — user explicitly stopped the mirror, no need to restore
    state.suspended.lock().unwrap().remove(&format!("__config__{}", device));

    let child = {
        let mut processes = state.processes.lock().unwrap();
        processes.remove(&device)
    };

    if let Some(mut c) = child {
        if let Some(pid) = c.id() {
             #[cfg(target_os = "windows")]
             {
                let _ = StdCommand::new("taskkill")
                    .args(&["/PID", &pid.to_string()])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
             }

             #[cfg(not(target_os = "windows"))]
             {
                 let _ = StdCommand::new("kill")
                    .arg(pid.to_string())
                    .output();
             }

            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        } else {
            let _ = c.kill().await;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn download_scrcpy(window: Window) -> Result<(), String> {
    use std::io::Write;
    
    let (os_tag, arch_tag, extension) = if cfg!(target_os = "windows") {
        let arch = if cfg!(target_arch = "x86_64") { "win64" } else { "win32" };
        (arch, arch, ".zip")
    } else if cfg!(target_os = "linux") {
        ("linux", "linux-x86_64", ".tar.gz")
    } else if cfg!(target_os = "macos") {
        let arch = if cfg!(target_arch = "aarch64") { "macos-aarch64" } else { "macos-x86_64" };
        ("macos", arch, ".tar.gz")
    } else {
        return Err("Unsupported OS for auto-download".to_string());
    };

    window.emit("scrcpy-log", format!("[SYSTEM] Detecting platform: {} ({})", os_tag, arch_tag)).unwrap();
    window.emit("scrcpy-status", json!({ "type": "downloading", "success": true, "message": format!("Fetching latest {} release...", arch_tag) })).unwrap();

    let client = reqwest::Client::builder().user_agent("metabook-Downloader").build().map_err(|e| e.to_string())?;
    
    // Attempt to get the latest release via API, but fallback to redirect scraping if rate limited
    let mut download_url = String::new();
    let mut filename = String::new();

    let api_url = "https://api.github.com/repos/Genymobile/scrcpy/releases/latest";
    let api_resp = client.get(api_url).send().await;

    let mut used_fallback = false;

    if let Ok(resp) = api_resp {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(assets) = json["assets"].as_array() {
                    for asset in assets {
                        let name = asset["name"].as_str().unwrap_or("");
                        if name.contains(arch_tag) && name.ends_with(extension) {
                            download_url = asset["browser_download_url"].as_str().unwrap_or("").to_string();
                            filename = name.to_string();
                            break;
                        }
                    }
                }
            }
        } else if resp.status() == reqwest::StatusCode::FORBIDDEN {
            window.emit("scrcpy-log", "[SYSTEM] API rate limited, attempting fallback discovery...").unwrap();
            used_fallback = true;
        }
    } else {
        used_fallback = true;
    }

    if used_fallback || download_url.is_empty() {
        // Fallback: Follow redirect of /releases/latest to get the tag name
        let redirect_res = client.get("https://github.com/Genymobile/scrcpy/releases/latest")
            .send().await.map_err(|e| format!("Fallback failed: {}", e))?;
        
        let final_url = redirect_res.url().as_str();
        // URL is like https://github.com/Genymobile/scrcpy/releases/tag/v2.7
        if let Some(tag) = final_url.split('/').next_back() {
            if tag.starts_with('v') {
                filename = format!("scrcpy-{}-{}{}", arch_tag, tag, extension);
                download_url = format!("https://github.com/Genymobile/scrcpy/releases/download/{}/{}", tag, filename);
                window.emit("scrcpy-log", format!("[SYSTEM] Discovered latest tag via fallback: {}", tag)).unwrap();
            }
        }
    }
    
    if download_url.is_empty() {
        return Err(format!("Could not find {} binary. (API rate limit might be active)", arch_tag));
    }

    window.emit("scrcpy-log", format!("[SYSTEM] Found asset: {}", filename)).unwrap();
    
    let current_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap());
        
    let temp_archive_path = current_dir.join(format!("scrcpy_temp{}", extension));
    let extract_path = current_dir.join("scrcpy-bin");
    
    {
        let mut file = std::fs::File::create(&temp_archive_path).map_err(|e| format!("Failed to create archive file: {}", e))?;
        let mut download_resp = client.get(&download_url).send().await.map_err(|e| format!("Failed to connect to download URL: {}", e))?;
        let total_size = download_resp.content_length().unwrap_or(0);
        
        window.emit("scrcpy-log", format!("[SYSTEM] Downloading: {} MB", total_size / 1024 / 1024)).unwrap();

        let mut downloaded: u64 = 0;
        while let Some(chunk) = download_resp.chunk().await.map_err(|e| e.to_string())? {
            file.write_all(&chunk).map_err(|e| format!("Failed to write chunk: {}", e))?;
            downloaded += chunk.len() as u64;
            if total_size > 0 {
                let percent = (downloaded * 100) / total_size;
                let _ = window.emit("download-progress", json!({ "percent": percent }));
            }
        }
    }
    
    window.emit("scrcpy-log", "[SYSTEM] Download finished. Starting extraction...").unwrap();
    window.emit("scrcpy-status", json!({ "type": "downloading", "success": true, "message": "Extracting binaries..." })).unwrap();

    if extract_path.exists() {
        let _ = std::fs::remove_dir_all(&extract_path);
    }
    
    let temp_extract_dir = current_dir.join("temp_extract");
    if temp_extract_dir.exists() {
        let _ = std::fs::remove_dir_all(&temp_extract_dir);
    }
    std::fs::create_dir_all(&temp_extract_dir).map_err(|e| e.to_string())?;

    if extension == ".zip" {
        window.emit("scrcpy-log", "[SYSTEM] Decompressing ZIP archive...").unwrap();
        let file = std::fs::File::open(&temp_archive_path).map_err(|e| format!("Failed to open zip: {}", e))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Failed to read zip archive: {}", e))?;
        archive.extract(&temp_extract_dir).map_err(|e| format!("Failed to extract: {}", e))?;
    } else {
        window.emit("scrcpy-log", "[SYSTEM] Decompressing TAR.GZ archive...").unwrap();
        let file = std::fs::File::open(&temp_archive_path).map_err(|e| format!("Failed to open tar.gz: {}", e))?;
        let tar = GzDecoder::new(file);
        let mut archive = Archive::new(tar);
        archive.unpack(&temp_extract_dir).map_err(|e| format!("Failed to extract tar: {}", e))?;
    }
    
    // Verify entries and move to scrcpy-bin
    let mut entries = std::fs::read_dir(&temp_extract_dir).map_err(|e| e.to_string())?;
    if let Some(entry) = entries.next() {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        
        if path.is_dir() {
            // Usually scrcpy archives contain a single root folder
            let _ = std::fs::rename(&path, &extract_path).or_else(|_| {
                copy_dir_all(&path, &extract_path)
            });
        } else {
            // If files are in root, rename the whole temp dir
            let _ = std::fs::rename(&temp_extract_dir, &extract_path).or_else(|_| {
                copy_dir_all(&temp_extract_dir, &extract_path)
            });
        }
    }
    
    // Cleanup
    if temp_extract_dir.exists() { let _ = std::fs::remove_dir_all(&temp_extract_dir); }
    if temp_archive_path.exists() { let _ = std::fs::remove_file(&temp_archive_path); }

    window.emit("scrcpy-status", json!({ "type": "download-complete", "success": true, "message": extract_path.to_string_lossy() })).unwrap();
    Ok(())
}

#[tauri::command]
pub async fn get_videos_dir(app_handle: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;
    app_handle.path().video_dir()
        .map(|p| p.to_string_lossy().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_report(app_handle: tauri::AppHandle, content: String, name: String) -> Result<String, String> {
    use std::fs;
    use tauri::Manager;

    let downloads = app_handle.path().download_dir()
        .map_err(|e| e.to_string())?;
    
    let path = downloads.join(&name);
    fs::write(&path, content).map_err(|e| e.to_string())?;
    
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn get_scrcpy_bin_dir() -> Result<String, String> {
    let current_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap());
        
    let extract_path = current_dir.join("scrcpy-bin");
    
    if extract_path.exists() {
        Ok(extract_path.to_string_lossy().to_string())
    } else {
        Ok(current_dir.to_string_lossy().to_string())
    }
}

pub fn get_local_scrcpy_version(custom_path: Option<String>) -> Option<String> {
    let exe_path = get_binary_path("scrcpy", custom_path);
    let mut cmd = std::process::Command::new(&exe_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.arg("--version").output().ok()?;
    if output.status.success() {
        let out_str = String::from_utf8_lossy(&output.stdout);
        for line in out_str.lines() {
            if line.contains("scrcpy") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if let Some(idx) = parts.iter().position(|&x| x == "scrcpy") {
                    if let Some(version) = parts.get(idx + 1) {
                        return Some(version.trim_start_matches('v').to_string());
                    }
                }
            }
        }
    }
    None
}

pub async fn get_latest_scrcpy_version() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent("metabook-Updater")
        .build()
        .map_err(|e| e.to_string())?;

    let api_url = "https://api.github.com/repos/Genymobile/scrcpy/releases/latest";
    let api_resp = client.get(api_url).send().await;

    let mut tag_name = String::new();
    let mut used_fallback = false;

    if let Ok(resp) = api_resp {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(tag) = json["tag_name"].as_str() {
                    tag_name = tag.trim_start_matches('v').to_string();
                }
            }
        } else if resp.status() == reqwest::StatusCode::FORBIDDEN {
            used_fallback = true;
        }
    } else {
        used_fallback = true;
    }

    if used_fallback || tag_name.is_empty() {
        let redirect_res = client.get("https://github.com/Genymobile/scrcpy/releases/latest")
            .send().await
            .map_err(|e| format!("Fallback failed: {}", e))?;
        
        let final_url = redirect_res.url().as_str();
        if let Some(tag) = final_url.split('/').next_back() {
            if tag.starts_with('v') || tag.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                tag_name = tag.trim_start_matches('v').to_string();
            }
        }
    }

    if tag_name.is_empty() {
        return Err("Could not determine latest version".to_string());
    }

    Ok(tag_name)
}

fn compare_versions(local: &str, remote: &str) -> bool {
    let local_parts: Vec<u32> = local.split('.')
        .filter_map(|s| s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok())
        .collect();
    let remote_parts: Vec<u32> = remote.split('.')
        .filter_map(|s| s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok())
        .collect();

    for i in 0..std::cmp::max(local_parts.len(), remote_parts.len()) {
        let local_val = local_parts.get(i).cloned().unwrap_or(0);
        let remote_val = remote_parts.get(i).cloned().unwrap_or(0);
        if remote_val > local_val {
            return true;
        } else if local_val > remote_val {
            return false;
        }
    }
    false
}

#[tauri::command]
pub async fn check_scrcpy_update(custom_path: Option<String>) -> serde_json::Value {
    let local_version = match get_local_scrcpy_version(custom_path.clone()) {
        Some(v) => v,
        None => return json!({ "update_available": false, "local_version": null, "latest_version": null, "message": "Scrcpy not installed or not working" })
    };

    let latest_version = match get_latest_scrcpy_version().await {
        Ok(v) => v,
        Err(e) => return json!({ "update_available": false, "local_version": local_version, "latest_version": null, "message": format!("Could not fetch latest release: {}", e) })
    };

    let update_available = compare_versions(&local_version, &latest_version);

    json!({
        "update_available": update_available,
        "local_version": local_version,
        "latest_version": latest_version
    })
}

#[tauri::command]
pub async fn validate_api_key(api_key: String, url: String) -> serde_json::Value {
    let client = match reqwest::Client::builder().build() {
        Ok(c) => c,
        Err(e) => return json!({ "valid": false, "status": 0, "message": e.to_string() }),
    };
    match client.get(&url).header("X-API-Key", &api_key).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            json!({ "valid": status >= 200 && status < 300, "status": status, "message": body })
        }
        Err(e) => json!({ "valid": false, "status": 0, "message": e.to_string() }),
    }
}

// ─── Batch / Multi-device commands ───────────────────────────────────────────

#[derive(serde::Serialize, Clone)]
pub struct BatchResult {
    pub device: String,
    pub success: bool,
    pub error: Option<String>,
}

// Inner helpers — reusable by both single-device and batch commands.

async fn push_file_inner(device: &str, file_path: &str, adb_path: &str) -> BatchResult {
    let output = create_command(adb_path)
        .arg("-s").arg(device)
        .arg("push").arg(file_path)
        .arg("/sdcard/Download/")
        .output().await;
    match output {
        Ok(o) if o.status.success() => BatchResult { device: device.to_string(), success: true, error: None },
        Ok(o) => BatchResult { device: device.to_string(), success: false, error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()) },
        Err(e) => BatchResult { device: device.to_string(), success: false, error: Some(e.to_string()) },
    }
}

async fn install_apk_inner(device: &str, file_path: &str, adb_path: &str) -> BatchResult {
    let output = create_command(adb_path)
        .arg("-s").arg(device)
        .arg("install").arg(file_path)
        .output().await;
    match output {
        Ok(o) if o.status.success() => BatchResult { device: device.to_string(), success: true, error: None },
        Ok(o) => BatchResult { device: device.to_string(), success: false, error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()) },
        Err(e) => BatchResult { device: device.to_string(), success: false, error: Some(e.to_string()) },
    }
}

async fn adb_command_inner(device: &str, cmd: &str, adb_path: &str) -> BatchResult {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let mut command = create_command(adb_path);
    command.arg("-s").arg(device).arg("shell");
    for part in &parts {
        command.arg(part);
    }
    let output = command.output().await;
    match output {
        Ok(o) if o.status.success() => BatchResult { device: device.to_string(), success: true, error: None },
        Ok(o) => BatchResult { device: device.to_string(), success: false, error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()) },
        Err(e) => BatchResult { device: device.to_string(), success: false, error: Some(e.to_string()) },
    }
}

/// Returns raw PNG bytes for a device screenshot.
/// Uses a 10-second timeout to avoid hanging on unresponsive devices.
/// Returns Err if the device is unreachable or screencap fails.
#[tauri::command]
pub async fn screencap_device(device: String, custom_path: Option<String>) -> Result<Vec<u8>, String> {
    let adb_path = get_binary_path("adb", custom_path);

    let output = timeout(
        Duration::from_secs(10),
        create_command(&adb_path)
            .arg("-s").arg(&device)
            .arg("exec-out").arg("screencap").arg("-p")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
    ).await
    .map_err(|_| format!("screencap timed out for {}", device))?
    .map_err(|e| e.to_string())?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    let bytes = output.stdout;

    // On Windows, ADB opens the pipe in text mode which turns every \n (0x0A)
    // into \r\n (0x0D 0x0A), corrupting PNG binary data. Replace \r\n pairs
    // with \n only — do NOT strip lone \r bytes, as 0x0D is valid in PNG data.
    #[cfg(target_os = "windows")]
    let bytes: Vec<u8> = {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                // skip the \r, keep the \n on the next iteration
                i += 1;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        out
    };

    #[cfg(not(target_os = "windows"))]
    let bytes = bytes;

    if bytes.len() < 100 {
        return Err(format!("screencap returned too few bytes ({}); device may be locked", bytes.len()));
    }

    Ok(bytes)
}

/// Launch scrcpy for multiple devices concurrently.
/// Each config must have its `device` field set.
#[tauri::command]
pub async fn batch_run_scrcpy(
    window: Window,
    _state: State<'_, ScrcpyState>,
    configs: Vec<ScrcpyConfig>,
    app_handle: tauri::AppHandle,
) -> Result<Vec<BatchResult>, String> {
    let mut handles = Vec::new();

    for config in configs {
        let window_clone = window.clone();
        let app_for_run = app_handle.clone();
        let app_for_state = app_handle.clone();
        let device = config.device.clone();

        let handle = tokio::spawn(async move {
            let state_inner = app_for_state.state::<ScrcpyState>();
            match run_scrcpy(window_clone, state_inner, config, app_for_run).await {
                Ok(_) => BatchResult { device, success: true, error: None },
                Err(e) => BatchResult { device, success: false, error: Some(e) },
            }
        });
        handles.push(handle);
    }

    let mut results = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(r) => results.push(r),
            Err(e) => results.push(BatchResult { device: "unknown".to_string(), success: false, error: Some(e.to_string()) }),
        }
    }
    Ok(results)
}

/// Stop scrcpy for multiple devices.
#[tauri::command]
pub async fn batch_stop_scrcpy(
    state: State<'_, ScrcpyState>,
    devices: Vec<String>,
    app_handle: tauri::AppHandle,
) -> Result<Vec<BatchResult>, String> {
    let mut results = Vec::new();
    for device in devices {
        // Clean up control socket and HID device
        {
            let control_state = app_handle.state::<ControlState>();
            let sock = control_state.sockets.lock().unwrap().remove(&device);
            if let Some(sock) = sock {
                let _ = sock.tx.send(ScrcpyControlMsg::UhidDestroy {
                    id: crate::scrcpy::constant::TOUCH_HID_ID,
                });
            }
        }
        let child = {
            let mut processes = state.processes.lock().unwrap();
            processes.remove(&device)
        };
        if let Some(mut c) = child {
            if let Some(pid) = c.id() {
                #[cfg(target_os = "windows")]
                let _ = StdCommand::new("taskkill").args(&["/PID", &pid.to_string()]).creation_flags(CREATE_NO_WINDOW).output();
                #[cfg(not(target_os = "windows"))]
                let _ = StdCommand::new("kill").arg(pid.to_string()).output();
            } else {
                let _ = c.kill().await;
            }
        }
        results.push(BatchResult { device, success: true, error: None });
    }
    Ok(results)
}

/// Push a file to multiple devices concurrently.
#[tauri::command]
pub async fn batch_push_file(
    devices: Vec<String>,
    file_path: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let mut handles = Vec::new();
    for device in devices {
        let fp = file_path.clone();
        let ap = adb_path.clone();
        handles.push(tokio::spawn(async move { push_file_inner(&device, &fp, &ap).await }));
    }
    let mut results = Vec::new();
    for h in handles { if let Ok(r) = h.await { results.push(r); } }
    Ok(results)
}

/// Install an APK on multiple devices concurrently.
#[tauri::command]
pub async fn batch_install_apk(
    devices: Vec<String>,
    file_path: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let mut handles = Vec::new();
    for device in devices {
        let fp = file_path.clone();
        let ap = adb_path.clone();
        handles.push(tokio::spawn(async move { install_apk_inner(&device, &fp, &ap).await }));
    }
    let mut results = Vec::new();
    for h in handles { if let Ok(r) = h.await { results.push(r); } }
    Ok(results)
}

/// Run an adb shell command on multiple devices concurrently.
#[tauri::command]
pub async fn batch_adb_command(
    devices: Vec<String>,
    cmd: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    let adb_path = get_binary_path("adb", custom_path);
    let mut handles = Vec::new();
    for device in devices {
        let c = cmd.clone();
        let ap = adb_path.clone();
        handles.push(tokio::spawn(async move { adb_command_inner(&device, &c, &ap).await }));
    }
    let mut results = Vec::new();
    for h in handles { if let Ok(r) = h.await { results.push(r); } }
    Ok(results)
}

// ─── Scrcpy Control Socket commands ──────────────────────────────────────────

/// Find a free local TCP port.
fn find_free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

/// Get device screen size via `adb shell wm size`.
async fn get_device_size(device: &str, adb_path: &str) -> (u32, u32) {
    let output = create_command(adb_path)
        .arg("-s").arg(device)
        .arg("shell").arg("wm").arg("size")
        .output().await;
    if let Ok(o) = output {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Physical size: ") {
                let mut parts = rest.trim().split('x');
                if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
                    if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                        return (w, h);
                    }
                }
            }
        }
    }
    (1080, 1920) // fallback
}

/// Start scrcpy-server directly via adb shell (no scrcpy client), then connect as the sole client.
/// This avoids the race condition where the scrcpy client connects before Rust can.
async fn start_server_and_connect(
    state: &tauri::State<'_, ControlState>,
    scrcpy_state: &tauri::State<'_, ScrcpyState>,
    device: &str,
    adb_path: &str,
    headless: bool,
) -> Result<(), String> {
    // Find scrcpy-server next to the scrcpy binary, resolving symlinks.
    // get_binary_path may return just "scrcpy" if it's on PATH, so resolve via `which`.
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let resolved = if std::path::Path::new(&scrcpy_bin).is_absolute() {
        std::fs::canonicalize(&scrcpy_bin).unwrap_or_else(|_| scrcpy_bin.clone().into())
    } else {
        // Ask the shell where scrcpy actually lives
        std::process::Command::new("sh")
            .args(["-c", &format!("which {}", scrcpy_bin)])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| std::path::PathBuf::from(s.trim()))
            .and_then(|p| std::fs::canonicalize(&p).ok())
            .unwrap_or_else(|| scrcpy_bin.clone().into())
    };
    // Bundled/portable layout: scrcpy-server sits alongside the scrcpy binary.
    // Homebrew/system layout:  scrcpy-server lives at <prefix>/share/scrcpy/scrcpy-server.
    let server_jar = resolved
        .parent()
        .map(|bin_dir| bin_dir.join("scrcpy-server"))
        .filter(|p| p.exists())
        .or_else(|| {
            resolved
                .parent()                          // bin/
                .and_then(|p| p.parent())          // scrcpy-VERSION/ or prefix/
                .map(|p| p.join("share/scrcpy/scrcpy-server"))
                .filter(|p| p.exists())
        })
        .ok_or_else(|| format!("scrcpy-server not found (resolved scrcpy to {})", resolved.display()))?;

    let server_jar_str = server_jar.to_string_lossy().to_string();
    eprintln!("[start_server] pushing {} to device {}", server_jar_str, device);

    // Push server to device
    let push = create_command(adb_path)
        .args(["-s", device, "push", &server_jar_str, "/data/local/tmp/scrcpy-server.jar"])
        .output().await
        .map_err(|e| format!("adb push failed: {}", e))?;
    if !push.status.success() {
        return Err(format!("adb push failed (stdout: {}) (stderr: {})",
            String::from_utf8_lossy(&push.stdout),
            String::from_utf8_lossy(&push.stderr)));
    }
    eprintln!("[start_server] push ok: {}", String::from_utf8_lossy(&push.stdout).trim());

    // Pick a free local port and a random scid (must fit in Java signed int, i.e. < 0x80000000)
    let port = find_free_port()?;
    let scid: u32 = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()) & 0x7FFFFFFFu32;
    let scid_hex = format!("{:08x}", scid);
    let socket_name = format!("localabstract:scrcpy_{}", scid_hex);
    let fwd = create_command(adb_path)
        .args(["-s", device, "forward", &format!("tcp:{}", port), &socket_name])
        .output().await
        .map_err(|e| format!("adb forward failed: {}", e))?;
    if !fwd.status.success() {
        return Err(format!("adb forward failed: {}", String::from_utf8_lossy(&fwd.stderr)));
    }

    // Start scrcpy-server in background via adb shell.
    // send_device_meta=false and send_dummy_byte=false simplify the handshake:
    // server sends nothing on connect, we just wait for control messages.
    // stdin=null is critical: adb shell closes the remote shell when its stdin reaches EOF.
    // Without it, the Tauri process's stdin (which may be closed) would kill the server.
    let scid_param = format!("scid={}", scid_hex);
    let server_child = create_command(adb_path)
        .args([
            "-s", device, "shell",
            "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
            "app_process", "/",
            "com.genymobile.scrcpy.Server", "4.1",
            &scid_param,
            "log_level=info",
            "video=false",
            "audio=false",
            "tunnel_forward=true",
            "power_on=false",
            "cleanup=false",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to start scrcpy-server: {}", e))?;

    // Store the server process so it gets cleaned up later
    let server_key = format!("__headless__{}", device);
    scrcpy_state.processes.lock().unwrap().insert(server_key, server_child);

    // Connect and read handshake, retrying if server closes connection early.
    // scrcpy-server is a Java app started via app_process; JVM initialization
    // takes ~500ms. If we connect before the server is ready, it accepts the
    // socket then immediately closes it (EOF). We detect this by checking whether
    // we receive the handshake bytes (1 dummy + 64 device name), and retry if not.
    use tokio::io::AsyncReadExt;
    let (read_half, write_half);
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        // Try to connect; server may not be listening yet, so retry on failure too
        let stream = loop {
            if std::time::Instant::now() >= deadline {
                return Err(format!("Timed out waiting for scrcpy-server on port {}", port));
            }
            match timeout(
                Duration::from_millis(300),
                TcpStream::connect(format!("127.0.0.1:{}", port)),
            ).await {
                Ok(Ok(s)) => break s,
                _ => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        };

        let (rh, wh) = stream.into_split();
        let mut rh = rh;

        // Read handshake: 1 dummy byte + 64 device name bytes.
        // If we get EOF, the server wasn't ready — close and retry.
        let mut handshake = [0u8; 65];
        match timeout(Duration::from_millis(500), rh.read(&mut handshake)).await {
            Ok(Ok(0)) => {
                // Server closed the connection — JVM not ready yet, wait and retry
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            Ok(Ok(_)) | Ok(Err(_)) | Err(_) => {
                // Got data (or timeout waiting for more) — server is up
                read_half = rh;
                write_half = wh;
                break;
            }
        }
    }

    let (tx, rx) = broadcast::channel::<ScrcpyControlMsg>(64);
    let (width, height) = get_device_size(device, adb_path).await;
    let device_log = device.to_string();
    let evict_map = Arc::clone(&state.sockets);

    // Unique id for this session so the writer task only evicts its own socket,
    // not a newer session's socket that was inserted after this one was killed.
    let session_id: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;

    // Keep reading so server stays alive
    let read_device_log = device_log.clone();
    tokio::spawn(async move {
        let mut rh = read_half;
        let mut buf = [0u8; 256];
        loop {
            match rh.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    eprintln!("[control-reader] {} server closed connection", read_device_log);
                    break;
                }
                Ok(_) => {}
            }
        }
    });

    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let mut wh = write_half;
        let mut rx = rx;
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    let data: Vec<u8> = msg.into();
                    if let Err(e) = wh.write_all(&data).await {
                        eprintln!("[control-writer] {} TCP write failed: {}", device_log, e);
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => {
                    eprintln!("[control-writer] {} channel error: {:?}", device_log, e);
                    break;
                }
            }
        }
        {
            let mut map = evict_map.lock().unwrap();
            if map.get(&device_log).map(|s| s.session_id) == Some(session_id) {
                eprintln!("[control-writer] {} writer task exiting, evicting socket", device_log);
                map.remove(&device_log);
            } else {
                eprintln!("[control-writer] {} writer task exiting, socket already replaced", device_log);
            }
        }
        let _ = wh.shutdown().await;
    });

    state.sockets.lock().unwrap().insert(device.to_string(), ControlSocket {
        tx: tx.clone(),
        width,
        height,
        headless,
        session_id,
    });

    // Register virtual HID keyboard and mouse devices so scripts can send
    // realistic input events that the phone sees as real USB peripherals.
    use crate::scrcpy::constant::{HID_ID_KEYBOARD, HID_ID_MOUSE, HID_KEYBOARD_RDESC, HID_MOUSE_RDESC};
    let _ = tx.send(ScrcpyControlMsg::UhidCreate {
        id: HID_ID_KEYBOARD, vendor_id: 0, product_id: 0,
        name: "Metabook Keyboard".into(), rdesc: HID_KEYBOARD_RDESC.to_vec(),
    });
    let _ = tx.send(ScrcpyControlMsg::UhidCreate {
        id: HID_ID_MOUSE, vendor_id: 0, product_id: 0,
        name: "Metabook Mouse".into(), rdesc: HID_MOUSE_RDESC.to_vec(),
    });

    // Wait for Android to register the virtual HID devices before returning.
    // Without this delay the first tap/key event arrives before the kernel
    // finishes creating the uhid nodes and is silently dropped.
    tokio::time::sleep(Duration::from_millis(800)).await;

    Ok(())
}

/// Establish a scrcpy control socket for `device`.
/// The control socket is now set up automatically by run_scrcpy via --tunnel-port.
/// This command is kept for API compatibility but is a no-op when a session is running.
#[tauri::command]
pub async fn connect_control(
    state: State<'_, ControlState>,
    device: String,
    _custom_path: Option<String>,
) -> Result<(), String> {
    if state.sockets.lock().unwrap().contains_key(&device) {
        return Ok(());
    }
    Err(format!("No active scrcpy session for {}. Start mirroring first.", device))
}

/// Disconnect and remove the control socket for `device`.
#[tauri::command]
pub async fn disconnect_control(
    state: State<'_, ControlState>,
    device: String,
    custom_path: Option<String>,
) -> Result<(), String> {
    state.sockets.lock().unwrap().remove(&device);
    // Remove adb forward
    let adb_path = get_binary_path("adb", custom_path);
    let _ = create_command(&adb_path)
        .args(["-s", &device, "forward", "--remove", "tcp:0"])
        .output().await;
    Ok(())
}

fn get_control_tx(state: &State<'_, ControlState>, device: &str) -> Result<(broadcast::Sender<ScrcpyControlMsg>, u32, u32), String> {
    let map = state.sockets.lock().unwrap();
    map.get(device)
        .map(|s| (s.tx.clone(), s.width, s.height))
        .ok_or_else(|| format!("Device {} not connected. Call connect_control first.", device))
}

fn is_control_alive(state: &tauri::State<'_, ControlState>, device: &str) -> bool {
    state.sockets.lock().unwrap().contains_key(device)
}

/// Ensure a control socket exists for `device`, starting scrcpy-server directly if needed.
async fn ensure_control(app: &tauri::AppHandle, device: &str) -> Result<(), String> {
    let control_state = app.state::<ControlState>();
    if is_control_alive(&control_state, device) {
        return Ok(());
    }
    let scrcpy_state = app.state::<ScrcpyState>();
    let adb_path = get_binary_path("adb", None);

    // Clean up any stale server process and wait for full exit
    let server_key = format!("__headless__{}", device);
    let old = scrcpy_state.processes.lock().unwrap().remove(&server_key);
    if let Some(mut c) = old {
        let _ = c.kill().await;
        let _ = c.wait().await;
    }

    let _ = create_command(&adb_path)
        .args(["-s", device, "forward", "--remove-all"])
        .output().await;

    start_server_and_connect(&control_state, &scrcpy_state, device, &adb_path, true).await
}

async fn send_hid_tap(
    state: &tauri::State<'_, ControlState>,
    device: &str,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(state, device)?;
    let pressure = half::f16::from_f32(1.0);
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: 0,
        x, y,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: 0,
        x, y,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

async fn send_hid_swipe(
    state: &tauri::State<'_, ControlState>,
    device: &str,
    x1: i32, y1: i32,
    x2: i32, y2: i32,
    duration_ms: u32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(state, device)?;
    let pressure = half::f16::from_f32(1.0);
    let frames = (duration_ms / 16).max(2) as i32;

    // DOWN
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: 0,
        x: x1, y: y1,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;

    // MOVE
    for i in 1..frames {
        let t = i as f32 / frames as f32;
        let mx = (x1 as f32 + (x2 - x1) as f32 * t) as i32;
        let my = (y1 as f32 + (y2 - y1) as f32 * t) as i32;
        tx.send(ScrcpyControlMsg::InjectTouchEvent {
            action: MotionEventAction::Move,
            pointer_id: 0,
            x: mx, y: my,
            w: w as u16, h: h as u16,
            pressure,
            action_button: MotionEventButtons::empty(),
            buttons: MotionEventButtons::empty(),
        }).map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(16)).await;
    }

    // UP
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: 0,
        x: x2, y: y2,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

/// Send a tap (touch down + up) at (x, y).
#[tauri::command]
pub async fn send_touch(
    state: State<'_, ControlState>,
    device: String,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(&state, &device)?;
    let pressure = half::f16::from_f32(1.0);
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: u64::MAX, // SC_POINTER_ID_MOUSE
        x, y,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::PRIMARY,
    }).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: u64::MAX,
        x, y,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

/// Send a swipe from (x1,y1) to (x2,y2) over duration_ms milliseconds.
#[tauri::command]
pub async fn send_swipe(
    state: State<'_, ControlState>,
    device: String,
    x1: i32, y1: i32,
    x2: i32, y2: i32,
    duration_ms: u32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(&state, &device)?;
    let steps = (duration_ms / 10).max(2) as i32;
    let pressure = half::f16::from_f32(1.0);

    // DOWN
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: u64::MAX,
        x: x1, y: y1,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::PRIMARY,
    }).map_err(|e| e.to_string())?;

    // MOVE steps
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let mx = (x1 as f32 + (x2 - x1) as f32 * t) as i32;
        let my = (y1 as f32 + (y2 - y1) as f32 * t) as i32;
        tx.send(ScrcpyControlMsg::InjectTouchEvent {
            action: MotionEventAction::Move,
            pointer_id: u64::MAX,
            x: mx, y: my,
            w: w as u16, h: h as u16,
            pressure,
            action_button: MotionEventButtons::empty(),
            buttons: MotionEventButtons::PRIMARY,
        }).map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // UP
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: u64::MAX,
        x: x2, y: y2,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

/// Send text input to the device.
#[tauri::command]
pub async fn send_text(
    state: State<'_, ControlState>,
    device: String,
    text: String,
) -> Result<(), String> {
    let (tx, _, _) = get_control_tx(&state, &device)?;
    tx.send(ScrcpyControlMsg::InjectText { text })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Send a keycode to the device. Accepts "HOME", "BACK", "RECENT", "POWER", etc.
#[tauri::command]
pub async fn send_key(
    state: State<'_, ControlState>,
    device: String,
    keycode: String,
) -> Result<(), String> {
    let (tx, _, _) = get_control_tx(&state, &device)?;
    let kc = match keycode.to_uppercase().as_str() {
        "HOME"   => Keycode::Home,
        "BACK"   => Keycode::Back,
        "RECENT" => Keycode::AppSwitch,
        "POWER"  => Keycode::Power,
        "VOLUME_UP"   => Keycode::VolumeUp,
        "VOLUME_DOWN" => Keycode::VolumeDown,
        "ENTER"  => Keycode::Enter,
        other => return Err(format!("Unknown keycode: {}", other)),
    };
    tx.send(ScrcpyControlMsg::InjectKeycode {
        action: KeyEventAction::Down,
        keycode: kc.clone(),
        repeat: 0,
        metastate: MetaState::NONE,
    }).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectKeycode {
        action: KeyEventAction::Up,
        keycode: kc,
        repeat: 0,
        metastate: MetaState::NONE,
    }).map_err(|e| e.to_string())?;
    Ok(())
}

// ─── Script Engine (Rhai) ─────────────────────────────────────────────────────

/// Returns "Rhai built-in" — the script runtime is embedded, no external install needed.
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

// ─── Aliyun OSS upload ────────────────────────────────────────────────────────

struct OssConfig {
    access_key_id: String,
    access_key_secret: String,
    bucket_name: String,
    endpoint: String,
}

fn load_oss_config(scripts_dir: &str) -> Result<OssConfig, String> {
    let path = std::path::Path::new(scripts_dir).join("configs").join("oss.json");
    let s = std::fs::read_to_string(&path)
        .map_err(|e| format!("Cannot read configs/oss.json: {}", e))?;
    let v: serde_json::Value = serde_json::from_str(&s)
        .map_err(|e| format!("Invalid configs/oss.json: {}", e))?;
    Ok(OssConfig {
        access_key_id:     v["access_key_id"].as_str().ok_or("missing access_key_id")?.to_string(),
        access_key_secret: v["access_key_secret"].as_str().ok_or("missing access_key_secret")?.to_string(),
        bucket_name:       v["bucket_name"].as_str().ok_or("missing bucket_name")?.to_string(),
        endpoint:          v["endpoint"].as_str().ok_or("missing endpoint")?.to_string(),
    })
}

/// Upload raw bytes to Aliyun OSS using HMAC-SHA1 auth.
/// key = object key, e.g. "task/device/step_20240101_120000.jpg"
fn oss_put(cfg: &OssConfig, key: &str, data: Vec<u8>, content_type: &str) -> Result<(), String> {
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    use base64::{Engine, engine::general_purpose::STANDARD};

    let date = chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let string_to_sign = format!(
        "PUT\n\n{}\n{}\n/{}/{}",
        content_type, date, cfg.bucket_name, key
    );

    let mut mac = Hmac::<Sha1>::new_from_slice(cfg.access_key_secret.as_bytes())
        .map_err(|e| e.to_string())?;
    mac.update(string_to_sign.as_bytes());
    let sig = STANDARD.encode(mac.finalize().into_bytes());

    // Strip scheme from endpoint to build host, e.g. "oss-cn-beijing.aliyuncs.com"
    let host_part = cfg.endpoint.trim_start_matches("https://").trim_start_matches("http://");
    let url = format!("https://{}.{}/{}", cfg.bucket_name, host_part, key);

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client.put(&url)
        .header("Date", &date)
        .header("Content-Type", content_type)
        .header("Authorization", format!("OSS {}:{}", cfg.access_key_id, sig))
        .body(data)
        .send()
        .map_err(|e| format!("OSS PUT failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("OSS PUT {} returned {}", key, resp.status()));
    }
    Ok(())
}

/// Encode raw PNG bytes → JPEG at the given quality (0–100), optionally downscaling to max_width.
fn png_to_jpeg(png: &[u8], quality: u8, max_width: u32) -> Result<Vec<u8>, String> {
    use image::ImageReader;
    use std::io::Cursor;

    let img = ImageReader::new(Cursor::new(png))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| format!("PNG decode failed: {}", e))?;

    let img = if max_width > 0 && img.width() > max_width {
        let scale = max_width as f32 / img.width() as f32;
        let new_h = (img.height() as f32 * scale) as u32;
        img.resize(max_width, new_h, image::imageops::FilterType::Triangle)
    } else {
        img
    };

    let mut buf = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder.encode_image(&img).map_err(|e| format!("JPEG encode failed: {}", e))?;
    Ok(buf)
}

/// Load configs/ui_coords.json and resolve a coord key for the given device.
fn resolve_coord(scripts_dir: &str, app: &tauri::AppHandle, device: &str, key: &str) -> Result<(i64, i64), String> {
    let coords_path = std::path::Path::new(scripts_dir).join("configs").join("ui_coords.json");
    let coords_str = std::fs::read_to_string(&coords_path)
        .map_err(|e| format!("Cannot read configs/ui_coords.json: {}", e))?;
    let coords: serde_json::Value = serde_json::from_str(&coords_str)
        .map_err(|e| format!("Invalid configs/ui_coords.json: {}", e))?;

    // Get screen size
    let control_state = app.state::<ControlState>();
    let (w, h) = {
        let sockets = control_state.sockets.lock().unwrap();
        if let Some(sock) = sockets.get(device) {
            (sock.width as f64, sock.height as f64)
        } else {
            (1080.0, 2400.0) // fallback
        }
    };

    // Resolve model + resolution
    let adb_path = get_binary_path("adb", None);
    let model = std::process::Command::new(&adb_path)
        .args(["-s", device, "shell", "getprop", "ro.product.model"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let resolution = format!("{}x{}", w as u32, h as u32);

    let section = coords.get(&model)
        .or_else(|| coords.get(&resolution))
        .or_else(|| coords.get("default"))
        .ok_or_else(|| format!("No coord section found for device {}", device))?;

    let entry = section.get(key)
        .or_else(|| coords["default"].get(key))
        .ok_or_else(|| format!("Coord key '{}' not found", key))?;

    let rx = entry[0].as_f64().ok_or("coord rx not a number")?;
    let ry = entry[1].as_f64().ok_or("coord ry not a number")?;
    Ok(((w * rx) as i64, (h * ry) as i64))
}

fn build_rhai_engine(
    app: tauri::AppHandle,
    device: String,
    scripts_dir: String,
    run_id: String,
    cancel: tokio_util::sync::CancellationToken,
) -> rhai::Engine {
    use rhai::{Engine, Dynamic};
    use tokio::runtime::Handle;

    let mut engine = Engine::new();

    // Cancellation check on every Rhai op (≈every instruction)
    {
        let cancel_chk = cancel.clone();
        engine.on_progress(move |_ops| {
            if cancel_chk.is_cancelled() {
                Some(Dynamic::from("脚本已停止"))
            } else {
                None
            }
        });
    }

    // print / debug → script-log event
    {
        let app_log = app.clone();
        let id_log = run_id.clone();
        engine.on_print(move |msg| {
            let _ = app_log.emit("script-log", serde_json::json!({
                "id": id_log, "line": msg, "stream": "stdout"
            }));
        });
    }
    {
        let app_log = app.clone();
        let id_log = run_id.clone();
        engine.on_debug(move |msg, _, _| {
            let _ = app_log.emit("script-log", serde_json::json!({
                "id": id_log, "line": msg, "stream": "stdout"
            }));
        });
    }

    // ── device_serial() ──────────────────────────────────────────────────────
    {
        let d = device.clone();
        engine.register_fn("device_serial", move || -> String { d.clone() });
    }

    // ── scripts_dir() ─────────────────────────────────────────────────────────
    {
        let sd = scripts_dir.clone();
        engine.register_fn("scripts_dir", move || -> String { sd.clone() });
    }

    // ── sleep(seconds: float) ─────────────────────────────────────────────────
    engine.register_fn("sleep", |secs: f64| {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs.max(0.0)));
    });

    // ── rand_float() -> float  [0.0, 1.0) ────────────────────────────────────
    engine.register_fn("rand_float", rand_f64);

    // ── tap(x, y) ─────────────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── tap([x, y]) — accepts coord() array ───────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("tap", move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x = arr.get(0).and_then(|v| v.as_int().ok()).ok_or("tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y = arr.get(1).and_then(|v| v.as_int().ok()).ok_or("tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── human_tap(x, y) ───────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("human_tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&state, &device, x as i32 + jx, y as i32 + jy).await
            }).map_err(|e| e.into())
        });
    }

    // ── human_tap([x, y]) ─────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("human_tap", move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x = arr.get(0).and_then(|v| v.as_int().ok()).ok_or("human_tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y = arr.get(1).and_then(|v| v.as_int().ok()).ok_or("human_tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&state, &device, x as i32 + jx, y as i32 + jy).await
            }).map_err(|e| e.into())
        });
    }

    // ── tap(coord_key: string) ────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("tap", move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone(); let sd = sd2.clone();
            let (x, y) = resolve_coord(&sd, &app, &device, key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── coord(key) -> array [x, y] ────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("coord", move |key: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            let (x, y) = resolve_coord(&sd2, &app2, &dev2, key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Ok(vec![Dynamic::from(x), Dynamic::from(y)])
        });
    }

    // ── swipe(x1, y1, x2, y2) / swipe(x1, y1, x2, y2, ms) ───────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("swipe", move |x1: i64, y1: i64, x2: i64, y2: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("swipe", move |x1: i64, y1: i64, x2: i64, y2: i64, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── swipe(from_key, to_key) / swipe(from_key, to_key, ms) ────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("swipe", move |from_key: &str, to_key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone(); let sd = sd2.clone();
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("swipe", move |from_key: &str, to_key: &str, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone(); let sd = sd2.clone();
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── swipe([x1,y1], [x2,y2]) / swipe([x1,y1], [x2,y2], ms) — coord() arrays ─
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("swipe", move |a1: rhai::Array, a2: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x1 = a1.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y1 = a1.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let x2 = a2.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y2 = a2.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("swipe", move |a1: rhai::Array, a2: rhai::Array, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let x1 = a1.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y1 = a1.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let x2 = a2.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y2 = a2.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── scroll helpers ────────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("scroll_down", move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            let (cx, cy) = {
                let state = app.state::<ControlState>();
                let sockets = state.sockets.lock().unwrap();
                sockets.get(&device).map(|s| (s.width as i32 / 2, s.height as i32 / 2)).unwrap_or((540, 1200))
            };
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, cx, cy, cx, cy - dist as i32, 400).await
            }).map_err(|e| e.into())
        });
    }
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("scroll_up", move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            let (cx, cy) = {
                let state = app.state::<ControlState>();
                let sockets = state.sockets.lock().unwrap();
                sockets.get(&device).map(|s| (s.width as i32 / 2, s.height as i32 / 2)).unwrap_or((540, 1200))
            };
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, cx, cy, cx, cy + dist as i32, 400).await
            }).map_err(|e| e.into())
        });
    }

    // ── type_text(s) ──────────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("type_text", move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let is_ascii = text.is_ascii();
                let state = app.state::<ControlState>();
                if is_ascii {
                    send_text(state, device, text).await
                } else {
                    // Non-ASCII: write to clipboard then paste with HID Ctrl+V
                    let (tx, _, _) = get_control_tx(&state, &device)?;
                    tx.send(ScrcpyControlMsg::SetClipboard { sequence: 0, paste: false, text })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    // Ctrl+V via HID
                    use crate::scrcpy::constant::HID_ID_KEYBOARD;
                    let (tx2, _, _) = get_control_tx(&state, &device)?;
                    let mut report = [0u8; 8];
                    report[0] = 0x01; // LCtrl
                    report[2] = 0x19; // V
                    tx2.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: report.to_vec() })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let (tx3, _, _) = get_control_tx(&state, &device)?;
                    tx3.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                        .map_err(|e| e.to_string())?;
                    Ok(())
                }
            }).map_err(|e| e.into())
        });
    }

    // ── clear_and_type(s) ─────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("clear_and_type", move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                // Ctrl+A
                use crate::scrcpy::constant::HID_ID_KEYBOARD;
                let (tx, _, _) = get_control_tx(&state, &device)?;
                let mut report = [0u8; 8];
                report[0] = 0x01; // LCtrl
                report[2] = 0x04; // A
                tx.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: report.to_vec() })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx2, _, _) = get_control_tx(&state, &device)?;
                tx2.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Backspace
                let (tx3, _, _) = get_control_tx(&state, &device)?;
                let mut del = [0u8; 8];
                del[2] = 0x2a; // Backspace
                tx3.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: del.to_vec() })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx4, _, _) = get_control_tx(&state, &device)?;
                tx4.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Now type the text
                let is_ascii = text.is_ascii();
                if is_ascii {
                    send_text(state, device, text).await
                } else {
                    let (tx5, _, _) = get_control_tx(&state, &device)?;
                    tx5.send(ScrcpyControlMsg::SetClipboard { sequence: 0, paste: false, text })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let (tx6, _, _) = get_control_tx(&state, &device)?;
                    let mut paste = [0u8; 8];
                    paste[0] = 0x01;
                    paste[2] = 0x19;
                    tx6.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: paste.to_vec() })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let (tx7, _, _) = get_control_tx(&state, &device)?;
                    tx7.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                        .map_err(|e| e.to_string())?;
                    Ok(())
                }
            }).map_err(|e| e.into())
        });
    }

    // ── press(key) ────────────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("press", move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let app = app2.clone(); let device = dev2.clone(); let key = key.to_string();
            Handle::current().block_on(async move {
                ensure_control(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_key(state, device, key).await
            }).map_err(|e| e.into())
        });
    }

    // ── start_app(package) ────────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("start_app", move |package: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let adb_path = get_binary_path("adb", None);
            let cmd = format!("monkey -p {} -c android.intent.category.LAUNCHER 1", package);
            std::process::Command::new(&adb_path)
                .args(["-s", &dev2, "shell", &cmd])
                .output()
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            let _ = app2; // keep alive
            Ok(())
        });
    }

    // ── shell(cmd) -> string ──────────────────────────────────────────────────
    {
        let dev2 = device.clone();
        engine.register_fn("shell", move |cmd: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let adb_path = get_binary_path("adb", None);
            let out = std::process::Command::new(&adb_path)
                .args(["-s", &dev2, "shell", cmd])
                .output()
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        });
    }

    // ── screen_size() -> array [w, h] ─────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone();
        engine.register_fn("screen_size", move || -> rhai::Array {
            let state = app2.state::<ControlState>();
            let sockets = state.sockets.lock().unwrap();
            let (w, h) = sockets.get(&dev2).map(|s| (s.width as i64, s.height as i64)).unwrap_or((1080, 2400));
            vec![Dynamic::from(w), Dynamic::from(h)]
        });
    }

    // ── load_json(path) -> Map ────────────────────────────────────────────────
    engine.register_fn("load_json", |path: &str| -> Result<rhai::Dynamic, Box<rhai::EvalAltResult>> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| -> Box<rhai::EvalAltResult> { format!("load_json: cannot read '{}': {}", path, e).into() })?;
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| -> Box<rhai::EvalAltResult> { format!("load_json: invalid JSON in '{}': {}", path, e).into() })?;
        Ok(json_to_rhai(&json))
    });

    // ── screenshot_save(label) ────────────────────────────────────────────────
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("screenshot_save", move |label: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let bytes = Handle::current().block_on(screencap_device(dev2.clone(), None))
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let dir = std::path::Path::new(&sd2).join("screenshots");
            std::fs::create_dir_all(&dir).map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            let filename = format!("{}_{}.png", label, chrono::Local::now().format("%Y%m%d_%H%M%S%3f"));
            let path = dir.join(&filename);
            std::fs::write(&path, &bytes).map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            let _ = app2;
            Ok(path.to_string_lossy().to_string())
        });
    }

    // ── capture_burst(label, task_name) ──────────────────────────────────────
    // Takes `count` screenshots (default 3) with random 100-250ms intervals,
    // saves as JPEG locally, and asynchronously uploads each frame to OSS.
    // Signature: capture_burst(label, task_name)
    // Matches Python: dev.capture_burst(label=label, oss=oss, task_name=task_name)
    {
        let app2 = app.clone(); let dev2 = device.clone(); let sd2 = scripts_dir.clone();
        engine.register_fn("capture_burst", move |label: &str, task_name: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            const COUNT: usize = 3;
            const JPEG_QUALITY: u8 = 50;
            const MAX_WIDTH: u32 = 480;

            let dir = std::path::Path::new(&sd2).join("screenshots");
            std::fs::create_dir_all(&dir)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

            let safe_serial = dev2.replace(':', "_").replace('.', "_");
            let ts = chrono::Local::now().format("%Y%m%d_%H%M%S%3f").to_string();
            let safe_label = if label.is_empty() {
                String::new()
            } else {
                format!("_{}", &label[..label.len().min(20)].replace('/', "_").replace(' ', "_"))
            };

            let oss_cfg = load_oss_config(&sd2).ok();
            let task_name = task_name.to_string();
            let label = label.to_string();

            let mut paths: rhai::Array = Vec::new();

            for j in 0..COUNT {
                if j > 0 {
                    let ms = 100 + (rand_f64() * 150.0) as u64;
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }

                let png = Handle::current()
                    .block_on(screencap_device(dev2.clone(), None))
                    .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;

                // Save JPEG locally
                let jpeg = png_to_jpeg(&png, JPEG_QUALITY, 0)
                    .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
                let filename = format!("{}{}_{}_{}.jpg", safe_serial, safe_label, ts, j + 1);
                let path = dir.join(&filename);
                std::fs::write(&path, &jpeg)
                    .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
                paths.push(rhai::Dynamic::from(path.to_string_lossy().to_string()));

                // Upload to OSS asynchronously (best-effort)
                if let Some(ref cfg) = oss_cfg {
                    let step = if label.is_empty() { format!("{}", j + 1) } else { format!("{}_{}", label, j + 1) };
                    let oss_key = format!("{}/{}/{}_{}.jpg", task_name, safe_serial, step, ts);
                    let upload_jpeg = png_to_jpeg(&png, JPEG_QUALITY, MAX_WIDTH)
                        .unwrap_or(jpeg.clone());
                    let access_key_id = cfg.access_key_id.clone();
                    let access_key_secret = cfg.access_key_secret.clone();
                    let bucket_name = cfg.bucket_name.clone();
                    let endpoint = cfg.endpoint.clone();
                    let app3 = app2.clone();
                    let run_id_log = format!("{}{}", safe_serial, safe_label);
                    let local_path = path.clone();
                    tokio::task::spawn_blocking(move || {
                        let cfg = OssConfig { access_key_id, access_key_secret, bucket_name, endpoint };
                        if let Err(e) = oss_put(&cfg, &oss_key, upload_jpeg, "image/jpeg") {
                            let _ = app3.emit("script-log", serde_json::json!({
                                "id": run_id_log, "line": format!("[oss] 上传失败: {}", e), "stream": "stderr"
                            }));
                        } else {
                            let _ = std::fs::remove_file(&local_path);
                        }
                    });
                }
            }

            let _ = app2.clone();
            Ok(paths)
        });
    }

    // ── http(method, url, body, headers) -> Map ───────────────────────────────
    engine.register_fn("http", |method: &str, url: &str, body: rhai::Map, headers: rhai::Map|
        -> Result<rhai::Map, Box<rhai::EvalAltResult>> {

        let client = reqwest::blocking::Client::new();
        let mut req = match method.to_uppercase().as_str() {
            "GET"    => client.get(url),
            "POST"   => client.post(url),
            "PUT"    => client.put(url),
            "DELETE" => client.delete(url),
            "PATCH"  => client.patch(url),
            other    => return Err(format!("http: unsupported method '{}'", other).into()),
        };

        for (k, v) in &headers {
            let val = v.clone().into_string()
                .map_err(|_| -> Box<rhai::EvalAltResult> { "http: header values must be strings".into() })?;
            req = req.header(k.as_str(), val);
        }

        if !body.is_empty() {
            let json_body: serde_json::Value = body.iter()
                .map(|(k, v)| (k.to_string(), rhai_to_json(v)))
                .collect();
            req = req.json(&json_body);
        }

        let resp = req.send()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        let status = resp.status().as_u16() as i64;
        let text = resp.text()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

        let body_val = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            json_to_rhai(&json)
        } else {
            rhai::Dynamic::from(text)
        };

        let mut result = rhai::Map::new();
        result.insert("status".into(), rhai::Dynamic::from(status));
        result.insert("body".into(), body_val);
        Ok(result)
    });

    engine
}

fn rhai_to_json(v: &rhai::Dynamic) -> serde_json::Value {
    if let Ok(i) = v.as_int() {
        serde_json::Value::Number(i.into())
    } else if let Ok(f) = v.as_float() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if let Ok(b) = v.as_bool() {
        serde_json::Value::Bool(b)
    } else if let Ok(s) = v.clone().into_string() {
        serde_json::Value::String(s)
    } else if let Ok(arr) = v.clone().into_array() {
        serde_json::Value::Array(arr.iter().map(rhai_to_json).collect())
    } else if let Some(map) = v.clone().try_cast::<rhai::Map>() {
        serde_json::Value::Object(map.iter().map(|(k, v)| (k.to_string(), rhai_to_json(v))).collect())
    } else {
        serde_json::Value::Null
    }
}

fn json_to_rhai(v: &serde_json::Value) -> rhai::Dynamic {
    match v {
        serde_json::Value::Null    => rhai::Dynamic::UNIT,
        serde_json::Value::Bool(b) => rhai::Dynamic::from(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() { rhai::Dynamic::from(i) }
            else if let Some(f) = n.as_f64() { rhai::Dynamic::from(f) }
            else { rhai::Dynamic::UNIT }
        }
        serde_json::Value::String(s) => rhai::Dynamic::from(s.clone()),
        serde_json::Value::Array(arr) => {
            rhai::Dynamic::from(arr.iter().map(json_to_rhai).collect::<rhai::Array>())
        }
        serde_json::Value::Object(obj) => {
            let map: rhai::Map = obj.iter()
                .map(|(k, v)| (k.clone().into(), json_to_rhai(v)))
                .collect();
            rhai::Dynamic::from(map)
        }
    }
}

/// Simple non-crypto random float [0.0, 1.0) using thread_rng seed.
fn rand_f64() -> f64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::SystemTime;
    let mut h = DefaultHasher::new();
    SystemTime::now().hash(&mut h);
    std::thread::current().id().hash(&mut h);
    (h.finish() as f64) / (u64::MAX as f64)
}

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

    script_state.runs.lock().unwrap().insert(run_id.clone(), cancel.clone());

    for device in devices.iter() {
        let device = device.clone();
        let source = source.clone();
        let scripts_dir = scripts_dir.clone();
        let run_id_dev = run_id.clone();
        let cancel_dev = cancel.clone();
        let app = app_handle.clone();

        // Connect control socket before running the script
        let connect_result = {
            let control_state = app.state::<ControlState>();
            let scrcpy_state = app.state::<ScrcpyState>();
            let adb_path = get_binary_path("adb", None);
            if !is_control_alive(&control_state, &device) {
                let mirror_running = scrcpy_state.processes.lock().unwrap().contains_key(&device);
                if mirror_running {
                    let child = scrcpy_state.processes.lock().unwrap().remove(&device);
                    if let Some(mut c) = child { let _ = c.kill().await; let _ = c.wait().await; }
                    control_state.sockets.lock().unwrap().remove(&device);
                }
                let server_key = format!("__headless__{}", device);
                let old = scrcpy_state.processes.lock().unwrap().remove(&server_key);
                if let Some(mut c) = old { let _ = c.kill().await; let _ = c.wait().await; }
                let _ = create_command(&adb_path)
                    .args(["-s", &device, "forward", "--remove-all"])
                    .output().await;
                start_server_and_connect(&control_state, &scrcpy_state, &device, &adb_path, true).await
            } else { Ok(()) }
        };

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

        // Run Rhai on a dedicated OS thread backed by a multi_thread tokio runtime.
        //
        // Why multi_thread: Rhai bindings are synchronous functions that call
        // Handle::current().block_on(future).  block_on parks the calling OS thread
        // until the future completes, relying on OTHER threads in the pool to drive
        // the reactor.  A current_thread runtime has no other threads, so the future
        // never makes progress and the script hangs forever.  With multi_thread the
        // worker threads keep the reactor spinning while the script thread is parked.
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("failed to build tokio rt for script thread");

            let eval_result = {
                let _guard = rt.enter();
                let engine = build_rhai_engine(app_run.clone(), device_run.clone(), scripts_dir, run_id_dev, cancel_dev);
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

            // Async cleanup: kill headless scrcpy and restore any suspended mirror session.
            rt.block_on(async {
                let scrcpy_state = app_run.state::<ScrcpyState>();
                let control_state = app_run.state::<ControlState>();
                for dev in &devices_fin {
                    control_state.sockets.lock().unwrap().remove(dev);
                    let key = format!("__headless__{}", dev);
                    let child = scrcpy_state.processes.lock().unwrap().remove(&key);
                    if let Some(mut c) = child {
                        let _ = c.kill().await;
                        let _ = c.wait().await;
                    }
                    let config_key = format!("__config__{}", dev);
                    let suspended = scrcpy_state.suspended.lock().unwrap().remove(&config_key);
                    if let Some(cfg_json) = suspended {
                        let _ = app_run.emit("restore-mirror", cfg_json);
                    }
                }
                let script_state = app_run.state::<ScriptState>();
                script_state.runs.lock().unwrap().remove(&run_id_fin);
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
    if let Some(token) = script_state.runs.lock().unwrap().get(&script_id) {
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


// ─── Group Control ────────────────────────────────────────────────────────────

/// Input event sent from the Master canvas to be broadcast to all followers.
#[derive(serde::Deserialize, Clone)]
#[serde(tag = "type")]
pub enum GroupInputEvent {
    TouchDown { x: i32, y: i32 },
    TouchMove { x: i32, y: i32 },
    TouchUp   { x: i32, y: i32 },
    Text      { text: String },
    Key       { keycode: String },
}

/// Start streaming video from scrcpy-server for the given device and push H.264
/// NAL units to the frontend via "mirror-frame" events.
#[tauri::command]
pub async fn start_mirror_stream(
    app: tauri::AppHandle,
    state: State<'_, ControlState>,
    scrcpy_state: State<'_, ScrcpyState>,
    mirror_state: State<'_, MirrorState>,
    device: String,
    custom_path: Option<String>,
) -> Result<(u32, u32), String> {
    // Stop any existing stream for this device first
    let old_token = mirror_state.streams.lock().unwrap().remove(&device);
    if let Some(t) = old_token {
        t.cancel();
    }

    let adb_path = get_binary_path("adb", custom_path);

    // Clean up stale server process
    let server_key = format!("__mirror__{}", device);
    let old = scrcpy_state.processes.lock().unwrap().remove(&server_key);
    if let Some(mut c) = old {
        let _ = c.kill().await;
        let _ = c.wait().await;
    }

    // Locate scrcpy-server jar
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let resolved = if std::path::Path::new(&scrcpy_bin).is_absolute() {
        std::fs::canonicalize(&scrcpy_bin).unwrap_or_else(|_| scrcpy_bin.clone().into())
    } else {
        std::process::Command::new("sh")
            .args(["-c", &format!("which {}", scrcpy_bin)])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| std::path::PathBuf::from(s.trim()))
            .and_then(|p| std::fs::canonicalize(&p).ok())
            .unwrap_or_else(|| scrcpy_bin.clone().into())
    };
    let server_jar = resolved
        .parent()
        .map(|d| d.join("scrcpy-server"))
        .filter(|p| p.exists())
        .or_else(|| {
            resolved.parent().and_then(|p| p.parent())
                .map(|p| p.join("share/scrcpy/scrcpy-server"))
                .filter(|p| p.exists())
        })
        .ok_or_else(|| format!("scrcpy-server not found (resolved scrcpy to {})", resolved.display()))?;

    let server_jar_str = server_jar.to_string_lossy().to_string();

    // Push server to device
    let push = create_command(&adb_path)
        .args(["-s", &device, "push", &server_jar_str, "/data/local/tmp/scrcpy-server.jar"])
        .output().await
        .map_err(|e| format!("adb push failed: {}", e))?;
    if !push.status.success() {
        return Err(format!("adb push failed: {}", String::from_utf8_lossy(&push.stderr)));
    }

    let port = find_free_port()?;
    let scid: u32 = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()) & 0x7FFFFFFFu32;
    let scid_hex = format!("{:08x}", scid);
    let socket_name = format!("localabstract:scrcpy_{}", scid_hex);

    let fwd = create_command(&adb_path)
        .args(["-s", &device, "forward", &format!("tcp:{}", port), &socket_name])
        .output().await
        .map_err(|e| format!("adb forward failed: {}", e))?;
    if !fwd.status.success() {
        return Err(format!("adb forward failed: {}", String::from_utf8_lossy(&fwd.stderr)));
    }

    // Start scrcpy-server with video=true, control=true
    // tunnel_forward=true: server does localServerSocket.accept() in order: video, control
    // We will make two TCP connections: first for video, second for control
    let scid_param = format!("scid={}", scid_hex);
    let server_child = create_command(&adb_path)
        .args([
            "-s", &device, "shell",
            "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
            "app_process", "/",
            "com.genymobile.scrcpy.Server", "4.1",
            &scid_param,
            "log_level=info",
            "video=true",
            "audio=false",
            "control=true",
            "tunnel_forward=true",
            "power_on=false",
            "cleanup=false",
            "send_device_meta=false",
            "send_dummy_byte=false",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to start scrcpy-server: {}", e))?;

    scrcpy_state.processes.lock().unwrap().insert(server_key, server_child);

    // Connect with retry (JVM takes ~500ms to init).
    // After TCP connect, peek 1 byte with a short timeout:
    //   - EOF (0 bytes)  → server not ready yet, retry
    //   - timeout        → server is ready (send_dummy_byte=false so nothing expected)
    use tokio::io::AsyncReadExt;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let video_stream = loop {
        if std::time::Instant::now() >= deadline {
            return Err(format!("Timed out waiting for scrcpy-server on port {}", port));
        }
        let s = match timeout(
            Duration::from_millis(300),
            TcpStream::connect(format!("127.0.0.1:{}", port)),
        ).await {
            Ok(Ok(s)) => s,
            _ => { tokio::time::sleep(Duration::from_millis(100)).await; continue; }
        };
        let mut probe = [0u8; 1];
        match timeout(Duration::from_millis(600), s.peek(&mut probe)).await {
            Ok(Ok(0)) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            Ok(Ok(_)) | Ok(Err(_)) | Err(_) => break s,
        }
    };

    // Second connection: control socket (server accepts video first, then control)
    let control_stream = timeout(
        Duration::from_secs(5),
        TcpStream::connect(format!("127.0.0.1:{}", port)),
    ).await
    .map_err(|_| "Timeout connecting control socket".to_string())?
    .map_err(|e| format!("Failed to connect control socket: {}", e))?;

    let (mut read_half, write_half) = video_stream.into_split();

    // Protocol (from scrcpy demuxer.c):
    // 1. Read 4-byte codec id (send_stream_meta=true by default)
    // 2. Read first 12-byte header which must be a session packet (MSB=1),
    //    containing width (bytes 4-7) and height (bytes 8-11)
    // 3. Then loop: 12-byte header + [size] bytes payload per frame

    // Step 1: codec id (4 bytes)
    let mut codec_id_buf = [0u8; 4];
    timeout(Duration::from_secs(10), read_half.read_exact(&mut codec_id_buf))
        .await
        .map_err(|_| "Timeout reading codec id".to_string())?
        .map_err(|e| format!("Failed to read codec id: {}", e))?;
    let codec_id = u32::from_be_bytes(codec_id_buf);
    eprintln!("[mirror] {} codec id: 0x{:08x}", device, codec_id);

    // Step 2: first session header (12 bytes, MSB must be 1)
    let mut session_hdr = [0u8; 12];
    timeout(Duration::from_secs(10), read_half.read_exact(&mut session_hdr))
        .await
        .map_err(|_| "Timeout reading session header".to_string())?
        .map_err(|e| format!("Failed to read session header: {}", e))?;

    if session_hdr[0] & 0x80 == 0 {
        return Err("Expected session header (MSB=1) as first packet".to_string());
    }
    let width  = u32::from_be_bytes([session_hdr[4], session_hdr[5], session_hdr[6], session_hdr[7]]);
    let height = u32::from_be_bytes([session_hdr[8], session_hdr[9], session_hdr[10], session_hdr[11]]);
    eprintln!("[mirror] {} video {}x{}", device, width, height);

    // Register control socket from the second connection
    {
        let (tx, rx) = broadcast::channel::<ScrcpyControlMsg>(64);
        let session_id: u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;

        let evict_map = Arc::clone(&state.sockets);
        let device_log = device.clone();

        let (ctrl_read, ctrl_write) = control_stream.into_split();

        // Keep control read half alive (server may send clipboard events etc.)
        tokio::spawn(async move {
            let mut rh = ctrl_read;
            let mut buf = [0u8; 256];
            loop {
                match rh.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        });

        // Writer task: drain broadcast channel → write to control TCP socket
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let mut wh = ctrl_write;
            let mut rx = rx;
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        let data: Vec<u8> = msg.into();
                        if wh.write_all(&data).await.is_err() { break; }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            {
                let mut map = evict_map.lock().unwrap();
                if map.get(&device_log).map(|s| s.session_id) == Some(session_id) {
                    map.remove(&device_log);
                }
            }
            let _ = wh.shutdown().await;
        });

        state.sockets.lock().unwrap().insert(device.clone(), ControlSocket {
            tx,
            width,
            height,
            headless: false,
            session_id,
        });

        // Register virtual HID devices
        use crate::scrcpy::constant::{HID_ID_KEYBOARD, HID_ID_MOUSE, HID_KEYBOARD_RDESC, HID_MOUSE_RDESC};
        let tx2 = state.sockets.lock().unwrap().get(&device).map(|s| s.tx.clone());
        if let Some(tx) = tx2 {
            let _ = tx.send(ScrcpyControlMsg::UhidCreate {
                id: HID_ID_KEYBOARD, vendor_id: 0, product_id: 0,
                name: "Metabook Keyboard".into(), rdesc: HID_KEYBOARD_RDESC.to_vec(),
            });
            let _ = tx.send(ScrcpyControlMsg::UhidCreate {
                id: HID_ID_MOUSE, vendor_id: 0, product_id: 0,
                name: "Metabook Mouse".into(), rdesc: HID_MOUSE_RDESC.to_vec(),
            });
        }
        // Wait for Android to register HID devices
        tokio::time::sleep(Duration::from_millis(800)).await;
    }


    // Spawn background task: read H.264 packets and emit to frontend
    let token = CancellationToken::new();
    let child_token = token.clone();
    let device_clone = device.clone();

    tokio::spawn(async move {
        // Keep write_half alive so the TCP connection stays open (server closes on write EOF)
        let _write_half = write_half;

        // Each packet: 12-byte header + [size] bytes payload
        // Header layout (from demuxer.c):
        //   bytes 0-7: pts_flags (u64 big-endian)
        //     bit63=1 → session packet (no payload, width in bytes 4-7, height in bytes 8-11)
        //     bit62=1 → config packet (SPS/PPS for H264, must be merged with next keyframe)
        //     bit61=1 → key frame
        //   bytes 8-11: payload size (u32 big-endian) — only for media packets
        let mut header = [0u8; 12];
        // For H264: config packets must be prepended to the next keyframe
        let mut pending_config: Option<Vec<u8>> = None;

        loop {
            tokio::select! {
                _ = child_token.cancelled() => break,
                result = read_half.read_exact(&mut header) => {
                    if let Err(e) = result {
                        eprintln!("[mirror] {} read header failed: {}", device_clone, e);
                        break;
                    }
                    let pts_flags = u64::from_be_bytes([
                        header[0], header[1], header[2], header[3],
                        header[4], header[5], header[6], header[7],
                    ]);

                    // Session packet (MSB=1): no payload, just new dimensions
                    if pts_flags & (1u64 << 63) != 0 {
                        let w = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
                        let h = u32::from_be_bytes([header[8], header[9], header[10], header[11]]);
                        eprintln!("[mirror] {} session update {}x{}", device_clone, w, h);
                        continue;
                    }

                    let size = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
                    if size == 0 { continue; }

                    let mut payload = vec![0u8; size];
                    if let Err(e) = read_half.read_exact(&mut payload).await {
                        eprintln!("[mirror] {} read payload failed: {}", device_clone, e);
                        break;
                    }

                    let is_config   = pts_flags & (1u64 << 62) != 0;
                    let is_keyframe = pts_flags & (1u64 << 61) != 0;

                    if is_config {
                        // Save config (SPS/PPS) to prepend to next keyframe
                        pending_config = Some(payload);
                        continue;
                    }

                    // For keyframes, prepend any pending config packet (SPS/PPS)
                    let final_payload = if is_keyframe {
                        if let Some(cfg) = pending_config.take() {
                            let mut merged = cfg;
                            merged.extend_from_slice(&payload);
                            merged
                        } else {
                            payload
                        }
                    } else {
                        payload
                    };

                    let _ = app.emit("mirror-frame", serde_json::json!({
                        "device": device_clone,
                        "data": final_payload,
                        "keyframe": is_keyframe,
                    }));
                }
            }
        }
        eprintln!("[mirror] {} stream task ended", device_clone);
    });

    mirror_state.streams.lock().unwrap().insert(device, token);
    Ok((width, height))
}

/// Stop the video stream for a device.
#[tauri::command]
pub async fn stop_mirror_stream(
    mirror_state: State<'_, MirrorState>,
    device: String,
) -> Result<(), String> {
    if let Some(token) = mirror_state.streams.lock().unwrap().remove(&device) {
        token.cancel();
    }
    Ok(())
}

/// Broadcast an input event to multiple follower devices simultaneously.
#[tauri::command]
pub async fn broadcast_input(
    state: State<'_, ControlState>,
    devices: Vec<String>,
    event: GroupInputEvent,
) -> Result<(), String> {
    let senders: Vec<_> = {
        let map = state.sockets.lock().unwrap();
        devices.iter().filter_map(|d| {
            map.get(d).map(|s| (s.tx.clone(), s.width, s.height))
        }).collect()
    };

    let pressure_down = half::f16::from_f32(1.0);

    for (tx, w, h) in senders {
        let msg = match &event {
            GroupInputEvent::TouchDown { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Down,
                pointer_id: u64::MAX,
                x: *x, y: *y,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::PRIMARY,
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchMove { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Move,
                pointer_id: u64::MAX,
                x: *x, y: *y,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::empty(),
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchUp { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Up,
                pointer_id: u64::MAX,
                x: *x, y: *y,
                w: w as u16, h: h as u16,
                pressure: half::f16::ZERO,
                action_button: MotionEventButtons::PRIMARY,
                buttons: MotionEventButtons::empty(),
            },
            GroupInputEvent::Text { text } => ScrcpyControlMsg::InjectText {
                text: text.clone(),
            },
            GroupInputEvent::Key { keycode } => {
                let kc = match keycode.to_uppercase().as_str() {
                    "HOME"        => Keycode::Home,
                    "BACK"        => Keycode::Back,
                    "RECENT"      => Keycode::AppSwitch,
                    "POWER"       => Keycode::Power,
                    "VOLUME_UP"   => Keycode::VolumeUp,
                    "VOLUME_DOWN" => Keycode::VolumeDown,
                    "ENTER"       => Keycode::Enter,
                    other => {
                        eprintln!("[broadcast_input] unknown keycode: {}", other);
                        continue;
                    }
                };
                let _ = tx.send(ScrcpyControlMsg::InjectKeycode {
                    action: KeyEventAction::Down,
                    keycode: kc.clone(),
                    repeat: 0,
                    metastate: MetaState::NONE,
                });
                ScrcpyControlMsg::InjectKeycode {
                    action: KeyEventAction::Up,
                    keycode: kc,
                    repeat: 0,
                    metastate: MetaState::NONE,
                }
            }
        };
        let _ = tx.send(msg);
    }
    Ok(())
}

