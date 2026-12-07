use super::*;

impl WidgetRenderer {
    pub fn click_date_picker(&mut self, x: f64, y: f64) -> DatePickOutcome {
        let indices: Vec<usize> = if self
            .date_picker_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.date_picker_bounds.len()).collect()
        } else {
            self.date_picker_hit_index
                .candidates(
                    self.date_picker_bounds.len(),
                    |index| {
                        let bounds = &self.date_picker_bounds[index];
                        [
                            bounds.origin_x,
                            bounds.header_y,
                            7.0 * bounds.cell,
                            24.0 + 6.0 * 30.0,
                        ]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = indices.into_iter().rev().find(|index| {
            self.date_picker_bounds.get(*index).is_some_and(|bounds| {
                let (local_x, local_y) =
                    super::hit_test::paint_local_point(bounds.paint_transform, x, y);
                local_x >= f64::from(bounds.origin_x)
                    && local_y >= f64::from(bounds.header_y)
                    && local_x < f64::from(bounds.origin_x + 7.0 * bounds.cell)
                    && local_y < f64::from(bounds.grid_y + 22.0 + 6.0 * 30.0)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
        });
        let Some(target_index) = target_index else {
            return DatePickOutcome::Missed;
        };
        let Some(bounds) = self.date_picker_bounds.get(target_index).cloned() else {
            return DatePickOutcome::Missed;
        };
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let in_header = local_y < f64::from(bounds.header_y + bounds.header_height);
        if in_header {
            let direction = if local_x < f64::from(bounds.origin_x + 24.0) {
                -1
            } else if local_x >= f64::from(bounds.origin_x + 7.0 * bounds.cell - 24.0) {
                1
            } else {
                return DatePickOutcome::Repaint;
            };
            return DatePickOutcome::Navigate {
                identity: bounds.identity.clone(),
                direction,
            };
        }
        if local_y < f64::from(bounds.grid_y + 22.0) {
            return DatePickOutcome::Repaint;
        }
        let column = ((local_x - f64::from(bounds.origin_x)) / f64::from(bounds.cell)).floor();
        let row = ((local_y - f64::from(bounds.grid_y + 22.0)) / 30.0).floor();
        if column < 0.0 || column >= 7.0 || row < 0.0 || row >= 6.0 {
            return DatePickOutcome::Repaint;
        }
        let slot = row as u32 * 7 + column as u32;
        if slot < bounds.first_weekday {
            return DatePickOutcome::Repaint;
        }
        let day = slot - bounds.first_weekday + 1;
        if day > bounds.days {
            return DatePickOutcome::Repaint;
        }
        let displayed = bounds.displayed.get();
        DatePickOutcome::Picked {
            id: bounds.id,
            date: crate::view::iso_date(displayed.year, displayed.month, day),
        }
    }

    pub fn begin_color_picker_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let indices: Vec<usize> = if self
            .color_picker_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.color_picker_bounds.len()).collect()
        } else {
            self.color_picker_hit_index
                .candidates(
                    self.color_picker_bounds.len(),
                    |index| {
                        let bounds = &self.color_picker_bounds[index];
                        [
                            bounds.area_x,
                            bounds.area_y,
                            bounds.area_width,
                            bounds.area_height,
                        ]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = indices.into_iter().rev().find(|index| {
            self.color_picker_bounds.get(*index).is_some_and(|bounds| {
                let (local_x, local_y) =
                    super::hit_test::paint_local_point(bounds.paint_transform, x, y);
                local_x >= f64::from(bounds.area_x)
                    && local_y >= f64::from(bounds.area_y)
                    && local_x < f64::from(bounds.area_x + bounds.area_width)
                    && local_y < f64::from(bounds.hue_y + 20.0)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
        })?;
        let bounds = self.color_picker_bounds.get(target_index)?.clone();
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let _ = local_x;
        let region = if local_y < f64::from(bounds.hue_y) {
            ColorPickerRegion::SaturationValue
        } else {
            ColorPickerRegion::Hue
        };
        self.active_color_picker = Some((bounds.identity.clone(), region));
        self.color_picker_value_at(&bounds, region, x, y)
    }

    /// Updates the captured color picker drag; keeps tracking after the
    /// pointer leaves the bounds, like sliders do.
    pub fn update_color_picker_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let (identity, region) = self.active_color_picker.as_ref()?.clone();
        let index = self.color_picker_identity_index.index_of(
            self.color_picker_bounds.len(),
            |index| self.color_picker_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.color_picker_bounds.get(index)?.clone();
        self.color_picker_value_at(&bounds, region, x, y)
    }

    pub fn active_color_picker(&mut self) -> Option<(ViewId, String)> {
        let (identity, _region) = self.active_color_picker.as_ref()?;
        let index = self.color_picker_identity_index.last_index_of(
            self.color_picker_bounds.len(),
            |index| self.color_picker_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.color_picker_bounds.get(index)?;
        Some((bounds.id, bounds.color.clone()))
    }

    /// Ends the drag, returning the final `(id, color)` when it changed.
    pub fn end_color_picker_drag(&mut self, x: f64, y: f64) -> (bool, ViewId, String) {
        let (changed, id, color) = match self.update_color_picker_drag(x, y) {
            Some((id, color)) => (true, id, color),
            None => match self.active_color_picker() {
                Some((id, color)) => (false, id, color),
                None => (false, ViewId(u64::MAX), String::new()),
            },
        };
        self.active_color_picker = None;
        (changed, id, color)
    }

    pub(crate) fn color_picker_value_at(
        &self,
        bounds: &ColorPickerBounds,
        region: ColorPickerRegion,
        x: f64,
        y: f64,
    ) -> Option<(ViewId, String)> {
        let mut rgb = crate::view::hex_to_rgb(&bounds.color)?;
        let (hue, saturation, value) = render::rgb_to_hsv(rgb);
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        if !local_x.is_finite() || !local_y.is_finite() {
            return None;
        }
        match region {
            ColorPickerRegion::SaturationValue => {
                let saturation =
                    ((local_x as f32 - bounds.area_x) / bounds.area_width.max(1.0)).clamp(0.0, 1.0);
                let picked_value = 1.0
                    - ((local_y as f32 - bounds.area_y) / bounds.area_height.max(1.0))
                        .clamp(0.0, 1.0);
                rgb = render::hsv_to_rgb(hue, saturation, picked_value);
            }
            ColorPickerRegion::Hue => {
                let hue = ((local_x as f32 - bounds.hue_x) / bounds.hue_width.max(1.0))
                    .clamp(0.0, 1.0)
                    * 360.0;
                rgb = render::hsv_to_rgb(hue, saturation, value);
            }
        }
        Some((bounds.id, crate::view::rgb_to_hex(rgb)))
    }

    pub(crate) fn adjust_focused_color_picker(
        &mut self,
        dx: i32,
        dy: i32,
        shift: bool,
    ) -> Option<(ViewId, String)> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .color_picker_bounds
            .iter()
            .find(|b| &b.identity == identity)?;
        let rgb = crate::view::hex_to_rgb(&bounds.color)?;
        let (mut hue, mut sat, mut val) = render::rgb_to_hsv(rgb);
        let step = if shift { 0.02 } else { 0.06 };
        if shift && dx != 0 {
            hue = (hue + dx as f32 * 10.0).rem_euclid(360.0);
        } else {
            sat = (sat + dx as f32 * step).clamp(0.0, 1.0);
            val = (val - dy as f32 * step).clamp(0.0, 1.0);
        }
        let next_rgb = render::hsv_to_rgb(hue, sat, val);
        Some((bounds.id, crate::view::rgb_to_hex(next_rgb)))
    }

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
        if crate::widgets::knob_interaction::knob_drag_active() {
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
        let position = local_x - f64::from(bounds.x) - 8.0;
        let fraction = self.slider_scrub.update(position, 0.0) as f32;
        let target = (f64::from(bounds.min)
            + (f64::from(bounds.max) - f64::from(bounds.min)) * f64::from(fraction)) as f32;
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

    pub fn adjust_focused_split_pane(
        &mut self,
        direction: f32,
        coarse: bool,
    ) -> Option<(ViewId, f32)> {
        let identity = self.focused_split_pane.as_ref()?;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            identity,
        )?;
        if !direction.is_finite() {
            return None;
        }
        let bounds = self.split_pane_bounds.get_mut(index)?;
        if !bounds.ratio.is_finite() {
            return None;
        }
        let step = if coarse { 0.1 } else { 0.01 };
        let ratio = (bounds.ratio + step * direction.signum()).clamp(0.05, 0.95);
        if ratio == bounds.ratio {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    /// Ends the active slider drag and returns its `(ViewId, final value)` so
    /// the runtime can deliver one release/commit notification per gesture.
    /// Also fires on cancellation paths; the value is the slider's current one.
    pub fn end_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        if self.active_transform_drag.is_some() {
            self.end_transform_drag();
            return None;
        }
        if crate::widgets::knob_interaction::knob_drag_active() {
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
        if crate::widgets::knob_interaction::knob_drag_active() {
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

    /// Compute flick velocity (ratio per second) from the trailing drag
    /// samples. Returns None when fewer than two samples within the window.
    pub(crate) fn split_pane_flick_velocity_now(&self) -> Option<f32> {
        let window = std::time::Duration::from_millis(150);
        let now = Instant::now();
        let recent: Vec<(Instant, f32)> = self
            .split_pane_flick_samples
            .iter()
            .copied()
            .filter(|(stamp, _)| now.saturating_duration_since(*stamp) <= window)
            .collect();
        if recent.len() < 2 {
            return None;
        }
        let first = recent.first()?;
        let last = recent.last()?;
        let dt = last.0.saturating_duration_since(first.0).as_secs_f32();
        if dt <= 1e-3 {
            return None;
        }
        Some((last.1 - first.1) / dt)
    }

    pub fn begin_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        self.split_pane_flick_samples.clear();
        self.split_pane_flick_velocity = None;
        let split_indices: Vec<usize> = if self
            .split_pane_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.split_pane_bounds.len()).collect()
        } else {
            self.split_pane_hit_index
                .candidates(
                    self.split_pane_bounds.len(),
                    |index| {
                        let bounds = &self.split_pane_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target = split_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y))?
            .clone();
        self.active_split_pane = Some(target.identity.clone());
        self.split_pane_drag_origin = Some((target.identity, target.ratio));
        let now = Instant::now();
        self.split_pane_flick_samples.push((now, target.ratio));
        let upd = self.update_split_pane_drag(x, y);
        upd.map(|(id, ratio)| {
            self.split_pane_flick_samples.push((Instant::now(), ratio));
            (id, ratio)
        })
    }

    pub fn update_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_split_pane.as_ref()?;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
        let span = if bounds.axis == crate::view::StackAxis::Horizontal {
            bounds.width
        } else {
            bounds.height
        };
        if !span.is_finite() || span <= 0.0 {
            return None;
        }
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        if !local_x.is_finite() || !local_y.is_finite() {
            return None;
        }
        let coordinate = if bounds.axis == crate::view::StackAxis::Horizontal {
            local_x as f32 - bounds.x
        } else {
            local_y as f32 - bounds.y
        };
        let ratio = (coordinate / span).clamp(0.05, 0.95);
        self.split_pane_flick_samples.push((Instant::now(), ratio));
        // Keep only the trailing 200 ms of samples. If every sample is older,
        // drop them all so a stale flick never leaks into the next drag.
        let window = std::time::Duration::from_millis(200);
        let cutoff = Instant::now().checked_sub(window);
        let keep = self
            .split_pane_flick_samples
            .iter()
            .position(|(stamp, _)| cutoff.is_some_and(|cutoff| *stamp >= cutoff));
        match keep {
            Some(index) => {
                self.split_pane_flick_samples.drain(..index);
            }
            None => self.split_pane_flick_samples.clear(),
        }
        if (ratio - bounds.ratio).abs() < 0.0005 {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn end_split_pane_drag(&mut self) -> bool {
        let active = self.active_split_pane.take().is_some();
        self.split_pane_drag_origin = None;
        self.split_pane_flick_velocity = self.split_pane_flick_velocity_now();
        active
    }

    /// Test hook: push a sample directly for deterministic flick velocity assertions.
    #[cfg(test)]
    pub(crate) fn split_pane_push_flick_sample(
        &mut self,
        time: crate::wasm_time::Instant,
        ratio: f32,
    ) {
        self.split_pane_flick_samples.push((time, ratio));
    }

    /// Takes the flick velocity computed at the most recent SplitPane release.    /// Takes the flick velocity computed at the most recent SplitPane release.
    /// `WidgetRenderer::sample_split_pane_ratio` consumes this automatically;
    /// hosts that want the raw value for their own spring can read it once.
    pub fn take_split_pane_flick_velocity(&mut self) -> Option<f32> {
        self.split_pane_flick_velocity.take()
    }

    pub fn cancel_split_pane_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, ratio) = self.split_pane_drag_origin.take()?;
        self.active_split_pane = None;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    /// Begins dragging the divider on the right edge of a fixed table header.
    /// Returns true when the press lands within a few logical pixels of a
    /// header track's right edge.
    pub fn begin_table_column_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.table_column_resize_bounds.iter().rev().find(|bounds| {
            let (rect_x, rect_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
            let edge = f64::from(bounds.x + bounds.width);
            (rect_x - edge).abs() <= 5.0
                && rect_y >= f64::from(bounds.y)
                && rect_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        }) else {
            return false;
        };
        self.active_table_column_drag = Some((bounds.id, bounds.column, x, bounds.width));
        true
    }

    /// Reports a new width for the column being dragged. The width is clamped
    /// to a practical range but not rounded: hosts persist the raw value and
    /// may re-declare it on the next build.
    pub fn update_table_column_drag(&mut self, x: f64) -> Option<(ViewId, u32, f32)> {
        if !x.is_finite() {
            return None;
        }
        let (id, column, start_x, start_width) = *self.active_table_column_drag.as_ref()?;
        let width = (f64::from(start_width) + x - start_x).clamp(40.0, 2400.0) as f32;
        if (width - start_width).abs() < 0.5 {
            return None;
        }
        Some((id, column, width))
    }

    pub fn end_table_column_drag(&mut self) -> bool {
        self.active_table_column_drag.take().is_some()
    }

    pub fn font_picker_families_list(&self) -> Vec<String> {
        crate::widgets::font_picker_families(&self.font_system)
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
        let len = bounds.families.len() as i32;
        let next = (current as i32 + delta).clamp(0, len - 1) as usize;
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
        let Some(bounds) = self.gradient_picker_bounds.iter().find(|b| &b.identity == focused) else {
            return false;
        };
        if bounds.stops.is_empty() {
            return false;
        }
        let cur = self.gradient_selected_stop.get(focused).copied().unwrap_or(0).min(bounds.stops.len() - 1);
        let next = (cur as i32 + delta).rem_euclid(bounds.stops.len() as i32) as usize;
        self.gradient_selected_stop.insert(focused.clone(), next);
        true
    }

    pub fn adjust_focused_gradient_picker(&mut self, delta: i32, fine: bool) -> Option<(ViewId, String)> {
        let focused = self.focused_button.clone()?;
        let idx = self.gradient_selected_stop.get(&focused).copied().unwrap_or(0);
        let bounds = self
            .gradient_picker_bounds
            .iter_mut()
            .find(|b| b.identity == focused)?;
        if bounds.stops.is_empty() {
            return None;
        }
        let idx = idx.min(bounds.stops.len() - 1);
        let step = if fine { 1.0 } else { 5.0 };
        bounds.stops[idx].position = (bounds.stops[idx].position + delta as f32 * step).clamp(0.0, 100.0);
        let css = crate::view::format_gradient_css(bounds.angle, &bounds.stops);
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, css))
    }

    pub fn select_focused_curve_point(&mut self, delta: i32) -> bool {
        let Some(focused) = self.focused_button.as_ref() else {
            return false;
        };
        let Some(bounds) = self.curve_editor_bounds.iter().find(|b| &b.identity == focused) else {
            return false;
        };
        if bounds.points.is_empty() {
            return false;
        }
        let cur = self.curve_selected_point.get(focused).copied().unwrap_or(0).min(bounds.points.len() - 1);
        let next = (cur as i32 + delta).rem_euclid(bounds.points.len() as i32) as usize;
        self.curve_selected_point.insert(focused.clone(), next);
        true
    }

    pub fn adjust_focused_curve_editor(&mut self, dx: i32, dy: i32, fine: bool) -> Option<(ViewId, String)> {
        let focused = self.focused_button.clone()?;
        let idx = self.curve_selected_point.get(&focused).copied().unwrap_or(0);
        let bounds = self
            .curve_editor_bounds
            .iter_mut()
            .find(|b| b.identity == focused)?;
        if bounds.points.is_empty() {
            return None;
        }
        let idx = idx.min(bounds.points.len() - 1);
        let step = if fine { 0.01 } else { 0.05 };
        bounds.points[idx].x = (bounds.points[idx].x + dx as f32 * step).clamp(0.0, 1.0);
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
            .draw(&mut scene, &dp_tree, crate::app::Viewport { width: 320, height: 320 }, &mut store, &crate::theme::Theme::light(), 1.0)
            .unwrap();
        let dp = renderer.date_picker_bounds.first().expect("date picker bounds");
        let below_y = f64::from(dp.grid_y + 22.0 + 6.0 * 30.0 + 10.0);
        let inside_x = f64::from(dp.origin_x + 10.0);
        assert!(matches!(
            renderer.click_date_picker(inside_x, below_y),
            DatePickOutcome::Missed
        ));

        let dv_id = NodePath { segments: vec![crate::view::NodePathSegment::Slot(1)] };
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
}
