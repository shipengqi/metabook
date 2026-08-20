use tauri::{Window, Emitter};
use std::path::Path;
use serde_json::json;
use tokio::net::TcpStream;
use tokio::process::Command as TokioCommand;
use tokio::time::Duration;
use super::{get_binary_path, create_command};
// PR-11: `AdbClient` was renamed to `SystemAdb` (production adapter
// for the `AdbBridge` trait). `fanout` is now a free function
// generic over `AdbBridge + Clone`, not an inherent method.
// PR-11b: import the trait too so `SystemAdb` values in this module
// can call trait methods (`.push`, `.install_apk`, `.shell_output`,
// `.disconnect`, `.connect`, `.pair`, `.screencap_png`, `.kill_server`).
use crate::domain::adb::{fanout, AdbBridge, SystemAdb};
// Re-exported: the domain `BatchResult` is the frontend contract type
// (serialised into the `batch_*` command return values). Keeping the
// name unchanged means `lib.rs::invoke_handler![]` doesn't move.
pub use crate::domain::adb::BatchResult;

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

// PR-11B-LINT-EXEMPT-BEGIN: `adb devices` returns a stdout listing
// that would require a bespoke `AdbBridge::list_devices` trait method
// with no second consumer — hypothetical seam per ADR-002. Stay raw
// until a second consumer materialises.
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

// PR-11B-LINT-EXEMPT-END

// PR-11B-LINT-EXEMPT-BEGIN: `adb mdns services` — same rationale as
// `get_devices` above.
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
// PR-11B-LINT-EXEMPT-END

#[tauri::command]
pub async fn adb_disconnect(ip: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    // PR-11b: routes through `AdbBridge::disconnect` — see ADR-008.
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let output = adb.disconnect(&ip).await.map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(json!({ "success": true, "message": stdout }))
}

#[tauri::command]
pub async fn adb_connect(window: Window, ip: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    // PR-11b: routes through `AdbBridge::connect` — the 5s timeout is
    // baked in there. `Ok(None)` = timed out; `Ok(Some(output))` = adb
    // returned before the deadline.
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Attempting wireless connection to {}...", ip));

    match adb.connect(&ip, 5).await {
        Ok(Some(output)) => {
            let out_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();

            // Log everything to terminal for visibility
            if !out_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB] {}", out_text)); }
            if !err_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB ERROR] {}", err_text)); }

            let success = output.status.success() && !out_text.contains("cannot connect") && !out_text.contains("failed");
            Ok(json!({ "success": success, "message": if out_text.is_empty() { err_text } else { out_text } }))
        }
        Ok(None) => {
            let _ = window.emit("scrcpy-log", format!("[SYSTEM] Connection to {} timed out after 5s.", ip));
            Ok(json!({ "success": false, "message": "connection timed out" }))
        }
        Err(e) => Err(format!("Failed to start adb connect: {}", e)),
    }
}

#[tauri::command]
pub async fn adb_pair(window: Window, ip: String, code: String, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    // PR-11b: routes through `AdbBridge::pair`.
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let _ = window.emit("scrcpy-log", format!("[SYSTEM] Pairing with {}...", ip));

    let output = adb.pair(&ip, &code).await.map_err(|e| e.to_string())?;

    let out_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !out_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB] {}", out_text)); }
    if !err_text.is_empty() { let _ = window.emit("scrcpy-log", format!("[ADB ERROR] {}", err_text)); }

    let success = output.status.success() && (out_text.contains("Successfully paired") || err_text.contains("Successfully paired"));

    Ok(json!({ "success": success, "message": if out_text.is_empty() { err_text } else { out_text } }))
}

#[tauri::command]
pub async fn adb_shell(device: String, command: String, custom_path: Option<String>) -> serde_json::Value {
    // PR-11b: routes through `AdbBridge::shell_output`. Behavioural
    // difference from pre-PR-11b: `shell_output` splits `command` on
    // whitespace and passes each token as a separate arg, whereas the
    // old code passed the whole string as one arg. Since `adb shell`
    // re-joins argv into a single shell-string device-side, this is
    // equivalent for typical commands like `getprop ro.product.model`
    // — only exotic quoting differs, and this handler has no live
    // frontend consumer (verified via grep during PR-11b).
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    match adb.shell_output(&device, &command).await {
        Ok(o) => {
            json!({ "success": o.status.success(), "output": String::from_utf8_lossy(&o.stdout).to_string() })
        }
        Err(e) => json!({ "success": false, "message": e.to_string() }),
    }
}

// PR-11B-LINT-EXEMPT-BEGIN: `run_terminal_command` is a user CLI
// passthrough for BOTH `adb` and `scrcpy` — the scrcpy branch can
// never route through `AdbBridge` at all, and the adb branch's argv
// is dynamically assembled from user input. Trait-ifying this would
// require an `AdbBridge::raw_argv(&[&str])` escape hatch that partly
// defeats the trait's purpose. Stay raw.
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
// PR-11B-LINT-EXEMPT-END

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
    // PR-11b: routes through `AdbBridge::push`. Returns `BatchResult`
    // internally; we map back to the legacy `{ success, message }`
    // JSON shape with the hard-coded messages the frontend already
    // logs (see `useScrcpyConfig.ts:197`).
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let r = adb.push(&device, Path::new(&file_path), "/sdcard/Download/").await;
    if r.success {
        json!({ "success": true, "message": "File pushed to Downloads" })
    } else {
        // `r.error` holds stderr or spawn-level message. Prefer it over
        // a generic "Transfer failed" so debug logs are informative;
        // fallback to the legacy string when adb was somehow silent.
        let msg = r.error.unwrap_or_else(|| "Transfer failed".to_string());
        json!({ "success": false, "message": msg })
    }
}

#[tauri::command]
pub async fn install_apk(device: String, file_path: String, custom_path: Option<String>) -> serde_json::Value {
    // PR-11b: routes through `AdbBridge::install_apk`. Behavioural
    // drift accepted here (documented in ADR-008 §Amendment PR-11b):
    // the success message was previously adb stdout (`"Success"`);
    // now it's the hard-coded `"Installed"`, mirroring `push_file`'s
    // pattern of legacy hard-coded success strings. Frontend logs
    // `[ADB] Installed` on the UI console; the user's install
    // workflow is otherwise identical.
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let r = adb.install_apk(&device, Path::new(&file_path)).await;
    if r.success {
        json!({ "success": true, "message": "Installed" })
    } else {
        let msg = r.error.unwrap_or_else(|| "Install failed".to_string());
        json!({ "success": false, "message": msg })
    }
}

#[tauri::command]
pub async fn kill_adb(window: Window, custom_path: Option<String>) -> Result<serde_json::Value, String> {
    // PR-11b: the adb portion (`adb kill-server`) goes through the
    // bridge; the OS-level fallback (`taskkill.exe` / `pkill`) is NOT
    // an adb operation and stays raw. The block below is exempted
    // from the reverse-dep lint via a sentinel comment.
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    let _ = window.emit("scrcpy-log", "[SYSTEM] Terminating ADB stack...".to_string());
    let _ = adb.kill_server().await.map_err(|e| e.to_string())?;

    // PR-11B-LINT-EXEMPT-BEGIN: taskkill/pkill are OS-level fallbacks,
    // not adb operations — they can't route through `AdbBridge`.
    #[cfg(target_os = "windows")]
    {
        let _ = TokioCommand::new("taskkill")
            .args(["/F", "/IM", "adb.exe", "/T"])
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
    // PR-11B-LINT-EXEMPT-END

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
            json!({ "valid": (200..300).contains(&status), "status": status, "message": body })
        }
        Err(e) => json!({ "valid": false, "status": 0, "message": e.to_string() }),
    }
}

// ─── Batch / Multi-device commands ───────────────────────────────────────────
//
// PR-10: the three `_inner` twins (push_file_inner / install_apk_inner /
// adb_command_inner) that previously duplicated push, install, and shell
// argv-building have been removed. All three batch commands now route
// through `fanout(&SystemAdb, ...)` (PR-11: `AdbClient::fanout` was
// pulled to a free function generic over `AdbBridge`; see ADR-008) —
// the domain layer owns the argv, timeout, and error mapping.
//
// The frontend-facing `BatchResult` shape is unchanged: it is now
// re-exported from `crate::domain::adb::BatchResult` at the top of this
// file. The JSON `{ device, success, error }` produced by
// `#[tauri::command] batch_*` is byte-identical to pre-PR-10.

/// Returns raw PNG bytes for a device screenshot.
///
/// PR-11b: this used to inline ~60 lines duplicating the 10s timeout,
/// non-zero-exit stderr surfacing, and legacy Windows CRLF-corruption
/// reversal that already live in `SystemAdb::screencap_png` (moved to
/// `domain/adb.rs` by PR-9). This command is now a one-line delegate.
#[tauri::command]
pub async fn screencap_device(device: String, custom_path: Option<String>) -> Result<Vec<u8>, String> {
    let adb = SystemAdb::new(get_binary_path("adb", custom_path));
    adb.screencap_png(&device).await
}

/// Push a file to multiple devices concurrently.
#[tauri::command]
pub async fn batch_push_file(
    devices: Vec<String>,
    file_path: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    // PR-11: `AdbClient` → `SystemAdb`; `fanout` is now a free fn.
    let client = SystemAdb::new(get_binary_path("adb", custom_path));
    let file_path: std::sync::Arc<str> = file_path.into();
    Ok(fanout(&client, devices, move |client, device| {
        let file_path = file_path.clone();
        async move {
            client
                .push(&device, Path::new(&*file_path), "/sdcard/Download/")
                .await
        }
    })
    .await)
}

/// Install an APK on multiple devices concurrently.
#[tauri::command]
pub async fn batch_install_apk(
    devices: Vec<String>,
    file_path: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    let client = SystemAdb::new(get_binary_path("adb", custom_path));
    let file_path: std::sync::Arc<str> = file_path.into();
    Ok(fanout(&client, devices, move |client, device| {
        let file_path = file_path.clone();
        async move { client.install_apk(&device, Path::new(&*file_path)).await }
    })
    .await)
}

/// Run an adb shell command on multiple devices concurrently.
#[tauri::command]
pub async fn batch_adb_command(
    devices: Vec<String>,
    cmd: String,
    custom_path: Option<String>,
) -> Result<Vec<BatchResult>, String> {
    let client = SystemAdb::new(get_binary_path("adb", custom_path));
    let cmd: std::sync::Arc<str> = cmd.into();
    Ok(fanout(&client, devices, move |client, device| {
        let cmd = cmd.clone();
        async move { client.shell(&device, &cmd).await }
    })
    .await)
}

