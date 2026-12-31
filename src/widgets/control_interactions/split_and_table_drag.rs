use super::*;

impl WidgetRenderer {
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
        let rtl = self.text_direction.is_rtl();
        let bounds = self.split_pane_bounds.get_mut(index)?;
        if !bounds.ratio.is_finite() {
            return None;
        }
        let step = if coarse { 0.1 } else { 0.01 };
        let sign = if bounds.axis == crate::view::StackAxis::Horizontal && rtl {
            -1.0
        } else {
            1.0
        };
        let ratio = (bounds.ratio + step * direction.signum() * sign).clamp(0.05, 0.95);
        if ratio == bounds.ratio {
            return None;
        }
        bounds.ratio = ratio;
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, ratio))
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
        let split_direction = self.text_direction;
        let target = split_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y, split_direction))?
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
        let rtl = self.text_direction.is_rtl();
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
        let fraction = (coordinate / span).clamp(0.0, 1.0);
        let ratio = if bounds.axis == crate::view::StackAxis::Horizontal && rtl {
            1.0 - fraction
        } else {
            fraction
        }
        .clamp(0.05, 0.95);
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
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, ratio))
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

    /// Takes the flick velocity computed at the most recent SplitPane release.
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
        let id = bounds.id;
        self.invalidate_paint_cache();
        Some((id, ratio))
    }

    /// Begins dragging the divider on the right edge of a fixed table header.
    /// Returns true when the press lands within a few logical pixels of a
    /// header track's right edge.
    pub fn begin_table_column_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.table_column_resize_bounds.iter().rev().find(|bounds| {
            let (rect_x, rect_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
            let edge = f64::from(self.logical_edge_x(
                bounds.x,
                bounds.width,
                crate::rtl_layout::LogicalEdge::End,
            ));
            (rect_x - edge).abs() <= 5.0
                && rect_y >= f64::from(bounds.y)
                && rect_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        }) else {
            return false;
        };
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        self.active_table_column_drag = Some((
            bounds.id,
            bounds.column,
            local_x,
            bounds.width,
            bounds.paint_transform,
        ));
        true
    }

    /// Reports a new width for the column being dragged. The width is clamped
    /// to a practical range but not rounded: hosts persist the raw value and
    /// may re-declare it on the next build.
    pub fn update_table_column_drag(&mut self, x: f64) -> Option<(ViewId, u32, f32)> {
        if !x.is_finite() {
            return None;
        }
        let (id, column, start_x, start_width, transform) =
            *self.active_table_column_drag.as_ref()?;
        let (local_x, _) = super::hit_test::paint_local_point(transform, x, 0.0);
        let delta = if self.text_direction.is_rtl() {
            start_x - local_x
        } else {
            local_x - start_x
        };
        let width = (f64::from(start_width) + delta).clamp(40.0, 2400.0) as f32;
        if (width - start_width).abs() < 0.5 {
            return None;
        }
        Some((id, column, width))
    }

    pub fn end_table_column_drag(&mut self) -> bool {
        self.active_table_column_drag.take().is_some()
    }
}
