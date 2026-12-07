use super::*;

impl WidgetRenderer {
    /// REQ-396: the focus-trap scope for a modal (modal overlay, command
    /// palette, select menu, context menu) that currently owns the screen.
    /// When a modal is open, Tab/Shift+Tab cycles only through the focusable
    /// targets inside it; Escape is the sanctioned way to leave it.
    pub(crate) fn focus_trap_scope(&self) -> Option<crate::view::NodePath> {
        if let Some(open) = self.open_context_menu.as_ref() {
            return Some(open.identity.clone());
        }
        if let Some(identity) = self.open_select.as_ref() {
            return Some(identity.clone());
        }
        if let Some(identity) = self.active_palette.as_ref() {
            return Some(identity.clone());
        }
        self.overlay_dismiss_bounds
            .last()
            .map(|bounds| bounds.identity.clone())
    }

    /// Focus-order indices visible under `scope`: every target whose identity
    /// starts with the scope's segments. Falls back to the unfiltered ring
    /// when no modal is open. The prefix test is the pinned pure
    /// `dsl_runtime_parity::scope_contains` helper, shared with declared
    /// `.focus_scope` boundaries.
    pub(crate) fn focus_trap_indices(&self, scope: Option<&crate::view::NodePath>) -> Vec<usize> {
        let paths: Vec<crate::view::NodePath> = self
            .focus_order
            .iter()
            .map(|target| target.identity.clone())
            .collect();
        crate::dsl_runtime_parity::filter_focus_indices(&paths, scope)
    }

    /// Effective trap for keyboard navigation. An enclosing declared
    /// `.focus_scope` wins when focus is already inside it; otherwise the
    /// modal trap (if any) applies. Empty `scopes` preserves the old behaviour
    /// exactly for trees without the marker.
    pub(crate) fn focus_scope_for_navigation(
        &self,
        scopes: &[crate::view::NodePath],
    ) -> Option<crate::view::NodePath> {
        let declared = self
            .focused_identity_path()
            .and_then(|id| crate::dsl_runtime_parity::innermost_scope(id, scopes));
        declared.cloned().or_else(|| self.focus_trap_scope())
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
        self.set_focus_at_with_modifiers(x, y, false)
    }

    pub fn set_focus_at_with_modifiers(
        &mut self,
        x: f64,
        y: f64,
        extend_selection: bool,
    ) -> bool {
        if self.pointer_blocked_by_overlay(x, y) {
            return false;
        }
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
            .find(|field| (field.editable || !field.password) && contains_field(field, x, y))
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
            let keep_anchor = extend_selection && !changed;
            field.editor.update(|editor| {
                editor.cursor = nearest;
                if !keep_anchor {
                    editor.anchor = nearest;
                }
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
        self.move_focus_with_scopes(reverse, &[])
    }

    /// Tab navigation with declared `.focus_scope` boundaries. Once focus is
    /// inside a scope, the cycle wraps inside that scope's descendants only.
    pub fn move_focus_with_scopes(
        &mut self,
        reverse: bool,
        scopes: &[crate::view::NodePath],
    ) -> bool {
        // REQ-396: when a modal is open, cycle only within it. A modal with
        // no focusable children keeps focus where it is.
        let scope = self.focus_scope_for_navigation(scopes);
        let order = self.focus_trap_indices(scope.as_ref());
        if order.is_empty() {
            return scope.is_some();
        }
        // Keep the original ring lookup set (pagination was intentionally not
        // part of it) so trees without the marker navigate exactly as before.
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref());
        let index = current.and_then(|identity| {
            order
                .iter()
                .position(|item| &self.focus_order[*item].identity == identity)
        });
        let next_order_index = crate::dsl_runtime_parity::cycle_focus_index(index, order.len(), reverse)
            .expect("non-empty focus ring");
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
        self.move_focus_direction_with_scopes(dx, dy, &[])
    }

    /// Arrow navigation honouring declared `.focus_scope` boundaries, with the
    /// same spatial ranking as the unscoped path.
    pub fn move_focus_direction_with_scopes(
        &mut self,
        dx: i32,
        dy: i32,
        scopes: &[crate::view::NodePath],
    ) -> bool {
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref())
            .cloned();
        let Some(current) = current else {
            return false;
        };
        let Some([x, y, width, height]) = self.focus_bounds_for(&current) else {
            return false;
        };
        let origin = (x + width * 0.5, y + height * 0.5);
        let mut best: Option<(f32, FocusTarget)> = None;
        let scope = self.focus_scope_for_navigation(scopes);
        for target in &self.focus_order {
            if target.identity == current {
                continue;
            }
            if let Some(scope) = scope.as_ref()
                && !crate::dsl_runtime_parity::scope_contains(&target.identity, scope)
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

#[cfg(test)]
mod focus_scope_tests {
    use super::*;

    fn path(slots: &[u32]) -> crate::view::NodePath {
        use crate::view::NodePathSegment;
        crate::view::NodePath {
            segments: slots.iter().copied().map(NodePathSegment::Slot).collect(),
        }
    }

    fn renderer_with_focus_ring() -> WidgetRenderer {
        let mut renderer = WidgetRenderer::new();
        for slots in [&[0][..], &[1, 0][..], &[1, 1][..], &[2][..]] {
            let identity = path(slots);
            renderer.focus_order.push(FocusTarget {
                id: crate::view::ViewId(slots.last().copied().unwrap_or(0) as u64),
                identity,
                is_text_field: false,
                is_slider: false,
                is_timeline: false,
                is_split_pane: false,
                is_drag_source: false,
                is_pagination: false,
            });
        }
        renderer.focused_button = Some(path(&[1, 0]));
        renderer
    }

    #[test]
    fn declared_scope_wraps_tab_inside_its_descendants() {
        let mut renderer = renderer_with_focus_ring();
        let scopes = vec![path(&[1])];
        assert_eq!(renderer.focus_scope_for_navigation(&scopes), Some(path(&[1])));
        assert!(renderer.move_focus_with_scopes(false, &scopes));
        assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
        assert!(renderer.move_focus_with_scopes(false, &scopes));
        assert_eq!(renderer.focused_button, Some(path(&[1, 0])));
        assert!(renderer.move_focus_with_scopes(true, &scopes));
        assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
    }

    #[test]
    fn no_marker_keeps_the_original_global_ring() {
        let mut renderer = renderer_with_focus_ring();
        assert_eq!(renderer.focus_scope_for_navigation(&[]), None);
        assert!(renderer.move_focus_with_scopes(false, &[]));
        assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
        assert!(renderer.move_focus_with_scopes(false, &[]));
        assert_eq!(renderer.focused_button, Some(path(&[2])));
    }

    #[test]
    fn scope_resolution_prefers_the_innermost_marker() {
        let mut renderer = renderer_with_focus_ring();
        let scopes = vec![path(&[1]), path(&[1, 0])];
        assert_eq!(
            renderer.focus_scope_for_navigation(&scopes),
            Some(path(&[1, 0]))
        );
        renderer.focused_button = Some(path(&[3]));
        assert_eq!(renderer.focus_scope_for_navigation(&scopes), None);
    }

    #[test]
    fn move_focus_advances_from_focused_pagination() {
        let mut renderer = WidgetRenderer::new();
        renderer.focus_order = vec![
            FocusTarget { id: ViewId(1), identity: path(&[0]), is_text_field: false, is_slider: false, is_timeline: false, is_split_pane: false, is_drag_source: false, is_pagination: true },
            FocusTarget { id: ViewId(2), identity: path(&[1]), is_text_field: false, is_slider: false, is_timeline: false, is_split_pane: false, is_drag_source: false, is_pagination: false },
        ];
        renderer.focused_pagination = Some(path(&[0]));
        assert!(renderer.move_focus_with_scopes(false, &[]));
        assert_eq!(renderer.focused_button, Some(path(&[1])));
        assert_eq!(renderer.focused_pagination, None);
    }
}
