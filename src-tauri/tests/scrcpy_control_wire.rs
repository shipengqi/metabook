//! Byte-for-byte assertions on `ScrcpyControlMsg`'s wire encoding.
//!
//! # Why this test exists
//!
//! The e2e attempt at asserting the mirror-input round-trip (PR-F on the
//! scrapped `feat/e2e-phase2` branch) tried to speak the scrcpy control
//! socket via a fake-adb daemon and stalled on Windows-specific
//! detached-process timing issues. Even had it worked, it would only
//! have proved "our fake matches our writer" — not "our writer matches
//! upstream scrcpy". If scrcpy ever changes the wire format (adds a
//! field, flips an endian, renumbers a type id), the fake would drift
//! silently.
//!
//! This test locks the on-wire layout to a known-good byte sequence.
//! Upstream scrcpy changes → this test breaks with a precise diff at
//! the exact byte offset, not a webdriver timeout 15 s deep in CI.
//!
//! # Layout (see `src/scrcpy/control_msg.rs::From` for the writer)
//!
//! `InjectTouchEvent` is 32 bytes big-endian:
//!
//! | offset  | field           | width | notes                          |
//! |---------|-----------------|-------|--------------------------------|
//! | 0       | type id         | 1     | `InjectTouchEvent as u8` = 2   |
//! | 1       | action          | 1     | `Down=0 / Up=1 / Move=2`       |
//! | 2..10   | pointer_id      | 8     | u64 BE                         |
//! | 10..14  | x               | 4     | i32 BE (as u32 bit pattern)    |
//! | 14..18  | y               | 4     | i32 BE                         |
//! | 18..20  | w               | 2     | u16 BE (stream width)          |
//! | 20..22  | h               | 2     | u16 BE (stream height)         |
//! | 22..24  | pressure        | 2     | `half::f16::to_bits()` BE      |
//! | 24..28  | action_button   | 4     | `MotionEventButtons::bits()` BE|
//! | 28..32  | buttons         | 4     | `MotionEventButtons::bits()` BE|
//!
//! `f16` bit patterns are *not* hard-coded — the test computes them
//! from `half::f16::from_f32(...)` at assertion time so that a future
//! upgrade of the `half` crate (e.g. changing internal representation
//! for NaN payload compatibility) surfaces as a `half` behaviour test
//! failure elsewhere, not as noise in this suite.

use half::f16;
use metabook_lib::scrcpy::constant::{MotionEventAction, MotionEventButtons};
use metabook_lib::scrcpy::control_msg::ScrcpyControlMsg;

/// Type id byte the scrcpy control-socket protocol expects for touch
/// events. Duplicated as a literal here (rather than importing the
/// crate's private `ScrcpyControlMsgType` enum) so this test also
/// guards against an accidental reorder of that enum's variants
/// changing the numeric value.
const TYPE_INJECT_TOUCH_EVENT: u8 = 2;

#[test]
fn inject_touch_event_down_encodes_to_32_bytes_big_endian() {
    // Values are the ones `commands::input::send_touch` uses on its
    // DOWN send, except x/y which are picked as small distinctive
    // integers so a swapped-field regression is easy to eyeball.
    let msg = ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Down,
        pointer_id: u64::MAX, // SC_POINTER_ID_MOUSE in scrcpy.
        x: 100,
        y: 200,
        w: 1080,
        h: 2400,
        pressure: f16::from_f32(1.0),
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::PRIMARY,
    };

    let bytes: Vec<u8> = msg.into();

    // Full 32-byte expected image assembled from named parts so the
    // diff on failure names the offending region.
    let pressure_bits = f16::from_f32(1.0).to_bits().to_be_bytes(); // 2 bytes
    let mut expected = Vec::with_capacity(32);
    expected.push(TYPE_INJECT_TOUCH_EVENT);          // [0]    = 0x02
    expected.push(0);                                // [1]    = action Down
    expected.extend_from_slice(&u64::MAX.to_be_bytes()); // [2..10]
    expected.extend_from_slice(&100i32.to_be_bytes());   // [10..14]
    expected.extend_from_slice(&200i32.to_be_bytes());   // [14..18]
    expected.extend_from_slice(&1080u16.to_be_bytes());  // [18..20]
    expected.extend_from_slice(&2400u16.to_be_bytes());  // [20..22]
    expected.extend_from_slice(&pressure_bits);          // [22..24]
    expected.extend_from_slice(&1u32.to_be_bytes());     // [24..28] PRIMARY
    expected.extend_from_slice(&1u32.to_be_bytes());     // [28..32] PRIMARY

    assert_eq!(
        bytes.len(),
        32,
        "InjectTouchEvent must serialise to exactly 32 bytes — scrcpy \
         control protocol has no length prefix and consumers read a \
         fixed-width frame."
    );
    assert_eq!(
        bytes, expected,
        "InjectTouchEvent DOWN wire encoding drift. If scrcpy upstream \
         changed the frame layout, update the offset table in this \
         file's docblock and adjust `expected` accordingly. If the \
         change was accidental (e.g. write_32be/write_16be swap), \
         revert it."
    );
}

#[test]
fn inject_touch_event_up_encodes_action_and_zero_pressure() {
    // Mirrors `send_touch`'s UP send: pressure zero, action_button
    // still PRIMARY (records which button lifted), buttons empty
    // (no button currently held). Covers the wire representation of
    // the second half of a tap, distinct from DOWN.
    let msg = ScrcpyControlMsg::InjectTouchEvent {
        action: MotionEventAction::Up,
        pointer_id: u64::MAX,
        x: 100,
        y: 200,
        w: 1080,
        h: 2400,
        pressure: f16::ZERO,
        action_button: MotionEventButtons::PRIMARY,
        buttons: MotionEventButtons::empty(),
    };

    let bytes: Vec<u8> = msg.into();

    assert_eq!(bytes.len(), 32);
    assert_eq!(bytes[0], TYPE_INJECT_TOUCH_EVENT, "type id");
    assert_eq!(bytes[1], 1, "action byte for Up = 1");
    // pressure bytes at 22..24 must be exactly zero for f16::ZERO.
    assert_eq!(&bytes[22..24], &[0, 0], "f16::ZERO must serialise as 0x0000");
    // action_button PRIMARY = 1 at [24..28]
    assert_eq!(&bytes[24..28], &1u32.to_be_bytes(), "action_button PRIMARY");
    // buttons empty = 0 at [28..32]
    assert_eq!(&bytes[28..32], &[0; 4], "buttons empty");
}
