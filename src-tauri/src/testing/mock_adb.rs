//! `MockAdb` — the test-side [`AdbBridge`] adapter.
//!
//! Records every call it receives and returns a configurable default
//! [`BatchResult`]. Deliberately minimal — no `expect_*` DSL, no
//! per-device routing. YAGNI: grow the API when the first real
//! integration test needs more (PR-11a's runner tests being the
//! likely first customer).
//!
//! [`AdbBridge`]: crate::domain::adb::AdbBridge
//! [`BatchResult`]: crate::domain::adb::BatchResult

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use parking_lot::Mutex;

use crate::domain::adb::{AdbBridge, BatchResult};

/// One recorded invocation. One variant per trait method that
/// [`MockAdb`] currently supports. `shell_output`, `connect`,
/// `disconnect`, and `pair` are `todo!()` in the impl below — when
/// the first test needs them, add a variant here.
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
    ScreencapPng {
        device: String,
    },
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

    // Deliberately unimplemented. When a test first reaches for one
    // of these, add an `AdbCall` variant and the recording body —
    // the compiler's `todo!` panic tells the implementer exactly
    // where to look.
    async fn shell_output(
        &self,
        _device: &str,
        _cmd: &str,
    ) -> std::io::Result<std::process::Output> {
        todo!("MockAdb::shell_output — grow the mock when the first test needs it (see PR-11 plan)")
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
}
