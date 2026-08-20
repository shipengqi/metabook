//! Wire structs for the Ok branches of every migrated
//! `#[tauri::command]`.
//!
//! # Why this module exists
//!
//! Before PR-18 every command hand-rolled its own JSON via
//! `serde_json::json!({...})`. Field names, casing, and shape drifted
//! between neighbouring commands, and the frontend had to consume
//! opaque `serde_json::Value`s with `res.foo` string lookups.
//!
//! PR-18 collapses those hand-rolled Values into named
//! `#[derive(Serialize)]` structs. Every field name here is
//! **byte-identical** to what the previous `json!({...})` emitted —
//! this is a type-tightening, not a wire-shape change on the Ok
//! branch. When a struct's field name differs from the legacy JSON
//! key, an explicit `#[serde(rename = "…")]` documents the mismatch.
//!
//! # Casing rules
//!
//! - **Structs that go over the wire as CamelCase in JS-land** use
//!   `#[serde(rename_all = "camelCase")]` on the struct. Multi-word
//!   Rust field names then flow through unchanged (e.g.
//!   `host_os` → `hostOs`, `update_available` → `updateAvailable`).
//! - **Structs that must preserve snake_case JSON keys** (either for
//!   legacy contract reasons or because the JS-side type spells them
//!   snake_case) omit the `rename_all` attribute or `rename` the
//!   specific field.
//!
//! The Err branch is always `AppError`; see `crate::error`.

use serde::Serialize;

// ── ADB / device management ────────────────────────────────────────

/// Return type of `check_scrcpy`. Field names match the legacy
/// `json!({"found": ..., "message": ...})` emission exactly.
#[derive(Debug, Serialize)]
pub struct BinaryStatus {
    pub found: bool,
    pub message: String,
}

/// Return type of `get_devices`. `offline_devices` is kept in
/// snake_case because the TS-side `DevicesResponse` interface spells
/// it that way — flipping to camelCase would ripple into every
/// consumer.
#[derive(Debug, Serialize)]
pub struct DevicesOk {
    pub devices: Vec<String>,
    pub offline_devices: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct MdnsService {
    pub name: String,
    pub service: String,
    pub address: String,
}

/// Return type of `get_mdns_devices`.
#[derive(Debug, Serialize)]
pub struct MdnsOk {
    pub services: Vec<MdnsService>,
}

/// Return type of `adb_connect` / `adb_disconnect` / `adb_pair` /
/// `kill_adb`. The `success` field encodes **business** success — for
/// `adb_connect`, `success:false` means "adb ran but the device
/// refused" (e.g. "cannot connect to X:5555"). IPC-layer failures
/// (spawn failed, timeout) are Err(AppError::*) and never produce an
/// `AdbOk`.
#[derive(Debug, Serialize)]
pub struct AdbOk {
    pub success: bool,
    pub message: String,
}

/// Return type of `adb_shell`. Asymmetric with legacy: the Ok branch
/// now always carries `output` (empty string when the shell wrote
/// nothing). Failure to spawn adb → Err(AppError::SpawnFailed).
#[derive(Debug, Serialize)]
pub struct AdbShellOk {
    pub success: bool,
    pub output: String,
}

/// Return type of `run_terminal_command`. `binary` is `"adb"` or
/// `"scrcpy"` — the resolver picks based on the leading token of
/// `cmd`.
#[derive(Debug, Serialize)]
pub struct TerminalOk {
    pub success: bool,
    pub binary: String,
    pub stdout: String,
    pub stderr: String,
}

/// Return type of `validate_api_key`. `status` is the HTTP status
/// code; `valid` is `2xx`.
#[derive(Debug, Serialize)]
pub struct ApiKeyOk {
    pub valid: bool,
    pub status: u16,
    pub message: String,
}

// ── scrcpy setup / update ─────────────────────────────────────────

/// Return type of `list_scrcpy_options`. `output` is stdout + stderr
/// concatenated (legacy behaviour) — the caller inspects it as raw
/// text with `output.split('\n')`.
#[derive(Debug, Serialize)]
pub struct ScrcpyOptionsOk {
    pub success: bool,
    pub output: String,
}

#[derive(Debug, Serialize)]
pub struct DriverEntry {
    pub id: String,
    pub label: String,
}

/// Return type of `get_render_drivers`. Uses camelCase across the
/// wire — the TS interface is `RenderDriverSupport { hostOs,
/// supportsRenderDriver, detectedDrivers, supportedDrivers,
/// diagnostics }`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderDriversOk {
    pub host_os: String,
    pub supports_render_driver: bool,
    pub detected_drivers: Vec<String>,
    pub supported_drivers: Vec<DriverEntry>,
    pub diagnostics: String,
}

/// Return type of `check_scrcpy_update`. Legacy keys were
/// `update_available`, `local_version`, `latest_version`, all in
/// snake_case on the JS side — preserve that with an explicit
/// `serde(rename_all = "snake_case")`. Post-PR-18 the `message`
/// field is only populated on the "up-to-date" path; genuine
/// fetch/network failures land in Err(AppError::Network).
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct UpdateCheckOk {
    pub update_available: bool,
    pub local_version: Option<String>,
    pub latest_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn binary_status_wire_shape() {
        let v = to_value(BinaryStatus {
            found: true,
            message: "Scrcpy Ready".into(),
        })
        .unwrap();
        assert_eq!(v, json!({ "found": true, "message": "Scrcpy Ready" }));
    }

    #[test]
    fn devices_ok_keeps_snake_case_key() {
        let v = to_value(DevicesOk {
            devices: vec!["emu-5554".into()],
            offline_devices: vec![],
        })
        .unwrap();
        assert_eq!(
            v,
            json!({ "devices": ["emu-5554"], "offline_devices": [] })
        );
    }

    #[test]
    fn mdns_ok_shape() {
        let v = to_value(MdnsOk {
            services: vec![MdnsService {
                name: "n".into(),
                service: "s".into(),
                address: "a".into(),
            }],
        })
        .unwrap();
        assert_eq!(
            v,
            json!({ "services": [ { "name": "n", "service": "s", "address": "a" } ] })
        );
    }

    #[test]
    fn adb_ok_success_field() {
        let v = to_value(AdbOk {
            success: false,
            message: "cannot connect".into(),
        })
        .unwrap();
        assert_eq!(v, json!({ "success": false, "message": "cannot connect" }));
    }

    #[test]
    fn adb_shell_ok_output_field() {
        let v = to_value(AdbShellOk {
            success: true,
            output: "hello\n".into(),
        })
        .unwrap();
        assert_eq!(v, json!({ "success": true, "output": "hello\n" }));
    }

    #[test]
    fn terminal_ok_all_fields_present() {
        let v = to_value(TerminalOk {
            success: true,
            binary: "adb".into(),
            stdout: "ok".into(),
            stderr: "".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            json!({ "success": true, "binary": "adb", "stdout": "ok", "stderr": "" })
        );
    }

    #[test]
    fn api_key_ok_shape() {
        let v = to_value(ApiKeyOk {
            valid: true,
            status: 200,
            message: "OK".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            json!({ "valid": true, "status": 200, "message": "OK" })
        );
    }

    #[test]
    fn scrcpy_options_ok_shape() {
        let v = to_value(ScrcpyOptionsOk {
            success: true,
            output: "line1\nline2".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            json!({ "success": true, "output": "line1\nline2" })
        );
    }

    #[test]
    fn render_drivers_ok_flips_to_camel_case() {
        let v = to_value(RenderDriversOk {
            host_os: "windows".into(),
            supports_render_driver: true,
            detected_drivers: vec!["opengl".into()],
            supported_drivers: vec![DriverEntry {
                id: "opengl".into(),
                label: "OpenGL".into(),
            }],
            diagnostics: "ok".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            json!({
                "hostOs": "windows",
                "supportsRenderDriver": true,
                "detectedDrivers": ["opengl"],
                "supportedDrivers": [{ "id": "opengl", "label": "OpenGL" }],
                "diagnostics": "ok",
            })
        );
    }

    #[test]
    fn update_check_ok_keeps_snake_case_and_skips_null_message() {
        let v_no_msg = to_value(UpdateCheckOk {
            update_available: false,
            local_version: Some("3.2".into()),
            latest_version: Some("3.2".into()),
            message: None,
        })
        .unwrap();
        // `message: null` is omitted, matching the legacy "no
        // message on the up-to-date branch" contract.
        assert_eq!(
            v_no_msg,
            json!({
                "update_available": false,
                "local_version": "3.2",
                "latest_version": "3.2",
            })
        );

        let v_with_msg = to_value(UpdateCheckOk {
            update_available: false,
            local_version: None,
            latest_version: None,
            message: Some("Scrcpy not installed or not working".into()),
        })
        .unwrap();
        assert_eq!(
            v_with_msg,
            json!({
                "update_available": false,
                "local_version": null,
                "latest_version": null,
                "message": "Scrcpy not installed or not working",
            })
        );
    }
}
