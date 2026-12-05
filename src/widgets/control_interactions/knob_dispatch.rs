//! REQ-578: live pointer/keyboard dispatch for the rotary knob.
//!
//! `paint_knob` publishes a `KnobSpec` under the node's stable identity. The
//! shared slider-style entry points (`begin_slider_drag`, `update_slider_drag`,
//! `end_slider_drag`, `cancel_slider_drag`, `adjust_focused_slider`) hand the
//! gesture to the helpers here whenever the hit target is one of those
//! identities, so a knob moves through `KnobInteraction` instead of the generic
//! horizontal slider bounds mapping.

use super::*;
use crate::widgets::knob_interaction::{
    KnobInteraction, KnobKey, knob_spec, set_active_knob, take_active_knob,
};

impl WidgetRenderer {
    /// Begin a rotary gesture when the pressed target is a painted knob.
    /// Returns `None` for ordinary sliders so the generic path still decides.
    pub(crate) fn begin_knob_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        // A stale active gesture would otherwise be overwritten silently.
        let _ = take_active_knob();
        let index = (0..self.slider_bounds.len()).rev().find(|&index| {
            let bounds = &self.slider_bounds[index];
            if bounds.disabled || bounds.scrub.is_some() {
                return false;
            }
            let Some(spec) = knob_spec(&bounds.identity) else {
                return false;
            };
            if !spec_matches_bounds(&spec, bounds) {
                return false;
            }
            let (local_x, local_y) =
                super::hit_test::paint_local_point(bounds.paint_transform, x, y);
            local_x >= f64::from(bounds.x)
                && local_y >= f64::from(bounds.y)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        })?;
        let bounds = self.slider_bounds[index].clone();
        let spec = knob_spec(&bounds.identity)?;
        let mut interaction = KnobInteraction::new(spec, f64::from(bounds.value));
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        interaction.drag_begin(local_x, local_y);
        let value = interaction.value();
        set_active_knob(Some((bounds.identity.clone(), interaction)));
        self.active_slider = Some(bounds.identity.clone());
        self.slider_drag_origin = Some((bounds.identity, bounds.value));
        self.begin_knob_undo(bounds.id, bounds.value);
        Some((bounds.id, value as f32))
    }

    /// Continue the captured knob gesture: vertical pointer travel moves the
    /// absolute value through `KnobInteraction::drag_move`.
    pub(crate) fn update_knob_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let (identity, mut interaction) = take_active_knob()?;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        );
        let value = if let Some(index) = index {
            let bounds = &self.slider_bounds[index];
            let (local_x, local_y) =
                super::hit_test::paint_local_point(bounds.paint_transform, x, y);
            let next = if local_x.is_finite() && local_y.is_finite() {
                interaction.drag_move(local_x, local_y) as f32
            } else {
                f32::NAN
            };
            if next.is_finite() && (next - bounds.value).abs() > f32::EPSILON {
                let id = bounds.id;
                self.slider_bounds
                    .get_mut(index)
                    .expect("indexed bounds")
                    .value = next;
                if let Some(session) = self.slider_undo.get_mut(&id.0) {
                    session.update(next);
                }
                Some((id, next))
            } else {
                None
            }
        } else {
            None
        };
        set_active_knob(Some((identity, interaction)));
        value
    }

    /// Release the captured knob and commit the gesture's undo transaction.
    pub(crate) fn end_knob_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, mut interaction) = take_active_knob()?;
        interaction.drag_end();
        self.active_slider = None;
        self.slider_drag_origin = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get(index)?;
        if let Some(session) = self.slider_undo.get_mut(&bounds.id.0) {
            session.end();
        }
        Some((bounds.id, bounds.value))
    }

    /// Cancel a knob gesture, restoring the press-time value without an undo.
    pub(crate) fn cancel_knob_drag(&mut self) -> Option<(ViewId, f32)> {
        let (_, mut interaction) = take_active_knob()?;
        interaction.drag_end();
        let (identity, origin) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get_mut(index)?;
        bounds.value = origin;
        if let Some(session) = self.slider_undo.get_mut(&bounds.id.0) {
            session.cancel();
        }
        Some((bounds.id, origin))
    }

    /// Keyboard nudge through the rotary model. `fine_modifier` selects the
    /// declared fine step; a focused ordinary slider is left to the generic
    /// `adjust_focused_slider` math.
    pub(crate) fn adjust_focused_knob(
        &mut self,
        direction: f32,
        fine_modifier: bool,
    ) -> Option<(ViewId, f32)> {
        let identity = self.focused_slider.as_ref()?.clone();
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get(index)?;
        if bounds.disabled {
            return None;
        }
        let spec = knob_spec(&identity)?;
        if !spec_matches_bounds(&spec, bounds) {
            return None;
        }
        let key = if direction > 0.0 {
            KnobKey::Up
        } else if direction < 0.0 {
            KnobKey::Down
        } else {
            return None;
        };
        let mut interaction = KnobInteraction::new(spec, f64::from(bounds.value));
        let value = interaction.key(key, fine_modifier) as f32;
        if (value - bounds.value).abs() <= f32::EPSILON {
            return None;
        }
        let id = bounds.id;
        self.slider_bounds
            .get_mut(index)
            .expect("indexed bounds")
            .value = value;
        Some((id, value))
    }

    fn begin_knob_undo(&mut self, id: ViewId, value: f32) {
        let session = self
            .slider_undo
            .entry(id.0)
            .or_insert_with(|| crate::undo_coalesce::DragUndoSession::new(value, 64));
        if session.is_open() {
            session.cancel();
        }
        session.sync_current(value);
        let _ = session.begin("Knob drag");
    }
}

/// A registry hit only counts when its bounds still describe the same control;
/// a stale entry from a removed knob must never capture a later slider.
fn spec_matches_bounds(
    spec: &crate::widgets::knob_interaction::KnobSpec,
    bounds: &SliderBounds,
) -> bool {
    // Bounds cross an f32/f64 boundary, so use a relative tolerance: large
    // declared ranges lose absolute precision when stored in `SliderBounds`.
    let tolerance = 1e-6 * (1.0 + spec.min.abs().max(spec.max.abs()));
    (spec.min - f64::from(bounds.min)).abs() <= tolerance
        && (spec.max - f64::from(bounds.max)).abs() <= tolerance
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        view::NodePath,
        widgets::knob_interaction::{
            KnobSpec, clear_knob_state, knob_drag_active, register_knob_spec,
        },
    };

    fn renderer_with_knob() -> WidgetRenderer {
        clear_knob_state();
        let mut renderer = WidgetRenderer::default();
        let identity = NodePath::default();
        let mut spec = KnobSpec::new("Volume", 0.0, 100.0);
        spec.step = 5.0;
        spec.fine_step = 1.0;
        spec.default = 25.0;
        spec.drag_range_px = 180.0;
        register_knob_spec(&identity, spec);
        renderer.slider_bounds.push(SliderBounds {
            id: ViewId(7),
            identity: identity.clone(),
            value: 25.0,
            min: 0.0,
            max: 100.0,
            disabled: false,
            scrub: None,
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 80.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        renderer.focused_slider = Some(identity);
        renderer
    }

    #[test]
    fn knob_pointer_drag_goes_through_the_rotary_model() {
        let mut renderer = renderer_with_knob();
        let (id, value) = renderer
            .begin_slider_drag(40.0, 70.0)
            .expect("knob press is captured");
        assert_eq!((id.0, value), (7, 25.0));
        assert!(knob_drag_active());
        let (_, up) = renderer
            .update_slider_drag(40.0, 10.0)
            .expect("knob drag reports a change");
        assert!(up > 25.0, "upward travel must increase: {up}");
        // The generic slider fraction would have used horizontal 40px travel;
        // the rotary model uses the 60px vertical travel over 180px range.
        assert!((up - (25.0 + 60.0 / 180.0 * 100.0)).abs() < 0.01, "{up}");
        let (_, released) = renderer.end_slider_drag().expect("release");
        assert_eq!(released, up);
        assert!(!knob_drag_active());
    }

    #[test]
    fn knob_keyboard_uses_declared_step_instead_of_slider_fraction() {
        let mut renderer = renderer_with_knob();
        let (_, coarse) = renderer
            .adjust_focused_slider(1.0, false)
            .expect("focused knob accepts arrow keys");
        assert_eq!(coarse, 30.0, "declared step 5, not 1% of the range");
        let (_, fine) = renderer
            .adjust_focused_slider(1.0, true)
            .expect("focused knob accepts modifier keys");
        assert_eq!(fine, 31.0, "declared fine step 1");
        clear_knob_state();
    }

    #[test]
    fn non_knob_slider_keeps_the_generic_path() {
        let mut renderer = renderer_with_knob();
        clear_knob_state();
        assert!(renderer.adjust_focused_knob(1.0, false).is_none());
        assert!(renderer.begin_slider_drag(40.0, 40.0).is_some());
        renderer.end_slider_drag();
    }
}
