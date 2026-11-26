//! Read-only access to the API Key the user configured in the client UI.
//!
//! Binding registered here:
//! - `api_key()` → String (throws when no key is configured)
//!
//! This is a capability, not a configuration source: the engine never reads
//! a business config file and never logs credential material. The script
//! explicitly decides to call `api_key()` instead of shipping a second copy
//! of the key in its own JSON config.

use std::sync::Arc;

use rhai::Engine;

use crate::domain::api_key::CredentialStore;

pub fn register(engine: &mut Engine, store: Arc<dyn CredentialStore>) {
    engine.register_fn("api_key", move || -> Result<String, Box<rhai::EvalAltResult>> {
        match store.read() {
            Ok(Some(key)) if !key.trim().is_empty() => Ok(key),
            Ok(_) => Err("api_key: 客户端尚未配置 API Key，请先在设置中保存并验证".into()),
            Err(_) => Err("api_key: 无法读取系统凭据存储".into()),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{AppError, AppResult};
    use parking_lot::Mutex;

    struct FakeStore {
        key: Mutex<Option<String>>,
        fail: bool,
    }
    impl CredentialStore for FakeStore {
        fn read(&self) -> AppResult<Option<String>> {
            if self.fail {
                return Err(AppError::Io("credential_store_unavailable".into()));
            }
            Ok(self.key.lock().clone())
        }
        fn write(&self, _: &str) -> AppResult<()> {
            panic!("api_key() binding must never write credentials")
        }
        fn delete(&self) -> AppResult<()> {
            panic!("api_key() binding must never delete credentials")
        }
    }

    #[test]
    fn api_key_binding_is_read_only_and_fails_closed() {
        let mut engine = Engine::new();
        let store = Arc::new(FakeStore {
            key: Mutex::new(None),
            fail: false,
        });
        register(&mut engine, store.clone());

        assert!(engine.eval::<String>("api_key()").is_err());
        *store.key.lock() = Some("saved-key".to_owned());
        assert_eq!(engine.eval::<String>("api_key()").unwrap(), "saved-key");
        // Zero-argument binding only: scripts cannot overwrite the saved key.
        assert!(engine.eval::<String>("api_key(\"other\")").is_err());

        let mut broken = Engine::new();
        register(
            &mut broken,
            Arc::new(FakeStore {
                key: Mutex::new(Some("saved-key".to_owned())),
                fail: true,
            }),
        );
        assert!(broken.eval::<String>("api_key()").is_err());
    }
}
