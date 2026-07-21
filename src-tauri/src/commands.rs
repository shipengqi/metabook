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
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use crate::scrcpy::control_socket::ControlSocket;
use crate::scrcpy::constant::{MotionEventAction, MotionEventButtons, Keycode, KeyEventAction, MetaState};
use tokio::process::Command as TokioCommand;
use tokio::io::{BufReader, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, TcpListener};
use tokio::time::{timeout, Duration};
use tokio::sync::broadcast;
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
        eprintln!("[control-writer] {} writer task exiting, evicting socket", device_log);
        evict_map.lock().unwrap().remove(&device_log);
        let _ = wh.shutdown().await;
    });

    state.sockets.lock().unwrap().insert(device.to_string(), ControlSocket {
        tx: tx.clone(),
        width,
        height,
        headless,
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
        pressure: half::f16::from_f32(0.0),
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
        pressure: half::f16::from_f32(0.0),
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

// ─── Script Engine commands ───────────────────────────────────────────────────

/// Minimal HTTP/1.1 RPC server for Python script ↔ Tauri communication.
/// Listens on `port`, dispatches JSON `{command, args}` to the appropriate Tauri logic.
async fn start_rpc_server(port: u16, app_handle: tauri::AppHandle) {
    let listener = match TcpListener::bind(format!("127.0.0.1:{}", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[rpc] Failed to bind port {}: {}", port, e);
            return;
        }
    };
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(s) => s,
            Err(_) => continue,
        };
        let app = app_handle.clone();
        tokio::spawn(async move {
            handle_rpc_conn(stream, app).await;
        });
    }
}

async fn handle_rpc_conn(mut stream: tokio::net::TcpStream, app: tauri::AppHandle) {
    // Read until end of HTTP headers
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1];
    loop {
        match stream.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(_) => buf.push(tmp[0]),
        }
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > 8192 {
            return;
        }
    }

    // Parse Content-Length
    let header_str = String::from_utf8_lossy(&buf);
    let content_length: usize = header_str
        .lines()
        .find(|l| l.to_lowercase().starts_with("content-length:"))
        .and_then(|l| l.split(':').nth(1))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);

    // Read body
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        if stream.read_exact(&mut body).await.is_err() {
            return;
        }
    }

    let result = dispatch_rpc(&body, &app).await;
    let resp_body = match result {
        Ok(data) => serde_json::to_string(&json!({ "data": data })).unwrap_or_default(),
        Err(e) => serde_json::to_string(&json!({ "error": e })).unwrap_or_default(),
    };
    let http_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        resp_body.len(),
        resp_body
    );
    let _ = stream.write_all(http_resp.as_bytes()).await;
}

async fn dispatch_rpc(body: &[u8], app: &tauri::AppHandle) -> Result<serde_json::Value, String> {
    let req: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| format!("Invalid JSON: {}", e))?;
    let command = req["command"].as_str().ok_or("Missing command")?;
    let args = &req["args"];

    match command {
        "connect_control" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let control_state = app.state::<ControlState>();
            let scrcpy_state = app.state::<ScrcpyState>();
            let adb_path = get_binary_path("adb", None);

            // Already have a working control socket — reuse it
            if is_control_alive(&control_state, &device) {
                return Ok(serde_json::Value::Null);
            }

            // If a mirror session is running for this device, suspend it.
            // We need the device free so scrcpy-server can bind its LocalServerSocket.
            let mirror_running = scrcpy_state.processes.lock().unwrap().contains_key(&device);
            if mirror_running {
                let child = scrcpy_state.processes.lock().unwrap().remove(&device);
                if let Some(mut c) = child {
                    let _ = c.kill().await;
                    let _ = c.wait().await;
                }
                control_state.sockets.lock().unwrap().remove(&device);
            }

            // Kill and wait for any lingering server process from the previous run
            let server_key = format!("__headless__{}", device);
            let old = scrcpy_state.processes.lock().unwrap().remove(&server_key);
            if let Some(mut c) = old {
                let _ = c.kill().await;
                let _ = c.wait().await;
            }

            let _ = create_command(&adb_path)
                .args(["-s", &device, "forward", "--remove-all"])
                .output().await;

            start_server_and_connect(&control_state, &scrcpy_state, &device, &adb_path, true).await?;

            Ok(serde_json::Value::Null)
        }
        "disconnect_control" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let control_state = app.state::<ControlState>();
            let scrcpy_state = app.state::<ScrcpyState>();

            let is_headless = control_state.sockets.lock().unwrap()
                .get(&device).map(|s| s.headless).unwrap_or(false);

            // Remove control socket
            control_state.sockets.lock().unwrap().remove(&device);

            if is_headless {
                // Kill the headless scrcpy we spawned
                let headless_key = format!("__headless__{}", device);
                let child = scrcpy_state.processes.lock().unwrap().remove(&headless_key);
                if let Some(mut c) = child {
                    let _ = c.kill().await;
                }

                // Restore suspended mirror session if there was one.
                // Config was saved to suspended["__config__DEVICE"] by run_scrcpy.
                let config_key = format!("__config__{}", device);
                let suspended = scrcpy_state.suspended.lock().unwrap().remove(&config_key);
                if let Some(cfg_json) = suspended {
                    let _ = app.emit("restore-mirror", cfg_json);
                }
            }

            Ok(serde_json::Value::Null)
        }
        "send_touch" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let x = args["x"].as_i64().ok_or("Missing x")? as i32;
            let y = args["y"].as_i64().ok_or("Missing y")? as i32;
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            send_hid_tap(&state, &device, x, y).await?;
            Ok(serde_json::Value::Null)
        }
        "send_swipe" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let x1 = args["x1"].as_i64().ok_or("Missing x1")? as i32;
            let y1 = args["y1"].as_i64().ok_or("Missing y1")? as i32;
            let x2 = args["x2"].as_i64().ok_or("Missing x2")? as i32;
            let y2 = args["y2"].as_i64().ok_or("Missing y2")? as i32;
            let duration_ms = args["duration_ms"].as_u64().unwrap_or(300) as u32;
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            send_hid_swipe(&state, &device, x1, y1, x2, y2, duration_ms).await?;
            Ok(serde_json::Value::Null)
        }
        "send_text" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let text = args["text"].as_str().ok_or("Missing text")?.to_string();
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            send_text(state, device, text).await?;
            Ok(serde_json::Value::Null)
        }
        "send_key" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let keycode = args["keycode"].as_str().ok_or("Missing keycode")?.to_string();
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            send_key(state, device, keycode).await?;
            Ok(serde_json::Value::Null)
        }
        "hid_key" => {
            // args: { device, keys: [u8], modifiers: u8, action: "down"|"up"|"press" }
            // keys: up to 6 USB HID usage codes (0x04=A, 0x28=Enter, 0x29=Esc, ...)
            // modifiers: bit0=LCtrl bit1=LShift bit2=LAlt bit3=LGui
            //            bit4=RCtrl bit5=RShift bit6=RAlt bit7=RGui
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let modifiers = args["modifiers"].as_u64().unwrap_or(0) as u8;
            let keys: Vec<u8> = args["keys"]
                .as_array()
                .unwrap_or(&vec![])
                .iter()
                .take(6)
                .map(|v| v.as_u64().unwrap_or(0) as u8)
                .collect();
            let action = args["action"].as_str().unwrap_or("press").to_string();
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            let (tx, _, _) = get_control_tx(&state, &device)?;
            use crate::scrcpy::constant::HID_ID_KEYBOARD;
            let mut report = [0u8; 8];
            report[0] = modifiers;
            for (i, &k) in keys.iter().enumerate() {
                report[2 + i] = k;
            }
            let tx2 = tx.clone();
            let down_data = report.to_vec();
            match action.as_str() {
                "down" => {
                    tx.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: down_data })
                        .map_err(|e| e.to_string())?;
                }
                "up" => {
                    tx.send(ScrcpyControlMsg::UhidInput {
                        id: HID_ID_KEYBOARD,
                        data: vec![0u8; 8],
                    })
                    .map_err(|e| e.to_string())?;
                }
                _ => {
                    tx.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: down_data })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    tx2.send(ScrcpyControlMsg::UhidInput {
                        id: HID_ID_KEYBOARD,
                        data: vec![0u8; 8],
                    })
                    .map_err(|e| e.to_string())?;
                }
            }
            Ok(serde_json::Value::Null)
        }
        "hid_mouse" => {
            // args: { device, buttons: u8, dx: i8, dy: i8, wheel: i8, hscroll: i8 }
            // buttons: bit0=left bit1=right bit2=middle
            // dx/dy: relative movement -127..127
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let buttons = args["buttons"].as_u64().unwrap_or(0) as u8;
            let dx = args["dx"].as_i64().unwrap_or(0).clamp(-127, 127) as i8;
            let dy = args["dy"].as_i64().unwrap_or(0).clamp(-127, 127) as i8;
            let wheel = args["wheel"].as_i64().unwrap_or(0).clamp(-127, 127) as i8;
            let hscroll = args["hscroll"].as_i64().unwrap_or(0).clamp(-127, 127) as i8;
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            let (tx, _, _) = get_control_tx(&state, &device)?;
            use crate::scrcpy::constant::HID_ID_MOUSE;
            let report = vec![buttons, dx as u8, dy as u8, wheel as u8, hscroll as u8];
            tx.send(ScrcpyControlMsg::UhidInput { id: HID_ID_MOUSE, data: report })
                .map_err(|e| e.to_string())?;
            Ok(serde_json::Value::Null)
        }
        "screencap_device" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let bytes = screencap_device(device, None).await?;
            Ok(serde_json::Value::Array(
                bytes
                    .into_iter()
                    .map(|b| serde_json::Value::Number(b.into()))
                    .collect(),
            ))
        }
        "adb_shell" => {
            let device = args
                .get("device")
                .and_then(|v| v.as_str())
                .ok_or("adb_shell: missing 'device'")?
                .to_string();
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or("adb_shell: missing 'command'")?
                .to_string();
            let result = adb_shell(device, command, None).await;
            Ok(result)
        }
        "set_clipboard" => {
            let device = args["device"].as_str().ok_or("Missing device")?.to_string();
            let text = args["text"].as_str().ok_or("Missing text")?.to_string();
            ensure_control(&app, &device).await?;
            let state = app.state::<ControlState>();
            let (tx, _, _) = get_control_tx(&state, &device)?;
            tx.send(ScrcpyControlMsg::SetClipboard {
                sequence: 0,
                paste: false,
                text,
            }).map_err(|e| e.to_string())?;
            Ok(serde_json::Value::Null)
        }
        other => Err(format!("Unknown command: {}", other)),
    }
}

/// Check if Python 3 is available. Returns version string or error.
#[tauri::command]
pub async fn check_python() -> Result<String, String> {
    for bin in &["python3", "python"] {
        if let Ok(o) = create_command(bin).arg("--version").output().await {
            if o.status.success() {
                return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
            }
        }
    }
    Err("Python not found. Please install Python 3.9+.".to_string())
}

/// List .py files in the scripts directory, recursing into subdirectories.
/// Skips lib/, __pycache__, and hidden directories.
/// Returns paths relative to scripts_dir, e.g. "test/test_basic.py".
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
            if dir_name == "lib" || dir_name.starts_with('.') || dir_name == "__pycache__" {
                continue;
            }
            collect_scripts(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("py") {
            if let Ok(rel) = path.strip_prefix(root) {
                if let Some(s) = rel.to_str() {
                    out.push(s.replace('\\', "/"));
                }
            }
        }
    }
}

/// Launch a Python script, passing device serials and RPC port.
/// Returns a script_id (= script filename stem).
#[tauri::command]
pub async fn run_script(
    window: Window,
    script_state: State<'_, ScriptState>,
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
    python_path: Option<String>,
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    let python_bin = python_path.as_deref().unwrap_or("python3");
    let devices_arg = devices.join(",");

    // Get or start the RPC server
    let (rpc_port, just_started) = {
        let mut port_lock = script_state.rpc_port.lock().unwrap();
        if port_lock.is_none() {
            let port = find_free_port()?;
            *port_lock = Some(port);
            let app_clone = app_handle.clone();
            tokio::spawn(async move {
                start_rpc_server(port, app_clone).await;
            });
            (port, true)
        } else {
            (port_lock.unwrap(), false)
        }
    };

    // Give the RPC server a moment to bind on first start
    if just_started {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let script_id = std::path::Path::new(&script_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("script")
        .to_string();

    let device_api_path = std::path::Path::new(&scripts_dir).join("device_api.py");

    let mut child = create_command(python_bin)
        .arg("-u") // unbuffered stdout
        .arg(&script_path)
        .arg("--devices").arg(&devices_arg)
        .arg("--rpc-port").arg(rpc_port.to_string())
        .arg("--device-api").arg(&device_api_path)
        .current_dir(&scripts_dir)
        .env("PYTHONPATH", &scripts_dir)  // allow 'from lib.xxx import ...' from any subdirectory
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start Python: {}", e))?;

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let script_id_clone = script_id.clone();
    let window_clone = window.clone();

    // Stream stdout
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = window_clone.emit("script-log", serde_json::json!({ "id": script_id_clone, "line": line, "stream": "stdout" }));
        }
    });

    // Stream stderr
    let script_id_clone2 = script_id.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = window.emit("script-log", serde_json::json!({ "id": script_id_clone2, "line": line, "stream": "stderr" }));
        }
    });

    script_state.processes.lock().unwrap().insert(script_id.clone(), child);

    // When Python exits (normally or killed), clean up headless scrcpy processes
    // and control sockets for all devices this script was using.
    {
        let app_clone = app_handle.clone();
        let script_id_mon = script_id.clone();
        let devices_mon = devices.clone();
        tokio::spawn(async move {
            // Wait for the Python process to exit
            loop {
                {
                    let script_state = app_clone.state::<ScriptState>();
                    let mut procs = script_state.processes.lock().unwrap();
                    if let Some(child) = procs.get_mut(&script_id_mon) {
                        if let Ok(Some(_)) = child.try_wait() {
                            procs.remove(&script_id_mon);
                            break;
                        }
                    } else {
                        break; // already removed by stop_script
                    }
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // Clean up each device's headless scrcpy + socket
            let scrcpy_state = app_clone.state::<ScrcpyState>();
            let control_state = app_clone.state::<ControlState>();
            for device in &devices_mon {
                control_state.sockets.lock().unwrap().remove(device);
                let headless_key = format!("__headless__{}", device);
                let child = scrcpy_state.processes.lock().unwrap().remove(&headless_key);
                if let Some(mut c) = child {
                    let _ = c.kill().await;
                    let _ = c.wait().await; // ensure full exit before next run can start
                }
                // Restore suspended mirror if there was one
                let config_key = format!("__config__{}", device);
                let suspended = scrcpy_state.suspended.lock().unwrap().remove(&config_key);
                if let Some(cfg_json) = suspended {
                    let _ = app_clone.emit("restore-mirror", cfg_json);
                }
            }
        });
    }

    Ok(script_id)
}

/// Stop a running script by script_id.
#[tauri::command]
pub async fn stop_script(
    script_state: State<'_, ScriptState>,
    script_id: String,
) -> Result<(), String> {
    let mut child = {
        script_state.processes.lock().unwrap().remove(&script_id)
    };
    if let Some(ref mut c) = child {
        c.kill().await.map_err(|e| e.to_string())?;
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

