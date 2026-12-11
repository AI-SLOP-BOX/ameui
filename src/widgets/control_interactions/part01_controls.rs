use super::*;

impl WidgetRenderer {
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
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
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
                let (rect_x, rect_y) =
                    super::hit_test::paint_local_point(bounds.paint_transform, x, y);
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
    ) -> bool {
        fn collect(
            node: &crate::view::ViewNode,
            target: &mut WidgetRenderer,
            states: &mut ViewStateStore,
            changed: &mut bool,
        ) {
            if let crate::view::ViewKind::Accordion { expanded, .. } = &node.kind
                && let Ok(state) = states.state_for(&node.identity, *expanded)
            {
                if let Some(prev) = target
                    .accordion_prop_expanded
                    .insert(node.identity.clone(), *expanded)
                    && prev != *expanded
                {
                    state.set(*expanded);
                }
                let value = state.get();
                if target
                    .accordion_expanded
                    .insert(node.identity.clone(), value)
                    != Some(value)
                {
                    *changed = true;
                }
            }
            for child in &node.children {
                collect(child, target, states, changed);
            }
        }
        let mut changed = false;
        collect(node, self, states, &mut changed);
        changed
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
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let button_width = 28.0f64;
        let direction = if local_x - f64::from(bounds.x) < button_width {
            -1.0
        } else if f64::from(bounds.x + bounds.width) - local_x < button_width {
            1.0
        } else {
            return None;
        };
        if !bounds.value.is_finite()
            || !bounds.step.is_finite()
            || !bounds.min.is_finite()
            || !bounds.max.is_finite()
        {
            return None;
        }
        let (lo, hi) = (bounds.min.min(bounds.max), bounds.min.max(bounds.max));
        let next = (bounds.value + direction * bounds.step).clamp(lo, hi);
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
}
