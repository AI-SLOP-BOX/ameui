use super::*;
use winit::{
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key, NamedKey},
};

/// Converts a winit event into Ame's platform-independent event vocabulary.
/// Unhandled platform events return `None` and remain private to the window layer.
pub fn translate(event: &WindowEvent, pointer_position: Option<(f64, f64)>) -> Option<AmeEvent> {
    translate_with_ime(event, pointer_position, false)
}

/// Translates a winit event while respecting whether text input has enabled the IME.
pub fn translate_with_ime(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_enabled: bool,
) -> Option<AmeEvent> {
    translate_with_modifiers(
        event,
        pointer_position,
        ime_enabled,
        KeyModifiers::default(),
    )
}

pub fn translate_with_modifiers(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_enabled: bool,
    modifiers: KeyModifiers,
) -> Option<AmeEvent> {
    Some(match event {
        WindowEvent::CloseRequested => AmeEvent::CloseRequested,
        WindowEvent::Occluded(occluded) => AmeEvent::WindowOccluded {
            occluded: *occluded,
        },
        WindowEvent::Resized(size) => AmeEvent::Resized {
            width: size.width,
            height: size.height,
        },
        WindowEvent::CursorMoved { position, .. } => AmeEvent::PointerMoved {
            x: position.x,
            y: position.y,
        },
        WindowEvent::CursorLeft { .. } => AmeEvent::PointerLeft,
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                MouseButton::Left => PointerButton::Primary,
                MouseButton::Right => PointerButton::Secondary,
                MouseButton::Middle => PointerButton::Middle,
                MouseButton::Back => PointerButton::Other(4),
                MouseButton::Forward => PointerButton::Other(5),
                MouseButton::Other(index) => PointerButton::Other(*index),
            };
            let (x, y) = match state {
                ElementState::Pressed => pointer_position?,
                ElementState::Released => pointer_position.unwrap_or((0.0, 0.0)),
            };
            match state {
                ElementState::Pressed => AmeEvent::PointerDown { button, x, y },
                ElementState::Released => AmeEvent::PointerUp { button, x, y },
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let (delta_x, delta_y) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (f64::from(*x) * 36.0, f64::from(*y) * 36.0),
                MouseScrollDelta::PixelDelta(position) => (position.x, position.y),
            };
            if !delta_x.is_finite() || !delta_y.is_finite() {
                return None;
            }
            AmeEvent::Scroll { delta_x, delta_y }
        }
        WindowEvent::PinchGesture { delta, phase, .. } => AmeEvent::Pinch {
            delta: *delta,
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::PanGesture { delta, phase, .. } => AmeEvent::Pan {
            delta_x: f64::from(delta.x),
            delta_y: f64::from(delta.y),
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::RotationGesture { delta, phase, .. } => AmeEvent::Rotate {
            delta_degrees: *delta,
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::KeyboardInput {
            event,
            is_synthetic,
            ..
        } => {
            if is_synthetic_key_press(*is_synthetic, event.state) {
                return None;
            }
            if event.state == ElementState::Pressed && !event.repeat {
                match &event.logical_key {
                    Key::Named(NamedKey::CapsLock) => {
                        let mut locks = crate::event::current_lock_key_state();
                        locks.toggle_caps_lock();
                        crate::event::set_lock_key_state(locks);
                    }
                    Key::Named(NamedKey::NumLock) => {
                        let mut locks = crate::event::current_lock_key_state();
                        locks.toggle_num_lock();
                        crate::event::set_lock_key_state(locks);
                    }
                    Key::Named(NamedKey::ScrollLock) => {
                        let mut locks = crate::event::current_lock_key_state();
                        locks.toggle_scroll_lock();
                        crate::event::set_lock_key_state(locks);
                    }
                    _ => {}
                }
            }
            if event.state == ElementState::Pressed
                && matches!(
                    &event.logical_key,
                    Key::Named(NamedKey::GoBack | NamedKey::BrowserBack)
                )
            {
                return Some(AmeEvent::BackRequested);
            }
            if event.state == ElementState::Pressed
                && let Some(text) = &event.text
                && should_emit_text_input(&event.logical_key, text.as_str(), ime_enabled, modifiers)
            {
                return Some(AmeEvent::TextInput(text.to_string()));
            }
            let key = match &event.logical_key {
                Key::Character(text) => text.to_string(),
                key => format!("{key:?}"),
            };
            AmeEvent::Key {
                key,
                pressed: event.state == ElementState::Pressed,
                repeat: event.repeat,
                modifiers,
            }
        }
        WindowEvent::Ime(Ime::Preedit(text, cursor_range)) => AmeEvent::ImePreedit {
            text: text.clone(),
            cursor_range: *cursor_range,
        },
        WindowEvent::Ime(Ime::Commit(text)) => AmeEvent::ImeCommit(text.clone()),
        WindowEvent::Ime(Ime::Enabled | Ime::Disabled) => return None,
        WindowEvent::Focused(focused) => AmeEvent::Focused(*focused),
        WindowEvent::ThemeChanged(theme) => AmeEvent::SystemThemeChanged {
            dark: theme_changed_to_dark(*theme),
        },
        WindowEvent::HoveredFile(path) => AmeEvent::FileDragEntered {
            path: path.to_string_lossy().into_owned(),
            x: pointer_position.map(|(x, _)| x),
            y: pointer_position.map(|(_, y)| y),
        },
        WindowEvent::HoveredFileCancelled => AmeEvent::FileDragExited,
        WindowEvent::DroppedFile(path) => AmeEvent::FileDropped {
            path: path.to_string_lossy().into_owned(),
            x: pointer_position.map(|(x, _)| x),
            y: pointer_position.map(|(_, y)| y),
        },
        WindowEvent::ModifiersChanged(_) => return None,
        WindowEvent::RedrawRequested => AmeEvent::RedrawRequested,
        _ => return None,
    })
}

pub(super) fn should_emit_text_input(
    logical_key: &Key,
    text: &str,
    ime_enabled: bool,
    modifiers: KeyModifiers,
) -> bool {
    // Allow AltGr (Control + Alt on Windows/X11) to emit printable text,
    // but never emit TextInput for Named or Dead keys (which compose with
    // the following keystroke or IME).
    !ime_enabled
        && (!modifiers.control || modifiers.alt)
        && !modifiers.super_key
        && !matches!(logical_key, Key::Named(_) | Key::Dead(_))
        && !text.is_empty()
        && !text.chars().any(char::is_control)
}

fn normalize_touch_phase(phase: winit::event::TouchPhase) -> TouchPhase {
    match phase {
        winit::event::TouchPhase::Started => TouchPhase::Started,
        winit::event::TouchPhase::Moved => TouchPhase::Moved,
        winit::event::TouchPhase::Ended => TouchPhase::Ended,
        winit::event::TouchPhase::Cancelled => TouchPhase::Cancelled,
    }
}

pub(super) fn is_synthetic_key_press(is_synthetic: bool, state: ElementState) -> bool {
    // Discard phantom key presses emitted on X11 focus gain (egui#4513 / winit#3691).
    is_synthetic && state == ElementState::Pressed
}
