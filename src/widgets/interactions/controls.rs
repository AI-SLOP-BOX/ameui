use super::*;

impl WidgetRenderer {
    /// Returns the active control that owns mouse motion and release events.
    /// While this is set, pointer movement must not retarget hover or other
    /// controls beneath the captured interaction.
    pub(crate) fn widget_pointer_capture(&self) -> Option<WidgetPointerCapture> {
        if self.active_slider.is_some() {
            Some(WidgetPointerCapture::Slider)
        } else if self.split_pane_drag_origin.is_some() {
            Some(WidgetPointerCapture::SplitPane)
        } else if self.active_scroll_thumb.is_some() {
            Some(WidgetPointerCapture::Scrollbar)
        } else if self.active_table_column_drag.is_some() {
            Some(WidgetPointerCapture::TableColumn)
        } else {
            None
        }
    }

    pub(crate) fn begin_table_column_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.table_column_resize_bounds.iter().rev().find(|bounds| {
            let edge = f64::from(bounds.x + bounds.width);
            (x - edge).abs() <= 5.0
                && y >= f64::from(bounds.y)
                && y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        }) else {
            return false;
        };
        self.active_table_column_drag =
            Some((bounds.table.clone(), bounds.column, x, bounds.width));
        // Seed from the measured track, so pressing a divider without moving
        // the pointer never changes a deliberately narrow initial column.
        self.table_column_widths
            .entry(bounds.table.clone())
            .or_default()
            .insert(bounds.column, bounds.width);
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn update_table_column_drag(&mut self, x: f64) {
        let Some((table, column, start_x, start_width)) = &self.active_table_column_drag else {
            return;
        };
        // Keep the divider grabbable and prevent a drag from creating an
        // effectively invisible or impractically oversized table column.
        let width = (f64::from(*start_width) + x - *start_x).clamp(40.0, 2400.0) as f32;
        self.table_column_widths
            .entry(table.clone())
            .or_default()
            .insert(*column, width);
        self.invalidate_paint_cache();
    }

    pub(crate) fn end_table_column_drag(&mut self) {
        self.active_table_column_drag = None;
    }

    /// Begins dragging the topmost enabled slider under the pointer.
    pub fn begin_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target = self
            .slider_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains_slider(bounds, x, y))?
            .clone();
        self.active_slider = Some(target.identity.clone());
        self.slider_drag_origin = Some((target.identity, target.value));
        self.update_slider_drag(x, y)
    }

    /// Updates the captured slider even after the pointer leaves its bounds.
    pub fn update_slider_drag(&mut self, x: f64, _y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_slider.as_ref()?;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
        let fraction = SliderTrackGeometry::new(bounds.x, bounds.width).fraction_at(x)?;
        let value = crate::view::snap_slider_value(
            bounds.min + (bounds.max - bounds.min) * fraction,
            bounds.min,
            bounds.max,
            bounds.step,
        );
        if (value - bounds.value).abs() <= f32::EPSILON * bounds.max.abs().max(1.0) {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }

    /// Adjust the enabled slider under the pointer by wheel steps. The native
    /// wheel delta is normalized to the same 36px unit used by line scrolling;
    /// pixel wheels therefore retain their finer-grained adjustment.
    pub(crate) fn adjust_slider_with_wheel(
        &mut self,
        x: f64,
        y: f64,
        delta_y: f64,
    ) -> Option<(ViewId, f32)> {
        if !delta_y.is_finite() || delta_y == 0.0 {
            return None;
        }
        let bounds = self
            .slider_bounds
            .iter_mut()
            .rev()
            .find(|bounds| !bounds.disabled && contains_slider(bounds, x, y))?;
        let step = bounds
            .step
            .filter(|step| step.is_finite() && *step > 0.0)
            .unwrap_or((bounds.max - bounds.min).abs() / 100.0);
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        let wheel_steps = (delta_y / 36.0).clamp(-100.0, 100.0);
        let value = crate::view::snap_slider_value(
            bounds.value - wheel_steps as f32 * step,
            bounds.min,
            bounds.max,
            bounds.step,
        );
        if (value - bounds.value).abs() <= f32::EPSILON * bounds.max.abs().max(1.0) {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }

    pub fn adjust_focused_split_pane(
        &mut self,
        direction: f32,
        coarse: bool,
    ) -> Option<(ViewId, f32)> {
        let identity = self.focused_split_pane.as_ref()?;
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)?;
        let step = if coarse { 0.1 } else { 0.01 };
        let ratio = bounds.clamp_ratio(bounds.ratio + step * direction.signum());
        if ratio == bounds.ratio {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn end_slider_drag(&mut self) -> bool {
        let active = self.active_slider.take().is_some();
        self.slider_drag_origin = None;
        active
    }

    pub fn cancel_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, value) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == identity)?;
        bounds.value = value;
        Some((bounds.id, value))
    }

    pub fn begin_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let id = self
            .split_pane_bounds
            .iter()
            .rev()
            .find(|bounds| split_divider_contains(bounds, x, y))?
            .id;
        self.begin_split_pane_drag_for(id, x, y)
    }

    pub(crate) fn begin_split_pane_drag_for(
        &mut self,
        id: ViewId,
        x: f64,
        y: f64,
    ) -> Option<(ViewId, f32)> {
        let target = self
            .split_pane_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.id == id && split_divider_contains(bounds, x, y))?
            .clone();
        self.active_split_pane = Some(target.identity.clone());
        self.split_pane_drag_origin = Some((target.identity, target.ratio));
        self.update_split_pane_drag(x, y)
    }

    pub fn update_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_split_pane.as_ref()?;
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)?;
        let span = if bounds.axis == crate::view::StackAxis::Horizontal {
            bounds.width
        } else {
            bounds.height
        };
        if !span.is_finite() || span <= 0.0 {
            return None;
        }
        let coordinate = if bounds.axis == crate::view::StackAxis::Horizontal {
            x as f32 - bounds.x
        } else {
            y as f32 - bounds.y
        };
        let ratio = bounds.clamp_ratio(coordinate / span);
        if (ratio - bounds.ratio).abs() < 0.0005 {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn end_split_pane_drag(&mut self) -> bool {
        let active = self.active_split_pane.take().is_some();
        self.split_pane_drag_origin = None;
        active
    }

    pub fn cancel_split_pane_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, ratio) = self.split_pane_drag_origin.take()?;
        self.active_split_pane = None;
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == identity)?;
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn adjust_focused_slider(&mut self, direction: f32, coarse: bool) -> Option<(ViewId, f32)> {
        let identity = self.focused_slider.as_ref()?;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
        let increment = bounds.step.map_or_else(
            || (bounds.max - bounds.min) * if coarse { 0.1 } else { 0.01 },
            |step| step * if coarse { 10.0 } else { 1.0 },
        );
        let value = crate::view::snap_slider_value(
            bounds.value + increment * direction.signum(),
            bounds.min,
            bounds.max,
            bounds.step,
        );
        if value == bounds.value {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }
    /// Returns a slider's logical-pixel rectangle from the latest layout.
    pub fn slider_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.slider_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }
}
