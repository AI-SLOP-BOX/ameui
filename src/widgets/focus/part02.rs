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
        ) -> Option<(
            String,
            crate::view::NodePath,
            usize,
            usize,
            u32,
            bool,
            Option<crate::view::AdaptiveGridSpec>,
        )> {
            if let ViewKind::VirtualList {
                height: _,
                row_height,
                start_index,
                total_count,
                source_id: Some(source_id),
                grid,
                variable_height,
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
                            *variable_height,
                            *grid,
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

        let Some((
            _source_id,
            list_identity,
            current_index,
            total_count,
            row_height,
            variable_height,
            grid,
        )) = find_virtual_list(&tree.root, &identity)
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
        let row_h = row_height as f32;
        let spacing = grid.map_or(0.0, |spec| spec.spacing as f32);
        let columns = grid.map_or(1, |spec| {
            crate::layout::AdaptiveGridMetrics::resolve(
                bounds.width.max(1.0),
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                total_count.max(1),
            )
            .map_or(1, |metrics| metrics.columns)
            .max(1)
        });
        let measured_height = |index: usize| -> f32 {
            self.virtual_row_heights
                .get(&(list_identity.clone(), index))
                .copied()
                .unwrap_or(row_h)
        };
        let row_top = |index: usize| -> f32 {
            if grid.is_some() {
                let row = index / columns;
                row as f32 * (row_h + spacing)
            } else if variable_height {
                (0..index).map(measured_height).sum()
            } else {
                index as f32 * row_h
            }
        };
        let target_start = row_top(target_index);
        let target_height = if grid.is_some() || !variable_height {
            row_h
        } else {
            measured_height(target_index)
        };
        let visible_end = bounds.motion.get().offset + bounds.height;
        let next_offset = if target_start < bounds.motion.get().offset {
            target_start
        } else if target_start + target_height > visible_end {
            target_start + target_height - bounds.height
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
        self.invalidate_paint_cache();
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
        if !self.overlay_allows_identity(&target.identity) {
            return false;
        }
        if let Some(scope) = self.focus_trap_scope()
            && !crate::dsl_runtime_parity::scope_contains(&target.identity, &scope)
        {
            return false;
        }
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
        self.invalidate_paint_cache();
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
    fn virtual_grid_keyboard_scroll_uses_grid_rows() {
        use crate::view::{AdaptiveGridSpec, StableKey, View};

        let total = 100;
        let rows = (0..total).map(|index| {
            (
                StableKey::from(index as u64),
                View::Text(format!("Item {index}")),
            )
        });
        let tree = View::virtual_list_grid_windowed(
            100,
            50,
            0,
            total,
            0,
            "rows",
            AdaptiveGridSpec {
                min_item_width: 80,
                max_item_width: None,
                max_columns: 4,
                spacing: 5,
            },
            rows,
        )
        .build()
        .expect("grid builds")
        .tree;
        let columns = crate::layout::AdaptiveGridMetrics::resolve(400.0, 80, None, 4, 5, total)
            .unwrap()
            .columns
            .max(1);
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 400,
                    height: 400,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("draws");
        renderer.focused_button = Some(tree.root.children[columns - 1].identity.clone());
        assert!(renderer.scroll_focused_virtual_neighbor(
            1,
            crate::event::KeyModifiers::default(),
            crate::platform::DesktopPlatform::current(),
        ));
        let offset = renderer.scroll_bounds[0].motion.get().offset;
        let expected = 5.0_f32;
        assert!(
            (offset - expected).abs() < 0.01,
            "next grid row must align to the viewport bottom: offset={offset}, expected={expected}"
        );
    }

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

    #[test]
    fn accessibility_focus_respects_open_select_and_palette_traps() {
        use crate::view::NodePathSegment;
        let path = |segments: &[u32]| crate::view::NodePath {
            segments: segments
                .iter()
                .copied()
                .map(NodePathSegment::Slot)
                .collect(),
        };
        let scope = path(&[1]);
        let inside = path(&[1, 0]);
        let outside = path(&[2, 0]);
        let mut renderer = WidgetRenderer::new();
        renderer.focus_order.push(FocusTarget {
            id: ViewId(10),
            identity: inside.clone(),
            is_text_field: false,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });
        renderer.focus_order.push(FocusTarget {
            id: ViewId(20),
            identity: outside,
            is_text_field: false,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });
        renderer.open_select = Some(scope.clone());
        assert!(!renderer.focus_accessibility_node(ViewId(20)));
        assert_eq!(renderer.focused_identity(), None);
        assert!(renderer.focus_accessibility_node(ViewId(10)));
        assert_eq!(renderer.focused_identity(), Some(&inside));
        renderer.clear_focus();
        renderer.open_select = None;
        renderer.active_palette = Some(scope);
        assert!(!renderer.focus_accessibility_node(ViewId(20)));
        assert_eq!(renderer.focused_identity(), None);
    }
}
