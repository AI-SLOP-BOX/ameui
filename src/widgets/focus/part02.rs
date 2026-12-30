use super::*;

impl WidgetRenderer {
    /// Moves keyboard focus between visible items in the same selection group.
    /// This gives Tree rows and selectable Table rows predictable Up/Down
    /// behavior while leaving text editing and dropdown navigation untouched.
    pub fn move_focused_selection(
        &mut self,
        direction: i32,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if direction == 0 {
            return None;
        }
        let (targets, index) = self.selection_targets_in_current_group()?;
        self.seed_selection_anchor_for_shift(modifiers, &targets, index);
        let next_index = if direction < 0 {
            index.checked_sub(1)?
        } else {
            index.checked_add(1).filter(|next| *next < targets.len())?
        };
        let target = targets.get(next_index)?.clone();
        self.apply_selection_focus_target(target, modifiers, platform)
    }

    /// Moves keyboard focus by multiple rows in the same selection group
    /// (PageUp/PageDown). Stops at the first/last row instead of wrapping.
    pub fn move_focused_selection_by(
        &mut self,
        direction: i32,
        count: usize,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if direction == 0 || count == 0 {
            return None;
        }
        let (targets, index) = self.selection_targets_in_current_group()?;
        self.seed_selection_anchor_for_shift(modifiers, &targets, index);
        let next_index = if direction < 0 {
            index.saturating_sub(count)
        } else {
            index
                .saturating_add(count)
                .min(targets.len().saturating_sub(1))
        };
        if next_index == index {
            return None;
        }
        let target = targets.get(next_index)?.clone();
        self.apply_selection_focus_target(target, modifiers, platform)
    }

    /// Jumps keyboard focus to the first or last item in the current
    /// selection group (Home/End) and returns the host-owned selection request.
    pub fn move_focused_selection_to_edge(
        &mut self,
        reverse: bool,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let (targets, index) = self.selection_targets_in_current_group()?;
        self.seed_selection_anchor_for_shift(modifiers, &targets, index);
        let next_index = if reverse {
            0
        } else {
            targets.len().saturating_sub(1)
        };
        if next_index == index {
            return None;
        }
        let target = targets.get(next_index)?.clone();
        self.apply_selection_focus_target(target, modifiers, platform)
    }

    /// Scrolls the next virtualized selection row into the mounted range when
    /// the current keyboard move reaches the edge of the rows currently built.
    /// Once the redraw materializes that row, the pending move is replayed
    /// through normal focus and host-selection paths.
    pub(crate) fn scroll_focused_virtual_neighbor(
        &mut self,
        direction: i32,
        _modifiers: KeyModifiers,
        _platform: crate::platform::DesktopPlatform,
    ) -> bool {
        if direction == 0 {
            return false;
        }
        let Some(identity) = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref())
            .cloned()
        else {
            return false;
        };
        let Some(tree) = self.last_painted_tree.as_ref() else {
            return false;
        };

        fn find_virtual_list(
            node: &ViewNode,
            target: &crate::view::NodePath,
        ) -> Option<(String, crate::view::NodePath, usize, usize, u32, u32)> {
            if let ViewKind::VirtualList {
                height,
                row_height,
                start_index,
                total_count,
                source_id: Some(source_id),
                ..
            } = &node.kind
            {
                for (local_index, child) in node.children.iter().enumerate() {
                    if contains_identity(child, target) {
                        return Some((
                            source_id.clone(),
                            node.identity.clone(),
                            start_index + local_index,
                            *total_count,
                            *row_height,
                            *height,
                        ));
                    }
                }
            }
            node.children
                .iter()
                .find_map(|child| find_virtual_list(child, target))
        }

        fn contains_identity(node: &ViewNode, target: &crate::view::NodePath) -> bool {
            &node.identity == target
                || node
                    .children
                    .iter()
                    .any(|child| contains_identity(child, target))
        }

        let Some((_source_id, list_identity, current_index, total_count, row_height, _height)) =
            find_virtual_list(&tree.root, &identity)
        else {
            return false;
        };
        let Some(target_index) = (if direction < 0 {
            current_index.checked_sub(1)
        } else {
            current_index
                .checked_add(1)
                .filter(|index| *index < total_count)
        }) else {
            return false;
        };
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.identity == list_identity && !bounds.horizontal)
        else {
            return false;
        };
        let target_start = target_index as f32 * row_height as f32;
        let visible_end = bounds.motion.get().offset + bounds.height;
        let next_offset = if target_start < bounds.motion.get().offset {
            target_start
        } else if target_start + row_height as f32 > visible_end {
            target_start + row_height as f32 - bounds.height
        } else {
            return false;
        }
        .clamp(0.0, bounds.max_offset.max(0.0));
        let motion = bounds.motion.get();
        if motion.offset == next_offset {
            return false;
        }
        bounds.motion.set(ScrollMotion {
            offset: next_offset,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            ..motion
        });
        true
    }

    pub(crate) fn focus_accessibility_node(&mut self, id: ViewId) -> bool {
        let Some(target) = self
            .focus_order
            .iter()
            .find(|target| target.id == id)
            .cloned()
        else {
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
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.last_insert = None;
                    editor.last_insert_cursor = None;
                });
            }
        }
        self.ensure_focus_visible(&target.identity);
        true
    }

    /// Returns the identity path of the currently focused interactive widget.
    pub fn focused_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_identity_path()
    }

    /// Programmatically focuses an existing interactive target by stable
    /// [`crate::view::NodePath`], revealing it inside scroll containers and
    /// keeping text-editor caret/preedit state in sync.
    ///
    /// Returns `false` when the target is absent, disabled (not in
    /// `focus_order`), or occluded by an active overlay/modal.
    pub fn focus_target(&mut self, identity: &crate::view::NodePath) -> bool {
        if !self.overlay_allows_identity(identity) {
            return false;
        }
        let Some(target) = self
            .focus_order
            .iter()
            .find(|target| &target.identity == identity)
            .cloned()
        else {
            return false;
        };
        let id = target.id;
        let ok = self.focus_accessibility_node(id);
        if ok {
            if target.is_text_field {
                self.caret_visible = true;
            }
            self.invalidate_paint_cache();
        }
        ok
    }

    /// Clears focus across all interactive widget categories.
    /// Returns `true` if any widget was previously focused.
    pub fn clear_focus(&mut self) -> bool {
        let had_focus = self.focused_identity_path().is_some();
        self.blur_focused_text_field_for(None);
        self.focused_text_field = None;
        self.focused_button = None;
        self.focused_slider = None;
        self.focused_timeline = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.focused_pagination = None;
        if had_focus {
            self.caret_visible = false;
            self.invalidate_paint_cache();
        }
        had_focus
    }
}

#[cfg(test)]
mod focus_target_tests {
    use super::*;
    use crate::view::{View, ViewId};

    #[test]
    fn focus_target_moves_between_widgets_and_clear_focus_resets() {
        let tree = View::VStack(vec![
            View::Text("first".to_owned()),
            View::Text("second".to_owned()),
            View::Text("missing".to_owned()),
        ])
        .build()
        .expect("builds")
        .tree;
        let first = tree.root.children[0].identity.clone();
        let second = tree.root.children[1].identity.clone();
        let missing = tree.root.children[2].identity.clone();

        let mut renderer = WidgetRenderer::new();
        renderer.focus_order.push(FocusTarget {
            id: ViewId(1),
            identity: first,
            is_text_field: true,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });
        renderer.focus_order.push(FocusTarget {
            id: ViewId(2),
            identity: second.clone(),
            is_text_field: true,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });

        assert!(renderer.focus_target(&second));
        assert_eq!(renderer.focused_identity(), Some(&second));
        assert!(!renderer.focus_target(&missing));
        assert_eq!(renderer.focused_identity(), Some(&second));
        assert!(renderer.clear_focus());
        assert_eq!(renderer.focused_identity(), None);
        assert!(!renderer.clear_focus());
    }
}
