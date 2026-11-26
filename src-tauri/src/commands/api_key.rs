use super::wire::{ApiKeyOk, ApiKeyStatus, SetApiKeyResult};
use crate::{
    domain::api_key::ApiKeyService,
    error::{AppError, AppResult},
    ClientIdState,
};
use tauri::{State, WebviewWindow};

fn require_main(label: &str) -> AppResult<()> {
    if label != "main" {
        return Err(AppError::InvalidConfig("api_key_window_forbidden".into()));
    }
    Ok(())
}
/// Stable Windows client ID to bind in livesrv's Key management page.
#[tauri::command]
pub fn get_client_id(state: tauri::State<'_, ClientIdState>) -> String {
    state.id.as_str().to_owned()
}
#[tauri::command]
pub async fn get_api_key_status(
    window: WebviewWindow,
    service: State<'_, ApiKeyService>,
) -> AppResult<ApiKeyStatus> {
    require_main(window.label())?;
    service.get_status().await
}
#[tauri::command]
pub async fn set_api_key(
    window: WebviewWindow,
    service: State<'_, ApiKeyService>,
    api_key: String,
) -> AppResult<SetApiKeyResult> {
    require_main(window.label())?;
    service.set_key(api_key).await
}
#[tauri::command]
pub async fn validate_api_key_candidate(
    window: WebviewWindow,
    service: State<'_, ApiKeyService>,
    api_key: String,
) -> AppResult<ApiKeyOk> {
    require_main(window.label())?;
    service.validate_candidate_key(api_key).await
}
#[tauri::command]
pub async fn validate_api_key(
    window: WebviewWindow,
    service: State<'_, ApiKeyService>,
) -> AppResult<ApiKeyOk> {
    require_main(window.label())?;
    service.validate_key().await
}
#[tauri::command]
pub async fn delete_api_key(
    window: WebviewWindow,
    service: State<'_, ApiKeyService>,
) -> AppResult<ApiKeyStatus> {
    require_main(window.label())?;
    service.delete_key().await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_commands_reject_other_windows() {
        assert!(require_main("main").is_ok());
        for label in ["splashscreen", "device-emulator-5554", ""] {
            assert_eq!(
                serde_json::to_value(require_main(label).unwrap_err()).unwrap(),
                serde_json::json!({"kind":"invalidConfig","message":"api_key_window_forbidden"})
            );
        }
    }
}
