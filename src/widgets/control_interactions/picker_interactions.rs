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
                            (bounds.grid_y + 22.0 + 6.0 * 30.0 - bounds.header_y)
                                .max(24.0 + 6.0 * 30.0),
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
                            (bounds.hue_y + 20.0 - bounds.area_y).max(bounds.area_height),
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

    /// Cancels any active color-picker drag without committing a final coordinate.
    /// Returns whether a drag was active.
    pub fn cancel_color_picker_drag(&mut self) -> bool {
        self.active_color_picker.take().is_some()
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

    /// Accessibility Increment/Decrement step for a color picker: raises or
    /// lowers the value channel by one keyboard step, keeping hue/saturation.
    pub(crate) fn step_color_picker_color(color: &str, increment: bool) -> Option<String> {
        let rgb = crate::view::hex_to_rgb(color)?;
        let (hue, saturation, value) = render::rgb_to_hsv(rgb);
        let next_value = (value + if increment { 0.06 } else { -0.06 }).clamp(0.0, 1.0);
        if next_value == value {
            return None;
        }
        let next_rgb = render::hsv_to_rgb(hue, saturation, next_value);
        Some(crate::view::rgb_to_hex(next_rgb))
    }
}
