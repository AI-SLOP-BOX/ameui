//! REQ-578 — Vello raster side of the rotary knob widget.
//!
//! The pure value model lives in `crate::numeric_control` (unmodified); the
//! pure drag/keyboard/focus model lives in `crate::widgets::knob_interaction`.
//! This module owns only the geometry and the Vello scene operations: a circular
//! body, a pointer that rotates with the normalized value, a background arc
//! track and a foreground arc whose length tracks the same value. Keeping the
//! paint step separate makes the headless measurement pin discriminating —
//! every per-frame pixel difference can only come from the value.

use crate::{
    layout::LayoutBox,
    numeric_control::{NumericValue, ValueScale},
    state::ViewStateStore,
    theme::Theme,
    view::{ViewKind, ViewNode},
    widgets::{FocusTarget, SliderBounds},
};
use vello::{
    Scene,
    kurbo::{Affine, BezPath, Circle, Stroke},
    peniko::{Color, Fill},
};

pub(crate) struct KnobPaintArgs<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) node: &'a ViewNode,
    pub(crate) bounds: LayoutBox,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) states: &'a mut ViewStateStore,
    pub(crate) theme: &'a Theme,
}

impl crate::widgets::WidgetRenderer {
    /// Live-renderer entry point dispatched from `render/part02.rs` for
    /// `ViewKind::Knob`. Derives geometry from the laid-out box, normalizes the
    /// absolute value through the shared pure model, paints the knob and
    /// registers it as a slider-like hit/focus target so pointer and keyboard
    /// navigation see a stable control identity.
    pub(crate) fn paint_knob(&mut self, args: KnobPaintArgs<'_>) -> Result<(), String> {
        let KnobPaintArgs {
            scene,
            node,
            bounds,
            x,
            y,
            states: _states,
            theme,
        } = args;
        let ViewKind::Knob {
            value,
            min,
            max,
            step,
            default,
            name,
            disabled,
            ..
        } = &node.kind
        else {
            return Ok(());
        };
        let model = NumericValue::new(*value, *min, *max, *default, ValueScale::Linear, 0.0, 0.0);
        let normalized = model.normalized();
        let width = bounds.size.width;
        let height = bounds.size.height;
        // Leave room for the arc track, which sits outside the body circle.
        let radius = (width.min(height) * 0.36).max(1.0) as f64;
        let geometry = KnobGeometry::new(
            (
                f64::from(x) + f64::from(width) * 0.5,
                f64::from(y) + f64::from(height) * 0.5,
            ),
            radius,
        );
        let style = KnobStyle {
            body: if *disabled {
                theme.disabled_button
            } else {
                theme.input_background
            },
            border: theme.input_border,
            track: theme.disabled_button,
            value: if *disabled {
                theme.disabled_text
            } else {
                theme.accent
            },
            pointer: if *disabled {
                theme.disabled_text
            } else {
                theme.text
            },
            border_width: 2.0,
        };
        paint_knob(scene, &geometry, &style, normalized);

        // A visible focus ring reuses the slider focus identity, giving the
        // knob a stable keyboard-focus target in the shared renderer.
        if !disabled && self.focused_slider.as_ref() == Some(&node.identity) {
            scene.stroke(
                &Stroke::new(1.5),
                Affine::IDENTITY,
                theme.focus_ring,
                None,
                &Circle::new(geometry.center, radius + 6.0),
            );
        }
        if !self.preserve_interaction_metadata {
            // Publish the immutable rotary model for the shared slider-style
            // pointer/keyboard dispatch. The drag range follows the painted
            // body height so a full 0..=1 sweep matches the visible control.
            let mut spec =
                crate::widgets::knob_interaction::KnobSpec::new(name.clone(), *min, *max);
            spec.step = *step;
            spec.default = *default;
            spec.drag_range_px = f64::from(height).max(40.0);
            crate::widgets::knob_interaction::register_knob_spec(&node.identity, spec);
            self.slider_bounds.push(SliderBounds {
                id: node.id,
                identity: node.identity.clone(),
                value: model.value() as f32,
                min: model.min() as f32,
                max: model.max() as f32,
                disabled: *disabled,
                scrub: None,
                x,
                y,
                width,
                height,
                clips: self.active_clips.clone(),
                paint_transform: self.paint_transform,
            });
            if !disabled {
                self.focus_order.push(FocusTarget {
                    id: node.id,
                    identity: node.identity.clone(),
                    is_text_field: false,
                    is_slider: true,
                    is_timeline: false,
                    is_split_pane: false,
                    is_drag_source: false,
                    is_pagination: false,
                });
            }
        }
        Ok(())
    }
}

/// Min position sits at the lower-left (135° in screen space, y grows down).
pub const KNOB_MIN_ANGLE: f64 = 0.75 * std::f64::consts::PI;
/// The pointer sweeps 270° clockwise, ending at the lower-right.
pub const KNOB_SWEEP: f64 = 1.5 * std::f64::consts::PI;

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// Scene-space placement of one knob. All radii/widths are in logical pixels;
/// `pointer_length` is a fraction of `radius`, and `angle`/`sweep` are radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KnobGeometry {
    pub center: (f64, f64),
    pub radius: f64,
    pub track_radius: f64,
    pub track_width: f64,
    pub value_width: f64,
    pub pointer_width: f64,
    pub pointer_length: f64,
    pub start_angle: f64,
    pub sweep: f64,
    pub arc_segments: usize,
}

impl KnobGeometry {
    /// Default proportions for a knob of the given body radius at `center`.
    pub fn new(center: (f64, f64), radius: f64) -> Self {
        let r = finite_or(radius, 24.0).abs().max(1.0);
        Self {
            center,
            radius: r,
            track_radius: r * 1.24,
            track_width: r * 0.14,
            value_width: r * 0.18,
            pointer_width: r * 0.10,
            pointer_length: r * 0.72,
            start_angle: KNOB_MIN_ANGLE,
            sweep: KNOB_SWEEP,
            arc_segments: 48,
        }
    }

    /// Finite-safe copy used by the paint path so a hostile spec can never put
    /// NaN/infinity into a Vello scene.
    pub fn sanitized(self) -> Self {
        let radius = finite_or(self.radius, 24.0)
            .abs()
            .clamp(1.0, 1.0e9);
        let clamp_positive = |value: f64, fallback: f64| finite_or(value, fallback).abs().max(0.5);
        Self {
            center: (finite_or(self.center.0, 0.0), finite_or(self.center.1, 0.0)),
            radius,
            track_radius: clamp_positive(self.track_radius, radius * 1.24),
            track_width: clamp_positive(self.track_width, radius * 0.14),
            value_width: clamp_positive(self.value_width, radius * 0.18),
            pointer_width: clamp_positive(self.pointer_width, radius * 0.10),
            pointer_length: finite_or(self.pointer_length, radius * 0.72)
                .abs()
                .clamp(radius * 0.1, radius * 1.2),
            start_angle: finite_or(self.start_angle, KNOB_MIN_ANGLE),
            sweep: finite_or(self.sweep, KNOB_SWEEP)
                .abs()
                .clamp(0.0, std::f64::consts::TAU),
            arc_segments: self.arc_segments.clamp(8, 256),
        }
    }

    /// Maps a `0.0..=1.0` track position onto the pointer angle.
    pub fn angle_for(&self, normalized: f64) -> f64 {
        let t = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.start_angle + self.sweep * t
    }

    /// Point on a concentric ring at `angle` and `radius`.
    pub fn point_at(&self, angle: f64, radius: f64) -> (f64, f64) {
        (
            self.center.0 + radius * angle.cos(),
            self.center.1 + radius * angle.sin(),
        )
    }

    /// Outer end of the pointer for a track position.
    pub fn pointer_tip(&self, normalized: f64) -> (f64, f64) {
        self.point_at(self.angle_for(normalized), self.pointer_length)
    }

    /// Sampled arc from track position `from_t` to `to_t` as a Vello polyline.
    pub fn arc_path(&self, from_t: f64, to_t: f64) -> BezPath {
        let from = if from_t.is_finite() {
            from_t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let to = if to_t.is_finite() {
            to_t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let segments = self.arc_segments.max(1);
        let count = if to >= from {
            ((to - from) * segments as f64).ceil().max(1.0) as usize
        } else {
            1
        };
        let mut path = BezPath::new();
        for step in 0..=count {
            let t = from + (to - from) * (step as f64 / count as f64);
            let (x, y) = self.point_at(self.angle_for(t), self.track_radius);
            if step == 0 {
                path.move_to((x, y));
            } else {
                path.line_to((x, y));
            }
        }
        path
    }
}

/// Colors and line widths for one knob. The bright `value`/`pointer` colors are
/// deliberately distinct from the dim `track`/`body` so a pixel pin can tell
/// the moving parts from the static chrome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KnobStyle {
    pub body: Color,
    pub border: Color,
    pub track: Color,
    pub value: Color,
    pub pointer: Color,
    pub border_width: f64,
}

impl KnobStyle {
    pub fn dark() -> Self {
        Self {
            body: Color::from_rgb8(42, 47, 60),
            border: Color::from_rgb8(104, 113, 134),
            track: Color::from_rgb8(64, 71, 88),
            value: Color::from_rgb8(60, 230, 140),
            pointer: Color::from_rgb8(245, 248, 255),
            border_width: 2.0,
        }
    }

    pub fn light() -> Self {
        Self {
            body: Color::from_rgb8(236, 239, 245),
            border: Color::from_rgb8(120, 130, 150),
            track: Color::from_rgb8(196, 202, 214),
            value: Color::from_rgb8(24, 160, 92),
            pointer: Color::from_rgb8(36, 42, 56),
            border_width: 2.0,
        }
    }
}

impl Default for KnobStyle {
    fn default() -> Self {
        Self::dark()
    }
}

/// Paint one rotary knob into `scene`. The three moving pieces — value arc,
/// end cap and pointer — all derive from the single `normalized` input, so a
/// value change always repaints the same coherent set of pixels.
pub fn paint_knob(scene: &mut Scene, geometry: &KnobGeometry, style: &KnobStyle, normalized: f64) {
    let g = geometry.sanitized();
    let t = if normalized.is_finite() {
        normalized.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let angle = g.angle_for(t);

    // Static background arc track.
    scene.stroke(
        &Stroke::new(g.track_width),
        Affine::IDENTITY,
        style.track,
        None,
        &g.arc_path(0.0, 1.0),
    );
    // Foreground value arc: at t = 0 this is a single segment (a short cap),
    // then grows monotonically with the value.
    scene.stroke(
        &Stroke::new(g.value_width),
        Affine::IDENTITY,
        style.value,
        None,
        &g.arc_path(0.0, t),
    );
    let (arc_x, arc_y) = g.point_at(angle, g.track_radius);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        style.value,
        None,
        &Circle::new((arc_x, arc_y), g.value_width * 0.5 + 1.0),
    );

    // Circular body and its outline.
    let body = Circle::new(g.center, g.radius);
    scene.fill(Fill::NonZero, Affine::IDENTITY, style.body, None, &body);
    scene.stroke(
        &Stroke::new(finite_or(style.border_width, 2.0).abs().max(0.5)),
        Affine::IDENTITY,
        style.border,
        None,
        &body,
    );

    // Pointer: a radial stroke plus a round end-cap dot, both following value.
    let (inner_x, inner_y) = g.point_at(angle, g.radius * 0.18);
    let (tip_x, tip_y) = g.pointer_tip(t);
    let mut pointer = BezPath::new();
    pointer.move_to((inner_x, inner_y));
    pointer.line_to((tip_x, tip_y));
    scene.stroke(
        &Stroke::new(g.pointer_width),
        Affine::IDENTITY,
        style.pointer,
        None,
        &pointer,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        style.pointer,
        None,
        &Circle::new((tip_x, tip_y), g.pointer_width * 0.6),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_and_pointer_follow_normalized_value() {
        let g = KnobGeometry::new((96.0, 96.0), 52.0);
        assert!((g.angle_for(0.0) - KNOB_MIN_ANGLE).abs() < 1e-12);
        assert!((g.angle_for(1.0) - (KNOB_MIN_ANGLE + KNOB_SWEEP)).abs() < 1e-12);
        assert!((g.angle_for(0.5) - (KNOB_MIN_ANGLE + KNOB_SWEEP * 0.5)).abs() < 1e-12);
        let top = g.pointer_tip(0.5);
        assert!(
            (top.0 - g.center.0).abs() < 1e-9,
            "midpoint pointer points straight up"
        );
        assert!(top.1 < g.center.1, "screen y grows down, up is smaller y");
    }

    #[test]
    fn non_finite_specs_are_sanitized() {
        let g = KnobGeometry {
            radius: f64::NAN,
            track_width: f64::INFINITY,
            arc_segments: 0,
            ..KnobGeometry::new((0.0, 0.0), 24.0)
        }
        .sanitized();
        assert!(g.radius.is_finite() && g.radius >= 1.0);
        assert!(g.track_width.is_finite() && g.track_width > 0.0);
        assert!(g.arc_segments >= 8);
        assert!(g.angle_for(f64::NAN).is_finite());

        let huge = KnobGeometry::new((0.0, 0.0), f64::MAX).sanitized();
        assert!(huge.radius.is_finite());
        assert!(huge.track_radius.is_finite());
        assert!(huge.track_width.is_finite());
        assert!(huge.value_width.is_finite());
        assert!(huge.pointer_width.is_finite());
        assert!(huge.pointer_length.is_finite());
        let _ = &huge;
    }
}
