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
//! # What lives here vs. `AdbClient`
//!
//! `adb forward --remove` is technically an ADB operation and could
//! live on `AdbClient`. It's here instead because:
//!
//! - The pre-refactor code passed a resolved `adb_path` string (from
//!   the `ControlSocket`'s cached path) rather than going through
//!   the normal `AdbClient` construction. Preserving that saves an
//!   extra `BinaryResolver` roundtrip per call.
//! - The `PR-14` `DeviceRegistry` design already plans to fold the
//!   forward-remove into a `DeviceSlot::shutdown` method. Keeping it
//!   as a free function now keeps the migration path clean — turning
//!   `remove_forward` into an `AdbClient` method later would just add
//!   noise to the diff.

use tokio::process::Child;

use crate::commands::create_command;

/// Run `adb -s <serial> forward --remove tcp:<host_port>`.
///
/// `adb_path` is the resolved path to the `adb` executable — usually
/// pulled from a `ControlSocket::adb_path` field where the client
/// previously cached it. Errors are swallowed (matches the pre-PR-13
/// `let _ = create_command(...)...output().await;` pattern): the
/// device may already be disconnected, the forward may already be
/// gone, and neither case is worth propagating.
pub async fn remove_forward(adb_path: &str, serial: &str, host_port: u16) {
    let _ = create_command(adb_path)
        .args([
            "-s",
            serial,
            "forward",
            "--remove",
            &format!("tcp:{}", host_port),
        ])
        .output()
        .await;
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

    #[tokio::test]
    async fn kill_scrcpy_child_none_is_noop() {
        // No child → no work, no panic. Guards the caller's usual
        // pattern `kill_scrcpy_child(state.processes.lock().remove(&key)).await`.
        kill_scrcpy_child(None).await;
    }

    #[tokio::test]
    async fn remove_forward_does_not_panic_on_missing_adb() {
        // We can't verify the argv without spawning a real process,
        // but we can assert the function tolerates a nonexistent adb
        // path without panicking — the pre-refactor code swallowed
        // the spawn error the same way (`let _ = ...`).
        remove_forward("__definitely_not_adb__", "emulator-5554", 27183).await;
    }
}
