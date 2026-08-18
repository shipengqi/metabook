//! `scrcpy-server` jar locator.
//!
//! # What this module owns
//!
//! One pure function, {@link locate_server_jar}, that answers: given a
//! `scrcpy` binary path (which may be absolute, a symlink, or just a
//! bare name to be resolved through PATH), where is the accompanying
//! `scrcpy-server` jar?
//!
//! # Why this module exists
//!
//! Before PR-12 the exact same 20-line block appeared twice inside
//! `commands/mirror.rs` (at `start_server_and_connect` L52-79 and
//! `start_mirror_stream` L426-448). Byte-identical duplication that
//! did three things:
//!
//! 1. Canonicalise the scrcpy path (or shell out to `sh -c "which
//!    <name>"` when the path is a bare command).
//! 2. Look for `scrcpy-server` alongside the resolved binary
//!    (bundled/portable layout).
//! 3. Fall back to `<prefix>/share/scrcpy/scrcpy-server` (Homebrew /
//!    system-package layout).
//!
//! Consolidating here means one place to update when scrcpy 5.x ships
//! with a different layout, one place to test the two-fallback
//! ordering, and one place to fix if the `sh -c` invocation itself
//! ever becomes a portability problem.
//!
//! # This PR is a byte-preserving extraction
//!
//! The two call sites in `mirror.rs` are switched to call this
//! function. No behavioural change, no error-shape change. Anything
//! that returned `Err("scrcpy-server not found ...")` before still
//! returns that exact string here.
//!
//! # Dependency classification
//!
//! In-process. Tests use a `tempfile`-free `TempDir` (see
//! `super::binary::tests`) to stage fixture directory trees. On
//! Windows the `sh -c which ...` fallback is never exercised (we
//! only get there when the scrcpy path is bare, which on Windows
//! implies `PATH` and typically requires no `which`), so unit tests
//! run without a POSIX shell.

use std::path::{Path, PathBuf};

/// Try to find `scrcpy-server` given the (possibly bare, possibly
/// symlinked) path to the `scrcpy` binary.
///
/// # Order
///
/// 1. If `scrcpy_bin` is absolute, canonicalise it. Otherwise treat
///    it as a `PATH` command and resolve via `sh -c "which <name>"`.
/// 2. Look at `<resolved>/../scrcpy-server` (bundled/portable layout).
/// 3. Look at `<resolved>/../../share/scrcpy/scrcpy-server`
///    (Homebrew / system-package layout).
/// 4. On complete failure return the message the pre-PR-12 code did
///    verbatim (`"scrcpy-server not found (resolved scrcpy to <path>)"`).
pub fn locate_server_jar(scrcpy_bin: &str) -> Result<PathBuf, String> {
    let resolved = resolve_scrcpy_binary(scrcpy_bin);
    if let Some(jar) = jar_next_to(&resolved) {
        return Ok(jar);
    }
    if let Some(jar) = jar_in_share(&resolved) {
        return Ok(jar);
    }
    Err(format!(
        "scrcpy-server not found (resolved scrcpy to {})",
        resolved.display()
    ))
}

/// Absolute-path canonicalise, or `sh -c which <name>` for bare
/// commands. Falls back to the raw string as a `PathBuf` if neither
/// succeeds — matching the pre-PR-12 behaviour, which used the
/// unresolved path as the "resolved" value in that case so error
/// messages carried the original input.
fn resolve_scrcpy_binary(scrcpy_bin: &str) -> PathBuf {
    if Path::new(scrcpy_bin).is_absolute() {
        return std::fs::canonicalize(scrcpy_bin).unwrap_or_else(|_| PathBuf::from(scrcpy_bin));
    }

    // Bare name — try to ask the shell where it lives. On systems
    // without `sh` this fall-through is exactly what the pre-PR-12
    // code did too.
    let via_which = std::process::Command::new("sh")
        .args(["-c", &format!("which {}", scrcpy_bin)])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| PathBuf::from(s.trim()))
        .and_then(|p| std::fs::canonicalize(&p).ok());

    via_which.unwrap_or_else(|| PathBuf::from(scrcpy_bin))
}

/// Sibling jar — the bundled / portable install layout.
fn jar_next_to(resolved: &Path) -> Option<PathBuf> {
    resolved
        .parent()
        .map(|bin_dir| bin_dir.join("scrcpy-server"))
        .filter(|p| p.exists())
}

/// Homebrew / system-package layout: `<prefix>/share/scrcpy/scrcpy-server`.
fn jar_in_share(resolved: &Path) -> Option<PathBuf> {
    resolved
        .parent() // bin/
        .and_then(|p| p.parent()) // prefix/
        .map(|prefix| prefix.join("share/scrcpy/scrcpy-server"))
        .filter(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Ad-hoc temp dir — same rationale as in `super::binary::tests`.
    /// Avoids adding `tempfile` as a dev-dep.
    struct Tmp {
        path: PathBuf,
    }
    impl Tmp {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir();
            let pid = std::process::id();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = base.join(format!("metabook-scrcpy-test-{tag}-{pid}-{nanos}"));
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
    fn finds_jar_beside_binary() {
        // Portable layout: <root>/bin/scrcpy + <root>/bin/scrcpy-server
        let tmp = Tmp::new("portable");
        let bin_dir = tmp.path.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();
        let jar = bin_dir.join("scrcpy-server");
        fs::write(&jar, b"fake").unwrap();

        let got = locate_server_jar(scrcpy.to_str().unwrap()).unwrap();
        // canonicalize collapses . / symlinks — both are absolute.
        assert_eq!(fs::canonicalize(got).unwrap(), fs::canonicalize(jar).unwrap());
    }

    #[test]
    fn falls_back_to_share_dir() {
        // Homebrew-style: <root>/bin/scrcpy + <root>/share/scrcpy/scrcpy-server
        let tmp = Tmp::new("homebrew");
        let bin_dir = tmp.path.join("bin");
        let share_dir = tmp.path.join("share").join("scrcpy");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&share_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();
        let jar = share_dir.join("scrcpy-server");
        fs::write(&jar, b"fake").unwrap();

        let got = locate_server_jar(scrcpy.to_str().unwrap()).unwrap();
        assert_eq!(fs::canonicalize(got).unwrap(), fs::canonicalize(jar).unwrap());
    }

    #[test]
    fn errors_when_jar_missing() {
        // scrcpy exists, jar is nowhere.
        let tmp = Tmp::new("no-jar");
        let bin_dir = tmp.path.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let scrcpy = bin_dir.join("scrcpy");
        fs::write(&scrcpy, b"fake").unwrap();

        let err = locate_server_jar(scrcpy.to_str().unwrap()).unwrap_err();
        // Preserve exact pre-PR-12 message prefix — frontend log parsers
        // (should any exist) rely on this string.
        assert!(err.starts_with("scrcpy-server not found"));
    }

    #[test]
    fn errors_when_binary_missing() {
        // No scrcpy binary; input string is treated as bare command,
        // `which` fails, `resolved` falls through to the raw string.
        let err = locate_server_jar("__definitely_not_scrcpy__").unwrap_err();
        assert!(err.starts_with("scrcpy-server not found"));
    }
}
