//! Stable identifier for this Windows Metabook installation.
//!
//! The livesrv API Key can be bound to a client so that all phones driven by
//! the same desktop app share one key. The ID is not a secret: it is stored as
//! plain text in the app config dir and generated once on first run.

use std::{fs, io, path::Path};

/// Generate a fresh `mb-<32 hex>` client identifier.
pub fn generate() -> String {
    format!("mb-{:016x}{:016x}", fastrand::u64(..), fastrand::u64(..))
}

fn valid(value: &str) -> bool {
    value.len() == 35
        && value.starts_with("mb-")
        && value[3..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Read the persisted ID, creating it on first run. A corrupt file is replaced.
pub fn load_or_create(path: &Path) -> io::Result<String> {
    if let Ok(content) = fs::read_to_string(path) {
        let existing = content.trim();
        if valid(existing) {
            return Ok(existing.to_owned());
        }
    }
    let id = generate();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, &id)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_have_expected_shape() {
        let id = generate();
        assert!(valid(&id), "{id}");
    }

    #[test]
    fn load_or_create_is_stable_and_repairs_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("metabook-client-id-test-{}", fastrand::u64(..)));
        let path = dir.join("client_id");
        let first = load_or_create(&path).expect("create");
        let second = load_or_create(&path).expect("reuse");
        assert_eq!(first, second);
        fs::write(&path, "garbage").expect("corrupt");
        let repaired = load_or_create(&path).expect("repair");
        assert!(valid(&repaired));
        let _ = fs::remove_dir_all(dir);
    }
}
