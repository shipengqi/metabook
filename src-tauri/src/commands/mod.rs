use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::process::Command as TokioCommand;

pub(crate) mod adb;
pub(crate) mod setup;
pub(crate) mod mirror;
pub(crate) mod input;
pub(crate) mod script;

pub use adb::*;
pub use setup::*;
pub use mirror::*;
pub use input::*;
pub use script::*;

static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

// Cache resolved binary paths keyed by binary name. Only populated when
// custom_folder is None/empty (custom folders may change at runtime).
static BINARY_PATH_CACHE: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();

fn binary_cache() -> &'static parking_lot::Mutex<std::collections::HashMap<String, String>> {
    BINARY_PATH_CACHE.get_or_init(|| parking_lot::Mutex::new(std::collections::HashMap::new()))
}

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

#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

pub(crate) fn get_binary_path(binary_name: &str, custom_folder: Option<String>) -> String {
    let has_custom = matches!(&custom_folder, Some(f) if !f.trim().is_empty());

    // Fast path: cached resolution (only when no custom_folder — that path
    // may change per call, so we don't cache it).
    if !has_custom {
        if let Some(cached) = binary_cache().lock().get(binary_name) {
            return cached.clone();
        }
    }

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
            let s = bundled.to_string_lossy().to_string();
            if !has_custom { binary_cache().lock().insert(binary_name.to_string(), s.clone()); }
            return s;
        }
    }

    // 3. Check local scrcpy-bin folder (relative to executable for portable/production)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
             let local_bin = exe_dir.join("scrcpy-bin").join(&binary_filename);
             if local_bin.exists() && local_bin.is_file() {
                 let s = local_bin.to_string_lossy().to_string();
                 if !has_custom { binary_cache().lock().insert(binary_name.to_string(), s.clone()); }
                 return s;
             }
        }
    }

    // 4. Fallback to current working directory scrcpy-bin
    if let Ok(current_dir) = std::env::current_dir() {
        let local_bin = current_dir.join("scrcpy-bin").join(&binary_filename);
        if local_bin.exists() && local_bin.is_file() {
            let s = local_bin.to_string_lossy().to_string();
            if !has_custom { binary_cache().lock().insert(binary_name.to_string(), s.clone()); }
            return s;
        }
    }

    // 5. Return simple name to rely on system PATH.
    // NOTE: intentionally NOT cached — user may install the binary later in this session.
    binary_name.to_string()
}

#[cfg(target_os = "windows")]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x08000000;

pub(crate) fn create_command<S: AsRef<std::ffi::OsStr>>(program: S) -> TokioCommand {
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
