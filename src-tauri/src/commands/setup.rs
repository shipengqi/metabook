use super::{get_binary_path, create_command};
use super::wire::{DriverEntry, RenderDriversOk, ScrcpyOptionsOk};
use crate::error::{AppError, AppResult};

#[tauri::command]
pub async fn list_scrcpy_options(
    device: String,
    arg: String,
    custom_path: Option<String>,
) -> AppResult<ScrcpyOptionsOk> {
    let exe_path = get_binary_path("scrcpy", custom_path);

    let mut command = create_command(&exe_path);
    command.arg("-s").arg(&device).arg(&arg);

    // Spawn failure (missing scrcpy binary, permission denied) is
    // now an IPC-layer error rather than an inlined success:false.
    let o = command
        .output()
        .await
        .map_err(|e| AppError::SpawnFailed(e.to_string()))?;

    let out_text = String::from_utf8_lossy(&o.stdout);
    let err_text = String::from_utf8_lossy(&o.stderr); // scrcpy often prints lists to stderr
    let combined = format!("{}{}", out_text, err_text);
    Ok(ScrcpyOptionsOk {
        success: o.status.success(),
        output: combined,
    })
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
pub async fn get_render_drivers(custom_path: Option<String>) -> AppResult<RenderDriversOk> {
    let exe_path = get_binary_path("scrcpy", custom_path);
    let host_os = detect_host_os().to_string();

    // Spawn failure is an IPC error post-PR-18. Note the pre-PR-18
    // behaviour rendered `success:false` inline with an empty
    // driver list; that carrier collapsed into `Err(SpawnFailed(...))`
    // and the frontend's catch synthesises the empty-list fallback.
    let o = create_command(&exe_path)
        .arg("--help")
        .output()
        .await
        .map_err(|e| AppError::SpawnFailed(e.to_string()))?;

    let out_text = String::from_utf8_lossy(&o.stdout);
    let err_text = String::from_utf8_lossy(&o.stderr);
    let combined = format!("{}{}", out_text, err_text);
    let lower = combined.to_lowercase();

    let supports_render_driver = lower.contains("--render-driver");
    if !supports_render_driver {
        return Ok(RenderDriversOk {
            host_os,
            supports_render_driver: false,
            detected_drivers: vec![],
            supported_drivers: vec![],
            diagnostics: "scrcpy does not advertise --render-driver in --help output"
                .to_string(),
        });
    }

    let detected_drivers = detect_render_drivers_from_help(&combined);
    let supported_drivers: Vec<DriverEntry> = detected_drivers
        .iter()
        .filter(|driver| is_driver_allowed_on_os(driver, &host_os))
        .map(|driver| DriverEntry {
            id: driver.clone(),
            label: render_driver_label(driver).to_string(),
        })
        .collect();

    Ok(RenderDriversOk {
        host_os,
        supports_render_driver: true,
        detected_drivers,
        supported_drivers,
        diagnostics: "render drivers parsed from scrcpy --help".to_string(),
    })
}


#[tauri::command]
pub async fn get_videos_dir(app_handle: tauri::AppHandle) -> AppResult<String> {
    use tauri::Manager;
    let dir = app_handle
        .path()
        .video_dir()
        .map_err(|e| AppError::PathResolve(format!("video_dir: {}", e)))?;
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn save_report(
    app_handle: tauri::AppHandle,
    content: String,
    name: String,
) -> AppResult<String> {
    use std::fs;
    use tauri::Manager;

    let downloads = app_handle
        .path()
        .download_dir()
        .map_err(|e| AppError::PathResolve(format!("download_dir: {}", e)))?;

    let path = downloads.join(&name);
    // `?` uses `From<io::Error>` → AppError::Io.
    fs::write(&path, content)?;

    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn get_scrcpy_bin_dir() -> AppResult<String> {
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

