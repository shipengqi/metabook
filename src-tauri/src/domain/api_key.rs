//! Application credentials and trusted validation. Never logs credential material.
use crate::error::{AppError, AppResult};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use reqwest::{header::HeaderValue, redirect::Policy, Client, Url};
use serde::Serialize;
use std::{sync::Arc, time::Duration};

pub(crate) const SERVICE: &str = "com.kb.metabook";
const ACCOUNT: &str = "user-api-key";
/// Client identity is not a secret, but lives in the same native credential
/// store as the API key so app-data deletion does not rotate it.
pub(crate) const CLIENT_ID_ACCOUNT: &str = "client-id";
const MAX_REVISION: u64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyValidationState {
    Unconfigured,
    Unchecked,
    Valid,
    Invalid,
    NetworkError,
    ServiceError,
    ConfigError,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CredentialStorage {
    None,
    System,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyStatus {
    pub configured: bool,
    pub storage: CredentialStorage,
    pub validation: ApiKeyValidationState,
    pub last_validated_at: Option<DateTime<Utc>>,
    pub revision: u64,
}
impl Default for ApiKeyStatus {
    fn default() -> Self {
        Self {
            configured: false,
            storage: CredentialStorage::None,
            validation: ApiKeyValidationState::Unconfigured,
            last_validated_at: None,
            revision: 0,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct ApiKeyValidationResult {
    pub valid: bool,
    pub status: u16,
    pub message: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetApiKeyResult {
    pub saved: bool,
    pub validation: ApiKeyValidationResult,
    pub state: ApiKeyStatus,
}

/// Synchronous port, called only on the blocking pool. Errors must be safe codes.
pub trait CredentialStore: Send + Sync {
    fn read(&self) -> AppResult<Option<String>>;
    fn write(&self, key: &str) -> AppResult<()>;
    fn delete(&self) -> AppResult<()>;
}
// Deliberately no Debug on any owner of credential material.
pub struct KeyringStore {
    service: String,
    unavailable: bool,
}
/// Native credential namespace shared by the API key and client id entries.
/// E2E isolation/fail-closed behaviour must stay identical for both.
pub(crate) fn native_credential_service() -> (String, bool) {
    let service = SERVICE.to_owned();
    #[cfg(debug_assertions)]
    if std::env::var_os("METABOOK_E2E").is_some() {
        // Fail closed: E2E must never access the real user entry.
        return match std::env::var("METABOOK_E2E_CREDENTIAL_NAMESPACE") {
            Ok(namespace) if valid_namespace(&namespace) => {
                (format!("{SERVICE}.e2e.{namespace}"), false)
            }
            _ => (service, true),
        };
    }
    (service, false)
}

impl KeyringStore {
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
                "api_key_credential_namespace_invalid".into(),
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
        keyring::Entry::new(&self.service, ACCOUNT)
            .map_err(|_| AppError::Io("credential_store_unavailable".into()))
    }
}
pub(crate) fn valid_namespace(namespace: &str) -> bool {
    !namespace.is_empty()
        && namespace.len() <= 64
        && namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub(crate) fn store_error(err: keyring::Error, operation: &str) -> AppError {
    let code = match err {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            "credential_store_unavailable"
        }
        _ => operation,
    };
    AppError::Io(code.into())
}
impl CredentialStore for KeyringStore {
    fn read(&self) -> AppResult<Option<String>> {
        match self.entry()?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(store_error(err, "credential_store_read_failed")),
        }
    }
    fn write(&self, key: &str) -> AppResult<()> {
        self.entry()?
            .set_password(key)
            .map_err(|err| store_error(err, "credential_store_write_failed"))
    }
    fn delete(&self) -> AppResult<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(store_error(err, "credential_store_delete_failed")),
        }
    }
}

/// Injectable time source; validity is never persisted.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}
struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
#[async_trait::async_trait]
pub trait KeyValidator: Send + Sync {
    /// Read-only validation: must never mutate server-side binding state.
    async fn validate(&self, key: &str) -> AppResult<ApiKeyValidationResult>;
    /// Validation performed when the user clicks Save. Implementations may
    /// ask the server to bind (or rebind) the Key to this Windows client.
    async fn validate_for_save(&self, key: &str) -> AppResult<ApiKeyValidationResult> {
        self.validate(key).await
    }
}
pub struct HttpKeyValidator {
    endpoint: AppResult<Url>,
    client: AppResult<Client>,
    /// Sent as X-Client-Id on every validation so livesrv can report binding
    /// conflicts. Binding itself only happens when X-Bind-Client is present.
    client_id: Option<Arc<String>>,
}
fn endpoint(value: &str, loopback: bool) -> AppResult<Url> {
    if value.is_empty() {
        return Err(AppError::InvalidConfig(
            "api_key_endpoint_not_configured".into(),
        ));
    }
    let invalid = || AppError::InvalidConfig("api_key_endpoint_invalid".into());
    if value.contains(char::from(0x5c))
        || value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(invalid());
    }
    let url = Url::parse(value).map_err(|_| invalid())?;
    let authority = value
        .split_once("://")
        .map(|(_, s)| s.split('/').next().unwrap_or(s));
    let allowed = if loopback {
        // Debug E2E harness: literal loopback hosts only. Tighter than production.
        value.starts_with("http://")
            && url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
            && authority.is_some_and(|raw| {
                raw == "127.0.0.1"
                    || raw.starts_with("127.0.0.1:")
                    || raw == "[::1]"
                    || raw.starts_with("[::1]:")
            })
    } else {
        // Deployments may use either scheme (e.g. an internal HTTP service).
        // Non-HTTPS traffic carries the key in plaintext; the deployment owner
        // is responsible for transport security. Everything else stays strict.
        (value.starts_with("https://") && url.scheme() == "https")
            || (value.starts_with("http://") && url.scheme() == "http")
    };
    if !allowed
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || authority.is_some_and(|s| s.contains('@'))
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(url)
}
impl HttpKeyValidator {
    async fn validate_request(&self, key: &str, bind_client: bool) -> AppResult<ApiKeyValidationResult> {
        let url = self.endpoint.as_ref().map_err(copy_safe_error)?;
        let client = self.client.as_ref().map_err(copy_safe_error)?;
        let mut header = HeaderValue::from_str(key)
            .map_err(|_| AppError::InvalidConfig("api_key_format_invalid".into()))?;
        header.set_sensitive(true);
        let mut request = client.get(url.clone()).header("X-API-Key", header);
        if let Some(client_id) = &self.client_id {
            let value = HeaderValue::from_str(client_id)
                .map_err(|_| AppError::InvalidConfig("api_key_client_id_invalid".into()))?;
            request = request.header("X-Client-Id", value);
        }
        if bind_client {
            // Only the Save flow may bind/rebind the Key on the server.
            request = request.header("X-Bind-Client", "1");
        }
        let response = request
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    AppError::Timeout("api_key_validation_timeout".into())
                } else {
                    AppError::Network("api_key_network_unavailable".into())
                }
            })?;
        let status = response.status().as_u16();
        // Ignore the body, including malicious reflections of the credential.
        let message = match status {
            200..=299 => "valid",
            401 | 403 => "invalid_key",
            429 => "rate_limited",
            500..=599 => "service_unavailable",
            _ => "unexpected_status",
        };
        Ok(ApiKeyValidationResult {
            valid: (200..300).contains(&status),
            status,
            message: message.into(),
        })
    }

    pub fn production() -> Self {
        #[cfg(debug_assertions)]
        if std::env::var_os("METABOOK_E2E").is_some() {
            if let Some(value) = std::env::var_os("METABOOK_E2E_VALIDATE_URL") {
                return Self::new(value.to_str().unwrap_or("invalid"), true);
            }
        }
        Self::new(env!("METABOOK_VALIDATE_URL"), false)
    }
    fn new(value: &str, loopback: bool) -> Self {
        Self {
            endpoint: endpoint(value, loopback),
            client: Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|_| AppError::Network("api_key_network_unavailable".into())),
            client_id: None,
        }
    }
    /// Attach the stable client ID to validation requests.
    pub fn with_client_id(mut self, client_id: Arc<String>) -> Self {
        self.client_id = Some(client_id);
        self
    }
    #[cfg(debug_assertions)]
    pub fn for_loopback_test(value: &str) -> Self {
        Self::new(value, true)
    }
    pub fn for_configured_endpoint(value: &str) -> Self {
        Self::new(value, false)
    }
}
/// Shared input contract for candidate keys. Never logs or retains the input.
fn normalized_key(input: &str) -> AppResult<&str> {
    let key = input.trim_matches(|c: char| matches!(c as u32, 0x09..=0x0d | 0x20));
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(AppError::InvalidConfig("api_key_format_invalid".into()));
    }
    Ok(key)
}

fn copy_safe_error(err: &AppError) -> AppError {
    match err {
        AppError::InvalidConfig(code) => AppError::InvalidConfig(code.clone()),
        _ => AppError::Network("api_key_network_unavailable".into()),
    }
}
#[async_trait::async_trait]
impl KeyValidator for HttpKeyValidator {
    async fn validate(&self, key: &str) -> AppResult<ApiKeyValidationResult> {
        self.validate_request(key, false).await
    }
    async fn validate_for_save(&self, key: &str) -> AppResult<ApiKeyValidationResult> {
        self.validate_request(key, true).await
    }
}
struct State {
    initialized: bool,
    status: ApiKeyStatus,
}
pub struct ApiKeyService {
    store: Arc<dyn CredentialStore>,
    validator: Arc<dyn KeyValidator>,
    clock: Arc<dyn Clock>,
    operations: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}
impl ApiKeyService {
    pub fn production() -> Self {
        Self::new(
            Arc::new(KeyringStore::production()),
            Arc::new(HttpKeyValidator::production()),
        )
    }
    pub fn new(store: Arc<dyn CredentialStore>, validator: Arc<dyn KeyValidator>) -> Self {
        Self::with_clock(store, validator, Arc::new(SystemClock))
    }
    pub fn with_clock(
        store: Arc<dyn CredentialStore>,
        validator: Arc<dyn KeyValidator>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            validator,
            clock,
            operations: tokio::sync::Mutex::new(()),
            state: Mutex::new(State {
                initialized: false,
                status: ApiKeyStatus::default(),
            }),
        }
    }
    async fn read(&self) -> AppResult<Option<String>> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.read())
            .await
            .map_err(|_| AppError::Io("credential_store_read_failed".into()))?
    }
    async fn initialize(&self) -> AppResult<()> {
        if self.state.lock().initialized {
            return Ok(());
        }
        let key = self.read().await?;
        self.publish_presence(key.is_some());
        Ok(())
    }
    fn publish_presence(&self, configured: bool) {
        let mut state = self.state.lock();
        let revision = state.status.revision;
        state.status = ApiKeyStatus {
            configured,
            storage: if configured {
                CredentialStorage::System
            } else {
                CredentialStorage::None
            },
            validation: if configured {
                ApiKeyValidationState::Unchecked
            } else {
                ApiKeyValidationState::Unconfigured
            },
            revision,
            ..ApiKeyStatus::default()
        };
        state.initialized = true;
    }
    fn snapshot(&self) -> ApiKeyStatus {
        let mut state = self.state.lock();
        if state.status.validation == ApiKeyValidationState::Valid
            && state.status.last_validated_at.is_some_and(|at| {
                self.clock.now().signed_duration_since(at) >= chrono::Duration::hours(24)
            })
        {
            state.status.validation = ApiKeyValidationState::Unchecked;
        }
        state.status.clone()
    }
    pub async fn get_status(&self) -> AppResult<ApiKeyStatus> {
        if !self.state.lock().initialized {
            let _operation = self.operations.lock().await;
            self.initialize().await?;
        }
        Ok(self.snapshot())
    }
    pub async fn set_key(&self, input: String) -> AppResult<SetApiKeyResult> {
        let key = normalized_key(&input)?;
        let _operation = self.operations.lock().await;
        self.initialize().await?;
        // 保存时才允许服务端把 Key 绑定/换绑到本机。
        let validation = self.validator.validate_for_save(key).await?;
        if !validation.valid {
            return Ok(SetApiKeyResult {
                saved: false,
                validation,
                state: self.snapshot(),
            });
        }
        let completed = self.clock.now();
        let store = self.store.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || store.write(&key))
            .await
            .map_err(|_| AppError::Io("credential_store_write_failed".into()))??;
        {
            let mut state = self.state.lock();
            state.status = ApiKeyStatus {
                configured: true,
                storage: CredentialStorage::System,
                validation: ApiKeyValidationState::Valid,
                last_validated_at: Some(completed),
                revision: (state.status.revision + 1).min(MAX_REVISION),
            };
            state.initialized = true;
        }
        Ok(SetApiKeyResult {
            saved: true,
            validation,
            state: self.snapshot(),
        })
    }
    /// Validate a candidate without reading, writing, or mutating credential state.
    pub async fn validate_candidate_key(&self, input: String) -> AppResult<ApiKeyValidationResult> {
        let key = normalized_key(&input)?.to_owned();
        let _operation = self.operations.lock().await;
        self.validator.validate(&key).await
    }
    pub async fn validate_key(&self) -> AppResult<ApiKeyValidationResult> {
        let _operation = self.operations.lock().await;
        let key = match self.read().await {
            Ok(key) => key,
            Err(err) => {
                let mut state = self.state.lock();
                if state.status.configured {
                    state.status.validation = ApiKeyValidationState::Unchecked;
                }
                state.initialized = false;
                return Err(err);
            }
        };
        let previous_time = self.state.lock().status.last_validated_at;
        self.publish_presence(key.is_some());
        if key.is_some() {
            self.state.lock().status.last_validated_at = previous_time;
        }
        let Some(key) = key else {
            return Ok(ApiKeyValidationResult {
                valid: false,
                status: 0,
                message: "not_configured".into(),
            });
        };
        let result = self.validator.validate(&key).await;
        let completed = self.clock.now();
        // Re-read to detect external credential edits while HTTP was in flight.
        let current = match self.read().await {
            Ok(current) => current,
            Err(err) => {
                self.state.lock().initialized = false;
                return Err(err);
            }
        };
        if current.as_deref() != Some(&key) {
            self.publish_presence(current.is_some());
            return result;
        }
        let mut state = self.state.lock();
        match &result {
            Ok(value) => {
                state.status.validation = if value.valid {
                    ApiKeyValidationState::Valid
                } else if matches!(value.status, 401 | 403) {
                    ApiKeyValidationState::Invalid
                } else {
                    ApiKeyValidationState::ServiceError
                };
                state.status.last_validated_at = Some(completed);
            }
            Err(AppError::InvalidConfig(_)) => {
                state.status.validation = ApiKeyValidationState::ConfigError
            }
            Err(_) => {
                state.status.validation = ApiKeyValidationState::NetworkError;
                state.status.last_validated_at = Some(completed);
            }
        }
        result
    }
    pub async fn delete_key(&self) -> AppResult<ApiKeyStatus> {
        let _operation = self.operations.lock().await;
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.delete())
            .await
            .map_err(|_| AppError::Io("credential_store_delete_failed".into()))??;
        {
            let mut state = self.state.lock();
            state.status = ApiKeyStatus {
                revision: (state.status.revision + 1).min(MAX_REVISION),
                ..ApiKeyStatus::default()
            };
            state.initialized = true;
        }
        Ok(self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The candidate validator must be read-only on the server: no
    /// X-Bind-Client header. Saving must send it so livesrv binds/rebinds.
    #[tokio::test]
    async fn only_save_validation_requests_client_binding() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback test listener");
        let addr = listener.local_addr().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let mut raw = String::new();
                loop {
                    let n = socket.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if raw.contains("\r\n\r\n") {
                        break;
                    }
                }
                tx.send(raw.to_ascii_lowercase()).unwrap();
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await
                    .unwrap();
            }
        });

        let validator = HttpKeyValidator::for_loopback_test(&format!("http://{addr}/validate"))
            .with_client_id(Arc::new("mb-test-client".to_owned()));
        assert!(validator.validate("candidate-key").await.unwrap().valid);
        assert!(validator.validate_for_save("save-key").await.unwrap().valid);
        server.await.unwrap();

        let candidate_headers = rx.recv().await.unwrap();
        let save_headers = rx.recv().await.unwrap();
        assert!(candidate_headers.contains("x-api-key: candidate-key"));
        assert!(candidate_headers.contains("x-client-id: mb-test-client"));
        assert!(!candidate_headers.contains("x-bind-client"));
        assert!(save_headers.contains("x-api-key: save-key"));
        assert!(save_headers.contains("x-client-id: mb-test-client"));
        assert!(save_headers.contains("x-bind-client: 1"));
    }

    #[test]
    fn trusted_endpoint_and_namespace_constraints() {
        assert!(endpoint("https://example.com/api/apikeys/validate", false).is_ok());
        // Deployments may supply a plain HTTP endpoint; other guards still apply.
        assert!(endpoint("http://116.62.202.132:8080/api/apikeys/validate", false).is_ok());
        assert!(endpoint("http://example.com/api/apikeys/validate", false).is_ok());
        assert!(endpoint("ftp://example.com", false).is_err());
        assert!(endpoint("https://u:p@example.com", false).is_err());
        assert!(endpoint("https://example.com?a=b", false).is_err());
        assert!(endpoint("http://[::1]:12345/validate", true).is_ok());
        assert!(endpoint("http://127.0.0.1:12345/validate", true).is_ok());
        for value in ["", "../user", "user.name", "space name", "非ASCII"] {
            assert!(!valid_namespace(value));
        }
        assert!(valid_namespace("run-123_worker_2"));
        assert!(!valid_namespace(&"x".repeat(65)));
    }
    #[test]
    fn compiled_validate_url_is_usable_when_configured() {
        // env!() is baked in by build.rs from either an exported CI variable or
        // the repo-root .env. An empty value stays a deliberate config error.
        let compiled = env!("METABOOK_VALIDATE_URL");
        let parsed = endpoint(compiled, false);
        if compiled.is_empty() {
            assert!(parsed.is_err());
        } else {
            assert!(
                compiled.starts_with("http://") || compiled.starts_with("https://"),
                "compile-time URL must be an absolute http(s) address"
            );
            assert!(parsed.is_ok(), "compile-time URL failed endpoint checks");
        }
    }
    #[test]
    fn keyring_errors_do_not_expose_underlying_material() {
        let error = keyring::Error::NoStorageAccess(Box::new(std::io::Error::other(
            "reflected-secret-canary",
        )));
        let safe = store_error(error, "credential_store_read_failed");
        assert_eq!(
            serde_json::to_value(&safe).unwrap(),
            serde_json::json!({"kind":"io","message":"credential_store_unavailable"})
        );
        assert!(!format!("{safe:?}").contains("reflected-secret-canary"));
    }
}

#[cfg(test)]
mod configuration_tests {
    use super::*;

    #[test]
    fn runtime_overrides_obey_build_mode_and_isolation() {
        if let Ok(case) = std::env::var("METABOOK_API_KEY_TEST_CASE") {
            let store = KeyringStore::production();
            let transport = HttpKeyValidator::production();
            if cfg!(debug_assertions) && case != "off" {
                if case == "isolated" {
                    assert_eq!(store.service, "com.kb.metabook.e2e.config-test");
                    assert!(!store.unavailable);
                    assert_eq!(
                        transport.endpoint.unwrap().as_str(),
                        "http://127.0.0.1:9/validate"
                    );
                } else {
                    assert!(store.unavailable);
                    assert!(transport.endpoint.is_err());
                }
            } else {
                assert_eq!(store.service, SERVICE);
                assert!(!store.unavailable);
                assert_eq!(
                    transport.endpoint.as_ref().ok(),
                    endpoint(env!("METABOOK_VALIDATE_URL"), false).as_ref().ok()
                );
            }
            return;
        }
        // Each configuration runs in a child process; no global env races with other tests.
        for case in ["off", "isolated", "unsafe"] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", "domain::api_key::configuration_tests::runtime_overrides_obey_build_mode_and_isolation"])
                .env("METABOOK_API_KEY_TEST_CASE", case)
                .env("METABOOK_E2E_VALIDATE_URL", if case == "unsafe" { "http://example.com" } else { "http://127.0.0.1:9/validate" })
                .env("METABOOK_E2E_CREDENTIAL_NAMESPACE", if case == "unsafe" { "../invalid" } else { "config-test" });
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
