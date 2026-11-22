//! REQ-385: DOM event -> AmeEvent mapping for the browser host.
//!
//! Kept target-independent (no `web-sys` types) so the mapping is unit-testable
//! on the native host and in CI. The wasm runner feeds primitive values read
//! from DOM events (`MouseEvent::button()`, `KeyboardEvent::key()`, modifier
//! booleans, client coordinates) into these pure functions.

use crate::event::{AmeEvent, KeyModifiers, PointerButton};

/// Maps a DOM `MouseEvent.button()` value to AmeUI's pointer button.
///
/// DOM: 0 = primary/left, 1 = middle, 2 = secondary/right. Anything else maps
/// to `Other` so no input is silently dropped.
pub(crate) fn dom_button(button: i16) -> PointerButton {
    match button {
        0 => PointerButton::Primary,
        1 => PointerButton::Middle,
        2 => PointerButton::Secondary,
        other => PointerButton::Other(other.max(0) as u16),
    }
}

/// Builds a pointer-down event from DOM client coordinates (already converted
/// to logical pixels by the caller).
pub(crate) fn dom_pointer_down(button: i16, x: f64, y: f64) -> AmeEvent {
    AmeEvent::PointerDown {
        button: dom_button(button),
        x,
        y,
    }
}

/// Builds a pointer-up event from DOM client coordinates.
pub(crate) fn dom_pointer_up(button: i16, x: f64, y: f64) -> AmeEvent {
    AmeEvent::PointerUp {
        button: dom_button(button),
        x,
        y,
    }
}

/// Builds a pointer-move event from DOM client coordinates.
pub(crate) fn dom_pointer_move(x: f64, y: f64) -> AmeEvent {
    AmeEvent::PointerMoved { x, y }
}

/// Builds a wheel/scroll event from DOM `deltaX`/`deltaY` (logical pixels).
pub(crate) fn dom_wheel(delta_x: f64, delta_y: f64) -> AmeEvent {
    AmeEvent::Scroll { delta_x, delta_y }
}

/// Builds a key event from DOM `KeyboardEvent` primitives.
///
/// `key` is the DOM `KeyboardEvent::key()` string; modifier flags come from
/// the corresponding boolean getters. `repeat` maps directly.
pub(crate) fn dom_key(
    key: &str,
    pressed: bool,
    repeat: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
    meta: bool,
) -> AmeEvent {
    AmeEvent::Key {
        key: key.to_owned(),
        pressed,
        repeat,
        modifiers: KeyModifiers {
            shift,
            control: ctrl,
            alt,
            super_key: meta,
        },
    }
}

/// Converts DOM client coordinates to logical canvas coordinates using the
/// canvas bounding rect origin and the device pixel ratio. Non-finite or
/// non-positive DPR falls back to 1.0.
pub(crate) fn dom_to_logical(
    client_x: f64,
    client_y: f64,
    rect_x: f64,
    rect_y: f64,
    dpr: f64,
) -> (f64, f64) {
    let dpr = if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    };
    ((client_x - rect_x) / dpr, (client_y - rect_y) / dpr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dom_buttons_map_to_pointer_buttons() {
        assert_eq!(dom_button(0), PointerButton::Primary);
        assert_eq!(dom_button(1), PointerButton::Middle);
        assert_eq!(dom_button(2), PointerButton::Secondary);
        assert_eq!(dom_button(7), PointerButton::Other(7));
        assert_eq!(dom_button(-1), PointerButton::Other(0));
    }

    #[test]
    fn pointer_events_carry_dom_coordinates() {
        assert!(matches!(
            dom_pointer_down(2, 12.5, 40.0),
            AmeEvent::PointerDown {
                button: PointerButton::Secondary,
                x: 12.5,
                y: 40.0
            }
        ));
        assert!(matches!(
            dom_pointer_up(0, 5.0, 6.0),
            AmeEvent::PointerUp {
                button: PointerButton::Primary,
                x: 5.0,
                y: 6.0
            }
        ));
        assert!(matches!(
            dom_pointer_move(1.0, 2.0),
            AmeEvent::PointerMoved { x: 1.0, y: 2.0 }
        ));
        assert!(matches!(
            dom_wheel(3.0, -4.0),
            AmeEvent::Scroll {
                delta_x: 3.0,
                delta_y: -4.0
            }
        ));
    }

    #[test]
    fn key_event_carries_modifiers_and_repeat() {
        match dom_key("k", true, false, true, false, false, true) {
            AmeEvent::Key {
                key,
                pressed,
                repeat,
                modifiers,
            } => {
                assert_eq!(key, "k");
                assert!(pressed);
                assert!(!repeat);
                assert!(modifiers.shift);
                assert!(modifiers.super_key);
                assert!(!modifiers.control);
                assert!(!modifiers.alt);
            }
            other => panic!("expected Key event, got {other:?}"),
        }
    }

    #[test]
    fn dom_to_logical_applies_rect_origin_and_dpr() {
        assert_eq!(dom_to_logical(120.0, 90.0, 20.0, 10.0, 2.0), (50.0, 40.0));
        assert_eq!(
            dom_to_logical(120.0, 90.0, 20.0, 10.0, f64::NAN),
            (100.0, 80.0)
        );
    }
}
