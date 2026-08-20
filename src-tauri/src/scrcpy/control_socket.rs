//! Per-device control-socket state held in `ControlState`.
//!
//! `ControlSocket` is the value shape that Tauri's `ControlState` map stores
//! (keyed by device serial). The wire protocol itself lives in
//! [`super::control_msg`]; this module carries only the runtime handles that
//! the mirror/input/script commands need to talk to a live scrcpy server.

use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::scrcpy::control_msg::ScrcpyControlMsg;

/// A live control-side connection to `scrcpy-server` for one device.
///
/// The `tx` half is cloned into every task that wants to emit control
/// messages (input, mirror lifecycle, script bindings). A background writer
/// task (spawned inline in `commands::mirror`) drains it into the TCP
/// stream. The optional `read_token` cancels that writer on cleanup.
pub struct ControlSocket {
    pub tx: broadcast::Sender<ScrcpyControlMsg>,
    pub width: u32,
    pub height: u32,
    /// Actual physical screen resolution (from `adb shell wm size`).
    /// Reserved for HID absolute mouse positioning; InjectTouchEvent uses
    /// `width/height` (stream frame dims) to satisfy scrcpy's frame-size validation.
    pub actual_width: u32,
    pub actual_height: u32,
    pub headless: bool,
    pub session_id: u64,
    pub forward_port: u16,
    // PR-11b: `adb_path: String` was here pre-PR-11a to feed
    // `commands::create_command(adb_path).forward --remove` during
    // cleanup. PR-11a routed cleanup through `AdbBridge::forward_remove`
    // (bridge owns its path); PR-11b deletes the field entirely since
    // no code path reads it anymore.
    /// Token to cancel the control-socket reader task on cleanup.
    pub read_token: CancellationToken,
}
