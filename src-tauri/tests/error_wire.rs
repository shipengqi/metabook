//! PR-18 wire-shape snapshots for `AppError`.
//!
//! # Purpose
//!
//! Every `#[tauri::command]` in Metabook now returns `AppResult<T>`;
//! when a command returns `Err(AppError::X(...))`, Tauri serialises
//! the error as `{ kind, message }`. This test locks that JSON
//! contract for every `AppError` variant we ship — accidentally
//! changing the `serde(tag/content/rename_all)` attributes or
//! renaming a variant would break the frontend `services/appError.ts`
//! discriminator, and this test rings the alarm first.
//!
//! # Scope
//!
//! This is a **contract test**, not a functional test. It doesn't
//! spawn Tauri or invoke commands — it constructs each `AppError`
//! variant directly and asserts `serde_json::to_value` against the
//! expected `{kind, message}` object.
//!
//! # When this test fails
//!
//! If you renamed a variant, added a variant, or changed a
//! `serde(rename)`, update BOTH sides:
//! 1. The `EXPECTED` table below.
//! 2. `src/services/appError.ts` on the frontend (its
//!    `AppErrorKind` union type).
//!
//! Then verify `src-tauri/tests/command_surface.rs` and
//! `docs/ipc-surface.md` stay in sync.

use metabook_lib::error::AppError;
use serde_json::{json, to_value, Value};

/// Every (constructor, expected JSON) pair, ordered as the variants
/// are declared in `src/error.rs`. If you add a variant, add a row
/// here — the `panic!` at the bottom of `all_variants_have_stable_wire_shape`
/// counts entries and complains if the total drifts from
/// `expected_variant_count`.
#[allow(deprecated)] // `AppError::Other` is intentionally exercised here
fn variants() -> Vec<(AppError, Value)> {
    vec![
        (
            AppError::DeviceNotConnected("emulator-5554".into()),
            json!({ "kind": "deviceNotConnected", "message": "emulator-5554" }),
        ),
        (
            AppError::BinaryNotFound("adb".into()),
            json!({ "kind": "binaryNotFound", "message": "adb" }),
        ),
        (
            AppError::ScrcpyStartTimeout(27183),
            // Note: this variant's payload is a `u16`, so JSON `message`
            // is a NUMBER. The frontend must not assume `message` is a
            // string across all variants — see `appError.ts`'s
            // `appErrorMessage(e)` helper which stringifies.
            json!({ "kind": "scrcpyStartTimeout", "message": 27183 }),
        ),
        (
            AppError::Timeout("adb connect 192.168.1.10 timed out".into()),
            json!({ "kind": "timeout", "message": "adb connect 192.168.1.10 timed out" }),
        ),
        (
            AppError::SpawnFailed("scrcpy: No such file or directory".into()),
            json!({ "kind": "spawnFailed", "message": "scrcpy: No such file or directory" }),
        ),
        (
            AppError::AdbCli("adb: error: no devices/emulators found".into()),
            json!({ "kind": "adbCli", "message": "adb: error: no devices/emulators found" }),
        ),
        (
            AppError::ScrcpyProtocol("Expected session header (MSB=1) as first packet".into()),
            json!({ "kind": "scrcpyProtocol", "message": "Expected session header (MSB=1) as first packet" }),
        ),
        (
            AppError::Script("Rhai runtime error".into()),
            json!({ "kind": "script", "message": "Rhai runtime error" }),
        ),
        (
            AppError::InvalidConfig("Unknown keycode: GUMBO".into()),
            json!({ "kind": "invalidConfig", "message": "Unknown keycode: GUMBO" }),
        ),
        (
            AppError::PathResolve("video_dir: HOME not set".into()),
            json!({ "kind": "pathResolve", "message": "video_dir: HOME not set" }),
        ),
        (
            AppError::WindowInit("label collision".into()),
            json!({ "kind": "windowInit", "message": "label collision" }),
        ),
        (
            AppError::Io("permission denied".into()),
            json!({ "kind": "io", "message": "permission denied" }),
        ),
        (
            AppError::Network("connection reset".into()),
            json!({ "kind": "network", "message": "connection reset" }),
        ),
        (
            AppError::Other("legacy transitional payload".into()),
            json!({ "kind": "other", "message": "legacy transitional payload" }),
        ),
    ]
}

#[test]
fn all_variants_have_stable_wire_shape() {
    // Total variant count — if this drifts, the `variants()` table
    // is out of sync with `enum AppError`. Update the constant AND
    // the table in the same commit.
    let expected_variant_count = 14;

    let rows = variants();
    assert_eq!(
        rows.len(),
        expected_variant_count,
        "variants() table has {} entries but the test expected {}. \
         Add / remove a row so this test covers every AppError variant.",
        rows.len(),
        expected_variant_count
    );

    for (err, expected) in rows {
        let got = to_value(&err).unwrap_or_else(|e| {
            panic!("serialising {err:?} failed: {e}");
        });
        assert_eq!(
            got, expected,
            "wire-shape mismatch for {err:?}: expected {expected}, got {got}"
        );
    }
}

#[test]
fn every_wire_object_has_exactly_kind_and_message_keys() {
    // Guard against accidentally adding a third field to an
    // `AppError` variant's serialisation. The frontend
    // `services/appError.ts::isAppError` uses key-presence to
    // discriminate, and gaining a third key without updating the
    // frontend would be silent breakage.
    #[allow(deprecated)]
    let all: Vec<AppError> = vec![
        AppError::DeviceNotConnected("d".into()),
        AppError::BinaryNotFound("b".into()),
        AppError::ScrcpyStartTimeout(1),
        AppError::Timeout("t".into()),
        AppError::SpawnFailed("s".into()),
        AppError::AdbCli("a".into()),
        AppError::ScrcpyProtocol("p".into()),
        AppError::Script("s".into()),
        AppError::InvalidConfig("i".into()),
        AppError::PathResolve("p".into()),
        AppError::WindowInit("w".into()),
        AppError::Io("i".into()),
        AppError::Network("n".into()),
        AppError::Other("o".into()),
    ];

    for err in all {
        let value = to_value(&err).unwrap();
        let obj = value
            .as_object()
            .unwrap_or_else(|| panic!("{err:?} did not serialise to a JSON object"));
        assert_eq!(
            obj.len(),
            2,
            "{err:?} serialised with {} fields, expected 2 ({{kind, message}}). Got: {value}",
            obj.len()
        );
        assert!(obj.contains_key("kind"), "{err:?}: missing `kind` key");
        assert!(obj.contains_key("message"), "{err:?}: missing `message` key");
    }
}

#[test]
fn kind_values_are_stable_camel_case() {
    // Snapshot the kind vocabulary. If a variant is renamed and
    // this test still passes, someone forgot the frontend
    // `services/appError.ts::AppErrorKind` type update.
    let expected_kinds: &[&str] = &[
        "deviceNotConnected",
        "binaryNotFound",
        "scrcpyStartTimeout",
        "timeout",
        "spawnFailed",
        "adbCli",
        "scrcpyProtocol",
        "script",
        "invalidConfig",
        "pathResolve",
        "windowInit",
        "io",
        "network",
        "other",
    ];

    let rows = variants();
    let got: Vec<&str> = rows
        .iter()
        .map(|(_, v)| v.get("kind").and_then(|k| k.as_str()).unwrap())
        .collect();

    assert_eq!(
        got, expected_kinds,
        "kind vocabulary drift. Update `src/services/appError.ts::AppErrorKind` if intentional."
    );
}

#[test]
fn api_key_failures_keep_existing_two_field_error_contract() {
    for (error, kind, code) in [
        (
            AppError::InvalidConfig("api_key_endpoint_invalid".into()),
            "invalidConfig",
            "api_key_endpoint_invalid",
        ),
        (
            AppError::Io("credential_store_write_failed".into()),
            "io",
            "credential_store_write_failed",
        ),
        (
            AppError::Network("api_key_network_unavailable".into()),
            "network",
            "api_key_network_unavailable",
        ),
        (
            AppError::Timeout("api_key_validation_timeout".into()),
            "timeout",
            "api_key_validation_timeout",
        ),
    ] {
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({"kind":kind,"message":code})
        );
    }
}
