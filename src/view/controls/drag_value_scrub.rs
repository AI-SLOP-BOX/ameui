//! REQ-542: pure, side-effect-free decisions behind the compact `DragValue`
//! scrub box. Kept in its own file so the widget state (`controls.rs`) and the
//! pointer layer can share the exact same math and pin it without a GUI.

use serde::{Deserialize, Serialize};

/// Pixels of horizontal travel per coarse step in the compact scrub box.
pub const SCRUB_PX_PER_STEP: f32 = 8.0;

/// Pure configuration carried from `DragValueView` to the pointer layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DragValueScrub {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub fine_step: Option<f32>,
    pub default_value: Option<f32>,
    pub precision: Option<u32>,
}

impl DragValueScrub {
    pub fn new(min: f32, max: f32, step: f32) -> Self {
        Self {
            min,
            max,
            step,
            fine_step: None,
            default_value: None,
            precision: None,
        }
    }
}

/// Sanitize a positive step: non-finite and non-positive values fall back to
/// `fallback`, which callers pass as the coarse step (or `1.0`).
fn positive_or(step: f32, fallback: f32) -> f32 {
    if step.is_finite() && step > 0.0 {
        step
    } else if fallback.is_finite() && fallback > 0.0 {
        fallback
    } else {
        1.0
    }
}

/// Effective quantum for one scrub tick. Shift selects `fine_step`, or the
/// conventional 0.1x of `step` when no fine step was declared.
pub fn scrub_step(step: f32, fine_step: Option<f32>, shift: bool) -> f32 {
    let coarse = positive_or(step, 1.0);
    if shift {
        fine_step.map_or(coarse * 0.1, |fine| positive_or(fine, coarse * 0.1))
    } else {
        coarse
    }
}

/// Reset target for Alt+click: the declared default, or the range minimum.
/// Non-finite defaults are ignored; clamping is the caller's final step.
pub fn reset_value(default_value: Option<f32>, min: f32) -> f32 {
    match default_value {
        Some(value) if value.is_finite() => value,
        _ => min,
    }
}

/// Snap onto the effective step's grid and clamp to the declared range.
/// The grid is anchored at zero (not at `min`) so negative and positive
/// inspector axes share the same tick marks.
pub fn quantize_scrub(value: f32, min: f32, max: f32, step: f32) -> f32 {
    if !min.is_finite() || !max.is_finite() {
        return if min.is_finite() { min } else { 0.0 };
    }
    let (lo, hi) = (min.min(max), min.max(max));
    if !value.is_finite() {
        return lo;
    }
    let step = positive_or(step, 1.0);
    let snapped = (value / step).round() * step;
    if snapped.is_finite() {
        snapped.clamp(lo, hi)
    } else {
        value.clamp(lo, hi)
    }
}

/// Signed value change for a horizontal drag of `dx_px` pixels. Modifiers are
/// applied here so the pointer layer and tests cannot disagree about Shift.
pub fn scrub_delta(
    dx_px: f32,
    px_per_step: f32,
    step: f32,
    fine_step: Option<f32>,
    shift: bool,
) -> f32 {
    if !dx_px.is_finite() || !px_per_step.is_finite() || px_per_step <= 0.0 {
        return 0.0;
    }
    let ticks = (dx_px / px_per_step).round();
    ticks * scrub_step(step, fine_step, shift)
}

/// Full pure scrub decision: current value + quantized drag delta, clamped.
pub fn scrub_value(
    current: f32,
    dx_px: f32,
    px_per_step: f32,
    spec: &DragValueScrub,
    shift: bool,
    min: f32,
    max: f32,
) -> f32 {
    let quantum = scrub_step(spec.step, spec.fine_step, shift);
    let delta = scrub_delta(dx_px, px_per_step, spec.step, spec.fine_step, shift);
    quantize_scrub(current + delta, min, max, quantum)
}

/// Presentation text for the compact box. `precision: None` preserves the
/// old `f32::to_string()` rendering; `Some(p)` pins the decimal count.
pub fn format_scrub_value(value: f32, precision: Option<u32>, unit: Option<&str>) -> String {
    let mut text = match precision {
        Some(p) => {
            let p = p.min(6) as usize;
            format!("{value:.p$}")
        }
        None => value.to_string(),
    };
    if let Some(unit) = unit
        && !unit.is_empty()
    {
        text.push(' ');
        text.push_str(unit);
    }
    text
}

/// Reads the leading numeric prefix of painted text (which may carry a unit
/// suffix such as `px`). Used by the paint layer to recover the current value.
pub fn parse_leading_number(text: &str) -> Option<f32> {
    let trimmed = text.trim_start();
    let end = trimmed
        .char_indices()
        .find(|(_, ch)| {
            !ch.is_ascii_digit()
                && *ch != '-'
                && *ch != '+'
                && *ch != '.'
                && *ch != 'e'
                && *ch != 'E'
        })
        .map_or(trimmed.len(), |(index, _)| index);
    trimmed[..end].parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Accepts both the plain numeric text and the optional unit suffix painted
/// in the compact box, so committing an edit does not lose the unit.
pub fn parse_scrub_text(text: &str, unit: Option<&str>) -> Option<f32> {
    let mut trimmed = text.trim();
    if let Some(unit) = unit
        && !unit.is_empty()
        && let Some(stripped) = trimmed.strip_suffix(unit)
    {
        trimmed = stripped.trim_end();
    }
    let value = trimmed.parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

impl crate::view::DragValueView {
    /// REQ-542: drop the slider and present one numeric scrub box.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Shift-sensitive quantum. Non-finite/non-positive values are ignored.
    pub fn fine_step(mut self, fine_step: f32) -> Self {
        if fine_step.is_finite() && fine_step > 0.0 {
            self.fine_step = Some(fine_step);
        }
        self
    }

    /// Value restored by Alt+click. Non-finite values are ignored.
    pub fn default_value(mut self, default: f32) -> Self {
        if default.is_finite() {
            self.default_value = Some(default);
        }
        self
    }

    /// Fixed decimal count shown in the compact box (clamped to 0..=6).
    pub fn precision(mut self, precision: u32) -> Self {
        self.precision = Some(precision.min(6));
        self
    }
}

/// Clamps a finite numeric edit to the declared range without snapping it to
/// a step grid.
fn clamp_scrub_value(value: f32, min: f32, max: f32) -> f32 {
    if !min.is_finite() || !max.is_finite() {
        return if min.is_finite() { min } else { 0.0 };
    }
    let (lo, hi) = (min.min(max), min.max(max));
    if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        lo
    }
}

/// Commits typed compact-box text: parses the number, snaps it to the
/// declared step only when a step was configured, and clamps to the range.
pub fn commit_scrub_text(
    text: &str,
    unit: Option<&str>,
    min: f32,
    max: f32,
    step: Option<f32>,
) -> Option<f32> {
    let value = parse_scrub_text(text, unit)?;
    Some(match step {
        Some(step) => quantize_scrub(value, min, max, step),
        None => clamp_scrub_value(value, min, max),
    })
}

/// Lowers a compact `DragValueView` into one TextField that owns both the
/// painted box and the scrub hit target (no Slider node is created).
pub(crate) fn lower_compact(mut field: crate::view::DragValueView) -> crate::view::View {
    use crate::view::{DragValueScrub, TextFieldView, View};
    use std::{cell::RefCell, rc::Rc};

    let declared_step = field.step.filter(|step| step.is_finite() && *step > 0.0);
    let spec = DragValueScrub {
        min: field.min,
        max: field.max,
        step: declared_step.unwrap_or(1.0),
        fine_step: field
            .fine_step
            .filter(|step| step.is_finite() && *step > 0.0),
        default_value: field.default_value.filter(|value| value.is_finite()),
        precision: field.precision,
    };
    let text = format_scrub_value(field.value, field.precision, field.unit.as_deref());
    let unit = field.unit.clone();
    let min = field.min;
    let max = field.max;
    let callback = Rc::new(RefCell::new(field.on_change.take()));
    let mut view = TextFieldView::new(text, "")
        .scrub(spec)
        .on_change(move |text| {
            let Some(value) = commit_scrub_text(&text, unit.as_deref(), min, max, declared_step)
            else {
                return;
            };
            if let Some(callback) = callback.borrow_mut().as_mut() {
                callback(value);
            }
        });
    if let Some(action_id) = field.action_id.take() {
        view = view.change_action_id(action_id);
    }
    View::TextField(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_selects_declared_fine_step_or_tenth() {
        assert_eq!(scrub_step(0.5, Some(0.05), false), 0.5);
        assert_eq!(scrub_step(0.5, Some(0.05), true), 0.05);
        assert_eq!(scrub_step(0.5, None, true), 0.05);
        assert_eq!(scrub_step(-1.0, Some(f32::NAN), false), 1.0);
    }

    #[test]
    fn alt_reset_prefers_default_then_min() {
        assert_eq!(reset_value(Some(3.5), -10.0), 3.5);
        assert_eq!(reset_value(None, -10.0), -10.0);
        assert_eq!(reset_value(Some(f32::INFINITY), -10.0), -10.0);
    }

    #[test]
    fn scrub_delta_quantizes_pixels_and_direction() {
        assert_eq!(scrub_delta(8.0, 8.0, 0.5, Some(0.05), false), 0.5);
        assert_eq!(scrub_delta(-8.0, 8.0, 0.5, Some(0.05), false), -0.5);
        assert_eq!(scrub_delta(8.0, 8.0, 0.5, Some(0.05), true), 0.05);
        assert_eq!(scrub_delta(3.0, 8.0, 0.5, None, false), 0.0);
        assert_eq!(scrub_delta(4.0, 8.0, 0.5, None, false), 0.5);
    }

    #[test]
    fn scrub_value_clamps_and_keeps_fine_precision() {
        let spec = DragValueScrub {
            min: -2.0,
            max: 2.0,
            step: 0.5,
            fine_step: Some(0.05),
            default_value: Some(0.0),
            precision: Some(1),
        };
        assert_eq!(scrub_value(1.0, 16.0, 8.0, &spec, false, -2.0, 2.0), 2.0);
        assert_eq!(scrub_value(1.0, -8.0, 8.0, &spec, true, -2.0, 2.0), 0.95);
        assert_eq!(
            scrub_value(f32::NAN, 8.0, 8.0, &spec, false, -2.0, 2.0),
            -2.0
        );
    }

    #[test]
    fn quantization_grid_is_anchored_at_zero() {
        assert_eq!(quantize_scrub(1.24, -10.0, 10.0, 0.5), 1.0);
        assert_eq!(quantize_scrub(1.26, -10.0, 10.0, 0.5), 1.5);
        assert_eq!(quantize_scrub(99.0, -10.0, 10.0, 0.5), 10.0);
    }

    #[test]
    fn text_round_trips_with_optional_unit() {
        assert_eq!(format_scrub_value(1.0, Some(1), Some("px")), "1.0 px");
        assert_eq!(format_scrub_value(1.25, None, None), "1.25");
        assert_eq!(parse_scrub_text(" 1.0 px ", Some("px")), Some(1.0));
        assert_eq!(parse_scrub_text("1.0", Some("px")), Some(1.0));
        assert_eq!(parse_scrub_text("oops px", Some("px")), None);
    }

    #[test]
    fn builder_fields_are_pure_and_sanitized() {
        use crate::view::DragValueView;
        let plain = DragValueView::new(1.0, 0.0, 10.0);
        assert!(!plain.compact);
        assert_eq!(plain.step, None);
        assert_eq!(plain.fine_step, None);
        assert_eq!(plain.default_value, None);
        assert_eq!(plain.precision, None);

        let built = DragValueView::new(1.0, 0.0, 10.0)
            .compact(true)
            .step(0.5)
            .fine_step(0.05)
            .default_value(0.0)
            .precision(9)
            .fine_step(f32::NAN);
        assert!(built.compact);
        assert_eq!(built.step, Some(0.5));
        assert_eq!(built.fine_step, Some(0.05));
        assert_eq!(built.default_value, Some(0.0));
        assert_eq!(built.precision, Some(6));
    }

    #[test]
    fn compact_lowering_builds_one_scrub_field_and_no_slider() {
        use crate::view::{DragValueView, View};
        let view: View = DragValueView::new(1.0, 0.0, 10.0)
            .compact(true)
            .step(0.5)
            .fine_step(0.05)
            .default_value(0.0)
            .precision(1)
            .unit("px")
            .action_id("changed")
            .into();
        let View::TextField(field) = view else {
            panic!("compact DragValue must lower directly to a TextField");
        };
        let spec = field.scrub.expect("compact field carries scrub spec");
        assert_eq!(spec.step, 0.5);
        assert_eq!(spec.fine_step, Some(0.05));
        assert_eq!(spec.default_value, Some(0.0));
        assert_eq!(spec.precision, Some(1));
        assert_eq!(field.value, "1.0 px");
        assert_eq!(field.change_action_id.as_deref(), Some("changed"));
    }

    #[test]
    fn legacy_lowering_keeps_text_field_slider_and_unit_shape() {
        use crate::view::{DragValueView, View};
        let view: View = DragValueView::new(1.0, 0.0, 10.0)
            .step(0.5)
            .unit("dB")
            .action_id("changed")
            .into();
        let View::HStack(children) = view else {
            panic!("legacy DragValue must stay an HStack");
        };
        assert_eq!(children.len(), 3);
        assert!(matches!(
            &children[0],
            View::Frame {
                child,
                width: Some(96),
                ..
            } if matches!(&**child, View::TextField(_))
        ));
        assert!(matches!(
            &children[1],
            View::Frame {
                child,
                width: Some(144),
                ..
            } if matches!(&**child, View::Slider(_))
        ));
        assert!(matches!(&children[2], View::Text(text) if text == "dB"));
    }

    #[test]
    fn quantize_scrub_handles_inverted_and_non_finite_bounds() {
        assert_eq!(quantize_scrub(5.3, 10.0, 0.0, 0.5), 5.5);
        assert_eq!(quantize_scrub(f32::NAN, 10.0, 0.0, 0.5), 0.0);
        assert_eq!(quantize_scrub(5.0, f32::NAN, 10.0, 0.5), 0.0);
    }
}

#[cfg(test)]
mod commit_step_tests {
    use super::*;

    #[test]
    fn commit_without_declared_step_preserves_fractional_text() {
        assert_eq!(commit_scrub_text("0.25", None, 0.0, 10.0, None), Some(0.25));
        assert_eq!(
            commit_scrub_text("0.25 px", Some("px"), 0.0, 10.0, None),
            Some(0.25)
        );
        assert_eq!(
            commit_scrub_text("99", None, 0.0, 10.0, None),
            Some(10.0),
            "out-of-range edits still clamp"
        );
        assert_eq!(
            commit_scrub_text("0.25", None, 0.0, 10.0, Some(0.5)),
            Some(0.5),
            "a declared step still quantizes"
        );
    }
}
