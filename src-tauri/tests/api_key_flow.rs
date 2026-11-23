#![cfg(debug_assertions)]
use chrono::{DateTime, Utc};
use metabook_lib::{
    domain::api_key::*,
    error::{AppError, AppResult},
};
use parking_lot::Mutex;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

// Test-only memory adapter, never accesses the developer's system credentials.
#[derive(Default)]
struct MemoryCredentialStore {
    key: Mutex<Option<String>>,
    fault: AtomicUsize,
    reads: AtomicUsize,
    writes: AtomicUsize,
}
impl CredentialStore for MemoryCredentialStore {
    fn read(&self) -> AppResult<Option<String>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.fault.load(Ordering::SeqCst) == 1 {
            return Err(AppError::Io("credential_store_read_failed".into()));
        }
        Ok(self.key.lock().clone())
    }
    fn write(&self, key: &str) -> AppResult<()> {
        if self.fault.load(Ordering::SeqCst) == 2 {
            return Err(AppError::Io("credential_store_write_failed".into()));
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        *self.key.lock() = Some(key.into());
        Ok(())
    }
    fn delete(&self) -> AppResult<()> {
        if self.fault.load(Ordering::SeqCst) == 3 {
            return Err(AppError::Io("credential_store_delete_failed".into()));
        }
        *self.key.lock() = None;
        Ok(())
    }
}
struct Validator {
    calls: AtomicUsize,
    outcome: AtomicUsize,
}
impl Default for Validator {
    fn default() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            outcome: AtomicUsize::new(200),
        }
    }
}
#[async_trait::async_trait]
impl KeyValidator for Validator {
    async fn validate(&self, _: &str) -> AppResult<ApiKeyValidationResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let status = self.outcome.load(Ordering::SeqCst);
        match status {
            0 => Err(AppError::Network("api_key_network_unavailable".into())),
            1 => Err(AppError::InvalidConfig(
                "api_key_endpoint_not_configured".into(),
            )),
            _ => Ok(ApiKeyValidationResult {
                valid: status == 200,
                status: status as u16,
                message: if status == 200 {
                    "valid"
                } else {
                    "invalid_key"
                }
                .into(),
            }),
        }
    }
}
fn fixture() -> (Arc<MemoryCredentialStore>, Arc<Validator>, ApiKeyService) {
    let store = Arc::new(MemoryCredentialStore::default());
    let validator = Arc::new(Validator::default());
    let service = ApiKeyService::new(store.clone(), validator.clone());
    (store, validator, service)
}
fn wire<T: serde::Serialize>(value: T) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

#[tokio::test]
async fn unconfigured_and_malformed_input_make_zero_requests() {
    let (store, validator, service) = fixture();
    assert_eq!(
        wire(service.get_status().await.unwrap()),
        serde_json::json!({
        "configured":false,"storage":"none","validation":"unconfigured","lastValidatedAt":null,"revision":0})
    );
    assert_eq!(
        wire(service.validate_key().await.unwrap()),
        serde_json::json!({"valid":false,"status":0,"message":"not_configured"})
    );
    for input in [
        "".into(),
        " \t\n".into(),
        "ab cd".into(),
        "ab\ncd".into(),
        "é".into(),
        "a\0b".into(),
        "a".repeat(4097),
    ] {
        assert_eq!(
            wire(service.set_key(input).await.unwrap_err()),
            serde_json::json!({"kind":"invalidConfig","message":"api_key_format_invalid"})
        );
    }
    assert_eq!(validator.calls.load(Ordering::SeqCst), 0);
    assert_eq!(store.writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn candidate_validation_is_read_only_and_rejects_bad_format_without_requests() {
    let (store, validator, service) = fixture();
    assert!(service.set_key("stored-key".into()).await.unwrap().saved);
    let original = wire(service.get_status().await.unwrap());
    let before = validator.calls.load(Ordering::SeqCst);

    let result = service
        .validate_candidate_key("candidate-key".into())
        .await
        .unwrap();
    assert_eq!(wire(result), serde_json::json!({"valid":true,"status":200,"message":"valid"}));
    assert_eq!(validator.calls.load(Ordering::SeqCst), before + 1);
    assert_eq!(store.read().unwrap().as_deref(), Some("stored-key"));
    assert_eq!(wire(service.get_status().await.unwrap()), original);

    for input in ["".into(), "ab cd".into(), "é".into(), "a".repeat(4097)] {
        assert_eq!(
            wire(service.validate_candidate_key(input).await.unwrap_err()),
            serde_json::json!({"kind":"invalidConfig","message":"api_key_format_invalid"})
        );
    }
    assert_eq!(validator.calls.load(Ordering::SeqCst), before + 1);
    assert_eq!(store.read().unwrap().as_deref(), Some("stored-key"));
    assert_eq!(wire(service.get_status().await.unwrap()), original);
}

#[tokio::test]
async fn candidate_and_storage_failures_preserve_original_transaction() {
    let (store, validator, service) = fixture();
    assert!(
        service
            .set_key("  original-key\t\x0b".into())
            .await
            .unwrap()
            .saved
    );
    let original = wire(service.get_status().await.unwrap());
    validator.outcome.store(401, Ordering::SeqCst);
    let rejected = service.set_key("candidate-key".into()).await.unwrap();
    assert!(!rejected.saved);
    assert_eq!(wire(rejected.state), original);
    assert_eq!(store.read().unwrap().as_deref(), Some("original-key"));
    validator.outcome.store(0, Ordering::SeqCst);
    assert!(service.set_key("candidate-key".into()).await.is_err());
    assert_eq!(wire(service.get_status().await.unwrap()), original);
    validator.outcome.store(1, Ordering::SeqCst);
    assert!(service.set_key("candidate-key".into()).await.is_err());
    assert_eq!(wire(service.get_status().await.unwrap()), original);
    validator.outcome.store(200, Ordering::SeqCst);
    store.fault.store(2, Ordering::SeqCst);
    assert_eq!(
        wire(service.set_key("candidate-key".into()).await.unwrap_err())["message"],
        "credential_store_write_failed"
    );
    assert_eq!(wire(service.get_status().await.unwrap()), original);
    store.fault.store(3, Ordering::SeqCst);
    assert!(service.delete_key().await.is_err());
    assert_eq!(wire(service.get_status().await.unwrap()), original);
    store.fault.store(0, Ordering::SeqCst);
    assert_eq!(
        service
            .set_key("replacement-key".into())
            .await
            .unwrap()
            .state
            .revision,
        2
    );
    assert_eq!(service.delete_key().await.unwrap().revision, 3);
    assert_eq!(service.delete_key().await.unwrap().revision, 4);
    assert!(!service.get_status().await.unwrap().configured);
}

#[tokio::test]
async fn read_retry_current_failures_and_external_changes() {
    let (store, validator, service) = fixture();
    store.fault.store(1, Ordering::SeqCst);
    assert!(service.get_status().await.is_err());
    store.fault.store(0, Ordering::SeqCst);
    assert!(!service.get_status().await.unwrap().configured);
    service.set_key("original-key".into()).await.unwrap();
    let timestamp = service.get_status().await.unwrap().last_validated_at;
    validator.outcome.store(1, Ordering::SeqCst);
    assert!(service.validate_key().await.is_err());
    let state = service.get_status().await.unwrap();
    assert_eq!(state.validation, ApiKeyValidationState::ConfigError);
    assert_eq!(state.last_validated_at, timestamp);
    validator.outcome.store(200, Ordering::SeqCst);
    service.validate_key().await.unwrap();
    store.fault.store(1, Ordering::SeqCst);
    assert!(service.validate_key().await.is_err());
    assert!(service.get_status().await.is_err());
    store.fault.store(0, Ordering::SeqCst);
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Unchecked
    );
    validator.outcome.store(0, Ordering::SeqCst);
    assert!(service.validate_key().await.is_err());
    let state = service.get_status().await.unwrap();
    assert_eq!(state.validation, ApiKeyValidationState::NetworkError);
    assert!(state.last_validated_at.is_some());
    validator.outcome.store(403, Ordering::SeqCst);
    assert!(!service.validate_key().await.unwrap().valid);
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Invalid
    );
    store.delete().unwrap();
    assert_eq!(
        service.validate_key().await.unwrap().message,
        "not_configured"
    );
    assert!(!service.get_status().await.unwrap().configured);
}

struct TestClock(Mutex<DateTime<Utc>>);
impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock()
    }
}
#[tokio::test]
async fn restart_unchecked_expiry_24_hours_and_safe_dto() {
    let (store, validator, _) = fixture();
    let clock = Arc::new(TestClock(Mutex::new(
        "2026-11-03T04:00:00Z".parse().unwrap(),
    )));
    let service = ApiKeyService::with_clock(store.clone(), validator.clone(), clock.clone());
    let saved = service.set_key("secret-never-in-dto".into()).await.unwrap();
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains("secret-never-in-dto"));
    assert_eq!(
        wire(&saved.state)["lastValidatedAt"],
        "2026-11-03T04:00:00Z"
    );
    *clock.0.lock() += chrono::Duration::hours(24) - chrono::Duration::seconds(1);
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Valid
    );
    *clock.0.lock() += chrono::Duration::seconds(1);
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Unchecked
    );
    let restarted = ApiKeyService::new(store, validator);
    let status = restarted.get_status().await.unwrap();
    assert_eq!(status.validation, ApiKeyValidationState::Unchecked);
    assert_eq!(status.revision, 0);
    assert!(status.last_validated_at.is_none());
}

async fn server(status: u16, delay: u64) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/validate", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut data = Vec::new();
        loop {
            let mut buf = [0; 1024];
            let size = socket.read(&mut buf).await.unwrap();
            if size == 0 {
                break;
            }
            data.extend_from_slice(&buf[..size]);
            if data.windows(4).any(|part| part == b"\r\n\r\n") {
                break;
            }
        }
        let request = String::from_utf8(data).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        let body = "reflected-secret-canary";
        let response = format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:9/redirect\r\nConnection: close\r\n\r\n{body}",body.len());
        let _ = socket.write_all(response.as_bytes()).await;
        request
    });
    (url, task)
}
#[tokio::test]
async fn http_status_contract_headers_redirect_and_body_secrecy() {
    for (status, message) in [
        (200, "valid"),
        (204, "valid"),
        (401, "invalid_key"),
        (403, "invalid_key"),
        (429, "rate_limited"),
        (500, "service_unavailable"),
        (302, "unexpected_status"),
        (404, "unexpected_status"),
    ] {
        let (url, task) = server(status, 0).await;
        let store = Arc::new(MemoryCredentialStore::default());
        store.write("reflected-secret-canary").unwrap();
        let service =
            ApiKeyService::new(store, Arc::new(HttpKeyValidator::for_loopback_test(&url)));
        let result = service.validate_key().await.unwrap();
        let state = service.get_status().await.unwrap();
        assert_eq!(
            state.validation,
            if (200..300).contains(&status) {
                ApiKeyValidationState::Valid
            } else if matches!(status, 401 | 403) {
                ApiKeyValidationState::Invalid
            } else {
                ApiKeyValidationState::ServiceError
            }
        );
        assert!(state.last_validated_at.is_some());
        assert_eq!(state.revision, 0);
        assert_eq!(result.status, status);
        assert_eq!(result.message, message);
        assert_eq!(result.valid, (200..300).contains(&status));
        assert!(!serde_json::to_string(&result)
            .unwrap()
            .contains("reflected-secret-canary"));
        let request = task.await.unwrap().to_lowercase();
        assert!(request.starts_with("get /validate http/1.1"));
        assert!(request.contains("x-api-key: reflected-secret-canary\r\n"));
    }
}
#[tokio::test]
async fn unsafe_urls_and_network_errors_are_safe() {
    for url in [
        "",
        "https://u:p@example.com",
        "https://@example.com",
        "https://example.com?a=b",
        "https://example.com#x",
        "ftp://example.com",
        "not a url",
        "https://example.com\n",
    ] {
        let validator = HttpKeyValidator::for_configured_endpoint(url);
        let error = wire(
            validator
                .validate("reflected-secret-canary")
                .await
                .unwrap_err(),
        );
        assert_eq!(error["kind"], "invalidConfig");
        assert_eq!(
            error["message"],
            if url.is_empty() {
                "api_key_endpoint_not_configured"
            } else {
                "api_key_endpoint_invalid"
            }
        );
    }
    for url in [
        "http://localhost:9",
        "http://2130706433:9",
        "http://127.1:9",
        "http://127.0.0.2:9",
        "https://127.0.0.1:9",
        "http://127.0.0.1:9?q=1",
    ] {
        assert_eq!(
            wire(
                HttpKeyValidator::for_loopback_test(url)
                    .validate("key")
                    .await
                    .unwrap_err()
            )["message"],
            "api_key_endpoint_invalid"
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let error = HttpKeyValidator::for_loopback_test(&url)
        .validate("reflected-secret-canary")
        .await
        .unwrap_err();
    assert_eq!(
        wire(&error),
        serde_json::json!({"kind":"network","message":"api_key_network_unavailable"})
    );
    assert!(!format!("{error:?}").contains("reflected-secret-canary"));
}
#[tokio::test]
async fn timeout_uses_fixed_code() {
    let (url, task) = server(200, 11_000).await;
    let error = HttpKeyValidator::for_loopback_test(&url)
        .validate("reflected-secret-canary")
        .await
        .unwrap_err();
    assert_eq!(
        wire(error),
        serde_json::json!({"kind":"timeout","message":"api_key_validation_timeout"})
    );
    task.abort();
}

struct PausedValidator {
    entered: Notify,
    resume: Notify,
    calls: AtomicUsize,
}
#[async_trait::async_trait]
impl KeyValidator for PausedValidator {
    async fn validate(&self, _: &str) -> AppResult<ApiKeyValidationResult> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        Ok(ApiKeyValidationResult {
            valid: true,
            status: 200,
            message: "valid".into(),
        })
    }
}
#[tokio::test]
async fn old_validation_cannot_overwrite_save_or_delete() {
    let store = Arc::new(MemoryCredentialStore::default());
    store.write("old-key").unwrap();
    let validator = Arc::new(PausedValidator {
        entered: Notify::new(),
        resume: Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let service = Arc::new(ApiKeyService::new(store.clone(), validator.clone()));
    let old = tokio::spawn({
        let s = service.clone();
        async move { s.validate_key().await.unwrap() }
    });
    validator.entered.notified().await;
    let save = tokio::spawn({
        let s = service.clone();
        async move { s.set_key("new-key".into()).await.unwrap() }
    });
    tokio::task::yield_now().await;
    assert_eq!(store.read().unwrap().as_deref(), Some("old-key"));
    validator.resume.notify_one();
    old.await.unwrap();
    assert_eq!(save.await.unwrap().state.revision, 1);
    assert_eq!(store.read().unwrap().as_deref(), Some("new-key"));
    service.delete_key().await.unwrap();
    assert!(!service.get_status().await.unwrap().configured);
}
#[tokio::test]
async fn external_edit_during_validation_does_not_validate_replacement() {
    let store = Arc::new(MemoryCredentialStore::default());
    store.write("old-key").unwrap();
    let validator = Arc::new(PausedValidator {
        entered: Notify::new(),
        resume: Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let service = Arc::new(ApiKeyService::new(store.clone(), validator.clone()));
    let old = tokio::spawn({
        let s = service.clone();
        async move { s.validate_key().await.unwrap() }
    });
    validator.entered.notified().await;
    store.write("external-key").unwrap();
    validator.resume.notify_one();
    old.await.unwrap();
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Unchecked
    );
    assert_eq!(service.get_status().await.unwrap().revision, 0);
}

#[test]
#[ignore = "Opt-in isolated native credential smoke; may prompt for OS authorization"]
fn isolated_native_store_round_trip() {
    let store = KeyringStore::isolated(&format!("rust-smoke-{}", std::process::id())).unwrap();
    struct Cleanup(KeyringStore);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.delete();
        }
    }
    let cleanup = Cleanup(store);
    cleanup.0.delete().unwrap();
    assert!(cleanup.0.read().unwrap().is_none());
    cleanup.0.write("valueless-native-smoke-key").unwrap();
    assert_eq!(
        cleanup.0.read().unwrap().as_deref(),
        Some("valueless-native-smoke-key")
    );
    cleanup.0.delete().unwrap();
    assert!(cleanup.0.read().unwrap().is_none());
}

#[tokio::test]
async fn deletion_waits_for_old_validation_then_revokes_state() {
    let store = Arc::new(MemoryCredentialStore::default());
    store.write("old-key").unwrap();
    let validator = Arc::new(PausedValidator {
        entered: Notify::new(),
        resume: Notify::new(),
        calls: AtomicUsize::new(0),
    });
    let service = Arc::new(ApiKeyService::new(store.clone(), validator.clone()));
    let old = tokio::spawn({
        let s = service.clone();
        async move { s.validate_key().await.unwrap() }
    });
    validator.entered.notified().await;
    let delete = tokio::spawn({
        let s = service.clone();
        async move { s.delete_key().await.unwrap() }
    });
    tokio::task::yield_now().await;
    assert!(store.read().unwrap().is_some());
    validator.resume.notify_one();
    old.await.unwrap();
    let state = delete.await.unwrap();
    assert!(!state.configured);
    assert_eq!(state.revision, 1);
    assert!(store.read().unwrap().is_none());
    assert_eq!(
        service.get_status().await.unwrap().validation,
        ApiKeyValidationState::Unconfigured
    );
}
