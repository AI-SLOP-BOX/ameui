use super::*;

impl WidgetRenderer {
    /// Hold Shift for fine (0.1x) slider scrubbing (REQ-400).
    pub fn set_slider_fine_scrub(&mut self, fine: bool) {
        self.slider_fine_scrub = fine;
    }

    /// REQ-542: modifier state for the next compact DragValue press. Shift is
    /// shared with sliders; Alt arms the reset-to-default decision. Native
    /// window hosts should forward `KeyModifiers` here on pointer-down.
    pub fn set_drag_value_modifiers(&mut self, shift: bool, alt: bool) {
        self.slider_fine_scrub = shift;
        self.drag_value_state.alt = alt;
    }

    pub fn update_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        // A captured transform handle is decided by the stored marker state;
        // it reports no slider change and must not fall through to scrubbing.
        if self.active_transform_drag.is_some() {
            self.update_transform_drag(x, y);
            return None;
        }
        // REQ-578: captured knob gestures are decided by the rotary model.
        if self.knob_drag_active() {
            return self.update_knob_drag(x, y);
        }
        let identity = self.active_slider.as_ref()?;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self
            .slider_bounds
            .get_mut(index)
            .filter(|bounds| !bounds.disabled)?;
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        if !local_x.is_finite() {
            return None;
        }
        // REQ-542: compact boxes scrub relative to pointer-down: every 8px is
        // one step (Shift selects fine_step). All decisions live in the pure
        // helpers so a headless pin cannot drift from the native gesture.
        if let Some(spec) = bounds.scrub {
            let origin = self
                .slider_drag_origin
                .as_ref()
                .map_or(bounds.value, |(_, value)| *value);
            let value = crate::view::scrub_value(
                origin,
                (local_x - self.drag_value_state.start_x) as f32,
                crate::view::SCRUB_PX_PER_STEP,
                &spec,
                self.slider_fine_scrub,
                spec.min,
                spec.max,
            );
            self.drag_value_state.changed |= (value - origin).abs() > f32::EPSILON;
            if (value - bounds.value).abs() <= f32::EPSILON {
                return None;
            }
            let id = bounds.id;
            bounds.value = value;
            if let Some(session) = self.slider_undo.get_mut(&id.0) {
                session.update(value);
            }
            return Some((id, value));
        }
        // REQ-435: progress comes from gesture_scrub's 1:1 distance map rather
        // than a local ad-hoc fraction. `begin_slider_drag` anchored the scrub
        // at the track's left edge, so this is the pointer's absolute offset.
        let position = if self.text_direction.is_rtl() {
            f64::from(bounds.x + bounds.width) - 8.0 - local_x
        } else {
            local_x - f64::from(bounds.x) - 8.0
        };
        let fraction = self.slider_scrub.update(position, 0.0) as f32;
        let target = (f64::from(bounds.min)
            + (f64::from(bounds.max) - f64::from(bounds.min)) * f64::from(fraction))
            as f32;
        // REQ-400: Shift scales pointer scrub sensitivity to 0.1x, moving
        // one tenth of the way from the current value toward the target.
        let value = if self.slider_fine_scrub {
            bounds.value + (target - bounds.value) * 0.1
        } else {
            target
        };
        if !value.is_finite() {
            return None;
        }
        if (value - bounds.value).abs() <= f32::EPSILON * bounds.max.abs().max(1.0) {
            return None;
        }
        let id = bounds.id;
        bounds.value = value;
        // REQ-462: move the transaction's live value only; no undo entry yet.
        if let Some(session) = self.slider_undo.get_mut(&id.0) {
            session.update(value);
        }
        Some((id, value))
    }

    /// Ends the active slider drag and returns its `(ViewId, final value)` so
    /// the runtime can deliver one release/commit notification per gesture.
    /// Also fires on cancellation paths; the value is the slider's current one.
    pub fn end_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        if self.active_transform_drag.is_some() {
            self.end_transform_drag();
            return None;
        }
        if self.knob_drag_active() {
            return self.end_knob_drag();
        }
        let identity = self.active_slider.take()?;
        self.slider_drag_origin = None;
        self.drag_value_state.alt = false;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get(index)?;
        // REQ-542: a plain click (press + release with no scrub travel) on a
        // compact box opens its numeric text editor with the value selected.
        let compact_click =
            bounds.scrub.is_some() && !self.drag_value_state.alt && !self.drag_value_state.changed;
        // REQ-435: the release policy is shared with gesture_scrub. Sliders use
        // a 0.0 commit threshold, so every valid drag decides Commit — the same
        // unconditional commit the slider had before this wiring.
        let velocity = self.slider_scrub.velocity();
        let config = self.slider_scrub.config();
        let outcome = self.slider_scrub.release();
        let decision = crate::gesture_scrub::decide(outcome.progress, velocity, config);
        // REQ-462: commit all the samples above as a single undo step.
        if decision.commits()
            && let Some(session) = self.slider_undo.get_mut(&bounds.id.0)
        {
            session.end();
        }
        let id = bounds.id;
        let value = bounds.value;
        if compact_click {
            self.focus_compact_drag_value(&identity);
        }
        Some((id, value))
    }

    pub fn cancel_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        if self.active_transform_drag.is_some() {
            self.cancel_transform_drag();
            return None;
        }
        if self.knob_drag_active() {
            return self.cancel_knob_drag();
        }
        let (identity, value) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get_mut(index)?;
        bounds.value = value;
        // REQ-462: a cancelled gesture leaves no undo entry and keeps the old value.
        if let Some(session) = self.slider_undo.get_mut(&bounds.id.0) {
            session.cancel();
        }
        Some((bounds.id, value))
    }

    pub fn font_picker_families_list(&mut self) -> Vec<String> {
        crate::widgets::font_picker_families(&mut self.parley_font_cx)
    }

    pub fn adjust_focused_stepper(&mut self, delta: i32) -> Option<(ViewId, f32)> {
        let focused = self.focused_button.as_ref()?;
        let target_id = self
            .focus_order
            .iter()
            .find(|t| &t.identity == focused)
            .map(|t| t.id)?;
        let bounds = self
            .stepper_bounds
            .iter()
            .find(|b| b.id == target_id && !b.disabled)?;
        if !bounds.value.is_finite()
            || !bounds.step.is_finite()
            || !bounds.min.is_finite()
            || !bounds.max.is_finite()
        {
            return None;
        }
        let (lo, hi) = (bounds.min.min(bounds.max), bounds.min.max(bounds.max));
        let next = (bounds.value + delta as f32 * bounds.step).clamp(lo, hi);
        if (next - bounds.value).abs() <= f32::EPSILON {
            return None;
        }
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, next))
    }

    pub fn adjust_focused_font_picker(&mut self, delta: i32) -> Option<(ViewId, String)> {
        let focused = self.focused_button.as_ref()?;
        let bounds = self
            .font_picker_bounds
            .iter_mut()
            .find(|b| &b.identity == focused)?;
        if bounds.families.is_empty() {
            return None;
        }
        let current = bounds
            .families
            .iter()
            .position(|f| f == &bounds.selected)
            .unwrap_or(0);
        let max_idx = bounds.families.len() - 1;
        let next = (current as i64 + i64::from(delta)).clamp(0, max_idx as i64) as usize;
        if next == current && !bounds.selected.is_empty() {
            return None;
        }
        let id = bounds.id;
        let family = bounds.families[next].clone();
        bounds.selected = family.clone();
        self.invalidate_paint_cache();
        Some((id, family))
    }

    pub fn select_focused_gradient_stop(&mut self, delta: i32) -> bool {
        let Some(focused) = self.focused_button.as_ref() else {
            return false;
        };
        let Some(bounds) = self
            .gradient_picker_bounds
            .iter()
            .find(|b| &b.identity == focused)
        else {
            return false;
        };
        if bounds.stops.is_empty() {
            return false;
        }
        let cur = self
            .gradient_selected_stop
            .get(focused)
            .copied()
            .unwrap_or(0)
            .min(bounds.stops.len() - 1);
        let next = (cur as i64 + i64::from(delta)).rem_euclid(bounds.stops.len() as i64) as usize;
        self.gradient_selected_stop.insert(focused.clone(), next);
        true
    }

    pub fn adjust_focused_gradient_picker(
        &mut self,
        delta: i32,
        fine: bool,
    ) -> Option<(ViewId, String)> {
        let focused = self.focused_button.clone()?;
        let id = self
            .gradient_picker_bounds
            .iter()
            .find(|b| b.identity == focused)?
            .id;
        self.adjust_gradient_picker_at(id, delta, fine)
    }

    /// Adjusts one gradient picker selected stop by `delta` steps, found by
    /// its node id. Shared by keyboard nudges and accessibility increments.
    pub fn adjust_gradient_picker_at(
        &mut self,
        target_id: ViewId,
        delta: i32,
        fine: bool,
    ) -> Option<(ViewId, String)> {
        let index = self
            .gradient_picker_bounds
            .iter()
            .position(|b| b.id == target_id)?;
        let identity = self.gradient_picker_bounds[index].identity.clone();
        let idx = self
            .gradient_selected_stop
            .get(&identity)
            .copied()
            .unwrap_or(0);
        let (id, css, new_index) = {
            let bounds = self.gradient_picker_bounds.get_mut(index)?;
            if bounds.stops.is_empty() {
                return None;
            }
            let idx = idx.min(bounds.stops.len() - 1);
            let step = if fine { 1.0 } else { 5.0 };
            bounds.stops[idx].position =
                (bounds.stops[idx].position + delta as f32 * step).clamp(0.0, 100.0);
            // Keep the same sorted stop order as pointer dragging so moving a
            // stop past a neighbor emits a monotonic CSS gradient and the
            // keyboard selection follows the stop it moved.
            let mut indexed: Vec<(usize, crate::view::GradientStop)> =
                bounds.stops.iter().cloned().enumerate().collect();
            indexed.sort_by(|(_, a), (_, b)| a.position.total_cmp(&b.position));
            let new_index = indexed
                .iter()
                .position(|(original, _)| *original == idx)
                .unwrap_or(idx);
            bounds.stops = indexed.into_iter().map(|(_, stop)| stop).collect();
            (
                bounds.id,
                crate::view::format_gradient_css(bounds.angle, &bounds.stops),
                new_index,
            )
        };
        self.gradient_selected_stop.insert(identity, new_index);
        self.invalidate_paint_cache();
        Some((id, css))
    }

    pub fn select_focused_curve_point(&mut self, delta: i32) -> bool {
        let Some(focused) = self.focused_button.as_ref() else {
            return false;
        };
        let Some(bounds) = self
            .curve_editor_bounds
            .iter()
            .find(|b| &b.identity == focused)
        else {
            return false;
        };
        if bounds.points.is_empty() {
            return false;
        }
        let cur = self
            .curve_selected_point
            .get(focused)
            .copied()
            .unwrap_or(0)
            .min(bounds.points.len() - 1);
        let next = (cur as i64 + i64::from(delta)).rem_euclid(bounds.points.len() as i64) as usize;
        self.curve_selected_point.insert(focused.clone(), next);
        true
    }

    pub fn adjust_focused_curve_editor(
        &mut self,
        dx: i32,
        dy: i32,
        fine: bool,
    ) -> Option<(ViewId, String)> {
        let focused = self.focused_button.clone()?;
        let id = self
            .curve_editor_bounds
            .iter()
            .find(|b| b.identity == focused)?
            .id;
        self.adjust_curve_editor_at(id, dx, dy, fine)
    }

    /// Adjusts one curve editor's selected point, found by its node id.
    /// Shared by keyboard nudges and accessibility increments.
    pub fn adjust_curve_editor_at(
        &mut self,
        target_id: ViewId,
        dx: i32,
        dy: i32,
        fine: bool,
    ) -> Option<(ViewId, String)> {
        let index = self
            .curve_editor_bounds
            .iter()
            .position(|b| b.id == target_id)?;
        let identity = self.curve_editor_bounds[index].identity.clone();
        let idx = self
            .curve_selected_point
            .get(&identity)
            .copied()
            .unwrap_or(0);
        let bounds = self.curve_editor_bounds.get_mut(index)?;
        if bounds.points.is_empty() {
            return None;
        }
        let last = bounds.points.len() - 1;
        let idx = idx.min(last);
        let step = if fine { 0.01 } else { 0.05 };
        let current_x = bounds.points[idx].x;
        // Endpoints pin to the domain edges; interior points stay between
        // their neighbors so keyboard edits match pointer dragging and
        // round-trip through `parse_curve_json`.
        if idx > 0 && idx < last {
            let min_x = bounds.points[idx - 1].x + 0.005;
            let max_x = bounds.points[idx + 1].x - 0.005;
            if min_x <= max_x {
                bounds.points[idx].x = (current_x + dx as f32 * step).clamp(min_x, max_x);
            }
        }
        bounds.points[idx].y = (bounds.points[idx].y - dy as f32 * step).clamp(0.0, 1.0);
        let json = crate::view::format_curve_json(&bounds.points);
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, json))
    }
}

#[cfg(test)]
mod control_regression_tests {
    use super::*;
    use crate::view::{NodePath, ViewId};

    #[test]
    fn click_date_picker_rejects_clicks_below_grid_and_drag_value_uses_local_start_x() {
        let mut renderer = WidgetRenderer::new();
        let state_context = crate::state::StateContext::default();
        let mut store = state_context.view_state_store();
        let dp_tree = crate::view::View::DatePicker(crate::view::DatePickerView::new("2026-12-06"))
            .build()
            .unwrap()
            .tree;
        let mut scene = vello::Scene::new();
        renderer
            .draw(
                &mut scene,
                &dp_tree,
                crate::app::Viewport {
                    width: 320,
                    height: 320,
                },
                &mut store,
                &crate::theme::Theme::light(),
                1.0,
            )
            .unwrap();
        let dp = renderer
            .date_picker_bounds
            .first()
            .expect("date picker bounds");
        let below_y = f64::from(dp.grid_y + 22.0 + 6.0 * 30.0 + 10.0);
        let inside_x = f64::from(dp.origin_x + 10.0);
        assert!(matches!(
            renderer.click_date_picker(inside_x, below_y),
            DatePickOutcome::Missed
        ));

        let dv_id = NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(1)],
        };
        renderer.slider_bounds.push(SliderBounds {
            id: ViewId(2),
            identity: dv_id,
            x: 10.0,
            y: 10.0,
            width: 80.0,
            height: 24.0,
            value: 50.0,
            min: 0.0,
            max: 100.0,
            disabled: false,
            scrub: Some(crate::view::DragValueScrub {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                fine_step: Some(0.1),
                default_value: Some(50.0),
                precision: Some(1),
            }),
            paint_transform: vello::kurbo::Affine::translate((100.0, 20.0)),
            clips: Vec::new(),
        });
        // Press at window x=120 -> local_x=20; drag to x=120 -> delta=0 -> no jump!
        assert!(renderer.begin_slider_drag(120.0, 35.0).is_some());
        assert!(renderer.update_slider_drag(120.0, 35.0).is_none());
    }

    #[test]
    fn curve_editor_keyboard_pins_endpoints_and_handles_extreme_deltas() {
        let mut renderer = WidgetRenderer::new();
        let curve_id = NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(10)],
        };
        renderer.focused_button = Some(curve_id.clone());
        renderer.curve_editor_bounds.push(CurveEditorBounds {
            id: ViewId(10),
            identity: curve_id.clone(),
            points: vec![
                crate::view::CurvePoint::new(0.0, 0.0),
                crate::view::CurvePoint::new(0.5, 0.5),
                crate::view::CurvePoint::new(1.0, 1.0),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 160.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

        // Extreme delta must not overflow.
        assert!(renderer.select_focused_curve_point(i32::MAX));
        assert!(renderer.select_focused_curve_point(i32::MIN));

        // Left endpoint x stays pinned at 0.0 and output stays parseable.
        renderer.curve_selected_point.insert(curve_id.clone(), 0);
        let (_, json) = renderer
            .adjust_focused_curve_editor(5, -2, false)
            .expect("left endpoint edit");
        let parsed = crate::view::parse_curve_json(&json).expect("curve remains valid");
        assert_eq!(parsed[0].x, 0.0);
        assert!(parsed[0].y > 0.0);

        // Right endpoint x stays pinned at 1.0.
        renderer.curve_selected_point.insert(curve_id.clone(), 2);
        let (_, json) = renderer
            .adjust_focused_curve_editor(-5, 2, false)
            .expect("right endpoint edit");
        let parsed = crate::view::parse_curve_json(&json).expect("curve remains valid");
        assert_eq!(parsed[2].x, 1.0);
        assert!(parsed[2].y < 1.0);

        // Interior point stays strictly between neighbors.
        renderer.curve_selected_point.insert(curve_id, 1);
        let (_, json) = renderer
            .adjust_focused_curve_editor(100, 0, false)
            .expect("interior point edit");
        let parsed = crate::view::parse_curve_json(&json).expect("curve remains valid");
        assert!(parsed[1].x > parsed[0].x && parsed[1].x < parsed[2].x);
    }

    #[test]
    fn font_picker_and_gradient_stop_handle_extreme_deltas() {
        let mut renderer = WidgetRenderer::new();
        let fp_id = NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(11)],
        };
        renderer.focused_button = Some(fp_id.clone());
        renderer.font_picker_bounds.push(FontPickerBounds {
            id: ViewId(11),
            identity: fp_id,
            selected: "A".to_owned(),
            families: vec!["A".to_owned(), "B".to_owned(), "C".to_owned()],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        assert_eq!(
            renderer.adjust_focused_font_picker(i32::MAX),
            Some((ViewId(11), "C".to_owned()))
        );
        assert_eq!(
            renderer.adjust_focused_font_picker(i32::MIN),
            Some((ViewId(11), "A".to_owned()))
        );

        let gp_id = NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(12)],
        };
        renderer.focused_button = Some(gp_id);
        renderer.gradient_picker_bounds.push(GradientPickerBounds {
            id: ViewId(12),
            identity: renderer.focused_button.clone().unwrap(),
            angle: 90,
            stops: vec![
                crate::view::GradientStop::new(0.0, "#000000"),
                crate::view::GradientStop::new(100.0, "#ffffff"),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 56.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        assert!(renderer.select_focused_gradient_stop(i32::MAX));
        assert!(renderer.select_focused_gradient_stop(i32::MIN));
    }

    #[test]
    fn gradient_keyboard_stop_edits_keep_order_and_selection() {
        let mut renderer = WidgetRenderer::new();
        let gp_id = NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(21)],
        };
        renderer.focused_button = Some(gp_id.clone());
        renderer.gradient_selected_stop.insert(gp_id.clone(), 1);
        renderer.gradient_picker_bounds.push(GradientPickerBounds {
            id: ViewId(21),
            identity: gp_id.clone(),
            angle: 90,
            stops: vec![
                crate::view::GradientStop::new(0.0, "#111111"),
                crate::view::GradientStop::new(25.0, "#222222"),
                crate::view::GradientStop::new(50.0, "#333333"),
                crate::view::GradientStop::new(100.0, "#444444"),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 56.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

        // Moving the selected stop past its neighbor keeps the list sorted
        // and re-points the keyboard selection at the moved stop.
        let (_, css) = renderer
            .adjust_focused_gradient_picker(10, false)
            .expect("gradient edit");
        let positions: Vec<f32> = renderer.gradient_picker_bounds[0]
            .stops
            .iter()
            .map(|stop| stop.position)
            .collect();
        assert_eq!(positions, vec![0.0, 50.0, 75.0, 100.0]);
        assert_eq!(
            renderer.gradient_selected_stop.get(&gp_id).copied(),
            Some(2)
        );
        assert_eq!(
            css,
            crate::view::format_gradient_css(90, &renderer.gradient_picker_bounds[0].stops)
        );

        // The next nudge moves the same stop (now at index 2), not the
        // neighbor it swapped with.
        let (_, css) = renderer
            .adjust_focused_gradient_picker(1, false)
            .expect("gradient edit");
        assert!(css.contains("80%"), "expected 80% stop, got {css}");
        let positions: Vec<f32> = renderer.gradient_picker_bounds[0]
            .stops
            .iter()
            .map(|stop| stop.position)
            .collect();
        assert_eq!(positions, vec![0.0, 50.0, 80.0, 100.0]);
    }
}
