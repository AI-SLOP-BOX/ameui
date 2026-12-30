use super::*;

impl WidgetRenderer {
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
        self.focused_pagination = None;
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
