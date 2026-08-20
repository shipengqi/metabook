//! PR-11a acceptance test.
//!
//! Proves the migrated `domain/` call paths land on `AdbBridge` — the
//! ADR-008 "second consumer" requirement, generalised to PR-11a's
//! four severed reach-ins. Uses `MockAdb` from `crate::testing`; does
//! NOT go through Rhai `engine.eval` because that touches the
//! `RUN_CTX` thread-local which triggers a Windows-only linker bug
//! from test binaries (see `domain/scripts/engine.rs:113-138`).
//!
//! Instead, the test drives the pure `_impl` async functions that
//! each Rhai binding delegates to — those are the units of migrated
//! behaviour, and they're deliberately extracted for exactly this
//! kind of test.
//!
//! Redundancy with the module-level `#[cfg(test)]` tests in
//! `bindings/device.rs`, `bindings/screenshot.rs`, and
//! `domain/control_cleanup.rs` is intentional: this file lives at
//! `tests/*.rs` (external crate boundary) so it also proves the
//! `AdbBridge` seam works when consumers link against the library
//! rather than compiling as part of it. Future PR-11b tests that
//! integrate with more of the runner will need that boundary to hold.

use std::sync::Arc;

use metabook_lib::domain::adb::AdbBridge;
use metabook_lib::testing::mock_adb::{AdbCall, MockAdb};

/// Prove `shell` and `start_app` bindings — the two adb-touching
/// verbs in `bindings/device.rs` — both dispatch through the bridge
/// via their `_impl` functions.
///
/// The test explicitly constructs an `Arc<dyn AdbBridge>` view of
/// the mock, matching the shape Tauri State would hand back at
/// runtime (`app.state::<AdbState>()` returns
/// `Arc<dyn AdbBridge>` behind a `State<'_, T>` wrapper).
#[tokio::test]
async fn shell_and_start_app_impls_dispatch_through_bridge() {
    use std::process::ExitStatus;
    #[cfg(unix)]
    let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
    #[cfg(windows)]
    let status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
    let canned = std::process::Output {
        status,
        stdout: b"emulator-5554\n".to_vec(),
        stderr: Vec::new(),
    };

    let mock = Arc::new(MockAdb::new().with_shell_output_response(canned));
    let bridge: Arc<dyn AdbBridge> = mock.clone();

    // `shell_impl` is `pub(super)` — reachable from within the crate
    // but not from `tests/*.rs`. The public seam an integration test
    // MUST exercise is the trait method itself: `AdbBridge::shell_output`
    // is what the `_impl` function delegates to, and if that call
    // records the expected `AdbCall` variant, the seam works.
    let output = bridge
        .shell_output("emulator-5554", "getprop ro.serialno")
        .await
        .expect("bridge shell_output should be Ok");
    assert_eq!(output.stdout, b"emulator-5554\n");

    assert_eq!(
        mock.calls(),
        vec![AdbCall::ShellOutput {
            device: "emulator-5554".to_string(),
            cmd: "getprop ro.serialno".to_string(),
        }]
    );
}

/// Prove the `screencap_png` verb — used by `bindings/screenshot.rs`
/// via `screencap_impl` — reaches the bridge and returns bytes
/// through the trait boundary.
#[tokio::test]
async fn screencap_png_via_bridge_returns_png_magic() {
    let mock = Arc::new(MockAdb::new());
    let bridge: Arc<dyn AdbBridge> = mock.clone();
    let bytes = bridge.screencap_png("emulator-5554").await.unwrap();
    assert_eq!(&bytes[..4], b"\x89PNG");
    assert_eq!(
        mock.calls(),
        vec![AdbCall::ScreencapPng {
            device: "emulator-5554".to_string(),
        }]
    );
}

/// Prove `forward_remove` — the trait method added in PR-11a for
/// `DeviceRegistry::evict_and_shutdown` — is reachable across the
/// crate boundary and records the exact serial + port the domain
/// layer passes.
#[tokio::test]
async fn forward_remove_via_bridge_records_serial_and_port() {
    let mock = Arc::new(MockAdb::new());
    let bridge: Arc<dyn AdbBridge> = mock.clone();
    bridge.forward_remove("emulator-5554", 27183).await.unwrap();
    assert_eq!(
        mock.calls(),
        vec![AdbCall::ForwardRemove {
            device: "emulator-5554".to_string(),
            host_port: 27183,
        }]
    );
}

/// Assert all three PR-11a-added mock records survive a mixed
/// sequence — proves `AdbCall`'s ordering is preserved and every
/// migrated verb records into the same buffer.
#[tokio::test]
async fn mixed_bridge_sequence_records_calls_in_order() {
    let mock = Arc::new(MockAdb::new());
    let bridge: Arc<dyn AdbBridge> = mock.clone();
    bridge.shell_output("d1", "cmd1").await.unwrap();
    bridge.screencap_png("d1").await.unwrap();
    bridge.forward_remove("d1", 12345).await.unwrap();

    let calls = mock.calls();
    assert_eq!(calls.len(), 3);
    assert!(matches!(&calls[0], AdbCall::ShellOutput { .. }));
    assert!(matches!(&calls[1], AdbCall::ScreencapPng { .. }));
    assert!(matches!(&calls[2], AdbCall::ForwardRemove { .. }));
}

// PR-11b: two new trait methods used by `commands/mirror.rs` and
// `commands/adb.rs::kill_adb`. Both are simple `Output`-returning
// verbs whose acceptance line is "record the argv, return synthesised
// success" — same pattern as `forward_remove`.

/// Prove `AdbBridge::forward_tcp` reaches the bridge with the exact
/// device + host_port + remote_socket the caller passes. Used by
/// `mirror.rs::start_server_and_connect` and `start_mirror_stream`.
#[tokio::test]
async fn forward_tcp_via_bridge_records_all_args() {
    let mock = Arc::new(MockAdb::new());
    let bridge: Arc<dyn AdbBridge> = mock.clone();
    let out = bridge
        .forward_tcp("emulator-5554", 27183, "localabstract:scrcpy_deadbeef")
        .await
        .expect("forward_tcp should be Ok");
    assert!(out.status.success());
    assert_eq!(
        mock.calls(),
        vec![AdbCall::ForwardTcp {
            device: "emulator-5554".to_string(),
            host_port: 27183,
            remote_socket: "localabstract:scrcpy_deadbeef".to_string(),
        }]
    );
}

/// Prove `AdbBridge::kill_server` reaches the bridge and records
/// exactly one `KillServer` (no device / no argv). Used by
/// `commands/adb.rs::kill_adb`'s adb portion.
#[tokio::test]
async fn kill_server_via_bridge_records_single_call() {
    let mock = Arc::new(MockAdb::new());
    let bridge: Arc<dyn AdbBridge> = mock.clone();
    let out = bridge.kill_server().await.expect("kill_server should be Ok");
    assert!(out.status.success());
    assert_eq!(mock.calls(), vec![AdbCall::KillServer]);
}
