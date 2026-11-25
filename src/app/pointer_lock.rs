//! Pure, platform-independent helpers for REQ-543 pointer locking.
//!
//! The native window layer owns the actual `CursorGrabMode::Locked` call;
//! these functions pin the decision and accumulation logic so headless tests
//! can verify it without an event loop.

/// Reserved `View::cursor` marker emitted by `.pointer_lock(true)` on a
/// declarative Canvas. The native window recognises it as a host opt-in.
pub const CANVAS_POINTER_LOCK_MARKER: &str = "__ame_canvas_pointer_lock";

/// Whether a drag should engage `CursorGrabMode::Locked`.
///
/// Locking only makes sense while the app explicitly opted in for the canvas
/// *and* a pointer button is held. The existing confined-drag path is used for
/// every other drag, so text selection and widget scrubbing are untouched.
pub const fn should_lock(requested: bool, button_held: bool) -> bool {
    requested && button_held
}

/// Adds one raw device delta to an accumulated `(x, y)` pair.
///
/// winit reports `MouseMotion { delta }` in unspecified device units and a
/// platform may briefly emit non-finite values during device changes. A
/// non-finite component is dropped *independently* so one bad axis never
/// corrupts the other.
pub fn accumulate_delta(accumulated: (f64, f64), delta: (f64, f64)) -> (f64, f64) {
    let (x, y) = accumulated;
    let (dx, dy) = delta;
    (
        if dx.is_finite() { x + dx } else { x },
        if dy.is_finite() { y + dy } else { y },
    )
}

/// True when both components of a raw delta can be delivered safely.
pub fn is_finite_delta(delta: (f64, f64)) -> bool {
    delta.0.is_finite() && delta.1.is_finite()
}

/// Translates winit's `DeviceEvent::MouseMotion` into Ame's raw delta event.
///
/// The window layer only calls this while a canvas owns a locked grab; the
/// translator itself is unconditional and easy to pin without an event loop.
pub fn translate_device_mouse_motion(delta: (f64, f64)) -> Option<crate::event::AmeEvent> {
    if !is_finite_delta(delta) {
        return None;
    }
    Some(crate::event::AmeEvent::PointerLockDelta {
        delta_x: delta.0,
        delta_y: delta.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_lock_requires_both_opt_in_and_held_button() {
        assert!(should_lock(true, true));
        assert!(!should_lock(true, false));
        assert!(!should_lock(false, true));
        assert!(!should_lock(false, false));
    }

    #[test]
    fn accumulate_delta_sums_signed_raw_motion() {
        let mut total = (0.0, 0.0);
        total = accumulate_delta(total, (12.5, -3.25));
        total = accumulate_delta(total, (-2.5, 8.0));
        assert_eq!(total, (10.0, 4.75));
    }

    #[test]
    fn device_mouse_motion_becomes_unclamped_serializable_pointer_lock_delta() {
        let event = translate_device_mouse_motion((-1234.5, 8192.0)).expect("finite delta");
        assert_eq!(
            event,
            crate::event::AmeEvent::PointerLockDelta {
                delta_x: -1234.5,
                delta_y: 8192.0,
            }
        );
        let json = serde_json::to_value(&event).expect("event serializes");
        assert_eq!(json["type"], "pointer_lock_delta");
        assert_eq!(json["data"]["delta_x"], -1234.5);
        assert_eq!(json["data"]["delta_y"], 8192.0);
        assert_eq!(
            serde_json::from_value::<crate::event::AmeEvent>(json)
                .expect("event deserializes"),
            event
        );
        assert_eq!(translate_device_mouse_motion((f64::NAN, 1.0)), None);
        assert_eq!(translate_device_mouse_motion((1.0, f64::INFINITY)), None);
    }

    #[test]
    fn accumulate_delta_ignores_non_finite_axis_independently() {
        let total = accumulate_delta((3.0, -4.0), (f64::NAN, 2.0));
        assert_eq!(total, (3.0, -2.0));
        let total = accumulate_delta(total, (1.0, f64::INFINITY));
        assert_eq!(total, (4.0, -2.0));
        assert!(!is_finite_delta((f64::NAN, 0.0)));
        assert!(is_finite_delta((-0.0, 0.0)));
    }
}
