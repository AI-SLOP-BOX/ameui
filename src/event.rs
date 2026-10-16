//! Normalized input and window events exposed to Ame UI applications.

use serde::{Deserialize, Serialize};
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::Key,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other(u16),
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
    PointerLeft,
    Scroll {
        delta_x: f64,
        delta_y: f64,
    },
    Key {
        key: String,
        pressed: bool,
        repeat: bool,
    },
    Focused(bool),
    RedrawRequested,
}

/// Converts a winit event into Ame's platform-independent event vocabulary.
/// Unhandled platform events return `None` and remain private to the window layer.
pub fn translate(event: &WindowEvent, pointer_position: Option<(f64, f64)>) -> Option<AmeEvent> {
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
            let key = match &event.logical_key {
                Key::Character(text) => text.to_string(),
                key => format!("{key:?}"),
            };
            AmeEvent::Key {
                key,
                pressed: event.state == ElementState::Pressed,
                repeat: event.repeat,
            }
        }
        WindowEvent::Focused(focused) => AmeEvent::Focused(*focused),
        WindowEvent::RedrawRequested => AmeEvent::RedrawRequested,
        _ => return None,
    })
}
