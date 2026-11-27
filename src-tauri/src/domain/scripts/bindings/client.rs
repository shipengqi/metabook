//! Client identity binding.
//!
//! Bindings registered here:
//! - `client_id()` → String, stable per credential-backed Metabook client
//!
//! livesrv can bind one API Key to one Metabook client. Every phone driven by
//! that client sends this ID in `X-Client-Id` and therefore shares the key.

use std::sync::Arc;

use rhai::Engine;

pub fn register(engine: &mut Engine, id: Arc<String>) {
    engine.register_fn("client_id", move || id.as_str().to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_id_binding_returns_the_injected_id() {
        let mut engine = Engine::new();
        register(&mut engine, Arc::new("mb-test-client".to_owned()));
        assert_eq!(engine.eval::<String>("client_id()").unwrap(), "mb-test-client");
    }
}
