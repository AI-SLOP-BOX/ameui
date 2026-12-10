use super::super::*;
use super::{TextFieldView, drag_value_scrub};

/// A horizontal, controlled slider with an optional Rust callback or portable action ID.
pub struct SliderView {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) thumb_color: Option<String>,
    pub(crate) active_color: Option<String>,
    pub(crate) track_color: Option<String>,
    pub(crate) track_thickness: Option<f32>,
    pub(crate) height: Option<f32>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) on_release: Option<Box<dyn FnMut(f32)>>,
}

/// Numeric text entry and pointer scrubbing presented as one control.
///
/// `compact = false` (the default) keeps the classic HStack(TextField, Slider)
/// tree byte-for-byte. `compact = true` lowers to a single numeric scrub box
/// with no slider (REQ-542).
pub struct DragValueView {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) step: Option<f32>,
    pub(crate) unit: Option<String>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) compact: bool,
    pub(crate) fine_step: Option<f32>,
    pub(crate) default_value: Option<f32>,
    pub(crate) precision: Option<u32>,
}

impl SliderView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            disabled: false,
            action_id: None,
            thumb_color: None,
            active_color: None,
            track_color: None,
            track_thickness: None,
            height: None,
            on_change: None,
            on_release: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Override the thumb color (`#RRGGBB` or `#RRGGBBAA`) without changing the theme (`REQ-661`).
    pub fn thumb_color(mut self, hex: impl Into<String>) -> Self {
        self.thumb_color = Some(hex.into());
        self
    }

    /// Override the active (filled) track color (`#RRGGBB` or `#RRGGBBAA`) (`REQ-661`).
    pub fn active_color(mut self, hex: impl Into<String>) -> Self {
        self.active_color = Some(hex.into());
        self
    }

    /// Override the inactive track color (`#RRGGBB` or `#RRGGBBAA`) (`REQ-661`).
    pub fn track_color(mut self, hex: impl Into<String>) -> Self {
        self.track_color = Some(hex.into());
        self
    }

    /// Track bar thickness in logical pixels (`2`–`24`) (`REQ-714`).
    pub fn track_thickness(mut self, thickness: f32) -> Self {
        self.track_thickness = Some(thickness);
        self
    }

    /// Control box height in logical pixels (`16`–`96`) (`REQ-714`).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Receives the committed value once when a drag ends (or a keyboard step
    /// lands), so hosts can create one undo entry per gesture instead of one
    /// per tick. `on_change` still fires continuously during drags.
    pub fn on_release(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_release = Some(Box::new(action));
        self
    }
}

impl DragValueView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            step: None,
            unit: None,
            action_id: None,
            on_change: None,
            compact: false,
            fine_step: None,
            default_value: None,
            precision: None,
        }
    }

    /// Quantization step for pointer scrubbing and text commits (REQ-400).
    pub fn step(mut self, step: f32) -> Self {
        self.step = Some(step);
        self
    }

    /// Suffix shown next to the numeric value (REQ-400).
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<DragValueView> for View {
    fn from(mut field: DragValueView) -> Self {
        // REQ-542: compact boxes never build a Slider. The legacy path below
        // is deliberately untouched when `compact` is false.
        if field.compact {
            return drag_value_scrub::lower_compact(field);
        }
        use std::{cell::RefCell, rc::Rc};

        let callback = Rc::new(RefCell::new(field.on_change.take()));
        let text_callback = Rc::clone(&callback);
        let slider_callback = Rc::clone(&callback);
        let (min, max) = (field.min.min(field.max), field.min.max(field.max));
        let step = field.step.filter(|value| value.is_finite() && *value > 0.0);
        let quantize: Rc<dyn Fn(f32) -> f32> = Rc::new(move |value| {
            if !value.is_finite() || !min.is_finite() || !max.is_finite() {
                return if min.is_finite() { min } else { 0.0 };
            }
            let clamped = value.clamp(min, max);
            match step {
                Some(step) => {
                    let snapped = min + ((clamped - min) / step).round() * step;
                    if snapped.is_finite() {
                        snapped.clamp(min, max)
                    } else {
                        clamped
                    }
                }
                None => clamped,
            }
        });
        let text_quantize = Rc::clone(&quantize);
        let slider_quantize = Rc::clone(&quantize);
        let mut text = TextFieldView::new(field.value.to_string(), "").on_change(move |text| {
            let Ok(value) = text.trim().parse::<f32>() else {
                return;
            };
            if value.is_finite()
                && let Some(callback) = text_callback.borrow_mut().as_mut()
            {
                callback(text_quantize(value));
            }
        });
        let mut slider =
            SliderView::new(field.value, field.min, field.max).on_change(move |value| {
                if let Some(callback) = slider_callback.borrow_mut().as_mut() {
                    callback(slider_quantize(value));
                }
            });
        if let Some(action_id) = field.action_id {
            text = text.change_action_id(action_id.clone());
            slider = slider.action_id(action_id);
        }
        let mut children = vec![
            View::TextField(text).frame(Some(96), None),
            View::Slider(slider).frame(Some(144), None),
        ];
        if let Some(unit) = field.unit {
            children.push(View::Text(unit));
        }
        View::HStack(children)
    }
}

impl From<SliderView> for View {
    fn from(slider: SliderView) -> Self {
        Self::Slider(slider)
    }
}
