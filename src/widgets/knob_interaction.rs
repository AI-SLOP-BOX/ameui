//! REQ-578 — pure pointer-drag / keyboard / focus model for the rotary knob.
//!
//! This module never touches Vello, events or a `ViewTree`. It reuses the
//! shared `crate::numeric_control::NumericValue` (read-only, unmodified) as the
//! source of truth: a drag writes a normalized track position, keyboard writes
//! step/fine-step deltas, and both read back through the same absolute value.
//! Hosts feed pointer samples and key intents in; the measurement pin drives
//! the exact API the widget will use.

use crate::numeric_control::{NumericValue, UnitSpec, ValueScale};

/// Immutable, validated configuration of one knob.
#[derive(Debug, Clone, PartialEq)]
pub struct KnobSpec {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub fine_step: f64,
    pub default: f64,
    /// Vertical pixels that span the whole `0.0..=1.0` track during a drag.
    pub drag_range_px: f64,
    pub unit: UnitSpec,
}

impl KnobSpec {
    pub fn new(name: impl Into<String>, min: f64, max: f64) -> Self {
        Self {
            name: name.into(),
            min,
            max,
            step: 0.0,
            fine_step: 0.0,
            default: min,
            drag_range_px: 180.0,
            unit: UnitSpec::fixed("", 2),
        }
    }

    fn range(&self) -> f64 {
        let range = finite_or(self.drag_range_px, 180.0);
        if range > 0.0 { range } else { 180.0 }
    }

    /// Build the shared pure value model for this spec.
    pub fn model(&self, value: f64) -> NumericValue {
        NumericValue::new(
            value,
            self.min,
            self.max,
            self.default,
            ValueScale::Linear,
            finite_or(self.step, 0.0),
            finite_or(self.fine_step, self.step),
        )
    }
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// Pure drag mapping: start from the normalized position at press, add the
/// upward pointer travel (smaller `y`) divided by the drag range, clamp to the
/// track. Up increases the value; down decreases it.
pub fn drag_normalized(origin_t: f64, origin_y: f64, y: f64, range_px: f64) -> f64 {
    let origin = if origin_t.is_finite() {
        origin_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let range = finite_or(range_px, 180.0);
    if range <= 0.0 {
        return origin;
    }
    let delta = finite_or(origin_y - y, 0.0) / range;
    (origin + delta).clamp(0.0, 1.0)
}

/// Keyboard intents handled by a focused knob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnobKey {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    /// Double-click / default-key restore of the configured default value.
    Reset,
}

/// Stable assistive-technology view of a knob. `name` and `focus_key` never
/// change as the value moves, so screen readers keep a stable identity for the
/// control while `value_text` carries the live reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnobA11y {
    pub name: String,
    pub role: &'static str,
    pub focus_key: String,
    pub value_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    origin_y: f64,
    origin_t: f64,
}

/// Mutable interaction state of one knob. The active drag (if any) is keyed by
/// its press position only; the pointer `x` is deliberately ignored so a knob
/// behaves as a vertical/rotary scrubber, not a horizontal slider.
#[derive(Debug, Clone, PartialEq)]
pub struct KnobInteraction {
    spec: KnobSpec,
    value: NumericValue,
    drag: Option<Drag>,
}

impl KnobInteraction {
    pub fn new(spec: KnobSpec, initial: f64) -> Self {
        let model = spec.model(initial);
        Self {
            spec,
            value: model,
            drag: None,
        }
    }

    pub fn spec(&self) -> &KnobSpec {
        &self.spec
    }

    pub fn model(&self) -> &NumericValue {
        &self.value
    }

    pub fn value(&self) -> f64 {
        self.value.value()
    }

    pub fn normalized(&self) -> f64 {
        self.value.normalized()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Begin a drag at pointer `(x, y)`. The absolute value is not changed yet.
    pub fn drag_begin(&mut self, _x: f64, y: f64) {
        self.drag = Some(Drag {
            origin_y: finite_or(y, 0.0),
            origin_t: self.value.normalized(),
        });
    }

    /// Move an active drag to `(x, y)`, writing the new absolute value through
    /// the shared model. Returns the stored value. Moves without a begin are
    /// ignored so stray pointer-move events cannot scrub the knob.
    pub fn drag_move(&mut self, _x: f64, y: f64) -> f64 {
        let Some(drag) = self.drag else {
            return self.value.value();
        };
        let t = drag_normalized(drag.origin_t, drag.origin_y, y, self.spec.range());
        self.value.set_normalized(t)
    }

    /// End the current drag. Later moves are ignored until a new press.
    pub fn drag_end(&mut self) {
        self.drag = None;
    }

    /// Apply one keyboard intent. Arrow keys fine-tune by the configured step;
    /// `Home`/`End` jump to the bounds and `Reset` restores the default.
    /// Returns the stored value.
    pub fn key(&mut self, key: KnobKey, fine_modifier: bool) -> f64 {
        match key {
            KnobKey::Up | KnobKey::Right => self.value.fine_tune(1, fine_modifier),
            KnobKey::Down | KnobKey::Left => self.value.fine_tune(-1, fine_modifier),
            KnobKey::Home => self.value.set_value(self.value.min()),
            KnobKey::End => self.value.set_value(self.value.max()),
            KnobKey::Reset => self.value.reset(),
        }
    }

    /// Stable accessibility snapshot. The name/role/focus key are value-independent.
    pub fn accessibility(&self) -> KnobA11y {
        KnobA11y {
            name: self.spec.name.clone(),
            role: "slider",
            focus_key: self.spec.name.clone(),
            value_text: self.value.to_display(&self.spec.unit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knob() -> KnobInteraction {
        let mut spec = KnobSpec::new("Volume", 0.0, 100.0);
        spec.step = 5.0;
        spec.fine_step = 1.0;
        spec.default = 25.0;
        KnobInteraction::new(spec, 25.0)
    }

    #[test]
    fn drag_up_increases_down_decreases() {
        let mut k = knob();
        k.drag_begin(0.0, 100.0);
        assert!(k.drag_move(0.0, 40.0) > 25.0);
        assert!(k.drag_move(0.0, 160.0) < 25.0);
    }

    #[test]
    fn stray_move_is_ignored_and_keys_step() {
        let mut k = knob();
        assert_eq!(k.drag_move(0.0, 0.0), 25.0);
        assert_eq!(k.key(KnobKey::Up, false), 30.0);
        assert_eq!(k.key(KnobKey::Down, true), 29.0);
        assert_eq!(k.key(KnobKey::End, false), 100.0);
        assert_eq!(k.key(KnobKey::Home, false), 0.0);
        assert_eq!(k.key(KnobKey::Reset, false), 25.0);
    }
}
