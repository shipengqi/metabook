use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::process::Command as TokioCommand;

use crate::domain::binary::BinaryResolver;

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

/// Process-wide binary resolver. Initialised lazily on first access;
/// `init_resource_dir` re-initialises it once with the Tauri-resolved
/// resource path so that bundled-binary lookups work.
///
/// Kept as a `OnceLock<BinaryResolver>` for API compatibility with
/// the pre-PR-8 `RESOURCE_DIR`/`BINARY_PATH_CACHE` pair — every
/// existing call to `get_binary_path(...)` still routes through here.
/// Migrating individual commands to accept a `&BinaryResolver`
/// parameter is a follow-up when they get their proper domain layer.
static RESOLVER: OnceLock<BinaryResolver> = OnceLock::new();

fn resolver() -> &'static BinaryResolver {
    // Fallback path: `init_resource_dir` was never called (e.g. dev
    // startup that errored out of the setup hook). Build a resolver
    // with no resource dir so the 5-tier fallback still works.
    RESOLVER.get_or_init(|| BinaryResolver::new(None))
}

/// Called once by Tauri's setup hook with the resolved resource dir.
/// Idempotent — subsequent calls are ignored (`OnceLock::set` returns
/// `Err`). Callers must not depend on later re-inits.
pub fn init_resource_dir(path: PathBuf) {
    let _ = RESOLVER.set(BinaryResolver::new(Some(path)));
}

#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

/// Legacy binary-lookup shim. Delegates to the process-wide
/// {@link BinaryResolver}. Kept `pub(crate)` so existing call sites
/// under `commands/*` compile unchanged.
pub(crate) fn get_binary_path(binary_name: &str, custom_folder: Option<String>) -> String {
    resolver().resolve(binary_name, custom_folder.as_deref())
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

/// Sibling of {@link create_command} that returns a **synchronous**
/// `std::process::Command`. Sets `CREATE_NO_WINDOW` on Windows so
/// blocking-context callers (Rhai script bindings inside
/// `tokio::task::spawn_blocking`) don't flash a console window.
///
/// PR-14c: introduced to close the CREATE_NO_WINDOW hazard in
/// `domain/scripts/bindings/device.rs` (start_app + shell) and
/// `domain/scripts/util.rs::resolve_coord`, all of which previously
/// used bare `std::process::Command::new`.
pub(crate) fn create_std_command<S: AsRef<std::ffi::OsStr>>(
    program: S,
) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
