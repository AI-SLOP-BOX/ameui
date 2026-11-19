use super::*;

impl WidgetRenderer {
    fn focus_policy_for(&self, identity: &crate::view::NodePath) -> crate::view::FocusPolicy {
        self.focus_policies
            .get(identity)
            .copied()
            .unwrap_or_default()
    }

    fn focus_rect(&self, identity: &crate::view::NodePath) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|b| [b.x, b.y, b.width, b.height])
            .or_else(|| {
                self.text_field_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.select_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.selection_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.table_cell_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.slider_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.split_pane_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .or_else(|| {
                self.drag_source_bounds
                    .iter()
                    .find(|b| &b.identity == identity)
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
    }

    /// Moves focus to the nearest visible focusable target in a cardinal direction.
    /// Candidates must be in the requested half-plane; alignment is preferred
    /// over a closer target far off-axis to make grid movement predictable.
    pub fn move_focus_direction(&mut self, dx: i32, dy: i32) -> bool {
        let Some(current) = self.focused_identity().cloned() else {
            return false;
        };
        let Some([x, y, width, height]) = self.focus_rect(&current) else {
            return false;
        };
        let origin = (x + width * 0.5, y + height * 0.5);
        let trap_scope = self
            .focus_scope_bounds
            .iter()
            .filter(|scope| scope.trap && current.segments.starts_with(&scope.identity.segments))
            .max_by_key(|scope| scope.identity.segments.len())
            .map(|scope| scope.identity.clone());
        let mut best: Option<(f32, FocusTarget)> = None;
        for target in &self.focus_order {
            if target.identity == current
                || self.focus_policy_for(&target.identity) == crate::view::FocusPolicy::None
                || self.focus_policy_for(&target.identity) == crate::view::FocusPolicy::ClickOnly
                || trap_scope
                    .as_ref()
                    .is_some_and(|scope| !target.identity.segments.starts_with(&scope.segments))
            {
                continue;
            }
            let Some([tx, ty, tw, th]) = self.focus_rect(&target.identity) else {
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
        self.apply_focus_target(&target);
        self.ensure_focus_visible(&target.identity);
        true
    }

    fn apply_focus_target(&mut self, target: &FocusTarget) {
        let identity = &target.identity;
        self.focused_text_field = target.is_text_field.then(|| identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| identity.clone());
        self.focused_slider = target.is_slider.then(|| identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| identity.clone());
        self.update_focus_actions();
        self.update_focused_tooltip();
    }

    pub(in crate::widgets) fn clear_modal_background_interactions(&mut self) {
        self.canvas_bounds.clear();
        self.button_bounds.clear();
        self.slider_bounds.clear();
        self.select_bounds.clear();
        self.open_select = None;
        self.context_menu_bounds.clear();
        self.open_context_menu = None;
        self.selection_bounds.clear();
        self.table_cell_bounds.clear();
        self.card_bounds.clear();
        self.split_pane_bounds.clear();
        self.table_column_resize_bounds.clear();
        self.drag_source_bounds.clear();
        self.drop_target_bounds.clear();
        self.gesture_surface_bounds.clear();
        self.backdrop_blur_bounds.clear();
        self.backdrop_blur_images.clear();
        self.hover_action_bounds.clear();
        self.focus_action_bounds.clear();
        self.text_field_bounds.clear();
        self.focus_order.clear();
        self.focus_scope_bounds.clear();
        self.scroll_bounds.clear();
        self.overlay_dismiss_bounds.clear();
        self.focused_text_field = None;
        self.focused_button = None;
        self.focused_slider = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.pending_overlay_dismiss = None;
        self.modal_overlay_identity = None;
        self.update_focused_tooltip();
    }

    pub(in crate::widgets) fn retain_top_modal_interactions(&mut self) {
        let Some(scope) = self.modal_interaction_scope.as_ref() else {
            return;
        };
        let is_inside =
            |identity: &crate::view::NodePath| identity.segments.starts_with(&scope.segments);

        self.canvas_bounds
            .retain(|(_, _, identity)| is_inside(identity));
        self.button_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.tooltip_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        let modal_identity = self.modal_overlay_identity.clone();
        self.overlay_dismiss_bounds
            .retain(|bounds| modal_identity.as_ref() == Some(&bounds.identity));
        self.slider_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.select_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.context_menu_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.selection_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.card_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.split_pane_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.drag_source_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.drop_target_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.hover_action_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.focus_action_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.text_field_bounds
            .retain(|bounds| is_inside(&bounds.identity));
        self.focus_order
            .retain(|target| is_inside(&target.identity));
        self.focus_scope_bounds
            .retain(|scope| is_inside(&scope.identity));
        self.scroll_bounds
            .retain(|bounds| is_inside(&bounds.identity));

        if self
            .open_select
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.open_select = None;
        }
        if self
            .open_context_menu
            .as_ref()
            .is_some_and(|menu| !is_inside(&menu.identity))
        {
            self.open_context_menu = None;
        }
        if self
            .pending_overlay_dismiss
            .as_ref()
            .is_some_and(|identity| modal_identity.as_ref() != Some(identity))
        {
            self.pending_overlay_dismiss = None;
        }
        if self
            .visible_tooltip
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.visible_tooltip = None;
        }
        if self
            .tooltip_hover_since
            .as_ref()
            .is_some_and(|hover| !is_inside(&hover.identity))
        {
            self.tooltip_hover_since = None;
        }
        if self
            .focused_tooltip_since
            .as_ref()
            .is_some_and(|tooltip| !is_inside(&tooltip.identity))
        {
            self.focused_tooltip_since = None;
        }
        if self
            .focused_text_field
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.focused_text_field = None;
        }
        if self
            .focused_button
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.focused_button = None;
        }
        if self
            .focused_slider
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.focused_slider = None;
        }
        if self
            .focused_split_pane
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.focused_split_pane = None;
        }
        if self
            .focused_drag_source
            .as_ref()
            .is_some_and(|identity| !is_inside(identity))
        {
            self.focused_drag_source = None;
        }
    }

    pub(in crate::widgets) fn focused_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
    }

    /// Expose the current semantic focus target to headless tests and tooling.
    /// This returns the retained identity instead of deriving focus from paint
    /// bounds, which can overlap or be absent for offscreen virtualized nodes.
    #[cfg(any(feature = "testing", test))]
    pub(crate) fn focused_node_path(&self) -> Option<&crate::view::NodePath> {
        self.focused_identity()
    }

    pub(in crate::widgets) fn restore_overlay_focus(&mut self) {
        let Some(identity) = self.overlay_focus_restore.take() else {
            return;
        };
        if self.modal_overlay_active
            && !self
                .modal_interaction_scope
                .as_ref()
                .is_some_and(|scope| identity.segments.starts_with(&scope.segments))
        {
            self.overlay_focus_restore = Some(identity);
            return;
        }
        let Some(target) = self
            .focus_order
            .iter()
            .find(|target| target.identity == identity)
            .cloned()
        else {
            return;
        };
        self.focused_text_field = target.is_text_field.then(|| identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| identity.clone());
        self.focused_slider = target.is_slider.then(|| identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| identity.clone());
        self.focused_drag_source = target.is_drag_source.then_some(identity);
        self.update_focus_actions();
        self.update_focused_tooltip();
    }

    pub(in crate::widgets) fn record_modal_focus_return(
        &mut self,
        overlay: &crate::view::NodePath,
        focus_return: bool,
    ) {
        let focus = if focus_return {
            self.modal_focus_returns
                .iter()
                .find(|(identity, _)| identity == overlay)
                .and_then(|(_, focus)| focus.clone())
                .or_else(|| self.focused_identity().cloned())
                .or_else(|| self.modal_focus_frame_origin.clone())
        } else {
            None
        };
        self.rendered_modal_focus_returns
            .push((overlay.clone(), focus));
    }

    pub(in crate::widgets) fn finish_modal_focus_frame(&mut self) {
        let old = std::mem::take(&mut self.modal_focus_returns);
        let new = std::mem::take(&mut self.rendered_modal_focus_returns);
        let common = old
            .iter()
            .zip(&new)
            .take_while(|((old_id, _), (new_id, _))| old_id == new_id)
            .count();
        if common < old.len() {
            let restore = if new.is_empty() {
                old.first().and_then(|(_, focus)| focus.clone())
            } else {
                old.get(common).and_then(|(_, focus)| focus.clone())
            };
            if restore.is_some() {
                self.overlay_focus_restore = restore;
            }
        }
        self.modal_focus_returns = new;
    }

    pub(in crate::widgets) fn update_focus_actions(&mut self) {
        let focused = self.focused_identity().cloned();
        let mut next = self
            .focus_action_bounds
            .iter()
            .filter(|bounds| {
                focused.as_ref().is_some_and(|focused| {
                    bounds.identity.segments.len() <= focused.segments.len()
                        && bounds
                            .identity
                            .segments
                            .iter()
                            .zip(&focused.segments)
                            .all(|(ancestor, child)| ancestor == child)
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        next.sort_by_key(|bounds| bounds.identity.segments.len());
        let next_identities = next
            .iter()
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();

        let mut exits = self
            .active_focus_actions
            .keys()
            .filter(|identity| !next_identities.contains(*identity))
            .cloned()
            .collect::<Vec<_>>();
        exits.sort_by_key(|identity| std::cmp::Reverse(identity.segments.len()));
        for identity in exits {
            if let Some((id, Some(action_id))) = self.active_focus_actions.remove(&identity) {
                self.pending_focus_actions.push((id, action_id));
            } else {
                self.active_focus_actions.remove(&identity);
            }
        }

        for bounds in next {
            if self.active_focus_actions.contains_key(&bounds.identity) {
                continue;
            }
            if let Some(action_id) = bounds.enter_action_id {
                self.pending_focus_actions.push((bounds.id, action_id));
            }
            self.active_focus_actions
                .insert(bounds.identity, (bounds.id, bounds.exit_action_id));
        }
    }

    pub(crate) fn take_focus_actions(&mut self) -> Vec<(ViewId, String)> {
        std::mem::take(&mut self.pending_focus_actions)
    }

    pub fn set_focus_at(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let next = self
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| {
                self.focus_policy_for(&field.identity) != crate::view::FocusPolicy::None
                    && self.focus_policy_for(&field.identity) != crate::view::FocusPolicy::TabOnly
                    && contains_field(field, x, y)
            })
            .map(|field| field.identity.clone());
        let button = self.button_bounds.iter().rev().find(|button| {
            !button.disabled
                && self.focus_policy_for(&button.identity) != crate::view::FocusPolicy::None
                && self.focus_policy_for(&button.identity) != crate::view::FocusPolicy::TabOnly
                && contains(button, x, y)
        });
        let next_button = button.map(|button| button.identity.clone());
        let select = self.select_bounds.iter().rev().find(|select| {
            !select.disabled
                && self.focus_policy_for(&select.identity) != crate::view::FocusPolicy::None
                && self.focus_policy_for(&select.identity) != crate::view::FocusPolicy::TabOnly
                && x >= f64::from(select.x)
                && y >= f64::from(select.y)
                && x < f64::from(select.x + select.width)
                && y < f64::from(select.y + select.height)
                && select.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        let next_button = next_button.or_else(|| select.map(|select| select.identity.clone()));
        let next_slider = self
            .slider_bounds
            .iter()
            .rev()
            .find(|slider| {
                !slider.disabled
                    && self.focus_policy_for(&slider.identity) != crate::view::FocusPolicy::None
                    && self.focus_policy_for(&slider.identity) != crate::view::FocusPolicy::TabOnly
                    && contains_slider(slider, x, y)
            })
            .map(|slider| slider.identity.clone());
        let next_split_pane = self
            .split_pane_bounds
            .iter()
            .rev()
            .find(|split| {
                self.focus_policy_for(&split.identity) != crate::view::FocusPolicy::None
                    && self.focus_policy_for(&split.identity) != crate::view::FocusPolicy::TabOnly
                    && split_divider_contains(split, x, y)
            })
            .map(|split| split.identity.clone());
        let next_drag_source = self
            .drag_source_bounds
            .iter()
            .rev()
            .find(|source| {
                self.focus_policy_for(&source.identity) != crate::view::FocusPolicy::None
                    && self.focus_policy_for(&source.identity) != crate::view::FocusPolicy::TabOnly
                    && contains_drag_source(source, x, y)
            })
            .map(|source| source.identity.clone());
        let changed = self.focused_text_field != next
            || self.focused_button != next_button
            || self.focused_slider != next_slider
            || self.focused_split_pane != next_split_pane
            || self.focused_drag_source != next_drag_source;
        self.focused_text_field = next;
        if changed && self.focused_text_field.is_some() {
            self.caret_visible = true;
        }
        self.focused_button = next_button;
        self.focused_slider = next_slider;
        self.focused_split_pane = next_split_pane;
        self.focused_drag_source = next_drag_source;
        self.update_focus_actions();
        self.update_focused_tooltip();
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

    /// Gives right-click editing menus their text target without collapsing an
    /// existing selection in the same field; users commonly right-click a
    /// selected word before choosing Copy or Cut.
    pub(crate) fn focus_for_text_context_menu(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| field.editable && contains_field(field, x, y))
            .cloned()
        else {
            return false;
        };
        if self.focused_text_field.as_ref() == Some(&field.identity) {
            let editor = field.editor.get();
            let (start, end) = crate::widgets::text_edit::selection_range(&editor, &field.value);
            if start != end {
                return true;
            }
        }
        self.set_focus_at(x, y)
    }

    /// Focus an editable text control by identity for deterministic headless
    /// tests that address controls semantically instead of synthesizing a
    /// platform pointer event.
    #[cfg(any(feature = "testing", test))]
    pub(crate) fn focus_text_input_by_id(&mut self, id: ViewId) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|field| field.id == id && field.editable)
        else {
            return false;
        };
        let identity = field.identity.clone();
        if self.focus_policy_for(&identity) == crate::view::FocusPolicy::None {
            return false;
        }
        field.editor.update(|editor| {
            editor.cursor = field.value.len();
            editor.anchor = field.value.len();
            editor.preferred_x = None;
            editor.preedit.clear();
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.focused_text_field = Some(identity);
        self.focused_button = None;
        self.focused_slider = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.caret_visible = true;
        self.update_focus_actions();
        self.update_focused_tooltip();
        true
    }

    /// Moves focus through the visible buttons and text fields in tree order.
    pub fn move_focus(&mut self, reverse: bool) -> bool {
        if self.focus_order.is_empty() {
            return false;
        }
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref());
        let trap_scope = current.and_then(|identity| {
            self.focus_scope_bounds
                .iter()
                .filter(|scope| {
                    scope.trap && identity.segments.starts_with(&scope.identity.segments)
                })
                .max_by_key(|scope| scope.identity.segments.len())
                .map(|scope| scope.identity.clone())
        });
        let targets = self
            .focus_order
            .iter()
            .filter(|target| {
                !matches!(
                    self.focus_policy_for(&target.identity),
                    crate::view::FocusPolicy::ClickOnly | crate::view::FocusPolicy::None
                ) && trap_scope
                    .as_ref()
                    .is_none_or(|scope| target.identity.segments.starts_with(&scope.segments))
            })
            .collect::<Vec<_>>();
        if targets.is_empty() {
            return false;
        }
        let index = current.and_then(|identity| {
            targets
                .iter()
                .position(|target| target.identity == *identity)
        });
        let next = match (index, reverse) {
            (Some(0), true) => targets.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % targets.len(),
            (None, true) => targets.len() - 1,
            (None, false) => 0,
        };
        let target = targets[next].clone();
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        if let Some(selection) = self
            .selection_bounds
            .iter()
            .find(|selection| selection.identity == target.identity)
        {
            self.selection_anchors
                .entry(selection.group.clone())
                .or_insert_with(|| selection.key.clone());
        } else if let Some(button) = self.button_bounds.iter().find(|button| {
            button.identity == target.identity
                && button.selection_group.is_some()
                && button.selection_key.is_some()
        }) {
            self.selection_anchors
                .entry(button.selection_group.clone().expect("checked above"))
                .or_insert_with(|| button.selection_key.clone().expect("checked above"));
        }
        self.update_focus_actions();
        self.update_focused_tooltip();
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

    #[cfg(feature = "accessibility")]
    pub(crate) fn focus_accessibility_node(&mut self, id: ViewId) -> bool {
        let Some(target) = self
            .focus_order
            .iter()
            .find(|target| target.id == id)
            .cloned()
        else {
            return false;
        };
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        self.update_focus_actions();
        self.update_focused_tooltip();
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
}
