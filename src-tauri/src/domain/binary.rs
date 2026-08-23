//! `BinaryResolver` — locate the `adb` / `scrcpy` / `app_process`
//! executables at runtime.
//!
//! # Why this module exists
//!
//! Before PR-8 this logic lived as three interlocking pieces in
//! `commands/mod.rs`:
//!
//! - A 126-line `get_binary_path()` function with a 5-tier fallback
//!   (custom folder → bundled resource → exe dir → cwd → system PATH).
//! - A `RESOURCE_DIR: OnceLock<PathBuf>` global set by Tauri's setup
//!   hook after `path().resource_dir()` returns.
//! - A `BINARY_PATH_CACHE: OnceLock<Mutex<HashMap>>` that memoised
//!   resolutions *only when no custom folder was given* (because
//!   custom folders can change mid-session, so their resolutions
//!   must not be cached).
//!
//! The 5-tier fallback was duplicated across the four `if bundled.exists()
//! ...` branches purely to conditionally write to the cache — the
//! "don't cache when custom is set" invariant was scattered.
//!
//! # What this module owns
//!
//! Everything above, behind a small interface:
//!
//! ```ignore
//! let resolver = BinaryResolver::new(app_resource_dir);
//! let adb = resolver.resolve("adb", None);              // consults cache
//! let adb = resolver.resolve("adb", Some(user_path));   // bypasses cache
//! ```
//!
//! The Windows `\\?\` extended-path prefix stripping happens once at
//! construction; the "don't cache with custom folder" invariant lives
//! in one place; the 5-tier fallback is a single ordered walk.
//!
//! # Dependency classification
//!
//! In-process. Every check is a `Path::exists()` and every write is
//! into an in-memory `HashMap`. Tests use `tempfile::TempDir` to
//! stage fixture directory trees — no adapter port needed.
//!
//! # Threading
//!
//! `BinaryResolver` is `Send + Sync`. The cache uses
//! `parking_lot::Mutex` (same as before) — short critical sections,
//! no `.await` while holding.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

/// Locator for external binaries bundled with (or installed alongside)
/// Metabook. Cheap to `Arc<T>` around the app.
pub struct BinaryResolver {
    /// Where Tauri resolved `app.path().resource_dir()`. `None` if the
    /// resource dir wasn't accessible at startup (dev mode / early
    /// setup failure). Stripped of the Windows `\\?\` prefix on
    /// construction — POSIX-style CRT `stat()` calls (used by scrcpy)
    /// do not recognise the extended-length form.
    resource_dir: Option<PathBuf>,
    /// Path memoisation, keyed by binary name. Populated only when
    /// the caller passed `custom: None` — custom folders may change
    /// per call, so their resolutions must not be cached.
    cache: Mutex<HashMap<String, String>>,
}

impl BinaryResolver {
    /// Construct a resolver. `resource_dir` should be the value
    /// returned by `app.path().resource_dir()` at Tauri startup.
    pub fn new(resource_dir: Option<PathBuf>) -> Self {
        let resource_dir = resource_dir.map(strip_windows_extended_prefix);
        Self {
            resource_dir,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Resolve `binary_name` to a path (or bare name for `PATH`
    /// fallback).
    ///
    /// # Resolution order
    ///
    /// 1. `custom` folder, if provided and non-empty.
    /// 2. `<resource_dir>/scrcpy-bin/<name>[.exe]`.
    /// 3. `<current_exe_dir>/scrcpy-bin/<name>[.exe]`.
    /// 4. `<current_dir>/scrcpy-bin/<name>[.exe]`.
    /// 5. Bare `binary_name` — relies on system `PATH` at spawn time.
    ///
    /// Steps 2–4 populate the cache; step 1 bypasses it entirely, and
    /// step 5 deliberately does not cache (the user may install the
    /// missing binary mid-session and expect a rescan).
    pub fn resolve(&self, binary_name: &str, custom: Option<&str>) -> String {
        let has_custom = matches!(custom, Some(c) if !c.trim().is_empty());

        if !has_custom {
            // Clone the value out and drop the guard at `;`. Writing
            // this as `if let Some(_) = self.cache.lock().get(...)` is
            // a footgun — Rust's temporary-lifetime rules keep the
            // MutexGuard alive for the whole if-let block, and later
            // `self.remember(...)` calls `self.cache.lock().insert(...)`
            // again. Today's control flow happens to drop the guard
            // before `remember` runs (the if-let block ends first), but
            // making the scope explicit removes the reader-side burden
            // of proving that. Same bug in `resolve_coord` (fixed) took
            // hours to diagnose.
            let cached = self.cache.lock().get(binary_name).cloned();
            if let Some(cached) = cached {
                return cached;
            }
        }

        let file_name = executable_name(binary_name);

        // 1) explicit user-set folder
        if let Some(folder) = custom {
            if !folder.trim().is_empty() {
                let full_path = Path::new(folder).join(&file_name);
                if is_file(&full_path) {
                    return path_to_string(&full_path);
                }
            }
        }

        // 2) bundled resource dir
        if let Some(dir) = &self.resource_dir {
            let bundled = dir.join("scrcpy-bin").join(&file_name);
            if is_file(&bundled) {
                let s = path_to_string(&bundled);
                self.remember(has_custom, binary_name, &s);
                return s;
            }
        }

        // 3) exe-dir sibling
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                let local_bin = exe_dir.join("scrcpy-bin").join(&file_name);
                if is_file(&local_bin) {
                    let s = path_to_string(&local_bin);
                    self.remember(has_custom, binary_name, &s);
                    return s;
                }
            }
        }

        // 4) cwd sibling
        if let Ok(cwd) = std::env::current_dir() {
            let local_bin = cwd.join("scrcpy-bin").join(&file_name);
            if is_file(&local_bin) {
                let s = path_to_string(&local_bin);
                self.remember(has_custom, binary_name, &s);
                return s;
            }
        }

        // 5) bare name — rely on PATH. NOT cached (see doc above).
        binary_name.to_string()
    }

    fn remember(&self, has_custom: bool, name: &str, path: &str) {
        if !has_custom {
            self.cache.lock().insert(name.to_string(), path.to_string());
        }
    }
}

fn is_file(p: &Path) -> bool {
    p.exists() && p.is_file()
}

fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// Compute the on-disk file name (with `.exe` on Windows) for a
/// binary given by short name.
fn executable_name(binary_name: &str) -> String {
    let exe_ext = std::env::consts::EXE_EXTENSION;
    if exe_ext.is_empty() {
        binary_name.to_string()
    } else {
        format!("{}.{}", binary_name, exe_ext)
    }
}

/// Strip Windows' `\\?\` extended-length path prefix.
///
/// Tauri's `path().resource_dir()` on Windows returns canonicalised
/// paths that start with `\\?\`. POSIX-style C programs (scrcpy uses
/// the MSVC CRT `stat()`) don't recognise that form and report
/// `ENOENT`. Strip once at construction so downstream `Path::exists()`
/// and any spawned subprocess see the plain form.
fn strip_windows_extended_prefix(path: PathBuf) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped.to_string());
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// Create `<root>/scrcpy-bin/<name>[.exe]` and return its path.
    fn make_bundled_binary(root: &Path, name: &str) -> PathBuf {
        let dir = root.join("scrcpy-bin");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(executable_name(name));
        fs::write(&file, b"fake").unwrap();
        file
    }

    /// Poor-man's `tempfile::TempDir` — we don't add a new dep for
    /// one test file. Uses a unique `std::env::temp_dir()` child and
    /// removes it on drop.
    struct Tmp {
        path: PathBuf,
    }
    impl Tmp {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir();
            let pid = std::process::id();
            // Nanoseconds since `SystemTime::now` — good enough for
            // uniqueness in a serialised test run and avoids
            // requiring `fastrand` here.
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = base.join(format!("metabook-test-{tag}-{pid}-{nanos}"));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn falls_back_to_bare_name_when_nothing_exists() {
        let tmp = Tmp::new("bare");
        let resolver = BinaryResolver::new(Some(tmp.path.clone()));
        // No file staged anywhere the resolver looks — expect the
        // caller to rely on system PATH via the bare name.
        assert_eq!(resolver.resolve("nonexistent-xyz", None), "nonexistent-xyz");
    }

    #[test]
    fn resolves_custom_folder_first() {
        let tmp = Tmp::new("custom");
        let custom_dir = tmp.path.join("custom");
        fs::create_dir_all(&custom_dir).unwrap();
        let file = custom_dir.join(executable_name("adb"));
        fs::write(&file, b"fake").unwrap();

        let resolver = BinaryResolver::new(None);
        let got = resolver.resolve("adb", Some(&custom_dir.to_string_lossy()));
        assert_eq!(got, file.to_string_lossy().to_string());
    }

    #[test]
    fn custom_folder_bypasses_cache() {
        // If a previous resolution cached a PATH fallback ("adb"),
        // a subsequent call with a custom folder must NOT return the
        // stale cached value.
        let tmp = Tmp::new("bypass");
        let resolver = BinaryResolver::new(None);

        // First call: nothing staged, gets bare name — NOT cached.
        // (See doc: bare-name fallback is deliberately uncached.)
        assert_eq!(resolver.resolve("adb", None), "adb");

        // Now stage a custom folder result.
        let custom = tmp.path.join("custom");
        fs::create_dir_all(&custom).unwrap();
        let file = custom.join(executable_name("adb"));
        fs::write(&file, b"fake").unwrap();

        let got = resolver.resolve("adb", Some(&custom.to_string_lossy()));
        assert_eq!(got, file.to_string_lossy().to_string());
    }

    #[test]
    fn resolves_bundled_resource_dir() {
        let tmp = Tmp::new("bundled");
        let file = make_bundled_binary(&tmp.path, "adb");
        let resolver = BinaryResolver::new(Some(tmp.path.clone()));
        assert_eq!(
            resolver.resolve("adb", None),
            file.to_string_lossy().to_string()
        );
    }

    #[test]
    fn caches_non_custom_resolutions() {
        let tmp = Tmp::new("cache");
        let file = make_bundled_binary(&tmp.path, "adb");
        let resolver = BinaryResolver::new(Some(tmp.path.clone()));

        // First call: real filesystem walk populates the cache.
        let first = resolver.resolve("adb", None);
        assert_eq!(first, file.to_string_lossy().to_string());

        // Delete the file from disk — a cache miss would now fall
        // through to bare "adb". A cache hit returns the memoised
        // path.
        fs::remove_file(&file).unwrap();
        assert_eq!(resolver.resolve("adb", None), first);
    }

    #[test]
    fn empty_custom_folder_falls_through_to_defaults() {
        // The pre-refactor code treated a non-`None` but empty/
        // whitespace-only string as "no custom folder" — the
        // `.trim().is_empty()` guard. Preserve that.
        let tmp = Tmp::new("empty-custom");
        let file = make_bundled_binary(&tmp.path, "adb");
        let resolver = BinaryResolver::new(Some(tmp.path.clone()));

        assert_eq!(
            resolver.resolve("adb", Some("   ")),
            file.to_string_lossy().to_string()
        );
        assert_eq!(
            resolver.resolve("adb", Some("")),
            file.to_string_lossy().to_string()
        );
    }
}
