use super::*;

impl WidgetRenderer {
    /// Clears preedit state and cancels IME composition on the previously
    /// focused text field unless it is also the next focus target.
    pub(crate) fn blur_focused_text_field_for(
        &mut self,
        keep_identity: Option<&crate::view::NodePath>,
    ) {
        if self.focused_text_field.as_ref() == keep_identity {
            return;
        }
        let previous = self
            .focused_text_field
            .as_ref()
            .and_then(|path| {
                self.text_field_bounds
                    .iter()
                    .find(|field| &field.identity == path)
            })
            .cloned();
        if let Some(previous) = previous {
            previous.editor.update(|editor| {
                editor.preedit.clear();
                editor.preedit_cursor = None;
            });
            self.machines.ime.cancel();
        }
    }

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

    /// Effective trap for keyboard navigation. An active modal trap wins over
    /// background `.focus_scope` boundaries; a declared `.focus_scope` nested
    /// inside the active modal (or when no modal is open) still applies.
    pub(crate) fn focus_scope_for_navigation(
        &self,
        scopes: &[crate::view::NodePath],
    ) -> Option<crate::view::NodePath> {
        let modal = self.focus_trap_scope();
        let declared = self
            .focused_identity_path()
            .and_then(|id| crate::dsl_runtime_parity::innermost_scope(id, scopes));
        match (modal, declared) {
            (Some(modal_scope), Some(declared_scope))
                if crate::dsl_runtime_parity::scope_contains(declared_scope, &modal_scope) =>
            {
                Some(declared_scope.clone())
            }
            (Some(modal_scope), _) => Some(modal_scope),
            (None, Some(declared_scope)) => Some(declared_scope.clone()),
            (None, None) => None,
        }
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
            .find(|field| field.editable && self.overlay_allows_identity(&field.identity))
            .map(|field| field.identity.clone());
        match identity {
            Some(id) => {
                self.blur_focused_text_field_for(Some(&id));
                self.focused_text_field = Some(id);
                self.focused_button = None;
                self.focused_slider = None;
                self.focused_timeline = None;
                self.focused_split_pane = None;
                self.focused_drag_source = None;
                self.focused_pagination = None;
                self.caret_visible = true;
                self.invalidate_paint_cache();
                true
            }
            None => false,
        }
    }

    pub fn set_focus_at(&mut self, x: f64, y: f64) -> bool {
        self.set_focus_at_with_modifiers(x, y, false)
    }

    pub fn set_focus_at_with_modifiers(&mut self, x: f64, y: f64, extend_selection: bool) -> bool {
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
        let split_direction = self.text_direction;
        let next_split_pane = self
            .split_pane_hit_index
            .candidates_transformed(
                self.split_pane_bounds.len(),
                |index| {
                    let split = &self.split_pane_bounds[index];
                    (
                        [split.x, split.y, split.width, split.height],
                        split.paint_transform,
                    )
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|split| split_divider_contains(split, x, y, split_direction))
            .map(|split| split.identity.clone());
        let next_pagination = self
            .pagination_hit_index
            .candidates_transformed(
                self.pagination_bounds.len(),
                |index| {
                    let pagination = &self.pagination_bounds[index];
                    (
                        [
                            pagination.x,
                            pagination.y,
                            pagination.width,
                            pagination.height,
                        ],
                        pagination.paint_transform,
                    )
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.pagination_bounds.get(index))
            .find(|bounds| contains_pagination(bounds, x, y))
            .map(|bounds| bounds.identity.clone());
        let next_drag_source = self
            .drag_source_hit_index
            .candidates_transformed(
                self.drag_source_bounds.len(),
                |index| {
                    let source = &self.drag_source_bounds[index];
                    (
                        [source.x, source.y, source.width, source.height],
                        source.paint_transform,
                    )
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
        if self.focused_text_field != next && self.focused_text_field.is_some() {
            if let Some(old) = self
                .focused_text_field
                .as_ref()
                .and_then(|path| {
                    self.text_field_bounds
                        .iter()
                        .find(|field| &field.identity == path)
                })
                .cloned()
            {
                old.editor.update(|editor| {
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                });
            }
            self.machines.ime.cancel();
        }
        self.focused_text_field = next;
        if self.focused_text_field.is_some() {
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
            let had_block_selection = field.editor.with(|editor| {
                editor.block_selection.is_some() || editor.block_selection_anchor.is_some()
            });
            field.editor.update(|editor| {
                editor.cursor = nearest;
                if !keep_anchor {
                    editor.anchor = nearest;
                }
                editor.preferred_x = None;
                editor.preedit.clear();
                editor.preedit_cursor = None;
                editor.last_insert = None;
                editor.last_insert_cursor = None;
                editor.block_selection = None;
                editor.block_selection_anchor = None;
            });
            self.machines.selection.abort();
            if had_block_selection {
                self.invalidate_paint_cache();
            }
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
        let next_order_index =
            crate::dsl_runtime_parity::cycle_focus_index(index, order.len(), reverse)
                .expect("non-empty focus ring");
        let target = self.focus_order[order[next_order_index]].clone();
        if let Some(old) = self
            .focused_text_field
            .as_ref()
            .and_then(|path| {
                self.text_field_bounds
                    .iter()
                    .find(|field| &field.identity == path)
            })
            .cloned()
            && self.focused_text_field.as_ref() != target.is_text_field.then_some(&target.identity)
        {
            old.editor.update(|editor| {
                editor.preedit.clear();
                editor.preedit_cursor = None;
            });
            self.machines.ime.cancel();
        }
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
        if target.is_text_field {
            self.caret_visible = true;
            if let Some(field) = self
                .text_field_bounds
                .iter()
                .find(|field| field.identity == target.identity)
            {
                let end = field.value.len();
                field.editor.update(|editor| {
                    editor.cursor = end;
                    editor.anchor = end;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.last_insert = None;
                    editor.last_insert_cursor = None;
                });
            }
        }
        self.ensure_focus_visible(&target.identity);
        self.invalidate_paint_cache();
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
            .or_else(|| {
                self.timeline_bounds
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
        self.blur_focused_text_field_for(target.is_text_field.then_some(&target.identity));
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
        if target.is_text_field {
            self.caret_visible = true;
            if let Some(field) = self
                .text_field_bounds
                .iter()
                .find(|field| field.identity == target.identity)
            {
                let end = field.value.len();
                field.editor.update(|editor| {
                    editor.cursor = end;
                    editor.anchor = end;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.last_insert = None;
                    editor.last_insert_cursor = None;
                });
            }
        }
        self.ensure_focus_visible(&target.identity);
        self.invalidate_paint_cache();
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusStateSnapshot {
    pub(crate) focused_text_field: Option<crate::view::NodePath>,
    pub(crate) focused_button: Option<crate::view::NodePath>,
    pub(crate) focused_slider: Option<crate::view::NodePath>,
    pub(crate) focused_canvas_item: Option<(String, usize)>,
    pub(crate) focused_timeline: Option<crate::view::NodePath>,
    pub(crate) focused_split_pane: Option<crate::view::NodePath>,
    pub(crate) focused_drag_source: Option<crate::view::NodePath>,
    pub(crate) focused_pagination: Option<crate::view::NodePath>,
}

impl WidgetRenderer {
    pub(crate) fn snapshot_focus_state(&self) -> FocusStateSnapshot {
        FocusStateSnapshot {
            focused_text_field: self.focused_text_field.clone(),
            focused_button: self.focused_button.clone(),
            focused_slider: self.focused_slider.clone(),
            focused_canvas_item: self.focused_canvas_item.clone(),
            focused_timeline: self.focused_timeline.clone(),
            focused_split_pane: self.focused_split_pane.clone(),
            focused_drag_source: self.focused_drag_source.clone(),
            focused_pagination: self.focused_pagination.clone(),
        }
    }

    pub(crate) fn restore_focus_state(&mut self, snapshot: FocusStateSnapshot) {
        self.focused_text_field = snapshot.focused_text_field;
        self.focused_button = snapshot.focused_button;
        self.focused_slider = snapshot.focused_slider;
        self.focused_canvas_item = snapshot.focused_canvas_item;
        self.focused_timeline = snapshot.focused_timeline;
        self.focused_split_pane = snapshot.focused_split_pane;
        self.focused_drag_source = snapshot.focused_drag_source;
        self.focused_pagination = snapshot.focused_pagination;
        self.invalidate_paint_cache();
    }
}

#[path = "part01_selection.rs"]
mod part01_selection;

#[cfg(test)]
#[path = "part01_tests.rs"]
mod focus_scope_tests;

impl WidgetRenderer {
    /// Programmatically moves focus to an existing enabled text field or button
    /// identified by its stable `NodePath`, returning `true` when applied (#1228).
    pub fn request_focus_by_path(&mut self, identity: &crate::view::NodePath) -> bool {
        if !self.overlay_allows_identity(identity) {
            return false;
        }
        if let Some(scope) = self.focus_trap_scope()
            && !crate::dsl_runtime_parity::scope_contains(identity, &scope)
        {
            return false;
        }
        if let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|b| &b.identity == identity && b.editable)
            .cloned()
        {
            self.clear_focus();
            self.set_focused_text_field(Some(field.identity));
            self.caret_visible = true;
            let end = field.value.len();
            field.editor.update(|editor| {
                editor.cursor = end;
                editor.anchor = end;
                editor.preedit.clear();
                editor.preedit_cursor = None;
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
            self.invalidate_paint_cache();
            return true;
        }
        if let Some(btn) = self
            .button_bounds
            .iter()
            .find(|b| &b.identity == identity && !b.disabled)
            .cloned()
        {
            self.clear_focus();
            self.focused_button = Some(btn.identity);
            self.invalidate_paint_cache();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod programmatic_focus_tests {
    use super::*;

    #[test]
    fn request_focus_by_path_returns_false_for_missing_target_and_clear_resets() {
        let mut renderer = WidgetRenderer::new();
        let missing = crate::view::NodePath::default();
        assert!(!renderer.request_focus_by_path(&missing));
        renderer.clear_focus();
        assert!(renderer.focused_button.is_none());
    }
}
