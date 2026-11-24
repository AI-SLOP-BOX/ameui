use super::*;

impl WidgetRenderer {
    /// REQ-396: the focus-trap scope for a modal (modal overlay, command
    /// palette, select menu, context menu) that currently owns the screen.
    /// When a modal is open, Tab/Shift+Tab cycles only through the focusable
    /// targets inside it; Escape is the sanctioned way to leave it.
    pub(crate) fn focus_trap_scope(&self) -> Option<crate::view::NodePath> {
        if let Some(identity) = self.active_palette.as_ref() {
            return Some(identity.clone());
        }
        if let Some(identity) = self.open_select.as_ref() {
            return Some(identity.clone());
        }
        if let Some(open) = self.open_context_menu.as_ref() {
            return Some(open.identity.clone());
        }
        self.overlay_dismiss_bounds
            .last()
            .map(|bounds| bounds.identity.clone())
    }

    /// Focus-order indices visible under `scope`: every target whose identity
    /// starts with the scope's segments. Falls back to the unfiltered ring
    /// when no modal is open.
    pub(crate) fn focus_trap_indices(&self, scope: Option<&crate::view::NodePath>) -> Vec<usize> {
        self.focus_order
            .iter()
            .enumerate()
            .filter(|(_, target)| {
                scope.is_none_or(|s| target.identity.segments.starts_with(&s.segments))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Focus the first editable text field in the current tree, if any.
    ///
    /// Launcher-style surfaces (a command palette whose search box is the
    /// centre of the UI) want the field focused on summon so the OS IME is
    /// engaged. Pointer-driven apps never call this; they keep the existing
    /// click-to-focus behaviour. Returns true when a field was focused.
    pub fn focus_first_editable_field(&mut self) -> bool {
        let identity = self
            .text_field_bounds
            .iter()
            .find(|field| field.editable)
            .map(|field| field.identity.clone());
        match identity {
            Some(id) => {
                self.focused_text_field = Some(id);
                self.invalidate_paint_cache();
                true
            }
            None => false,
        }
    }

    pub fn set_focus_at(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let field_indices: Vec<usize> = if self
            .text_field_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.text_field_bounds.len()).collect()
        } else {
            self.text_field_hit_index
                .candidates(
                    self.text_field_bounds.len(),
                    |index| {
                        let field = &self.text_field_bounds[index];
                        [field.x, field.y, field.width, field.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let next = field_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .find(|field| field.editable && contains_field(field, x, y))
            .map(|field| field.identity.clone());
        let button_index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|button| !button.disabled && contains(button, x, y))
            });
        let button = button_index.and_then(|index| self.button_bounds.get(index));
        let next_button = button.map(|button| button.identity.clone());
        let select_indices: Vec<usize> = if self
            .select_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.select_bounds.len()).collect()
        } else {
            self.select_hit_index
                .candidates(
                    self.select_bounds.len(),
                    |index| {
                        let select = &self.select_bounds[index];
                        [select.x, select.y, select.width, select.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let select_index = select_indices.into_iter().rev().find(|index| {
            self.select_bounds
                .get(*index)
                .is_some_and(|bounds| !bounds.disabled && contains_select(bounds, x, y))
        });
        let select = select_index.and_then(|index| self.select_bounds.get(index));
        let next_button = next_button.or_else(|| select.map(|select| select.identity.clone()));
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
                        let slider = &self.slider_bounds[index];
                        [slider.x, slider.y, slider.width, slider.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let next_slider = slider_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.slider_bounds.get(index))
            .find(|slider| !slider.disabled && contains_slider(slider, x, y))
            .map(|slider| slider.identity.clone());
        let next_timeline = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.disabled
                    && contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .map(|bounds| bounds.identity.clone());
        let next_split_pane = self
            .split_pane_hit_index
            .candidates(
                self.split_pane_bounds.len(),
                |index| {
                    let split = &self.split_pane_bounds[index];
                    [split.x, split.y, split.width, split.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|split| split_divider_contains(split, x, y))
            .map(|split| split.identity.clone());
        let next_pagination = self
            .pagination_hit_index
            .candidates(
                self.pagination_bounds.len(),
                |index| {
                    let pagination = &self.pagination_bounds[index];
                    [
                        pagination.x,
                        pagination.y,
                        pagination.width,
                        pagination.height,
                    ]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.pagination_bounds.get(index))
            .find(|bounds| {
                y >= f64::from(bounds.y)
                    && y < f64::from(bounds.y + bounds.height)
                    && x >= f64::from(bounds.x)
                    && x < f64::from(bounds.x + bounds.width)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .map(|bounds| bounds.identity.clone());
        let next_drag_source = self
            .drag_source_hit_index
            .candidates(
                self.drag_source_bounds.len(),
                |index| {
                    let source = &self.drag_source_bounds[index];
                    [source.x, source.y, source.width, source.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.drag_source_bounds.get(index))
            .find(|source| contains_drag_source(source, x, y))
            .map(|source| source.identity.clone());
        let changed = self.focused_text_field != next
            || self.focused_button != next_button
            || self.focused_slider != next_slider
            || self.focused_timeline != next_timeline
            || self.focused_split_pane != next_split_pane
            || self.focused_drag_source != next_drag_source
            || self.focused_pagination != next_pagination;
        self.focused_text_field = next;
        if changed && self.focused_text_field.is_some() {
            self.caret_visible = true;
        }
        self.focused_button = next_button;
        self.focused_slider = next_slider;
        self.focused_timeline = next_timeline;
        self.focused_split_pane = next_split_pane;
        self.focused_drag_source = next_drag_source;
        self.focused_pagination = next_pagination;
        if let Some(field) = self
            .focused_text_field
            .as_ref()
            .and_then(|path| {
                self.text_field_bounds
                    .iter()
                    .find(|field| &field.identity == path)
            })
            .cloned()
        {
            let nearest = self.cursor_index_at(&field, x, y);
            field.editor.update(|editor| {
                editor.cursor = nearest;
                editor.anchor = nearest;
                editor.preferred_x = None;
                editor.preedit.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
        }
        changed
    }

    /// Moves focus through the visible buttons and text fields in tree order.
    pub fn move_focus(&mut self, reverse: bool) -> bool {
        // REQ-396: when a modal is open, cycle only within it. A modal with
        // no focusable children keeps focus where it is.
        let scope = self.focus_trap_scope();
        let order = self.focus_trap_indices(scope.as_ref());
        if order.is_empty() {
            return scope.is_some();
        }
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref());
        let index = current.and_then(|identity| {
            order
                .iter()
                .position(|item| &self.focus_order[*item].identity == identity)
        });
        let next_order_index = match (index, reverse) {
            (Some(0), true) => order.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % order.len(),
            (None, true) => order.len() - 1,
            (None, false) => 0,
        };
        let target = self.focus_order[order[next_order_index]].clone();
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_timeline
            && !target.is_split_pane
            && !target.is_drag_source
            && !target.is_pagination)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        self.focused_pagination = target.is_pagination.then(|| target.identity.clone());
        if target.is_text_field
            && let Some(field) = self
                .text_field_bounds
                .iter()
                .find(|field| field.identity == target.identity)
        {
            let end = field.value.len();
            field.editor.update(|editor| {
                editor.cursor = end;
                editor.anchor = end;
                editor.preedit.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
        }
        self.ensure_focus_visible(&target.identity);
        true
    }

    pub(crate) fn focus_bounds_for(&self, identity: &crate::view::NodePath) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            .or_else(|| {
                self.text_field_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.select_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.selection_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.table_cell_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.slider_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.split_pane_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.drag_source_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.pagination_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
    }

    /// Moves focus spatially; virtualized Table cells participate as individual targets.
    pub fn move_focus_direction(&mut self, dx: i32, dy: i32) -> bool {
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .cloned();
        let Some(current) = current else {
            return false;
        };
        let Some([x, y, width, height]) = self.focus_bounds_for(&current) else {
            return false;
        };
        let origin = (x + width * 0.5, y + height * 0.5);
        let mut best: Option<(f32, FocusTarget)> = None;
        let scope = self.focus_trap_scope();
        for target in &self.focus_order {
            if target.identity == current {
                continue;
            }
            if let Some(scope) = scope.as_ref()
                && !target.identity.segments.starts_with(&scope.segments)
            {
                continue;
            }
            let Some([tx, ty, tw, th]) = self.focus_bounds_for(&target.identity) else {
                continue;
            };
            let offset_x = tx + tw * 0.5 - origin.0;
            let offset_y = ty + th * 0.5 - origin.1;
            let primary = offset_x * dx as f32 + offset_y * dy as f32;
            if !primary.is_finite() || primary <= 0.5 {
                continue;
            }
            let cross = (offset_x * dy as f32 - offset_y * dx as f32).abs();
            let score = primary + cross * 2.0;
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
            {
                best = Some((score, target.clone()));
            }
        }
        let Some((_, target)) = best else {
            return false;
        };
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_timeline
            && !target.is_split_pane
            && !target.is_drag_source
            && !target.is_pagination)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        self.focused_pagination = target.is_pagination.then(|| target.identity.clone());
        self.ensure_focus_visible(&target.identity);
        self.invalidate_paint_cache();
        true
    }

    /// Shared tail for selection-focused keyboard chains: install focus on the
    /// target and emit the host-owned selection request for that target.
    pub(crate) fn apply_selection_focus_target(
        &mut self,
        target: SelectionKeyboardTarget,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let (id, identity, group, key) = target;
        self.focused_text_field = None;
        self.focused_button = Some(identity.clone());
        self.focused_slider = None;
        self.focused_timeline = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.ensure_focus_visible(&identity);
        self.invalidate_paint_cache();
        self.selection_action_for_data(id, group, key, modifiers, platform)
    }

    pub(crate) fn selection_targets_in_current_group(
        &self,
    ) -> Option<(Vec<SelectionKeyboardTarget>, usize)> {
        let current_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())?
            .clone();
        let current_group = self
            .selection_bounds
            .iter()
            .find(|bounds| bounds.identity == current_identity)
            .map(|bounds| bounds.group.clone())
            .or_else(|| {
                self.button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == current_identity)
                    .and_then(|bounds| bounds.selection_group.clone())
            })?;
        let targets = self
            .focus_order
            .iter()
            .filter_map(|target| {
                if let Some(bounds) = self
                    .selection_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)
                {
                    return Some((
                        bounds.id,
                        bounds.identity.clone(),
                        bounds.group.clone(),
                        bounds.key.clone(),
                    ));
                }
                let bounds = self
                    .button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)?;
                Some((
                    bounds.id,
                    bounds.identity.clone(),
                    bounds.selection_group.clone()?,
                    bounds.selection_key.clone()?,
                ))
            })
            .filter(|(_, _, group, _)| group == &current_group)
            .collect::<Vec<_>>();
        let index = targets
            .iter()
            .position(|(_, identity, _, _)| identity == &current_identity)?;
        Some((targets, index))
    }

    /// Flattened selection targets in focus order, across all groups.
    /// Shared by `selection_targets_in_current_group` and the search-box
    /// arrow path (REQ-235): the focused search field itself is not a
    /// selection target, so we list them without requiring a group match.
    pub(crate) fn selection_targets_flattened(&self) -> Vec<SelectionKeyboardTarget> {
        self.focus_order
            .iter()
            .filter_map(|target| {
                if let Some(bounds) = self
                    .selection_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)
                {
                    return Some((
                        bounds.id,
                        bounds.identity.clone(),
                        bounds.group.clone(),
                        bounds.key.clone(),
                    ));
                }
                let bounds = self
                    .button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)?;
                Some((
                    bounds.id,
                    bounds.identity.clone(),
                    bounds.selection_group.clone()?,
                    bounds.selection_key.clone()?,
                ))
            })
            .collect()
    }

    /// Moves selection focus while a single-line search `TextField` is
    /// focused (REQ-235): Up/Down arrows navigate the selection list
    /// instead of being consumed by the field. Returns the emitted
    /// host-selection action like `move_focused_selection`. The search
    /// field keeps its focus afterwards — arrows drive the list, not the
    /// field's caret. Returns `None` when there is no selection list.
    pub fn move_search_selection_focus(
        &mut self,
        direction: i32,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if direction == 0 {
            return None;
        }
        let search_identity = self.focused_text_field.clone()?;
        let targets = self.selection_targets_flattened();
        if targets.is_empty() {
            return None;
        }
        // Start at the currently focused selection row (if any) and move
        // forward/backward in flattened focus order, wrapping.
        let index = self
            .focused_button
            .as_ref()
            .and_then(|identity| targets.iter().position(|(_, id, _, _)| id == identity));
        let next_index = match index {
            Some(index) => {
                (index as i64 + direction as i64).rem_euclid(targets.len() as i64) as usize
            }
            None => {
                if direction > 0 {
                    0
                } else {
                    targets.len() - 1
                }
            }
        };
        let target = targets.get(next_index)?.clone();
        let action = self.apply_selection_focus_target(target, modifiers, platform);
        // Keep the search box focused: arrows navigate the list, not the field.
        self.focused_text_field = Some(search_identity);
        action
    }

    /// Records the focused row as the range anchor for Shift-extension moves
    /// so `selection_action_for_data` can emit the original origin row, not the
    /// target row, as the anchor of the host-owned Extend selection.
    pub(crate) fn seed_selection_anchor_for_shift(
        &mut self,
        modifiers: KeyModifiers,
        targets: &[SelectionKeyboardTarget],
        index: usize,
    ) {
        if !modifiers.shift {
            return;
        }
        let Some((_, _, group, key)) = targets.get(index) else {
            return;
        };
        self.selection_anchors
            .entry(group.clone())
            .or_insert_with(|| key.clone());
    }
}
