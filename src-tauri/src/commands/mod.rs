use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::process::Command as TokioCommand;

use crate::domain::binary::BinaryResolver;

pub(crate) mod adb;
pub(crate) mod api_key;
pub(crate) mod setup;
pub(crate) mod mirror;
pub(crate) mod input;
pub(crate) mod script;
// PR-18: shared wire structs for every migrated `#[tauri::command]`'s
// Ok branch. Err = AppError. See src-tauri/src/error.rs and the
// module docstring.
pub(crate) mod wire;

pub use adb::*;
pub use api_key::*;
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
///
/// # E2E shim
///
/// If **both** `METABOOK_E2E=1` and `METABOOK_E2E_BIN_DIR=<dir>` are
/// set at process start, this function first looks for `<dir>/<name>[.exe]`
/// and — if that file exists — returns its path, short-circuiting the
/// resolver's usual 5-tier fallback. This is the sole seam through
/// which the e2e harness redirects `adb` and `scrcpy` invocations to
/// argv-driven fake binaries (see `e2e/fake-bins/`). Every other
/// production call path is untouched.
///
/// The guard is deliberately two independent env vars — a release
/// binary launched by a user cannot accidentally take this branch
/// without both being set together. See `docs/adr/ADR-010`.
pub(crate) fn get_binary_path(binary_name: &str, custom_folder: Option<String>) -> String {
    if std::env::var_os("METABOOK_E2E").is_some() {
        if let Some(dir) = std::env::var_os("METABOOK_E2E_BIN_DIR") {
            let exe_ext = std::env::consts::EXE_EXTENSION;
            let file_name = if exe_ext.is_empty() {
                binary_name.to_string()
            } else {
                format!("{binary_name}.{exe_ext}")
            };
            let candidate = PathBuf::from(dir).join(file_name);
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    resolver().resolve(binary_name, custom_folder.as_deref())
}

// F5: `CREATE_NO_WINDOW` now lives in `domain/process_guard.rs`. The
// command layer reuses `process_guard::configure` so spawn policy has
// a single source of truth (was duplicated here and in domain/adb.rs).

pub(crate) fn create_command<S: AsRef<std::ffi::OsStr>>(program: S) -> TokioCommand {
    let mut cmd = TokioCommand::new(program);
    crate::domain::process_guard::configure(&mut cmd);
    cmd
}

// PR-14c introduced `create_std_command` as a sync sibling of
// `create_command`, used by Rhai bindings (`bindings/device.rs`,
// `util.rs::resolve_coord`) that spawn adb from `spawn_blocking`
// contexts on Windows. PR-11a routed all three of those sites
// through `AdbBridge::shell_output` (async), so the sync helper had
// no remaining callers and was deleted here. If a future Rhai
// binding truly needs a sync spawn, resurrect from git history —
// don't reinvent, and prefer async-through-`Handle::current().block_on`
// where possible.
