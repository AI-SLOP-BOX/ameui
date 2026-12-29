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
        3 => PointerButton::Other(4),
        4 => PointerButton::Other(5),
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
///
/// DOM reports positive `deltaY` for downward scrolling while AmeUI's native
/// scroll convention uses negative values for downward motion, so the vertical
/// delta is flipped to keep both hosts aligned.
pub(crate) fn dom_wheel(delta_x: f64, delta_y: f64) -> AmeEvent {
    AmeEvent::Scroll {
        delta_x,
        delta_y: -delta_y,
    }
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

/// Map a DOM `KeyboardEvent::code()` to a layout-independent shortcut key.
///
/// Japanese, Dvorak and full-width layouts change `key` but keep `code`, so
/// shortcuts such as Ctrl+Z must read the physical code.
pub(crate) fn physical_shortcut_key(code: &str) -> Option<String> {
    if let Some(rest) = code.strip_prefix("Key") {
        if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_alphabetic()) {
            return Some(rest.to_ascii_lowercase());
        }
        return None;
    }
    if let Some(rest) = code.strip_prefix("Digit") {
        if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()) {
            return Some(rest.to_owned());
        }
        return None;
    }
    if let Some(number) = code.strip_prefix("F").and_then(|rest| rest.parse::<u8>().ok())
        && (1..=24).contains(&number)
    {
        return Some(format!("Named(F{number})"));
    }
    let mapped = match code {
        "Space" => "Named(Space)",
        "Enter" | "NumpadEnter" => "Named(Enter)",
        "Escape" => "Named(Escape)",
        "Tab" => "Named(Tab)",
        "Backspace" => "Named(Backspace)",
        "Delete" => "Named(Delete)",
        "Insert" => "Named(Insert)",
        "ArrowUp" => "Named(ArrowUp)",
        "ArrowDown" => "Named(ArrowDown)",
        "ArrowLeft" => "Named(ArrowLeft)",
        "ArrowRight" => "Named(ArrowRight)",
        "Home" => "Named(Home)",
        "End" => "Named(End)",
        "PageUp" => "Named(PageUp)",
        "PageDown" => "Named(PageDown)",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        "IntlRo" => "\\",
        _ => return None,
    };
    Some(mapped.to_owned())
}

pub(crate) struct ComposedKeyInput<'a> {
    pub(crate) key: &'a str,
    pub(crate) code: Option<&'a str>,
    pub(crate) is_composing: bool,
    pub(crate) pressed: bool,
    pub(crate) repeat: bool,
    pub(crate) shift: bool,
    pub(crate) ctrl: bool,
    pub(crate) alt: bool,
    pub(crate) meta: bool,
}

/// IME-aware key mapping. While `is_composing` is true the DOM `keydown` is
/// part of an in-flight conversion (notably the Enter that confirms it), so
/// no `Key` event is emitted — otherwise the commit also submits the form.
/// A physical `code` is preferred for the reported shortcut key.
pub(crate) fn dom_key_composed(input: ComposedKeyInput<'_>) -> Option<AmeEvent> {
    if input.is_composing {
        return None;
    }
    let shortcut_key = input
        .code
        .and_then(physical_shortcut_key)
        .unwrap_or_else(|| input.key.to_owned());
    Some(dom_key(
        &shortcut_key,
        input.pressed,
        input.repeat,
        input.shift,
        input.ctrl,
        input.alt,
        input.meta,
    ))
}

/// Converts DOM client coordinates to logical CSS canvas coordinates using the
/// canvas bounding rect origin.
///
/// Both `MouseEvent.clientX`/`clientY` and `Element.getBoundingClientRect()`
/// are already reported in CSS logical pixels, so subtracting the rect origin
/// directly yields logical widget coordinates regardless of `dpr`.
pub(crate) fn dom_to_logical(
    client_x: f64,
    client_y: f64,
    rect_x: f64,
    rect_y: f64,
    _dpr: f64,
) -> (f64, f64) {
    (client_x - rect_x, client_y - rect_y)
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
            dom_wheel(3.0, 4.0),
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
    fn dom_to_logical_subtracts_css_rect_origin_without_dividing_by_dpr() {
        // clientX/Y and bounding rect are both CSS logical pixels at every DPR.
        for dpr in [1.0, 2.0, 3.0, f64::NAN] {
            assert_eq!(dom_to_logical(120.0, 90.0, 20.0, 10.0, dpr), (100.0, 80.0));
        }
    }
}

#[cfg(test)]
mod ime_key_tests {
    use super::*;

    #[test]
    fn composing_enter_is_not_a_shortcut() {
        assert!(
            dom_key_composed(ComposedKeyInput {
                key: "Enter",
                code: Some("Enter"),
                is_composing: true,
                pressed: true,
                repeat: false,
                shift: false,
                ctrl: false,
                alt: false,
                meta: false,
            })
            .is_none()
        );
        assert!(
            dom_key_composed(ComposedKeyInput {
                key: "Enter",
                code: Some("Enter"),
                is_composing: false,
                pressed: true,
                repeat: false,
                shift: false,
                ctrl: false,
                alt: false,
                meta: false,
            })
            .is_some()
        );
    }

    #[test]
    fn shortcut_key_uses_physical_code_on_non_latin_layout() {
        // Japanese layout reports key="゚" (or similar) for the Z position.
        let event = dom_key_composed(ComposedKeyInput {
            key: "゚",
            code: Some("KeyZ"),
            is_composing: false,
            pressed: true,
            repeat: false,
            shift: false,
            ctrl: true,
            alt: false,
            meta: false,
        })
        .expect("key event");
        match event {
            AmeEvent::Key { key, modifiers, .. } => {
                assert_eq!(key, "z");
                assert!(modifiers.control);
            }
            other => panic!("expected Key, got {other:?}"),
        }
        assert_eq!(physical_shortcut_key("Digit1").as_deref(), Some("1"));
        assert_eq!(physical_shortcut_key("Enter").as_deref(), Some("Named(Enter)"));
        assert_eq!(
            physical_shortcut_key("ArrowUp").as_deref(),
            Some("Named(ArrowUp)")
        );
        assert_eq!(physical_shortcut_key("Slash").as_deref(), Some("/"));
    }
}
