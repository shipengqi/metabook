//! Shared primitives for cleaning up per-device scrcpy state.
//!
//! # Why this module exists
//!
//! Before PR-13, `commands/mirror.rs` had four call sites that each
//! ran a subset of the same shutdown steps:
//!
//! - `disconnect_control` — remove socket + adb-forward-remove +
//!   kill the `__headless__` server child.
//! - `stop_mirror_stream` — cancel stream token + remove socket +
//!   adb-forward-remove + kill the `__mirror__` server child.
//! - `cleanup_device_stream` — everything above, PLUS kill the
//!   `__headless__` child, sleep 50 ms, and emit `stream-released`.
//! - `start_mirror_stream`'s preemption path — cancel any existing
//!   stream entry and fire its `notify_preempted` callback.
//!
//! The five ops the four sites choose from are:
//!
//! 1. Cancel a mirror `MirrorStreamEntry` and fire its
//!    `notify_preempted` callback.
//! 2. Remove the `ControlSocket` from `ControlState`.
//! 3. `adb -s <serial> forward --remove tcp:<port>`.
//! 4. `.kill().await; .wait().await;` on a scrcpy-server child.
//! 5. Emit `stream-released` on the app handle.
//!
//! Rather than manufacture a full `ControlChannel` deep module that
//! would need to know about `Tauri::State<'_, ...>` (a hard-to-test
//! coupling), this module ships **only the two primitives that were
//! most obviously duplicated**: `remove_forward` and
//! `kill_scrcpy_child`. Cleanup call sites still compose them
//! explicitly — that keeps the differing subsets legible instead of
//! hidden behind a `bitflags`-shaped boolean soup.
//!
//! # PR-11a: `remove_forward` now goes through `AdbBridge`
//!
//! The pre-PR-11a version of `remove_forward` took a resolved
//! `adb_path: &str` and called `commands::create_command(adb_path)`
//! inline. That was the last raw `create_command("adb"...)` reach-in
//! from `domain/` into `commands/`, and the reverse-dep test at
//! `tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`
//! forbids it going forward.
//!
//! `remove_forward` now takes `&Arc<dyn AdbBridge>` and delegates to
//! [`AdbBridge::forward_remove`]. `ControlSocket.adb_path` remains
//! populated (mirror.rs still reads it for other purposes — its
//! full removal is PR-11b's job), but nothing under `domain/` reads
//! it anymore.
//!
//! [`AdbBridge::forward_remove`]: crate::domain::adb::AdbBridge::forward_remove

use std::sync::Arc;

use tokio::process::Child;

use crate::domain::adb::AdbBridge;

/// Run `adb -s <serial> forward --remove tcp:<host_port>` via the
/// injected `AdbBridge`.
///
/// Errors are swallowed (matches the pre-PR-13 `let _ = ...` pattern
/// AND the new `AdbBridge::forward_remove` contract, which folds
/// non-zero exits into `Ok(())`): the device may already be
/// disconnected, the forward may already be gone, and neither case
/// is worth propagating.
pub async fn remove_forward(bridge: &Arc<dyn AdbBridge>, serial: &str, host_port: u16) {
    let _ = bridge.forward_remove(serial, host_port).await;
}

/// `.kill().await; .wait().await;` on a scrcpy-server child, ignoring
/// any errors from either step. The pre-PR-13 code did this five
/// times across the module with identical `let _ = c.kill()...`
/// wording; consolidating means one place to hook a debug print if
/// we ever need one.
pub async fn kill_scrcpy_child(child: Option<Child>) {
    if let Some(mut c) = child {
        let _ = c.kill().await;
        let _ = c.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mock_adb::{AdbCall, MockAdb};

    #[tokio::test]
    async fn kill_scrcpy_child_none_is_noop() {
        // No child → no work, no panic. Guards the caller's usual
        // pattern `kill_scrcpy_child(state.processes.lock().remove(&key)).await`.
        kill_scrcpy_child(None).await;
    }

    #[tokio::test]
    async fn remove_forward_delegates_to_bridge() {
        let mock = Arc::new(MockAdb::new());
        let bridge: Arc<dyn AdbBridge> = mock.clone();
        remove_forward(&bridge, "emulator-5554", 27183).await;
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ForwardRemove {
                device: "emulator-5554".to_string(),
                host_port: 27183,
            }]
        );
    }
}
