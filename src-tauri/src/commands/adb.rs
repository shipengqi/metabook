use tauri::{Window, Emitter};
use std::process::Stdio;
use serde_json::json;
use tokio::net::TcpStream;
use tokio::process::Command as TokioCommand;
use tokio::time::{timeout, Duration};
use super::{get_binary_path, create_command};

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

/// Spawn a long-running task that subscribes to `adb host:track-devices`.
///
/// Whenever adb reports a device list change (plug / unplug / auth / offline),
/// emits a `device-list-changed` event. The frontend re-invokes `get_devices`
/// on each event, so this task doesn't need to parse the ADB payload itself
/// — it only reads the framed messages to know that "something happened".
///
/// Runs in the background for the app's lifetime. Reconnects with a 2s
/// backoff if the ADB server is down or the socket drops.
///
/// Respects `ANDROID_ADB_SERVER_PORT` (matches `adb` CLI behaviour).
pub fn spawn_adb_device_tracker(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let port: u16 = std::env::var("ANDROID_ADB_SERVER_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5037);

        loop {
            // Connect to adb server
            let stream = TcpStream::connect(("127.0.0.1", port)).await;
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            };

            // Send: [4-hex-length]"host:track-devices"
            const REQ: &str = "host:track-devices";
            let hdr = format!("{:04x}{}", REQ.len(), REQ);
            if stream.write_all(hdr.as_bytes()).await.is_err() {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }

            // Read 4-byte status (OKAY / FAIL)
            let mut status = [0u8; 4];
            if stream.read_exact(&mut status).await.is_err() {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            if &status != b"OKAY" {
                // Server rejected the request; wait and retry.
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }

            // Now read framed payloads: [4-hex-length][payload].
            // We don't care about the payload — just its arrival tells us
            // the device list may have changed.
            loop {
                let mut len_buf = [0u8; 4];
                if stream.read_exact(&mut len_buf).await.is_err() {
                    break; // connection dropped → reconnect
                }
                let len = match std::str::from_utf8(&len_buf)
                    .ok()
                    .and_then(|s| u32::from_str_radix(s, 16).ok())
                {
                    Some(n) => n as usize,
                    None => break, // malformed length → reconnect
                };
                // Drain and discard the payload
                let mut payload = vec![0u8; len];
                if len > 0 && stream.read_exact(&mut payload).await.is_err() {
                    break;
                }
                let _ = app.emit("device-list-changed", ());
            }

            // Fell out of read loop → reconnect after brief backoff
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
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
            .creation_flags(super::CREATE_NO_WINDOW)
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

    // Detect and undo legacy `adb shell` CRLF corruption if present.
    //
    // Older adb on Windows opened stdout in text mode, converting every
    // \n (0x0A) into \r\n (0x0D 0x0A). This mangles PNG binary data — and
    // critically, applying an unconditional `\r\n → \n` strip is wrong,
    // because the PNG magic itself contains 0D 0A:
    //   valid PNG magic:  89 50 4E 47 0D 0A 1A 0A
    //   post-CRLF magic:  89 50 4E 47 0D 0D 0A 1A 0D 0A
    //
    // We use the magic bytes 4-6 as a probe:
    //   * modern `adb exec-out` (Platform Tools ≥ r23):
    //       bytes[4..8] == 0D 0A 1A 0A  → pass through, no strip.
    //   * legacy CRLF-corrupted stream:
    //       bytes[4..7] == 0D 0D 0A     → apply `\r\n → \n` reversal.
    let bytes = output.stdout;

    let bytes: Vec<u8> = if bytes.len() >= 8
        && &bytes[0..4] == b"\x89PNG"
        && bytes[4] == 0x0D && bytes[5] == 0x0D && bytes[6] == 0x0A
    {
        // Legacy CRLF-corrupted stream — strip every \r that precedes a \n.
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if i + 1 < bytes.len() && bytes[i] == b'\r' && bytes[i + 1] == b'\n' {
                i += 1; // skip \r; \n copied next iter
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        out
    } else {
        // Modern adb — bytes are already binary-clean.
        bytes
    };

    if bytes.len() < 100 {
        return Err(format!("screencap returned too few bytes ({}); device may be locked", bytes.len()));
    }

    Ok(bytes)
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

