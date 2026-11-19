use super::*;

impl WidgetRenderer {
    pub fn begin_rating_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        }) else {
            return false;
        };
        let Some((rating, _)) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip) else {
            return false;
        };
        self.rating_drag_group = Some(rating_group_for_path(&bounds.identity));
        self.rating_drag_value = Some(rating);
        true
    }

    pub fn update_rating_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        let group = self.rating_drag_group.as_ref()?;
        let bounds = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && rating_group_for_path(&bounds.identity) == *group
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        })?;
        let (rating, _) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip)?;
        if self.rating_drag_value == Some(rating) {
            return None;
        }
        let id = bounds.id;
        let action_id = bounds.action_id.clone()?;
        let value = bounds.action_value.clone()?;
        self.rating_drag_value = Some(rating);
        Some((id, action_id, value))
    }

    pub fn end_rating_drag(&mut self) {
        self.rating_drag_group = None;
        self.rating_drag_value = None;
    }

    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        if self.visible_tooltip.is_some() {
            None
        } else {
            self.tooltip_hover_since
                .as_ref()
                .map(|(_, since)| *since + std::time::Duration::from_millis(500))
        }
    }

    pub(crate) fn activate_tooltip_if_due(&mut self, now: Instant) -> bool {
        let Some((path, since)) = self.tooltip_hover_since.as_ref() else {
            return false;
        };
        if now.duration_since(*since) < std::time::Duration::from_millis(500) {
            return false;
        }
        self.visible_tooltip = Some(path.clone());
        true
    }

    /// Begins a pointer press and returns its button target, if any.
    pub fn begin_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        self.cancel_button_press();
        let index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })?;
        let bounds = self.button_bounds.get(index)?;
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::PointerDown(bounds.identity.clone()),
        );
        Some(bounds.id)
    }

    pub fn begin_overlay_dismiss(&mut self, x: f64, y: f64) {
        self.pending_overlay_dismiss = self
            .overlay_hit_index
            .candidates(
                self.overlay_dismiss_bounds.len(),
                |index| {
                    let bounds = &self.overlay_dismiss_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.overlay_dismiss_bounds.get(index))
            .find(|bounds| {
                contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.identity.clone());
    }

    pub fn end_overlay_dismiss(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let identity = self.pending_overlay_dismiss.take()?;
        self.overlay_dismiss_bounds
            .iter()
            .rev()
            .find(|bounds| {
                bounds.identity == identity
                    && contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.id)
    }

    pub fn active_overlay_dismiss_target(&self) -> Option<ViewId> {
        self.overlay_dismiss_bounds.last().map(|bounds| bounds.id)
    }

    /// Ends the current pointer press; only returns a button if released inside it.
    pub fn end_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let path = self.press.pointer_target().cloned()?;
        let index = self.button_hit_index.index_of(&self.button_bounds, &path)?;
        let bounds = self.button_bounds.get(index)?;
        let inside = !bounds.disabled && contains(bounds, x, y);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::PointerUp(inside.then_some(path.clone())),
        );
        bounds.pressed.set(false);
        if inside {
            return Some(bounds.id);
        }

        // Rating is composed from regular buttons. If a pointer starts on one
        // star and ends on another in the same rating row, commit the star at
        // the release point instead of treating the gesture as a cancelled click.
        if !is_rating_button(bounds) {
            return None;
        }
        let mut rating_group = bounds.identity.clone();
        rating_group.segments.pop();
        self.button_hit_index
            .candidates(&self.button_bounds, x, y)
            .iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(*index))
            .find(|candidate| {
                !candidate.disabled
                    && candidate.identity != path
                    && is_rating_button(candidate)
                    && candidate.identity.segments.len() == rating_group.segments.len() + 1
                    && candidate
                        .identity
                        .segments
                        .starts_with(&rating_group.segments)
                    && contains(candidate, x, y)
            })
            .map(|candidate| candidate.id)
    }

    pub fn cancel_button_press(&mut self) -> bool {
        let Some(path) = self.press.pointer_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::PointerCancel,
        );
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    /// Shows the focused button's pressed appearance while Enter or Space is held.
    pub fn press_focused_button(&mut self) -> bool {
        let Some(path) = self.focused_button.as_ref() else {
            return false;
        };
        // Focus traversal already records a stable identity; resolve it through
        // the frame's index so keyboard activation does not rescan every button.
        let Some(index) = self.button_hit_index.index_of(&self.button_bounds, path) else {
            return false;
        };
        let Some(bounds) = self
            .button_bounds
            .get(index)
            .filter(|bounds| !bounds.disabled)
        else {
            return false;
        };
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::KeyboardDown(bounds.identity.clone()),
        );
        true
    }

    /// Clears the pressed appearance when the activating key is released.
    pub fn release_focused_button(&mut self) -> bool {
        let Some(path) = self.press.keyboard_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::KeyboardUp,
        );
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    pub fn clear_hover(&mut self) -> bool {
        self.pointer_position = None;
        let mut changed = self.cancel_button_press();
        if let Some(previous) = self.hovered_card.take() {
            self.retarget_card_hover(&previous, 0.0);
            changed = true;
        }
        changed |= !self.hovered_rating_values.is_empty();
        self.hovered_rating_values.clear();
        changed |= self.tooltip_hover_since.take().is_some();
        changed |= self.visible_tooltip.take().is_some();
        self.button_hit_index.ensure(&self.button_bounds);
        for identity in std::mem::take(&mut self.hovered_button_identities) {
            if let Some(index) = self.button_hit_index.by_identity.get(&identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && bounds.hovered.get()
            {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        changed
    }

    /// Begins dragging the topmost enabled slider under the pointer.
    pub fn begin_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let slider_indices: Vec<usize> = if self
            .slider_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.slider_bounds.len()).collect()
        } else {
            self.slider_hit_index
                .candidates(
                    self.slider_bounds.len(),
                    |index| {
                        let bounds = &self.slider_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = slider_indices.into_iter().rev().find(|index| {
            self.slider_bounds
                .get(*index)
                .is_some_and(|bounds| !bounds.disabled && contains_slider(bounds, x, y))
        })?;
        let target = self.slider_bounds.get(target_index)?.clone();
        self.active_slider = Some(target.identity.clone());
        self.slider_drag_origin = Some((target.identity, target.value));
        self.update_slider_drag(x, y)
    }

    /// Updates the captured slider even after the pointer leaves its bounds.
    /// Begins a color picker drag at the hovered region (field or hue bar).
    /// Handles a pointer-down on pagination's ◀/▶ buttons and returns the
    /// new page value.
    pub fn click_pagination(&mut self, x: f64, y: f64) -> Option<(ViewId, i64)> {
        let pagination_indices: Vec<usize> = if self
            .pagination_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.pagination_bounds.len()).collect()
        } else {
            self.pagination_hit_index
                .candidates(
                    self.pagination_bounds.len(),
                    |index| {
                        let bounds = &self.pagination_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = pagination_indices.into_iter().rev().find(|index| {
            self.pagination_bounds
                .get(*index)
                .is_some_and(|bounds| contains_pagination(bounds, x, y))
        })?;
        let bounds = self.pagination_bounds.get(target_index)?;
        let (local_x, _) = if bounds.paint_transform == vello::kurbo::Affine::IDENTITY {
            (x, 0.0)
        } else {
            let point = bounds.paint_transform.inverse() * vello::kurbo::Point::new(x, 0.0);
            (point.x, point.y)
        };
        let button = 32.0f64;
        let direction: i64 = if local_x - f64::from(bounds.x) < button {
            -1
        } else if f64::from(bounds.x + bounds.width) - local_x < button {
            1
        } else {
            return None;
        };
        let next = (bounds.page + direction).clamp(1, bounds.total_pages.max(1));
        if next == bounds.page {
            return None;
        }
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on an accordion header: toggles the
    /// node-scoped expanded state. Returns whether the section was hit.
    pub fn click_accordion(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self
            .accordion_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (rect_x, rect_y) = if bounds.paint_transform == vello::kurbo::Affine::IDENTITY {
                    (x, y)
                } else {
                    let point = bounds.paint_transform.inverse() * vello::kurbo::Point::new(x, y);
                    (point.x, point.y)
                };
                rect_x >= f64::from(bounds.x)
                    && rect_y >= f64::from(bounds.y)
                    && rect_x < f64::from(bounds.x + bounds.width)
                    && rect_y < f64::from(bounds.y + bounds.header_height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
        else {
            return false;
        };
        bounds.hovered.update(|expanded| *expanded = !*expanded);
        self.accordion_expanded
            .insert(bounds.identity, bounds.hovered.get());
        true
    }

    /// Handles a pointer-down on a stepper's −/+ buttons and returns the
    /// adjusted value.
    /// Reads each accordion's node-scoped expanded state before layout so
    /// the layout pass can show or hide bodies.
    pub fn prepare_accordions(
        &mut self,
        node: &crate::view::ViewNode,
        states: &mut ViewStateStore,
    ) {
        fn collect(
            node: &crate::view::ViewNode,
            target: &mut WidgetRenderer,
            states: &mut ViewStateStore,
        ) {
            if let crate::view::ViewKind::Accordion { expanded, .. } = &node.kind
                && let Ok(state) = states.state_for(&node.identity, *expanded)
            {
                target
                    .accordion_expanded
                    .insert(node.identity.clone(), state.get());
            }
            for child in &node.children {
                collect(child, target, states);
            }
        }
        collect(node, self, states);
    }

    pub fn click_stepper(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let stepper_indices: Vec<usize> = if self
            .stepper_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.stepper_bounds.len()).collect()
        } else {
            self.stepper_hit_index
                .candidates(
                    self.stepper_bounds.len(),
                    |index| {
                        let bounds = &self.stepper_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = stepper_indices.into_iter().rev().find(|index| {
            self.stepper_bounds
                .get(*index)
                .is_some_and(|bounds| !bounds.disabled && contains_stepper(bounds, x, y))
        })?;
        let bounds = self.stepper_bounds.get_mut(target_index)?;
        let (local_x, _) = if bounds.paint_transform == vello::kurbo::Affine::IDENTITY {
            (x, 0.0)
        } else {
            let point = bounds.paint_transform.inverse() * vello::kurbo::Point::new(x, 0.0);
            (point.x, point.y)
        };
        let button_width = 28.0f64;
        let direction = if local_x - f64::from(bounds.x) < button_width {
            -1.0
        } else if f64::from(bounds.x + bounds.width) - local_x < button_width {
            1.0
        } else {
            return None;
        };
        let next = (bounds.value + direction * bounds.step).clamp(bounds.min, bounds.max);
        if next == bounds.value {
            return None;
        }
        bounds.value = next;
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on a date picker: nav buttons shift the
    /// displayed month (local repaint only); a day cell reports the picked
    /// date as `(id, "YYYY-MM-DD")`.
    /// Shifts a date picker's displayed month (node-scoped navigation state).
    pub fn shift_displayed_month(&mut self, identity: &crate::view::NodePath, direction: i32) {
        if let Some(bounds) = self
            .date_picker_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()
        {
            bounds
                .displayed
                .update(|displayed| *displayed = displayed.shifted(direction));
        }
    }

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

    fn color_picker_value_at(
        &self,
        bounds: &ColorPickerBounds,
        region: ColorPickerRegion,
        x: f64,
        y: f64,
    ) -> Option<(ViewId, String)> {
        let mut rgb = crate::view::hex_to_rgb(&bounds.color)?;
        let (hue, saturation, value) = render::rgb_to_hsv(rgb);
        let (local_x, local_y) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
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

    pub fn update_slider_drag(&mut self, x: f64, _y: f64) -> Option<(ViewId, f32)> {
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
        let (local_x, _) = if bounds.paint_transform == vello::kurbo::Affine::IDENTITY {
            (x, 0.0)
        } else {
            let point = bounds.paint_transform.inverse() * vello::kurbo::Point::new(x, 0.0);
            (point.x, point.y)
        };
        let usable_width = (bounds.width - 16.0).max(1.0);
        let fraction = ((local_x as f32 - bounds.x - 8.0) / usable_width).clamp(0.0, 1.0);
        let value = bounds.min + (bounds.max - bounds.min) * fraction;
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
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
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
        let identity = self.active_slider.take()?;
        self.slider_drag_origin = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get(index)?;
        Some((bounds.id, bounds.value))
    }

    pub fn cancel_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, value) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get_mut(index)?;
        bounds.value = value;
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
    pub(crate) fn split_pane_push_flick_sample(&mut self, time: std::time::Instant, ratio: f32) {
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
}
