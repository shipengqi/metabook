//! `MockAdb` — the test-side [`AdbBridge`] adapter.
//!
//! Records every call it receives and returns configurable defaults.
//! Deliberately minimal — no `expect_*` DSL, no per-device routing.
//! Six of the eight [`AdbBridge`] verbs are recorded (`push`,
//! `install_apk`, `shell`, `shell_output`, `screencap_png`,
//! `forward_remove`); `connect`, `disconnect`, and `pair` remain
//! `todo!()` since no `domain/` consumer needs them yet — add a
//! variant to [`AdbCall`] and a recording impl when they do.
//!
//! [`AdbBridge`]: crate::domain::adb::AdbBridge
//! [`BatchResult`]: crate::domain::adb::BatchResult
//!
//! [`AdbBridge`]: crate::domain::adb::AdbBridge
//! [`BatchResult`]: crate::domain::adb::BatchResult

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use parking_lot::Mutex;

use crate::domain::adb::{AdbBridge, BatchResult};

/// One recorded invocation. One variant per trait method that
/// [`MockAdb`] currently supports. `connect`, `disconnect`, and
/// `pair` are `todo!()` in the impl below — when the first test
/// needs them, add a variant here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdbCall {
    Push {
        device: String,
        local: PathBuf,
        remote: String,
    },
    InstallApk {
        device: String,
        apk: PathBuf,
    },
    Shell {
        device: String,
        cmd: String,
    },
    /// PR-11a: promoted from `todo!()` for the `shell` and `start_app`
    /// Rhai bindings that need raw stdout.
    ShellOutput {
        device: String,
        cmd: String,
    },
    ScreencapPng {
        device: String,
    },
    /// PR-11a: added for `DeviceRegistry::evict_and_shutdown`.
    ForwardRemove {
        device: String,
        host_port: u16,
    },
    /// PR-11b: added for `commands/mirror.rs`'s scrcpy-server setup.
    ForwardTcp {
        device: String,
        host_port: u16,
        remote_socket: String,
    },
    /// PR-11b: added for `commands/adb.rs::kill_adb`'s adb portion.
    KillServer,
}

/// In-memory `AdbBridge` for tests. `Clone` returns another handle
/// to the *same* recording buffer, so calls made by tasks spawned
/// from [`fanout`] show up when the parent inspects `.calls()`.
///
/// [`fanout`]: crate::domain::adb::fanout
#[derive(Debug, Clone)]
pub struct MockAdb {
    calls: Arc<Mutex<Vec<AdbCall>>>,
    default_response: Arc<BatchResult>,
    /// Canned `Output` returned by `shell_output`. `None` → synthesise
    /// an empty-stdout success. Wrapped in `Arc` for cheap `Clone`.
    shell_output_response: Arc<Option<std::process::Output>>,
    /// If true, `shell_output` records the call and then never
    /// returns (an infinite `pending().await`). Used by the
    /// `resolve_coord` regression test to prove that the caller's
    /// `MODEL_PROBE_TIMEOUT` fires — see
    /// `domain::scripts::util::probe_model_impl`.
    shell_output_hangs: bool,
}

impl Default for MockAdb {
    fn default() -> Self {
        Self::new()
    }
}

impl MockAdb {
    /// Fresh mock with a success default. `device` on the returned
    /// `BatchResult` is filled in per-call from the method's `device`
    /// argument — the field on the stored default is a placeholder.
    pub fn new() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            default_response: Arc::new(BatchResult {
                device: String::new(),
                success: true,
                error: None,
            }),
            shell_output_response: Arc::new(None),
            shell_output_hangs: false,
        }
    }

    /// Override the default response returned by every batch method.
    /// The `device` field on the response is still overwritten per
    /// call — this lets a test simulate "every device fails with
    /// message X" without hand-crafting each row.
    pub fn with_default_response(mut self, r: BatchResult) -> Self {
        self.default_response = Arc::new(r);
        self
    }

    /// Set the canned `Output` returned by every `shell_output` call.
    /// Without this, `shell_output` returns a synthesised empty-stdout
    /// success. Kept as a single global override — YAGNI wins over a
    /// per-call routing DSL until a test actually needs one.
    pub fn with_shell_output_response(mut self, output: std::process::Output) -> Self {
        self.shell_output_response = Arc::new(Some(output));
        self
    }

    /// Make `shell_output` hang forever after recording the call —
    /// the returned future is `pending()` and never resolves. Simulates
    /// the Windows + wireless-ADB stall PR-11a introduced (see
    /// `domain::scripts::util::probe_model_impl`). The test wraps the
    /// call in `tokio::time::timeout` to observe that behaviour.
    ///
    /// Mutually exclusive with `with_shell_output_response`; when
    /// `shell_output_hangs` is set the canned response is ignored.
    pub fn with_hanging_shell_output(mut self) -> Self {
        self.shell_output_hangs = true;
        self
    }

    /// Snapshot the recorded calls in the order they arrived.
    pub fn calls(&self) -> Vec<AdbCall> {
        self.calls.lock().clone()
    }

    /// Build a `BatchResult` from the configured default, overriding
    /// the `device` field to match this call's argument.
    fn respond(&self, device: &str) -> BatchResult {
        BatchResult {
            device: device.to_string(),
            success: self.default_response.success,
            error: self.default_response.error.clone(),
        }
    }
}

/// Build a zero-exit, empty-stdout, empty-stderr `Output`. Used by
/// every mock method that returns `std::io::Result<Output>` when no
/// canned response is configured. Free function because
/// `std::process::Output` has no constructor and the platform-cfg
/// dance is a nuisance to inline everywhere.
fn empty_success_output() -> std::process::Output {
    use std::process::ExitStatus;
    #[cfg(unix)]
    let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
    #[cfg(windows)]
    let status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
    std::process::Output {
        status,
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

#[async_trait]
impl AdbBridge for MockAdb {
    async fn push(&self, device: &str, local: &Path, remote: &str) -> BatchResult {
        self.calls.lock().push(AdbCall::Push {
            device: device.to_string(),
            local: local.to_path_buf(),
            remote: remote.to_string(),
        });
        self.respond(device)
    }

    async fn install_apk(&self, device: &str, apk: &Path) -> BatchResult {
        self.calls.lock().push(AdbCall::InstallApk {
            device: device.to_string(),
            apk: apk.to_path_buf(),
        });
        self.respond(device)
    }

    async fn shell(&self, device: &str, cmd: &str) -> BatchResult {
        self.calls.lock().push(AdbCall::Shell {
            device: device.to_string(),
            cmd: cmd.to_string(),
        });
        self.respond(device)
    }

    async fn screencap_png(&self, device: &str) -> Result<Vec<u8>, String> {
        self.calls.lock().push(AdbCall::ScreencapPng {
            device: device.to_string(),
        });
        // Minimal PNG magic — enough to satisfy any "looks like a PNG"
        // downstream check without dragging a real fixture in.
        Ok(vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
    }

    /// PR-11a: promoted from `todo!()`. The Rhai `shell` and
    /// `start_app` bindings need raw stdout; without recording here,
    /// tests can't verify that migrated call paths actually reach
    /// the bridge.
    async fn shell_output(
        &self,
        device: &str,
        cmd: &str,
    ) -> std::io::Result<std::process::Output> {
        self.calls.lock().push(AdbCall::ShellOutput {
            device: device.to_string(),
            cmd: cmd.to_string(),
        });
        // `with_hanging_shell_output()` — never resolve. Simulates
        // the Windows + wireless-ADB stall for `probe_model_impl`'s
        // timeout regression test.
        if self.shell_output_hangs {
            std::future::pending::<()>().await;
            unreachable!("pending() future never resolves");
        }
        // Return the canned response if configured, else synthesise a
        // zero-exit empty-stdout Output. `std::process::Output` has no
        // constructor — build via ExitStatus platform shims.
        if let Some(canned) = self.shell_output_response.as_ref() {
            Ok(canned.clone())
        } else {
            Ok(empty_success_output())
        }
    }

    /// PR-11a: `DeviceRegistry::evict_and_shutdown`'s only trait dep.
    async fn forward_remove(&self, device: &str, host_port: u16) -> std::io::Result<()> {
        self.calls.lock().push(AdbCall::ForwardRemove {
            device: device.to_string(),
            host_port,
        });
        Ok(())
    }

    /// PR-11b: `commands/mirror.rs` uses this to open the scrcpy-server
    /// socket forward. Recorded + returns a synthesised empty-success
    /// `Output`, same shape as `shell_output`.
    async fn forward_tcp(
        &self,
        device: &str,
        host_port: u16,
        remote_socket: &str,
    ) -> std::io::Result<std::process::Output> {
        self.calls.lock().push(AdbCall::ForwardTcp {
            device: device.to_string(),
            host_port,
            remote_socket: remote_socket.to_string(),
        });
        Ok(empty_success_output())
    }

    /// PR-11b: `commands/adb.rs::kill_adb` uses this for `adb kill-server`.
    async fn kill_server(&self) -> std::io::Result<std::process::Output> {
        self.calls.lock().push(AdbCall::KillServer);
        Ok(empty_success_output())
    }

    async fn connect(
        &self,
        _ip: &str,
        _timeout_secs: u64,
    ) -> std::io::Result<Option<std::process::Output>> {
        todo!("MockAdb::connect — grow the mock when the first test needs it (see PR-11 plan)")
    }

    async fn disconnect(&self, _ip: &str) -> std::io::Result<std::process::Output> {
        todo!("MockAdb::disconnect — grow the mock when the first test needs it (see PR-11 plan)")
    }

    async fn pair(
        &self,
        _ip: &str,
        _code: &str,
    ) -> std::io::Result<std::process::Output> {
        todo!("MockAdb::pair — grow the mock when the first test needs it (see PR-11 plan)")
    }
}

#[cfg(test)]
mod mock_tests {
    use super::*;
    use crate::domain::adb::fanout;

    #[tokio::test]
    async fn records_push_call() {
        let mock = MockAdb::new();
        let r = mock
            .push("emu-5554", Path::new("/tmp/a.apk"), "/sdcard/Download/")
            .await;
        // Response uses the configured default (success = true) with
        // the device field filled from the call.
        assert!(r.success);
        assert_eq!(r.device, "emu-5554");
        assert_eq!(
            mock.calls(),
            vec![AdbCall::Push {
                device: "emu-5554".to_string(),
                local: PathBuf::from("/tmp/a.apk"),
                remote: "/sdcard/Download/".to_string(),
            }]
        );
    }

    #[tokio::test]
    async fn default_response_override_flips_success() {
        let mock = MockAdb::new().with_default_response(BatchResult {
            device: String::new(),
            success: false,
            error: Some("simulated failure".to_string()),
        });
        let r = mock.shell("emu", "getprop ro.product.model").await;
        assert!(!r.success);
        assert_eq!(r.error.as_deref(), Some("simulated failure"));
    }

    // PR-11 acceptance test — proves both trait dispatch AND the
    // generic `fanout` compose with `MockAdb`. This is the second
    // consumer ADR-002 required before the trait was legitimate.
    #[tokio::test]
    async fn fanout_over_mock_dispatches_to_each_device() {
        let mock = MockAdb::new().with_default_response(BatchResult {
            device: String::new(),
            success: true,
            error: None,
        });
        let devices = vec!["d1".to_string(), "d2".to_string()];
        let results = fanout(&mock, devices, |m, d| async move {
            m.push(&d, Path::new("/a"), "/b").await
        })
        .await;

        // (a) 2 results returned.
        assert_eq!(results.len(), 2);
        // (b) both success.
        assert!(results.iter().all(|r| r.success));
        // (c) both devices seen (order-tolerant — fanout uses
        // tokio::spawn so ordering is unspecified).
        let mut devs: Vec<String> = results.iter().map(|r| r.device.clone()).collect();
        devs.sort();
        assert_eq!(devs, vec!["d1".to_string(), "d2".to_string()]);

        // Mock also recorded 2 push calls, one per device.
        let mut recorded_devs: Vec<String> = mock
            .calls()
            .into_iter()
            .map(|c| match c {
                AdbCall::Push { device, .. } => device,
                other => panic!("expected only Push calls, got {:?}", other),
            })
            .collect();
        recorded_devs.sort();
        assert_eq!(recorded_devs, vec!["d1".to_string(), "d2".to_string()]);
    }

    // PR-11a: promoted shell_output from `todo!()`. Two tests — one
    // for the default empty-stdout path, one for the canned response.
    #[tokio::test]
    async fn shell_output_default_returns_empty_success_and_records() {
        let mock = MockAdb::new();
        let out = mock
            .shell_output("emu-5554", "getprop ro.product.model")
            .await
            .expect("mock shell_output should be Ok");
        assert!(out.status.success());
        assert!(out.stdout.is_empty());
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ShellOutput {
                device: "emu-5554".to_string(),
                cmd: "getprop ro.product.model".to_string(),
            }]
        );
    }

    #[tokio::test]
    async fn shell_output_returns_canned_response_when_set() {
        use std::process::ExitStatus;
        #[cfg(unix)]
        let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
        #[cfg(windows)]
        let status =
            <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
        let canned = std::process::Output {
            status,
            stdout: b"Pixel 7\n".to_vec(),
            stderr: Vec::new(),
        };
        let mock = MockAdb::new().with_shell_output_response(canned);
        let out = mock.shell_output("emu", "getprop ro.product.model").await.unwrap();
        assert_eq!(out.stdout, b"Pixel 7\n");
    }

    // PR-11a: new trait method.
    #[tokio::test]
    async fn forward_remove_records_and_returns_ok() {
        let mock = MockAdb::new();
        mock.forward_remove("emu-5554", 27183).await.unwrap();
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ForwardRemove {
                device: "emu-5554".to_string(),
                host_port: 27183,
            }]
        );
    }

    // PR-11b: two new trait methods.
    #[tokio::test]
    async fn forward_tcp_records_and_returns_ok() {
        let mock = MockAdb::new();
        let out = mock
            .forward_tcp("emu-5554", 27183, "localabstract:scrcpy_deadbeef")
            .await
            .expect("mock forward_tcp should be Ok");
        assert!(out.status.success());
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ForwardTcp {
                device: "emu-5554".to_string(),
                host_port: 27183,
                remote_socket: "localabstract:scrcpy_deadbeef".to_string(),
            }]
        );
    }

    #[tokio::test]
    async fn kill_server_records_and_returns_ok() {
        let mock = MockAdb::new();
        let out = mock.kill_server().await.expect("mock kill_server should be Ok");
        assert!(out.status.success());
        assert_eq!(mock.calls(), vec![AdbCall::KillServer]);
    }
}
