//! Normalized input and window events exposed to Ame UI applications.

use serde::{Deserialize, Serialize};
use winit::{
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::Key,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other(u16),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum AmeEvent {
    CloseRequested,
    Resized {
        width: u32,
        height: u32,
    },
    PointerMoved {
        x: f64,
        y: f64,
    },
    PointerDown {
        button: PointerButton,
        x: f64,
        y: f64,
    },
    PointerUp {
        button: PointerButton,
        x: f64,
        y: f64,
    },
    ButtonClicked(crate::view::ViewId),
    TextFieldChanged(crate::view::ViewId, String),
    PointerLeft,
    Scroll {
        delta_x: f64,
        delta_y: f64,
    },
    Key {
        key: String,
        pressed: bool,
        repeat: bool,
        modifiers: KeyModifiers,
    },
    TextInput(String),
    ImePreedit {
        text: String,
        cursor_range: Option<(usize, usize)>,
    },
    ImeCommit(String),
    Focused(bool),
    RedrawRequested,
}

/// Converts a winit event into Ame's platform-independent event vocabulary.
/// Unhandled platform events return `None` and remain private to the window layer.
pub fn translate(event: &WindowEvent, pointer_position: Option<(f64, f64)>) -> Option<AmeEvent> {
    translate_with_ime(event, pointer_position, false)
}

/// Translates a winit event while respecting whether the window IME is active.
pub fn translate_with_ime(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_active: bool,
) -> Option<AmeEvent> {
    translate_with_modifiers(event, pointer_position, ime_active, KeyModifiers::default())
}

pub fn translate_with_modifiers(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_active: bool,
    modifiers: KeyModifiers,
) -> Option<AmeEvent> {
    Some(match event {
        WindowEvent::CloseRequested => AmeEvent::CloseRequested,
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
            let (x, y) = pointer_position?;
            match state {
                ElementState::Pressed => AmeEvent::PointerDown { button, x, y },
                ElementState::Released => AmeEvent::PointerUp { button, x, y },
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let (delta_x, delta_y) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (f64::from(*x), f64::from(*y)),
                MouseScrollDelta::PixelDelta(position) => (position.x, position.y),
            };
            AmeEvent::Scroll { delta_x, delta_y }
        }
        WindowEvent::KeyboardInput { event, .. } => {
            if event.state == ElementState::Pressed
                && !ime_active
                && !modifiers.control
                && !modifiers.super_key
                && let Some(text) = &event.text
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
        WindowEvent::ModifiersChanged(_) => return None,
        WindowEvent::RedrawRequested => AmeEvent::RedrawRequested,
        _ => return None,
    })
}
