use tauri::State;
use crate::domain::registry::DeviceRegistry;
use crate::error::{AppError, AppResult};
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use crate::scrcpy::constant::{MotionEventAction, MotionEventButtons, Keycode, KeyEventAction, MetaState};
use tokio::sync::broadcast;
use tokio::time::Duration;

// `get_control_tx` and the `send_hid_*` helpers below are called from
// `domain::scripts::bindings::input` (Rhai bindings), which expects
// `Result<_, String>` so it can `.map_err(|e| e.into())` into
// `Box<rhai::EvalAltResult>` (`From<String>` is provided by rhai).
// Keep those helpers on the legacy String surface — the Rhai side is
// a different contract than the IPC boundary. The `#[tauri::command]`
// wrappers below convert the String into a specific `AppError`
// variant at the seam.

/// Convenience: convert the "Device not connected" String returned
/// from `get_control_tx` into a specific AppError variant.
fn device_not_connected(msg: String) -> AppError {
    AppError::DeviceNotConnected(msg)
}

/// Look up the broadcast sender + dims for `device`.
///
/// PR-14c/d: this used to `.lock()` the `ControlState.sockets` map
/// directly; now it delegates to `DeviceRegistry::with_control`, which
/// runs the closure while holding a short critical section on the
/// registry's `parking_lot::Mutex` and returns the tuple by value.
pub(crate) fn get_control_tx(
    registry: &DeviceRegistry,
    device: &str,
) -> Result<(broadcast::Sender<ScrcpyControlMsg>, u32, u32), String> {
    registry
        .with_control(device, |s| (s.tx.clone(), s.width, s.height))
        .ok_or_else(|| {
            format!(
                "Device {} not connected. Call connect_control first.",
                device
            )
        })
}

pub(crate) async fn send_hid_tap(
    registry: &DeviceRegistry,
    device: &str,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(registry, device)?;
    let pressure = half::f16::from_f32(1.0);
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: 0,
        x, y,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: 0,
        x, y,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) async fn send_hid_swipe(
    registry: &DeviceRegistry,
    device: &str,
    x1: i32, y1: i32,
    x2: i32, y2: i32,
    duration_ms: u32,
) -> Result<(), String> {
    let (tx, w, h) = get_control_tx(registry, device)?;
    let pressure = half::f16::from_f32(1.0);
    let frames = (duration_ms / 16).max(2) as i32;

    // DOWN
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: 0,
        x: x1, y: y1,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;

    // MOVE
    for i in 1..frames {
        let t = i as f32 / frames as f32;
        let mx = (x1 as f32 + (x2 - x1) as f32 * t) as i32;
        let my = (y1 as f32 + (y2 - y1) as f32 * t) as i32;
        tx.send(ScrcpyControlMsg::InjectTouchEvent {
            action: MotionEventAction::Move,
            pointer_id: 0,
            x: mx, y: my,
            w: w as u16, h: h as u16,
            pressure,
            action_button: MotionEventButtons::empty(),
            buttons: MotionEventButtons::empty(),
        }).map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(16)).await;
    }

    // UP
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: 0,
        x: x2, y: y2,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    }).map_err(|e| e.to_string())?;
    Ok(())
}

/// Send a tap (touch down + up) at (x, y).
#[tauri::command]
pub async fn send_touch(
    registry: State<'_, DeviceRegistry>,
    device: String,
    x: i32,
    y: i32,
) -> AppResult<()> {
    let (tx, w, h) = get_control_tx(&registry, &device).map_err(device_not_connected)?;
    let pressure = half::f16::from_f32(1.0);
    // `?` on `tx.send(...)` routes through
    // `From<broadcast::SendError<_>>` → AppError::DeviceNotConnected.
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: u64::MAX, // SC_POINTER_ID_MOUSE
        x, y,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::PRIMARY,
    })?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: u64::MAX,
        x, y,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    })?;
    Ok(())
}

/// Send a swipe from (x1,y1) to (x2,y2) over duration_ms milliseconds.
#[tauri::command]
pub async fn send_swipe(
    registry: State<'_, DeviceRegistry>,
    device: String,
    x1: i32, y1: i32,
    x2: i32, y2: i32,
    duration_ms: u32,
) -> AppResult<()> {
    let (tx, w, h) = get_control_tx(&registry, &device).map_err(device_not_connected)?;
    let steps = (duration_ms / 10).max(2) as i32;
    let pressure = half::f16::from_f32(1.0);

    // DOWN
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: u64::MAX,
        x: x1, y: y1,
        w: w as u16, h: h as u16,
        pressure,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::PRIMARY,
    })?;

    // MOVE steps
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let mx = (x1 as f32 + (x2 - x1) as f32 * t) as i32;
        let my = (y1 as f32 + (y2 - y1) as f32 * t) as i32;
        tx.send(ScrcpyControlMsg::InjectTouchEvent {
            action: MotionEventAction::Move,
            pointer_id: u64::MAX,
            x: mx, y: my,
            w: w as u16, h: h as u16,
            pressure,
            action_button: MotionEventButtons::empty(),
            buttons: MotionEventButtons::PRIMARY,
        })?;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // UP
    tx.send(ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: u64::MAX,
        x: x2, y: y2,
        w: w as u16, h: h as u16,
        pressure: half::f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    })?;
    Ok(())
}

/// Send text input to the device.
#[tauri::command]
pub async fn send_text(
    registry: State<'_, DeviceRegistry>,
    device: String,
    text: String,
) -> AppResult<()> {
    let (tx, _, _) = get_control_tx(&registry, &device).map_err(device_not_connected)?;
    tx.send(ScrcpyControlMsg::InjectText { text })?;
    Ok(())
}

/// Send a keycode to the device. Accepts "HOME", "BACK", "RECENT", "POWER", etc.
#[tauri::command]
pub async fn send_key(
    registry: State<'_, DeviceRegistry>,
    device: String,
    keycode: String,
) -> AppResult<()> {
    let (tx, _, _) = get_control_tx(&registry, &device).map_err(device_not_connected)?;
    let kc = match keycode.to_uppercase().as_str() {
        "HOME"   => Keycode::Home,
        "BACK"   => Keycode::Back,
        "RECENT" => Keycode::AppSwitch,
        "POWER"  => Keycode::Power,
        "VOLUME_UP"   => Keycode::VolumeUp,
        "VOLUME_DOWN" => Keycode::VolumeDown,
        "ENTER"  => Keycode::Enter,
        other => {
            return Err(AppError::InvalidConfig(format!(
                "Unknown keycode: {}",
                other
            )))
        }
    };
    tx.send(ScrcpyControlMsg::InjectKeycode {
        action: KeyEventAction::Down,
        keycode: kc.clone(),
        repeat: 0,
        metastate: MetaState::NONE,
    })?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    tx.send(ScrcpyControlMsg::InjectKeycode {
        action: KeyEventAction::Up,
        keycode: kc,
        repeat: 0,
        metastate: MetaState::NONE,
    })?;
    Ok(())
}
