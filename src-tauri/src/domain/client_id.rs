//! Stable identifier for this Metabook client installation.
//!
//! The livesrv API Key can be bound to a client so that all phones driven by
//! the same desktop app share one key. The ID is not a secret: it is generated
//! locally and persisted in the native credential store alongside the API key,
//! so uninstalling with "delete app data" does not rotate it. The app config
//! dir keeps a mirrored cache for fallback when the credential store is
//! unavailable, but the credential store is authoritative.

use crate::{
    domain::api_key::{
        native_credential_service, store_error, valid_namespace, CLIENT_ID_ACCOUNT, SERVICE,
    },
    error::{AppError, AppResult},
};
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

/// Port for the credential-backed client id. Kept separate from the API key
/// `CredentialStore`: the id is not secret, but needs the same persistence
/// lifetime and E2E namespace isolation.
pub trait ClientIdStore: Send + Sync {
    fn read(&self) -> AppResult<Option<String>>;
    fn write(&self, id: &str) -> AppResult<()>;
}

/// Native credential-store adapter using the same service/namespace as the
/// API key entry, with a distinct `client-id` account.
pub struct KeyringClientIdStore {
    service: String,
    unavailable: bool,
}

impl KeyringClientIdStore {
    pub fn production() -> Self {
        let (service, unavailable) = native_credential_service();
        Self {
            service,
            unavailable,
        }
    }

    /// Explicit isolation for opt-in platform smoke tests.
    pub fn isolated(namespace: &str) -> AppResult<Self> {
        if !valid_namespace(namespace) {
            return Err(AppError::InvalidConfig(
                "client_id_credential_namespace_invalid".into(),
            ));
        }
        Ok(Self {
            service: format!("{SERVICE}.e2e.{namespace}"),
            unavailable: false,
        })
    }

    fn entry(&self) -> AppResult<keyring::Entry> {
        if self.unavailable {
            return Err(AppError::Io("credential_store_unavailable".into()));
        }
        keyring::Entry::new(&self.service, CLIENT_ID_ACCOUNT)
            .map_err(|_| AppError::Io("credential_store_unavailable".into()))
    }

    #[cfg(test)]
    fn delete(&self) -> AppResult<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(store_error(err, "credential_store_delete_failed")),
        }
    }
}

impl ClientIdStore for KeyringClientIdStore {
    fn read(&self) -> AppResult<Option<String>> {
        match self.entry()?.get_password() {
            Ok(id) => Ok(Some(id.trim().to_owned())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(store_error(err, "credential_store_read_failed")),
        }
    }

    fn write(&self, id: &str) -> AppResult<()> {
        if !valid(id) {
            return Err(AppError::InvalidConfig("client_id_format_invalid".into()));
        }
        self.entry()?
            .set_password(id)
            .map_err(|err| store_error(err, "credential_store_write_failed"))
    }
}

fn io_error(err: io::Error) -> AppError {
    AppError::Io(format!("client_id_io_failed: {:?}", err.kind()))
}

/// Mirror the authoritative id into the config-dir cache. Cache write failure
/// is non-fatal when the credential store already has a valid id.
fn cache_to_file(path: &Path, id: &str) {
    if let Ok(content) = fs::read_to_string(path) {
        let existing = content.trim();
        if existing == id && valid(existing) {
            return;
        }
    }
    if let Err(err) = write_file(path, id) {
        eprintln!("metabook: failed to cache client id in app config dir: {err}");
    }
}

fn write_file(path: &Path, id: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, id)
}

/// Read the persisted ID, creating it on first run. A corrupt file is replaced.
///
/// Kept as the file-only primitive so the fallback path stays easy to test.
pub fn load_or_create(path: &Path) -> io::Result<String> {
    if let Ok(content) = fs::read_to_string(path) {
        let existing = content.trim();
        if valid(existing) {
            return Ok(existing.to_owned());
        }
    }
    let id = generate();
    write_file(path, &id)?;
    Ok(id)
}

/// Resolve the client id at startup.
///
/// The credential store is authoritative: a valid stored id wins over a
/// different config-dir value and is mirrored back to the cache. When the
/// store is empty, corrupt or unavailable, the config-dir cache is used (or
/// created) and then backfilled into the store on a best-effort basis.
pub fn load_or_create_persistent<S: ClientIdStore + ?Sized>(
    store: &S,
    path: &Path,
) -> AppResult<String> {
    match store.read() {
        Ok(Some(value)) => {
            let existing = value.trim();
            if valid(existing) {
                cache_to_file(path, existing);
                return Ok(existing.to_owned());
            }
            eprintln!("metabook: discarding invalid client id in credential store");
        }
        Ok(None) => {}
        Err(err) => eprintln!("metabook: client id credential store unavailable: {err}"),
    }

    let id = load_or_create(path).map_err(io_error)?;
    if let Err(err) = store.write(&id) {
        eprintln!("metabook: failed to persist client id in credential store: {err}");
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, sync::Mutex};

    #[derive(Default)]
    struct MemoryClientIdStore {
        value: Mutex<Option<String>>,
        fail_read: bool,
        fail_write: bool,
    }

    impl ClientIdStore for MemoryClientIdStore {
        fn read(&self) -> AppResult<Option<String>> {
            if self.fail_read {
                return Err(AppError::Io("credential_store_unavailable".into()));
            }
            Ok(self.value.lock().unwrap().clone())
        }

        fn write(&self, id: &str) -> AppResult<()> {
            if self.fail_write {
                return Err(AppError::Io("credential_store_unavailable".into()));
            }
            *self.value.lock().unwrap() = Some(id.to_owned());
            Ok(())
        }
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "metabook-client-id-test-{name}-{}",
                fastrand::u64(..)
            ))
            .join("client_id")
    }

    fn cleanup(path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn generated_ids_have_expected_shape() {
        let id = generate();
        assert!(valid(&id), "{id}");
    }

    #[test]
    fn load_or_create_is_stable_and_repairs_corrupt_file() {
        let path = temp_path("file-only");
        let first = load_or_create(&path).expect("create");
        let second = load_or_create(&path).expect("reuse");
        assert_eq!(first, second);
        fs::write(&path, "garbage").expect("corrupt");
        let repaired = load_or_create(&path).expect("repair");
        assert!(valid(&repaired));
        cleanup(&path);
    }

    #[test]
    fn credential_store_wins_over_file_and_backfills_cache() {
        let path = temp_path("store-wins");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "mb-00000000000000000000000000000001").unwrap();
        let store = MemoryClientIdStore {
            value: Mutex::new(Some("mb-00000000000000000000000000000002".into())),
            ..Default::default()
        };

        let id = load_or_create_persistent(&store, &path).unwrap();
        assert_eq!(id, "mb-00000000000000000000000000000002");
        assert_eq!(fs::read_to_string(&path).unwrap(), id);
        cleanup(&path);
    }

    #[test]
    fn file_id_is_backfilled_to_empty_credential_store() {
        let path = temp_path("backfill");
        let file_id = "mb-00000000000000000000000000000003";
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file_id).unwrap();
        let store = MemoryClientIdStore::default();

        let id = load_or_create_persistent(&store, &path).unwrap();
        assert_eq!(id, file_id);
        assert_eq!(store.value.lock().unwrap().as_deref(), Some(file_id));
        cleanup(&path);
    }

    #[test]
    fn missing_state_generates_and_persists_to_both() {
        let path = temp_path("fresh");
        let store = MemoryClientIdStore::default();

        let id = load_or_create_persistent(&store, &path).unwrap();
        assert!(valid(&id));
        assert_eq!(fs::read_to_string(&path).unwrap(), id);
        assert_eq!(store.value.lock().unwrap().as_deref(), Some(id.as_str()));
        cleanup(&path);
    }

    #[test]
    fn corrupt_states_are_repaired() {
        let path = temp_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "garbage").unwrap();
        let store = MemoryClientIdStore {
            value: Mutex::new(Some("not-a-client-id".into())),
            ..Default::default()
        };

        let id = load_or_create_persistent(&store, &path).unwrap();
        assert!(valid(&id));
        assert_eq!(fs::read_to_string(&path).unwrap(), id);
        assert_eq!(store.value.lock().unwrap().as_deref(), Some(id.as_str()));
        cleanup(&path);
    }

    #[test]
    fn credential_store_errors_fall_back_to_file() {
        let path = temp_path("store-error");
        let file_id = "mb-00000000000000000000000000000004";
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file_id).unwrap();
        let store = MemoryClientIdStore {
            fail_read: true,
            fail_write: true,
            ..Default::default()
        };

        let id = load_or_create_persistent(&store, &path).unwrap();
        assert_eq!(id, file_id);
        assert_eq!(fs::read_to_string(&path).unwrap(), file_id);
        cleanup(&path);
    }

    #[test]
    fn isolated_keyring_store_rejects_unsafe_namespace() {
        let err = match KeyringClientIdStore::isolated("../bad") {
            Ok(_) => panic!("unsafe namespace must be rejected"),
            Err(err) => err,
        };
        assert_eq!(
            serde_json::to_value(err).unwrap(),
            serde_json::json!({
                "kind": "invalidConfig",
                "message": "client_id_credential_namespace_invalid"
            })
        );
    }

    #[test]
    fn native_store_rejects_invalid_id_before_keyring_access() {
        let store = KeyringClientIdStore::isolated("write-validation").unwrap();
        let err = match store.write("not-a-client-id") {
            Ok(_) => panic!("invalid id must be rejected"),
            Err(err) => err,
        };
        assert_eq!(
            serde_json::to_value(err).unwrap(),
            serde_json::json!({
                "kind": "invalidConfig",
                "message": "client_id_format_invalid"
            })
        );
    }

    #[test]
    fn credential_store_id_survives_cache_write_failure() {
        let parent = temp_path("cache-write-failure")
            .parent()
            .unwrap()
            .to_path_buf();
        fs::write(&parent, "not a directory").unwrap();
        let path = parent.join("client_id");
        let id = "mb-00000000000000000000000000000005";
        let store = MemoryClientIdStore {
            value: Mutex::new(Some(id.into())),
            ..Default::default()
        };

        let resolved = load_or_create_persistent(&store, &path).unwrap();
        assert_eq!(resolved, id);
        assert_eq!(store.value.lock().unwrap().as_deref(), Some(id));
        let _ = fs::remove_file(&parent);
    }

    #[test]
    #[ignore = "Opt-in isolated native client-id smoke; may prompt for OS authorization"]
    fn isolated_native_client_id_store_round_trip() {
        let store =
            KeyringClientIdStore::isolated(&format!("rust-client-id-smoke-{}", std::process::id()))
                .unwrap();
        struct Cleanup(KeyringClientIdStore);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.delete();
            }
        }
        let cleanup = Cleanup(store);
        cleanup.0.delete().unwrap();
        assert!(cleanup.0.read().unwrap().is_none());

        let id = generate();
        cleanup.0.write(&id).unwrap();
        assert_eq!(cleanup.0.read().unwrap().as_deref(), Some(id.as_str()));

        // Stored values are trimmed on read; tolerate whitespace from older tools.
        cleanup
            .0
            .entry()
            .unwrap()
            .set_password(&format!(" {id} "))
            .unwrap();
        assert_eq!(cleanup.0.read().unwrap().as_deref(), Some(id.as_str()));

        cleanup.0.delete().unwrap();
        assert!(cleanup.0.read().unwrap().is_none());
    }

    #[test]
    fn runtime_overrides_obey_build_mode_and_isolation() {
        if let Ok(case) = std::env::var("METABOOK_CLIENT_ID_TEST_CASE") {
            let store = KeyringClientIdStore::production();
            if cfg!(debug_assertions) && case != "off" {
                if case == "isolated" {
                    assert_eq!(store.service, "com.kb.metabook.e2e.config-test");
                    assert!(!store.unavailable);
                } else {
                    assert!(store.unavailable);
                }
            } else {
                assert_eq!(store.service, SERVICE);
                assert!(!store.unavailable);
            }
            return;
        }

        // Each configuration runs in a child process; no global env races.
        for case in ["off", "isolated", "unsafe"] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "domain::client_id::tests::runtime_overrides_obey_build_mode_and_isolation",
                ])
                .env("METABOOK_CLIENT_ID_TEST_CASE", case)
                .env(
                    "METABOOK_E2E_CREDENTIAL_NAMESPACE",
                    if case == "unsafe" {
                        "../invalid"
                    } else {
                        "config-test"
                    },
                );
            if case == "off" {
                child.env_remove("METABOOK_E2E");
            } else {
                child.env("METABOOK_E2E", "1");
            }
            let output = child.output().unwrap();
            assert!(
                output.status.success(),
                "configuration child failed: {case}"
            );
        }
    }
}
