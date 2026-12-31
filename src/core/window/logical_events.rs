use winit::event::WindowEvent;

use super::geometry::{logical_size, valid_scale_factor};
use crate::event::AmeEvent;

pub(crate) fn to_logical_event(
    event: &AmeEvent,
    source: &WindowEvent,
    scale_factor: f64,
) -> AmeEvent {
    let scale_factor = valid_scale_factor(scale_factor);
    match event {
        AmeEvent::Resized { width, height } => AmeEvent::Resized {
            width: logical_size(*width, *height, scale_factor).0,
            height: logical_size(*width, *height, scale_factor).1,
        },
        AmeEvent::PointerMoved { x, y } => AmeEvent::PointerMoved {
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerDown { button, x, y } => AmeEvent::PointerDown {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerUp { button, x, y } => AmeEvent::PointerUp {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::StylusPointer {
            phase,
            pointer_id,
            x,
            y,
            button,
            pressure,
            tilt,
            coalesced_samples,
        } => AmeEvent::StylusPointer {
            phase: *phase,
            pointer_id: *pointer_id,
            x: x / scale_factor,
            y: y / scale_factor,
            button: *button,
            pressure: *pressure,
            tilt: *tilt,
            coalesced_samples: coalesced_samples
                .iter()
                .map(|sample| crate::app::CanvasPointerSample {
                    x: sample.x / scale_factor,
                    y: sample.y / scale_factor,
                    pressure: sample.pressure,
                    tilt: sample.tilt,
                })
                .collect(),
        },
        AmeEvent::Touch {
            pointer_id,
            phase,
            x,
            y,
            pressure,
        } => AmeEvent::Touch {
            pointer_id: *pointer_id,
            phase: *phase,
            x: x / scale_factor,
            y: y / scale_factor,
            pressure: *pressure,
        },
        AmeEvent::Scroll { delta_x, delta_y } => {
            let pixel_delta = matches!(
                source,
                WindowEvent::MouseWheel {
                    delta: winit::event::MouseScrollDelta::PixelDelta(_),
                    ..
                }
            );
            let scale = if pixel_delta { scale_factor } else { 1.0 };
            AmeEvent::Scroll {
                delta_x: delta_x / scale,
                delta_y: delta_y / scale,
            }
        }
        AmeEvent::Pinch { delta, phase } => AmeEvent::Pinch {
            delta: *delta,
            phase: *phase,
        },
        AmeEvent::Pan {
            delta_x,
            delta_y,
            phase,
        } => AmeEvent::Pan {
            delta_x: delta_x / scale_factor,
            delta_y: delta_y / scale_factor,
            phase: *phase,
        },
        AmeEvent::Rotate {
            delta_degrees,
            phase,
        } => AmeEvent::Rotate {
            delta_degrees: *delta_degrees,
            phase: *phase,
        },
        AmeEvent::FileDragEntered { path, x, y } => AmeEvent::FileDragEntered {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        AmeEvent::FileDropped { path, x, y } => AmeEvent::FileDropped {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        _ => event.clone(),
    }
}

pub(crate) fn next_ime_composition_state(current: bool, event: &winit::event::Ime) -> bool {
    match event {
        winit::event::Ime::Preedit(text, _) => !text.is_empty(),
        winit::event::Ime::Commit(_) | winit::event::Ime::Disabled => false,
        winit::event::Ime::Enabled => current,
    }
}

pub(crate) fn text_input_is_captured(
    ime_composing: bool,
    captures_keyboard: bool,
    accepts_text_input: bool,
    has_global_shortcuts: bool,
) -> bool {
    ime_composing
        || captures_keyboard
        || (!accepts_text_input && has_global_shortcuts)
}

pub(crate) fn should_submit_enter(
    key: &str,
    pressed: bool,
    repeat: bool,
    ime_composing: bool,
) -> bool {
    key == "Named(Enter)" && pressed && !repeat && !ime_composing
}

/// Window (in milliseconds) after an `Ime::Commit` during which a trailing
/// `Named(Enter)` press is treated as the IME confirmation key rather than a
/// separate form submit or newline (common on Windows MS-IME and some Wayland/macOS IMEs).
pub(crate) const IME_COMMIT_ENTER_GUARD_MS: u64 = 120;

pub(crate) fn ime_commit_recently_suppressed(
    last_ime_commit_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    last_ime_commit_at.is_some_and(|at| {
        now.saturating_duration_since(at)
            <= std::time::Duration::from_millis(IME_COMMIT_ENTER_GUARD_MS)
    })
}
