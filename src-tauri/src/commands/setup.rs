use tauri::{Window, Emitter};
use std::path::Path;
use serde_json::json;
use flate2::read::GzDecoder;
use tar::Archive;
use super::{get_binary_path, create_command};
use super::wire::{DriverEntry, RenderDriversOk, ScrcpyOptionsOk, UpdateCheckOk};
use crate::domain::scrcpy_installer::{
    compare_versions, fetch_latest_tag, platform_tags,
};
use crate::error::{AppError, AppResult};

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
pub async fn download_scrcpy(window: Window) -> AppResult<()> {
    use std::io::Write;

    // Platform-specific archive naming. `platform_tags()` still
    // returns `Result<_, String>` at the domain layer; route into
    // `AppError::InvalidConfig` because the failure mode is
    // "unrecognised OS/arch".
    let tags = platform_tags().map_err(AppError::InvalidConfig)?;
    let os_tag = tags.os_tag;
    let arch_tag = tags.arch_tag;
    let extension = tags.extension;

    window.emit("scrcpy-log", format!("[SYSTEM] Detecting platform: {} ({})", os_tag, arch_tag)).unwrap();
    window.emit("scrcpy-status", json!({ "type": "downloading", "success": true, "message": format!("Fetching latest {} release...", arch_tag) })).unwrap();

    // `?` uses `From<reqwest::Error> for AppError` (→ Network).
    let client = reqwest::Client::builder()
        .user_agent("metabook-Downloader")
        .build()?;

    let tag_version = fetch_latest_tag().await.map_err(|e| {
        AppError::Network(format!("Could not find {} binary. ({})", arch_tag, e))
    })?;
    let tag = format!("v{}", tag_version);
    let filename = format!("scrcpy-{}-{}{}", arch_tag, tag, extension);
    let download_url = format!(
        "https://github.com/Genymobile/scrcpy/releases/download/{}/{}",
        tag, filename,
    );

    window.emit("scrcpy-log", format!("[SYSTEM] Resolved latest tag: {}", tag)).unwrap();
    window.emit("scrcpy-log", format!("[SYSTEM] Found asset: {}", filename)).unwrap();

    let current_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    let temp_archive_path = current_dir.join(format!("scrcpy_temp{}", extension));
    let extract_path = current_dir.join("scrcpy-bin");

    {
        // All three bubbles below use `?` — io::Error → AppError::Io,
        // reqwest::Error → AppError::Network. The old "Failed to X:"
        // context strings are gone; the frontend can now discriminate
        // on `kind` and localise its own message.
        let mut file = std::fs::File::create(&temp_archive_path)?;
        let mut download_resp = client.get(&download_url).send().await?;
        let total_size = download_resp.content_length().unwrap_or(0);

        window
            .emit(
                "scrcpy-log",
                format!("[SYSTEM] Downloading: {} MB", total_size / 1024 / 1024),
            )
            .unwrap();

        let mut downloaded: u64 = 0;
        while let Some(chunk) = download_resp.chunk().await? {
            file.write_all(&chunk)?;
            downloaded += chunk.len() as u64;
            if let Some(percent) = (downloaded * 100).checked_div(total_size) {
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
    std::fs::create_dir_all(&temp_extract_dir)?;

    if extension == ".zip" {
        window.emit("scrcpy-log", "[SYSTEM] Decompressing ZIP archive...").unwrap();
        // `?` → From<zip::result::ZipError> for AppError → AppError::Io.
        let file = std::fs::File::open(&temp_archive_path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        archive.extract(&temp_extract_dir)?;
    } else {
        window.emit("scrcpy-log", "[SYSTEM] Decompressing TAR.GZ archive...").unwrap();
        let file = std::fs::File::open(&temp_archive_path)?;
        let tar = GzDecoder::new(file);
        let mut archive = Archive::new(tar);
        archive.unpack(&temp_extract_dir)?;
    }

    // Verify entries and move to scrcpy-bin
    let mut entries = std::fs::read_dir(&temp_extract_dir)?;
    if let Some(entry) = entries.next() {
        let entry = entry?;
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

pub fn get_local_scrcpy_version(custom_path: Option<String>) -> Option<String> {
    let exe_path = get_binary_path("scrcpy", custom_path);
    let mut cmd = std::process::Command::new(&exe_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(super::CREATE_NO_WINDOW);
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

#[tauri::command]
pub async fn check_scrcpy_update(custom_path: Option<String>) -> AppResult<UpdateCheckOk> {
    // E2E short-circuit — the modal update alert overlays the device
    // grid and blocks every clickable in specs. `fake-scrcpy --version`
    // reports `3.4-fake`, which will never match the pinned scrcpy tag,
    // so leaving this path live would pop the alert on every session.
    // See docs/adr/ADR-010-e2e-with-tauri-driver.md for the shim seam.
    if std::env::var_os("METABOOK_E2E").is_some() {
        return Ok(UpdateCheckOk {
            update_available: false,
            local_version: None,
            latest_version: None,
            message: None,
        });
    }

    // Two "not really an error" branches survive as `Ok(UpdateCheckOk{ update_available: false, message: Some(...) })`:
    //   - local scrcpy not installed
    //   - the version-check API couldn't be reached
    // These are informational to the UI (they populate the "check again later" banner),
    // not IPC-layer failures. Genuine IPC-side errors are absent here — the command
    // is `Ok` on every branch it can reach.
    let local_version = match get_local_scrcpy_version(custom_path.clone()) {
        Some(v) => v,
        None => {
            return Ok(UpdateCheckOk {
                update_available: false,
                local_version: None,
                latest_version: None,
                message: Some("Scrcpy not installed or not working".to_string()),
            });
        }
    };

    // Uses the same `fetch_latest_tag` probe as `download_scrcpy` —
    // see `domain::scrcpy_installer` for the API + redirect fallback.
    let latest_version = match fetch_latest_tag().await {
        Ok(v) => v,
        Err(e) => {
            return Ok(UpdateCheckOk {
                update_available: false,
                local_version: Some(local_version),
                latest_version: None,
                message: Some(format!("Could not fetch latest release: {}", e)),
            });
        }
    };

    let update_available = compare_versions(&local_version, &latest_version);
    Ok(UpdateCheckOk {
        update_available,
        local_version: Some(local_version),
        latest_version: Some(latest_version),
        message: None,
    })
}

