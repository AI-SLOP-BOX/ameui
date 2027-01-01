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

/// Builds a release event for a cancelled DOM pointer (`pointercancel`).
///
/// The browser fires `pointercancel` when it stops tracking a pointer instead
/// of `pointerup`; releasing at the last known coordinates keeps host-side
/// button presses and slider drags from staying stuck.
pub(crate) fn dom_pointer_cancel(button: i16, x: f64, y: f64) -> AmeEvent {
    dom_pointer_up(button, x, y)
}

/// Builds an IME pre-edit event from the DOM composition text and optional
/// selection range (byte offsets).
pub(crate) fn dom_ime_preedit(text: &str, cursor_range: Option<(usize, usize)>) -> AmeEvent {
    AmeEvent::ImePreedit {
        text: text.to_owned(),
        cursor_range,
    }
}

/// Builds an IME commit event from the DOM composition text.
pub(crate) fn dom_ime_commit(text: &str) -> AmeEvent {
    AmeEvent::ImeCommit(text.to_owned())
}

/// Builds the window focus-loss event delivered for a DOM `blur`.
pub(crate) fn dom_blur() -> AmeEvent {
    AmeEvent::Focused(false)
}

/// Builds the window focus-gain event delivered for a DOM `focus`.
pub(crate) fn dom_focus() -> AmeEvent {
    AmeEvent::Focused(true)
}

/// Builds a native-file drag enter event from DOM coordinates.
pub(crate) fn dom_file_drag_entered(path: &str, x: f64, y: f64) -> AmeEvent {
    AmeEvent::FileDragEntered {
        path: path.to_owned(),
        x: Some(x),
        y: Some(y),
    }
}

/// Builds the native-file drag exit event.
pub(crate) fn dom_file_drag_exited() -> AmeEvent {
    AmeEvent::FileDragExited
}

/// Builds a native-file drop event from DOM coordinates.
pub(crate) fn dom_file_dropped(path: &str, x: f64, y: f64) -> AmeEvent {
    AmeEvent::FileDropped {
        path: path.to_owned(),
        x: Some(x),
        y: Some(y),
    }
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
    if let Some(number) = code
        .strip_prefix("F")
        .and_then(|rest| rest.parse::<u8>().ok())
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

/// Whether a host `resize` should override the canvas's CSS box size.
///
/// Host pages call `resize` with the logical size they read back from
/// `getBoundingClientRect()`. Writing that same size back as inline CSS would
/// pin a responsive `max-width: 100%` clamp forever: once the viewport narrows
/// the inline width records the smaller size and the canvas can never grow
/// again. Only write inline CSS when the caller explicitly asks for a logical
/// size that differs from the element's current CSS box.
pub(crate) fn resize_should_write_css_style(
    requested_width: u32,
    requested_height: u32,
    css_width: f64,
    css_height: f64,
) -> bool {
    let matches =
        |css: f64, requested: u32| css.is_finite() && (css - f64::from(requested)).abs() <= 0.5;
    !(matches(css_width, requested_width) && matches(css_height, requested_height))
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
        assert!(matches!(
            dom_pointer_cancel(0, 8.0, 9.0),
            AmeEvent::PointerUp {
                button: PointerButton::Primary,
                x: 8.0,
                y: 9.0
            }
        ));
    }

    #[test]
    fn ime_composition_events_carry_text_and_range() {
        assert!(matches!(
            dom_ime_preedit("にほ", Some((1, 3))),
            AmeEvent::ImePreedit {
                text,
                cursor_range: Some((1, 3))
            } if text == "にほ"
        ));
        assert!(matches!(
            dom_ime_preedit("", None),
            AmeEvent::ImePreedit {
                text,
                cursor_range: None
            } if text.is_empty()
        ));
        assert!(matches!(
            dom_ime_commit("日本"),
            AmeEvent::ImeCommit(text) if text == "日本"
        ));
    }

    #[test]
    fn focus_and_file_drag_events_map_dom_lifecycle() {
        assert!(matches!(dom_blur(), AmeEvent::Focused(false)));
        assert!(matches!(dom_focus(), AmeEvent::Focused(true)));
        assert!(matches!(
            dom_file_drag_entered("photo.png", 4.0, 5.0),
            AmeEvent::FileDragEntered {
                path,
                x: Some(4.0),
                y: Some(5.0)
            } if path == "photo.png"
        ));
        assert!(matches!(dom_file_drag_exited(), AmeEvent::FileDragExited));
        assert!(matches!(
            dom_file_dropped("photo.png", 6.0, 7.0),
            AmeEvent::FileDropped {
                path,
                x: Some(6.0),
                y: Some(7.0)
            } if path == "photo.png"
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

    #[test]
    fn resize_only_overrides_css_when_the_requested_logical_size_differs() {
        // Reading the CSS box back and passing it to resize must not write
        // inline width/height, or a max-width clamp becomes permanent.
        assert!(!resize_should_write_css_style(360, 240, 360.0, 240.0));
        assert!(!resize_should_write_css_style(360, 240, 360.4, 239.7));
        // An explicit logical size different from the CSS box does update it.
        assert!(resize_should_write_css_style(480, 240, 300.0, 150.0));
        assert!(resize_should_write_css_style(480, 240, 480.0, 150.0));
        // Layout-less / hidden elements have no finite CSS box to preserve.
        assert!(resize_should_write_css_style(480, 240, 0.0, 0.0));
        assert!(resize_should_write_css_style(480, 240, f64::NAN, 240.0));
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
        assert_eq!(
            physical_shortcut_key("Enter").as_deref(),
            Some("Named(Enter)")
        );
        assert_eq!(
            physical_shortcut_key("ArrowUp").as_deref(),
            Some("Named(ArrowUp)")
        );
        assert_eq!(physical_shortcut_key("Slash").as_deref(), Some("/"));
    }
}
