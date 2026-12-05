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

/// Upper bound for a scripted swipe, in milliseconds.
///
/// Swipes are implemented as a loop of injected touch-move messages with
/// a fixed per-frame sleep. An unbounded duration turns a single bad call
/// (`swipe(..., -1)` wrapping to `u32::MAX`, or just a huge literal) into
/// a blocking task that runs for days and floods the broadcast channel.
/// 10 s is well beyond any realistic UI gesture.
const MAX_SWIPE_MS: u32 = 10_000;

#[inline]
pub(crate) fn clamp_swipe_ms(ms: u32) -> u32 {
    ms.min(MAX_SWIPE_MS)
}

/// Send text to the focused field, choosing the right transport.
///
/// ASCII goes through scrcpy's `InjectText`. Non-ASCII uses clipboard-paste
/// (`paste: true`) because T9 / 九宫格 IMEs intercept HID Ctrl+V.
pub(crate) async fn send_text_auto(
    registry: State<'_, DeviceRegistry>,
    device: String,
    text: String,
) -> Result<(), String> {
    if text.is_ascii() {
        send_text(registry, device, text)
            .await
            .map_err(|e| e.to_string())
    } else {
        let (tx, _, _) = get_control_tx(&registry, &device)?;
        tx.send(ScrcpyControlMsg::SetClipboard {
            sequence: 0,
            paste: true,
            text,
        })
        .map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(150)).await;
        Ok(())
    }
}

/// Ctrl+A + Backspace via UHID keyboard reports, then send text.
///
/// Keeping the raw HID frames here (rather than in a Rhai binding) means
/// bindings only translate arguments and never construct protocol messages.
pub(crate) async fn clear_and_type_auto(
    registry: State<'_, DeviceRegistry>,
    device: String,
    text: String,
) -> Result<(), String> {
    use crate::scrcpy::constant::HID_ID_KEYBOARD;

    let (tx, _, _) = get_control_tx(&registry, &device)?;
    let mut report = [0u8; 8];
    report[0] = 0x01; // LCtrl
    report[2] = 0x04; // A
    tx.send(ScrcpyControlMsg::UhidInput {
        id: HID_ID_KEYBOARD,
        data: report.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;

    for data in [vec![0u8; 8], {
        let mut del = vec![0u8; 8];
        del[2] = 0x2a; // Backspace
        del
    }] {
        let (tx, _, _) = get_control_tx(&registry, &device)?;
        tx.send(ScrcpyControlMsg::UhidInput {
            id: HID_ID_KEYBOARD,
            data,
        })
        .map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let (tx, _, _) = get_control_tx(&registry, &device)?;
    tx.send(ScrcpyControlMsg::UhidInput {
        id: HID_ID_KEYBOARD,
        data: vec![0u8; 8],
    })
    .map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(50)).await;

    send_text_auto(registry, device, text).await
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
    let frames = (clamp_swipe_ms(duration_ms) / 16).max(2) as i32;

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

/// Body of `send_touch` extracted so integration tests can drive it
/// without a Tauri app harness. `State<'_, T>` has no public
/// constructor, so tests reach `send_touch_impl` directly with a
/// borrowed `DeviceRegistry` — the wrapper below is a one-line thin
/// adapter that hands ownership of `State`'s deref target to us.
///
/// Semantics MUST stay in lockstep with `send_touch`: this function is
/// the sole place the DOWN → 50 ms sleep → UP sequence is defined for
/// the mouse-tap contract. See
/// `#[cfg(test)] mod tests::send_touch_impl_emits_down_then_up_frames`
/// below for the assertion that guards the emission order + pointer_id
/// + coordinates + button flags.
pub(crate) async fn send_touch_impl(
    registry: &DeviceRegistry,
    device: &str,
    x: i32,
    y: i32,
) -> AppResult<()> {
    let (tx, w, h) = get_control_tx(registry, device).map_err(device_not_connected)?;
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

/// Send a tap (touch down + up) at (x, y).
#[tauri::command]
pub async fn send_touch(
    registry: State<'_, DeviceRegistry>,
    device: String,
    x: i32,
    y: i32,
) -> AppResult<()> {
    send_touch_impl(&registry, &device, x, y).await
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
    let steps = (clamp_swipe_ms(duration_ms) / 10).max(2) as i32;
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

#[cfg(test)]
mod tests {
    //! Command-body tests. Drive `send_touch_impl` directly (rather
    //! than the `#[tauri::command]` wrapper, which needs a Tauri app
    //! harness for `State<'_, _>`) and observe the resulting broadcast
    //! frames via a co-owned `broadcast::Receiver`.
    //!
    //! The e2e attempt at this same assertion (PR-F on the deleted
    //! `feat/e2e-phase2` branch) stalled on Windows-specific process
    //! timing. Landing the same guarantee here — on the pure
    //! `send_touch_impl` seam — is faster, deterministic, and catches
    //! a `commands::input` regression regardless of whether the mirror
    //! subsystem is wired up. See docs/adr/ADR-010 §"Fake-scrcpy
    //! control socket is not planned" for the rationale.
    use super::*;
    use crate::scrcpy::control_socket::ControlSocket;
    use tokio_util::sync::CancellationToken;

    /// Build a `ControlSocket` around a live `broadcast::channel(cap)`
    /// and return the paired `Receiver` so the test can observe every
    /// message `send_touch_impl` pushes through. Kept private to this
    /// mod — the registry's own `#[cfg(test)] mod tests` has its own
    /// `dummy_control_socket()` helper that drops the receiver (fine
    /// for its plumbing tests, wrong for a semantics test that needs
    /// the sender to succeed).
    fn control_socket_with_receiver(
        width: u32,
        height: u32,
    ) -> (ControlSocket, broadcast::Receiver<ScrcpyControlMsg>) {
        let (tx, rx) = broadcast::channel(16);
        let sock = ControlSocket {
            tx,
            width,
            height,
            actual_width: width,
            actual_height: height,
            headless: true,
            session_id: 1,
            forward_port: 0,
            read_token: CancellationToken::new(),
        };
        (sock, rx)
    }

    /// The test pays the 50 ms real wall-clock delay `send_touch_impl`
    /// bakes in between DOWN and UP. Enabling paused-time would need
    /// `tokio` `test-util` feature (currently not in deps); the ~50 ms
    /// cost is acceptable for a two-call scenario and matches the
    /// production timing byte-for-byte.
    ///
    /// `MotionEventBUttons` isn't `PartialEq` (bitflags derive is
    /// conservative), so button flags are compared via `.bits()`. The
    /// `is_empty()` helper is provided by bitflags directly.
    #[tokio::test]
    async fn send_touch_impl_emits_down_then_up_frames() {
        let registry = DeviceRegistry::new();
        let (sock, mut rx) = control_socket_with_receiver(1080, 2400);
        registry.insert_control("emulator-5554", sock);

        // Drive the command to completion. Cheap because the tap
        // sequence is (send, sleep 50 ms, send) with no I/O.
        send_touch_impl(&registry, "emulator-5554", 100, 200)
            .await
            .expect("send_touch_impl returned Err with a live control socket");

        // Two frames must now be sitting in the broadcast buffer.
        let first = rx.try_recv().expect("first (DOWN) frame missing");
        let second = rx.try_recv().expect("second (UP) frame missing");
        assert!(
            rx.try_recv().is_err(),
            "expected exactly two frames — a third would mean the tap sequence emits an extra send"
        );

        // Assert the DOWN frame's semantics — matches the wire test's
        // "DOWN" case one-for-one. If either test breaks alone it
        // localises the regression to encoding (wire test) vs
        // command body semantics (this test).
        match first {
            ScrcpyControlMsg::InjectTouchEvent {
                action,
                pointer_id,
                x, y,
                w, h,
                action_button,
                buttons,
                ..
            } => {
                assert_eq!(action, MotionEventAction::Down);
                assert_eq!(pointer_id, u64::MAX, "SC_POINTER_ID_MOUSE");
                assert_eq!((x, y), (100, 200));
                assert_eq!((w, h), (1080, 2400));
                assert_eq!(action_button.bits(), MotionEventButtons::PRIMARY.bits());
                assert_eq!(
                    buttons.bits(),
                    MotionEventButtons::PRIMARY.bits(),
                    "DOWN must report PRIMARY as currently-held"
                );
            }
            other => panic!("expected InjectTouchEvent DOWN, got {other:?}"),
        }

        match second {
            ScrcpyControlMsg::InjectTouchEvent {
                action,
                pointer_id,
                x, y,
                pressure,
                action_button,
                buttons,
                ..
            } => {
                assert_eq!(action, MotionEventAction::Up);
                assert_eq!(pointer_id, u64::MAX);
                assert_eq!((x, y), (100, 200), "UP must use same coords as DOWN");
                assert_eq!(pressure, half::f16::ZERO, "UP releases pressure");
                assert_eq!(
                    action_button.bits(),
                    MotionEventButtons::PRIMARY.bits(),
                    "action_button records which button lifted"
                );
                assert!(buttons.is_empty(), "no button held after UP");
            }
            other => panic!("expected InjectTouchEvent UP, got {other:?}"),
        }
    }

    /// Absence of a control socket must surface as
    /// `AppError::DeviceNotConnected`, not a panic or a silent Ok —
    /// the frontend gates card-visible errors on this variant.
    #[tokio::test]
    async fn send_touch_impl_rejects_when_device_not_connected() {
        let registry = DeviceRegistry::new();
        let err = send_touch_impl(&registry, "no-such-device", 0, 0)
            .await
            .expect_err("no control socket → send_touch must reject");
        assert!(
            matches!(err, AppError::DeviceNotConnected(_)),
            "expected DeviceNotConnected, got {err:?}"
        );
    }

    /// A scripted swipe must not be able to request a multi-day loop by
    /// passing an unbounded duration (including `u32::MAX` from a wrapped
    /// negative literal).
    #[test]
    fn clamp_swipe_ms_caps_duration() {
        assert_eq!(clamp_swipe_ms(0), 0);
        assert_eq!(clamp_swipe_ms(300), 300);
        assert_eq!(clamp_swipe_ms(MAX_SWIPE_MS), MAX_SWIPE_MS);
        assert_eq!(clamp_swipe_ms(MAX_SWIPE_MS + 1), MAX_SWIPE_MS);
        assert_eq!(clamp_swipe_ms(u32::MAX), MAX_SWIPE_MS);
    }
}
