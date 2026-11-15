use super::*;

fn collect_focus_metadata(
    node: &ViewNode,
    orders: &mut HashMap<crate::view::NodePath, i32>,
    policies: &mut HashMap<crate::view::NodePath, crate::view::FocusPolicy>,
) {
    if let Some(properties) = node.accessibility.as_ref() {
        if let Some(order) = properties.tab_order {
            orders.insert(node.identity.clone(), order);
        }
        if let Some(policy) = properties.focus_policy {
            policies.insert(node.identity.clone(), policy);
        }
    }
    for child in &node.children {
        collect_focus_metadata(child, orders, policies);
    }
}

fn is_text_leaf(kind: &ViewKind) -> bool {
    matches!(
        kind,
        ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::StyledText { .. }
    )
}

fn contains_action_button(node: &ViewNode) -> bool {
    matches!(node.kind, ViewKind::Button { .. }) || node.children.iter().any(contains_action_button)
}

fn is_flexible_heading_leaf(kind: &ViewKind) -> bool {
    matches!(
        kind,
        ViewKind::Text(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::StyledText { .. }
    )
}

fn collect_single_line_text_nodes(
    node: &ViewNode,
    inherited_single_line: bool,
    inherited_ellipsis: bool,
    inside_grid: bool,
    single_line_nodes: &mut HashSet<ViewId>,
    ellipsis_nodes: &mut HashSet<ViewId>,
) {
    if inherited_single_line && is_text_leaf(&node.kind) {
        single_line_nodes.insert(node.id);
    }
    if inherited_ellipsis && is_flexible_heading_leaf(&node.kind) {
        ellipsis_nodes.insert(node.id);
    }

    let status_content = node
        .accessibility
        .as_ref()
        .is_some_and(|properties| properties.role == Some(crate::view::AccessibilityRole::Status));
    let horizontal = matches!(
        node.kind,
        ViewKind::HStack
            | ViewKind::Stack {
                axis: crate::view::StackAxis::Horizontal,
                ..
            }
            | ViewKind::AlignedStack {
                axis: crate::view::StackAxis::Horizontal,
                ..
            }
    );
    let inside_grid = inside_grid
        || matches!(
            node.kind,
            ViewKind::Grid { .. } | ViewKind::AdaptiveGrid { .. }
        );
    for (index, child) in node.children.iter().enumerate() {
        // A compact row label should not wrap merely because its sibling is a
        // fixed-size control. Status labels are also deliberately single-line;
        // their enclosing pill computes a width from the full label.
        // Grid cells need to shrink to their assigned column; compact controls
        // elsewhere keep their single-line labels at natural width.
        // A horizontal row item can be a Card/VStack containing the actual
        // label several levels down (thumbnail + title/metadata + action).
        // Carry the row's min-content contract through those wrappers or
        // Taffy sees only an auto-sized column and may squeeze its text to 1px.
        // Padding is intentionally excluded: padded prose should use remaining
        // row width and wrap naturally when the row cannot fit it.
        let nested_row_label = horizontal
            && matches!(
                child.kind,
                ViewKind::VStack
                    | ViewKind::Stack {
                        axis: crate::view::StackAxis::Vertical,
                        ..
                    }
                    | ViewKind::AlignedStack {
                        axis: crate::view::StackAxis::Vertical,
                        ..
                    }
                    | ViewKind::Card
                    | ViewKind::CardStyled { .. }
                    | ViewKind::TextAlignment { .. }
                    | ViewKind::ActionCard { .. }
            );
        // In a heading/action row, let the label consume the space left by a
        // trailing button. After Flexbox resolves that width the renderer can
        // fit an ellipsis to it, while the button keeps its natural width.
        // Other compact rows retain their single-line label contract.
        let flexible_heading = horizontal
            && is_flexible_heading_leaf(&child.kind)
            && node.children[index + 1..]
                .iter()
                .any(contains_action_button);
        let single_line = !inside_grid
            && !flexible_heading
            && (status_content || (horizontal && is_text_leaf(&child.kind)) || nested_row_label);
        collect_single_line_text_nodes(
            child,
            inherited_single_line || single_line,
            inherited_ellipsis || flexible_heading,
            inside_grid,
            single_line_nodes,
            ellipsis_nodes,
        );
    }
}

impl WidgetRenderer {
    /// Returns whether the last rendered tree contains an active modal overlay.
    /// Window-close handling uses this snapshot to avoid destroying a tree
    /// while its modal interaction scope is still active.
    pub fn has_modal_overlay(&self) -> bool {
        self.modal_overlay_active
    }

    /// Layout and paint the current view tree into the frame's Vello scene.
    pub fn draw(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
    ) -> Result<(), String> {
        self.draw_with_layout_reuse(scene, tree, viewport, states, theme, scale_factor, false)
    }

    /// Draws a new scene while reusing the retained Taffy result when geometry is unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_layout_reuse(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        reuse_layout: bool,
    ) -> Result<(), String> {
        let context = StateContext::default();
        self.draw_with_assets(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout,
            &AssetStore::default(),
            &context,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_assets(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        reuse_layout: bool,
        assets: &AssetStore,
        state_context: &StateContext,
    ) -> Result<(), String> {
        let mut no_canvas = |_: &str, _: &mut Scene, _: crate::app::CanvasBounds| {};
        self.draw_with_assets_and_canvas(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout,
            assets,
            state_context,
            &mut no_canvas,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_canvas(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        mut canvas_painter: impl FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let context = StateContext::default();
        self.draw_with_assets_and_canvas(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            false,
            &AssetStore::default(),
            &context,
            &mut canvas_painter,
        )
    }

    /// Layout and paint widgets while invoking `canvas_painter` at each visible
    /// Canvas slot, in tree order and under Ame's effective clip.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_assets_and_canvas(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        mut reuse_layout: bool,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        self.single_line_text_nodes.clear();
        self.ellipsis_text_nodes.clear();
        collect_single_line_text_nodes(
            &tree.root,
            false,
            false,
            false,
            &mut self.single_line_text_nodes,
            &mut self.ellipsis_text_nodes,
        );
        self.modal_focus_frame_origin = self.focused_identity().cloned();
        // Renderer entry points are public and can receive trees without going
        // through the app runtime. Validate changed snapshots before recursive
        // layout/paint walks; the bounded iterative comparison also protects
        // this check from malformed depth and node counts.
        let (tree_unchanged, _) = tree.compare_with_limits(self.last_painted_tree.as_ref())?;
        let focus_recovery = if !tree_unchanged
            && !self.modal_overlay_active
            && self.overlay_focus_restore.is_none()
        {
            self.focused_identity().and_then(|focused| {
                self.focus_order
                    .iter()
                    .position(|target| &target.identity == focused)
                    .map(|index| {
                        let trap_scope = self
                            .focus_scope_bounds
                            .iter()
                            .filter(|scope| {
                                scope.trap && focused.segments.starts_with(&scope.identity.segments)
                            })
                            .max_by_key(|scope| scope.identity.segments.len())
                            .map(|scope| scope.identity.clone());
                        (
                            self.focus_order
                                .iter()
                                .map(|target| target.identity.clone())
                                .collect::<Vec<_>>(),
                            index,
                            trap_scope,
                        )
                    })
            })
        } else {
            None
        };
        if !tree_unchanged {
            tree.validate()?;
            self.spinner_active = tree_has_spinner(&tree.root);
        }
        self.scroll_sync_map = collect_scroll_sync_map(&tree.root);
        if !self.layout_tree_valid {
            self.layout_tree = LayoutTree::new();
            self.layout_nodes.clear();
            self.flattened_grid_for_each_nodes.clear();
            self.retained_layout_nodes.clear();
            self.active_layout_paths.clear();
            self.virtual_content_nodes.clear();
            self.virtual_leading_nodes.clear();
            self.virtual_trailing_nodes.clear();
            self.layout_shell = None;
            self.layout_root = None;
            self.layout_tree_valid = true;
            reuse_layout = false;
            self.invalidate_paint_cache();
        }
        let virtual_range_changed = self.prepare_virtual_ranges(&tree.root, states)?;
        let has_portals = tree_contains_portal(&tree.root);
        let animation_active = self.has_active_animations();
        let reuse_layout =
            reuse_layout && !virtual_range_changed && !animation_active && !has_portals;
        if virtual_range_changed {
            self.invalidate_paint_cache();
        }
        if !tree_unchanged {
            self.active_asset_keys = Arc::new(tree.asset_keys());
        }
        let active_assets = Arc::clone(&self.active_asset_keys);
        self.asset_images
            .retain(|key, _| active_assets.contains(&key.asset));
        self.asset_image_order
            .retain(|key| active_assets.contains(&key.asset));
        self.asset_decode_failures
            .retain(|key| active_assets.contains(&key.asset));
        self.pending_asset_decodes
            .retain(|(key, _)| active_assets.contains(&key.asset));
        self.pending_asset_decode_bytes = self
            .pending_asset_decodes
            .iter()
            .map(|(_, asset)| asset.bytes.len())
            .sum();
        self.queued_asset_decodes
            .retain(|key| active_assets.contains(&key.asset));
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        self.asset_request_retries
            .retain(|key, _| active_assets.contains(key));
        self.asset_request_failures
            .retain(|key| active_assets.contains(key));
        self.pending_asset_requests
            .retain(|key| active_assets.contains(key));
        self.asset_image_bytes = self
            .asset_images
            .keys()
            .map(|key| key.width as usize * key.height as usize * 4)
            .sum();
        while let Ok((key, result)) = self.asset_decode_receiver.try_recv() {
            self.asset_decode_in_flight.remove(&key);
            let asset_key = key.asset.clone();
            match result {
                Ok(image) if active_assets.contains(&key.asset) => {
                    self.cache_asset_image(key, image)
                }
                Ok(_) => {}
                Err(_) if active_assets.contains(&key.asset) => {
                    self.asset_decode_failures.insert(key);
                }
                Err(_) => {}
            }
            self.invalidate_asset(&asset_key);
        }
        while self.asset_decode_in_flight.len() < 4 {
            let Some((key, asset)) = self.pending_asset_decodes.pop_front() else {
                break;
            };
            self.queued_asset_decodes.remove(&key);
            self.pending_asset_decode_bytes = self
                .pending_asset_decode_bytes
                .saturating_sub(asset.bytes.len());
            if active_assets.contains(&key.asset)
                && !self.start_asset_decode(key, asset, state_context)
            {
                break;
            }
        }
        if self.theme != *theme {
            // A theme change invalidates tinted text pixels even when the
            // ViewTree is identical; layout buffers remain valid and are kept.
            self.clear_theme_sensitive_text_caches();
        }
        self.theme = *theme;
        self.scale_factor = usable_scale_factor(scale_factor);
        let scale_bits = self.scale_factor.to_bits();
        let viewport_changed = self.last_painted_viewport != Some(viewport);
        let asset_only_frame = self.asset_only_invalidation
            && tree_unchanged
            && !viewport_changed
            && !virtual_range_changed
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme);
        let has_custom_canvas = tree_contains_canvas(&tree.root);
        self.canvas_bounds.clear();
        if !has_custom_canvas
            && !self.inspector_enabled
            && !self.accessibility_enabled
            && !has_portals
            && self.scene_cache_valid
            && !animation_active
            && tree_unchanged
            && self.last_painted_viewport == Some(viewport)
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme)
        {
            scene.append(&self.cached_scene, None);
            self.draw_repaint_flash_overlay(scene);
            self.draw_pointer_drag_ghost(scene, viewport);
            return Ok(());
        }
        if !tree_unchanged {
            self.retain_text_caches_for_tree(tree, theme);
        }
        self.cacheable_scene_paths = if has_portals {
            self.node_scene_cache.clear();
            self.node_scene_recency.clear();
            HashSet::new()
        } else {
            collect_cacheable_scene_paths(&tree.root, &self.virtual_ranges)
        };
        self.node_scene_cache
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.preserve_interaction_metadata = asset_only_frame;
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        let profile_start = Instant::now();
        if !asset_only_frame {
            self.modal_overlay_active = false;
            self.modal_interaction_scope = None;
            self.modal_overlay_identity = None;
            self.rendered_modal_focus_returns.clear();
            self.button_bounds.clear();
            self.tooltip_bounds.clear();
            self.cursor_region_bounds.clear();
            self.toast_bounds.clear();
            self.seen_toast_nodes.clear();
            self.overlay_dismiss_bounds.clear();
            self.slider_bounds.clear();
            self.select_bounds.clear();
            self.context_menu_bounds.clear();
            self.selection_bounds.clear();
            self.card_bounds.clear();
            self.split_pane_bounds.clear();
            self.table_column_resize_bounds.clear();
            self.drag_source_bounds.clear();
            self.drop_target_bounds.clear();
            self.hover_action_bounds.clear();
            self.cursor_bounds.clear();
            self.focus_action_bounds.clear();
            self.markdown_link_bounds.clear();
            self.text_field_bounds.clear();
            self.focus_order.clear();
            self.focus_scope_bounds.clear();
            self.scroll_bounds.clear();
        }
        self.active_clips.clear();
        self.active_scroll_paths.clear();
        if self.inspector_enabled || self.accessibility_enabled {
            self.inspector_nodes.clear();
        }
        self.layout_nodes.clear();
        self.portal_layers.clear();
        self.portal_anchor_bounds.clear();
        self.paint_transform = Affine::IDENTITY;
        let mut layout = std::mem::take(&mut self.layout_tree);
        self.layout_tree_valid = false;
        let insets = self.viewport_insets;
        // A width-capped app keeps the traditional 24px side gutters. An
        // uncapped workspace explicitly opts into edge-to-edge layout, so do
        // not leave hidden gutters that prevent full-bleed sidebars.
        let horizontal_gutter = if self.max_content_width.is_some() {
            48.0
        } else {
            0.0
        };
        let available_width =
            (viewport.width as f32 - insets.left as f32 - insets.right as f32 - horizontal_gutter)
                .max(1.0);
        let content_width = self
            .max_content_width
            .map_or(available_width, |max_width| available_width.min(max_width));
        self.text_wrap_width = (content_width - horizontal_gutter).max(1.0);
        let content = if reuse_layout {
            self.map_retained_layout_nodes(&tree.root)?;
            if viewport_changed {
                self.refresh_text_measurements(&mut layout, &tree.root)?;
            }
            None
        } else {
            self.active_layout_paths.clear();
            Some(self.create_layout_node(&mut layout, &tree.root)?)
        };
        let content = content
            .or_else(|| self.layout_nodes.get(&tree.root.id).copied())
            .ok_or("missing retained root layout node")?;
        // The app root sits in a fixed-height window shell. Let intrinsic-height
        // roots claim the remaining space so descendant `.grow()` nodes can
        // divide the real viewport remainder. Preserve explicitly sized roots.
        if tree_has_grow(&tree.root)
            && !matches!(
                &tree.root.kind,
                ViewKind::Frame {
                    height: Some(_),
                    ..
                } | ViewKind::RelativeFrame {
                    height: Some(_),
                    ..
                } | ViewKind::AspectRatio { .. }
                    | ViewKind::ScrollView { .. }
                    | ViewKind::VirtualList { .. }
            )
        {
            // A grow descendant needs a viewport-sized root to receive free
            // space. Intrinsic leaves and ratio-constrained roots must retain
            // their measured size instead of stretching to the window height.
            layout.set_root_flex_grow(content)?;
        }
        let profile_nodes = Instant::now();
        // Built-in window chrome reserves 28 logical pixels above app content.
        // Give the layout tree the true client height so root scroll views can
        // shrink to the visible viewport instead of trapping their scroll range
        // behind the window edge.
        let content_height =
            (viewport.height as f32 - insets.top as f32 - insets.bottom as f32 - 28.0).max(1.0);
        let shell = layout.upsert(
            self.layout_shell,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                size: LayoutSize {
                    width: length(content_width),
                    height: length(content_height),
                },
                align_items: taffy::AlignItems::STRETCH,
                justify_content: taffy::JustifyContent::FLEX_START,
                ..Default::default()
            },
            &[content],
        )?;
        self.layout_shell = Some(shell);
        let mut root_children = vec![shell];
        for (_, portal_layer) in &self.portal_layers {
            layout.set_absolute_fill(*portal_layer)?;
            root_children.push(*portal_layer);
        }
        let root = layout.upsert(
            self.layout_root,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                size: LayoutSize {
                    width: length(viewport.width as f32),
                    height: length(viewport.height as f32),
                },
                align_items: taffy::AlignItems::CENTER,
                justify_content: taffy::JustifyContent::FLEX_START,
                padding: taffy::geometry::Rect {
                    top: taffy::style::LengthPercentage::length(insets.top as f32),
                    right: taffy::style::LengthPercentage::length(insets.right as f32),
                    bottom: taffy::style::LengthPercentage::length(insets.bottom as f32),
                    left: taffy::style::LengthPercentage::length(insets.left as f32),
                },
                ..Default::default()
            },
            &root_children,
        )?;
        self.layout_root = Some(root);
        if !reuse_layout || viewport_changed {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        if !reuse_layout || viewport_changed {
            let mut responsive_layout_converged = false;
            for _ in 0..=256 {
                self.responsive_hidden_nodes.clear();
                if !self.finalize_responsive_branches(&tree.root, &mut layout)? {
                    responsive_layout_converged = true;
                    break;
                }
                layout.compute(root, viewport.width as f32, viewport.height as f32)?;
            }
            if !responsive_layout_converged {
                return Err("responsive layout did not converge".to_owned());
            }
        }
        if (!reuse_layout || viewport_changed)
            && self.finalize_adaptive_grid_columns(&tree.root, &mut layout)?
        {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        if (!reuse_layout || viewport_changed)
            && self.remeasure_constrained_text(&mut layout, &tree.root)?
        {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        let profile_layout = Instant::now();
        let shell_box = layout.layout(shell)?;
        self.update_layout_motion(&layout, &tree, shell_box)?;
        let mut widget_scene = Scene::new();
        self.paint_node(
            &mut widget_scene,
            &layout,
            &tree.root,
            states,
            theme,
            assets,
            state_context,
            shell_box.location.x,
            shell_box.location.y + 28.0,
            canvas_painter,
        )?;
        if self.inspector_enabled {
            self.mark_inspector_overflows(&tree.root, &layout)?;
        }
        self.draw_open_select_menu(&mut widget_scene, theme, viewport.height as f32 - 28.0);
        self.draw_open_context_menu(
            &mut widget_scene,
            theme,
            viewport.width as f32,
            viewport.height as f32 - 28.0,
        );
        self.paint_portal_layers(
            &mut widget_scene,
            &layout,
            states,
            theme,
            assets,
            state_context,
            viewport,
            canvas_painter,
        )?;
        // Focus targets are discovered during paint in tree order. Apply
        // explicit accessibility tab orders afterward so visual layout and
        // paint traversal remain unchanged while keyboard traversal is stable.
        let mut tab_orders = HashMap::new();
        let mut focus_policies = HashMap::new();
        collect_focus_metadata(&tree.root, &mut tab_orders, &mut focus_policies);
        self.focus_policies = focus_policies;
        self.focus_order.sort_by_key(|target| {
            tab_orders
                .get(&target.identity)
                .copied()
                .map(|order| (0_u8, order))
                .unwrap_or((1, 0))
        });
        self.retain_top_modal_interactions();
        self.finish_modal_focus_frame();
        self.restore_overlay_focus();
        self.modal_focus_frame_origin = None;
        self.paint_visible_generic_tooltip(&mut widget_scene, theme, viewport);
        self.toast_statuses
            .retain(|identity, _| self.seen_toast_nodes.contains(identity));
        self.active_toasts
            .retain(|identity, _| self.seen_toast_nodes.contains(identity));
        self.paint_notification_toasts(&mut widget_scene, theme, viewport);
        let profile_paint = Instant::now();
        if !reuse_layout {
            self.retain_animation_state_for_active_paths();
            let removed_paths: Vec<_> = self
                .retained_layout_nodes
                .keys()
                .filter(|path| !self.active_layout_paths.contains(*path))
                .cloned()
                .collect();
            let mut removed_nodes = HashSet::new();
            for path in removed_paths {
                if let Some(node) = self.retained_layout_nodes.remove(&path) {
                    removed_nodes.insert(node);
                }
            }
            // Flattened ForEach rows can intentionally share their enclosing
            // Grid's layout node. Remove stale path aliases first, then delete
            // each Taffy node once only when no retained path still references it.
            let retained_nodes: HashSet<_> = self.retained_layout_nodes.values().copied().collect();
            for node in removed_nodes.difference(&retained_nodes) {
                layout.remove(*node)?;
            }
            let removed_virtual_lists: Vec<_> = self
                .virtual_content_nodes
                .keys()
                .filter(|path| !self.virtual_ranges.contains_key(*path))
                .cloned()
                .collect();
            for path in removed_virtual_lists {
                if let Some(node) = self.virtual_content_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_leading_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_trailing_nodes.remove(&path) {
                    layout.remove(node)?;
                }
            }
        }
        self.layout_tree = layout;
        self.layout_tree_valid = true;
        scene.append(&widget_scene, None);
        self.draw_repaint_flash_overlay(scene);
        self.draw_pointer_drag_ghost(scene, viewport);
        self.cached_scene = widget_scene;
        self.scene_cache_valid = true;
        self.last_painted_tree = Some(tree.clone());
        self.last_painted_viewport = Some(viewport);
        self.last_painted_scale_bits = Some(scale_bits);
        self.last_painted_theme = Some(*theme);
        self.preserve_interaction_metadata = false;
        self.asset_only_invalidation = false;
        if profile {
            eprintln!(
                "ame-ui frame {:?} nodes={:.2}ms layout={:.2}ms paint={:.2}ms",
                viewport,
                profile_nodes.duration_since(profile_start).as_secs_f64() * 1000.0,
                profile_layout.duration_since(profile_nodes).as_secs_f64() * 1000.0,
                profile_paint.duration_since(profile_layout).as_secs_f64() * 1000.0,
            );
        }
        if self.focused_text_field.as_ref().is_some_and(|path| {
            !self
                .text_field_bounds
                .iter()
                .any(|field| &field.identity == path)
        }) {
            self.focused_text_field = None;
        }
        if viewport_changed
            && let Some(identity) = self.focused_text_field.clone()
            && self.ensure_focus_visible(&identity)
        {
            // The just-recorded scene used the old scroll offset. Ask the
            // window loop for one frame with the newly visible editor.
            self.followup_redraw_requested = true;
        }
        if self.focused_button.as_ref().is_some_and(|path| {
            !self
                .button_bounds
                .iter()
                .any(|button| &button.identity == path && !button.disabled)
                && !self
                    .select_bounds
                    .iter()
                    .any(|select| &select.identity == path && !select.disabled)
                // SelectionItem is a keyboard button too, but its geometry is
                // stored separately from ordinary buttons and Select menus.
                && !self
                    .selection_bounds
                    .iter()
                    .any(|selection| &selection.identity == path)
        }) {
            self.focused_button = None;
        }
        if self.focused_slider.as_ref().is_some_and(|path| {
            !self
                .slider_bounds
                .iter()
                .any(|slider| &slider.identity == path && !slider.disabled)
        }) {
            self.focused_slider = None;
        }
        if self.focused_split_pane.as_ref().is_some_and(|path| {
            !self
                .split_pane_bounds
                .iter()
                .any(|split| &split.identity == path)
        }) {
            self.focused_split_pane = None;
        }
        if self.focused_drag_source.as_ref().is_some_and(|path| {
            !self
                .drag_source_bounds
                .iter()
                .any(|source| &source.identity == path && drag_source_visible(source))
        }) {
            self.focused_drag_source = None;
        }
        if self.modal_overlay_active
            && self.focused_text_field.is_none()
            && self.focused_button.is_none()
            && self.focused_slider.is_none()
            && self.focused_split_pane.is_none()
            && self.focused_drag_source.is_none()
            && let Some(target) = self.focus_order.iter().find(|target| target.is_text_field)
        {
            self.focused_text_field = Some(target.identity.clone());
            self.caret_visible = true;
            self.followup_redraw_requested = true;
        }
        if !self.modal_overlay_active
            && self.focused_identity().is_none()
            && let Some((previous_order, previous_index, previous_trap_scope)) = focus_recovery
        {
            let is_currently_focusable = |identity: &crate::view::NodePath| {
                let remains_in_trap = previous_trap_scope.as_ref().is_none_or(|scope| {
                    !self
                        .focus_scope_bounds
                        .iter()
                        .any(|current| current.trap && current.identity == *scope)
                        || identity.segments.starts_with(&scope.segments)
                });
                remains_in_trap
                    && self
                        .focus_order
                        .iter()
                        .any(|target| target.identity == *identity)
            };
            let next_identity = previous_order
                .iter()
                .skip(previous_index.saturating_add(1))
                .find(|identity| is_currently_focusable(identity))
                .or_else(|| {
                    previous_order[..previous_index]
                        .iter()
                        .rev()
                        .find(|identity| is_currently_focusable(identity))
                })
                .cloned();
            if let Some(target) = next_identity.and_then(|identity| {
                self.focus_order
                    .iter()
                    .find(|target| target.identity == identity)
                    .cloned()
            }) {
                self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
                self.focused_button = (!target.is_text_field
                    && !target.is_slider
                    && !target.is_split_pane
                    && !target.is_drag_source)
                    .then(|| target.identity.clone());
                self.focused_slider = target.is_slider.then(|| target.identity.clone());
                self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
                self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
                self.caret_visible = target.is_text_field;
                self.ensure_focus_visible(&target.identity);
                self.followup_redraw_requested = true;
            }
        }
        self.update_focus_actions();
        Ok(())
    }

    pub(in crate::widgets) fn prepare_virtual_ranges(
        &mut self,
        root: &ViewNode,
        states: &mut ViewStateStore,
    ) -> Result<bool, String> {
        fn collect(
            renderer: &WidgetRenderer,
            node: &ViewNode,
            states: &mut ViewStateStore,
            ranges: &mut HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            requested: &mut HashMap<String, std::ops::Range<usize>>,
            row_height_snapshots: &mut HashMap<crate::view::NodePath, VirtualRowHeightSnapshot>,
            active_metrics: &mut HashMap<crate::view::NodePath, crate::layout::VirtualListMetrics>,
        ) -> Result<(), String> {
            if let ViewKind::VirtualList {
                height,
                row_height,
                row_heights,
                row_heights_revision,
                overscan,
                total_count,
                start_index,
                source_id,
                scroll_to,
                grid,
            } = &node.kind
            {
                let columns = grid.map(|spec| {
                    let measured_width = renderer
                        .layout_nodes
                        .get(&node.id)
                        .and_then(|layout_node| renderer.layout_tree.layout(*layout_node).ok())
                        .map_or(spec.min_item_width as f32, |bounds| bounds.size.width);
                    render::adaptive_grid_column_count(
                        measured_width,
                        spec.min_item_width,
                        spec.max_columns,
                        spec.spacing,
                        *total_count,
                    )
                });
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let previous_snapshot = renderer.virtual_row_height_snapshots.get(&node.identity);
                let row_heights_unchanged = match (row_heights, previous_snapshot) {
                    (Some(current), Some(previous)) => {
                        match (*row_heights_revision, previous.heights_revision) {
                            (Some(current_revision), Some(previous_revision))
                                if current_revision == previous_revision =>
                            {
                                true
                            }
                            _ => previous
                                .heights
                                .as_ref()
                                .is_some_and(|previous| current.as_ref() == previous.as_ref()),
                        }
                    }
                    (None, Some(previous)) => previous.heights.is_none(),
                    _ => false,
                };
                let list_metrics = if let Some(row_heights) = row_heights {
                    previous_snapshot
                        .filter(|_| row_heights_unchanged)
                        .map(|snapshot| snapshot.metrics.clone())
                        .or_else(|| crate::layout::VirtualListMetrics::new(row_heights))
                } else {
                    crate::layout::VirtualListMetrics::uniform(*total_count, *row_height)
                }
                .ok_or_else(|| {
                    "virtual list row heights are outside the supported range".to_owned()
                })?;
                active_metrics.insert(node.identity.clone(), list_metrics.clone());
                let row_pitch = *row_height as f32 + grid.map_or(0.0, |spec| spec.spacing as f32);
                let total_rows =
                    columns.map_or(*total_count, |columns| total_count.div_ceil(columns));
                let content_height = match (columns, grid) {
                    (Some(_), Some(spec)) => render::grid_content_height(
                        total_rows,
                        *row_height as f32,
                        spec.spacing as f32,
                    ),
                    _ => list_metrics.total_height() as f32,
                };
                let max_offset = (content_height - *height as f32).max(0.0);
                let current_motion = motion.get();
                let command_changed = scroll_to
                    .is_some_and(|command| current_motion.last_command != Some(command as i64));
                let anchored_offset = if !command_changed && grid.is_none() {
                    previous_snapshot.and_then(|previous| {
                        let previous_anchor = previous.anchor.as_ref();
                        let keyed_index = previous_anchor.and_then(|anchor| {
                            node.children
                                .iter()
                                .position(|child| child.identity == anchor.identity)
                                .map(|local_index| start_index.saturating_add(local_index))
                                .filter(|index| *index < list_metrics.len())
                        });
                        let anchor_moved =
                            previous_anchor.is_some_and(|anchor| keyed_index != Some(anchor.index));
                        let content_changed = !row_heights_unchanged
                            || list_metrics.len() != previous.metrics.len()
                            || anchor_moved;
                        if !content_changed || list_metrics.is_empty() {
                            return None;
                        }
                        let index = keyed_index
                            .or_else(|| {
                                previous_anchor
                                    .map(|anchor| anchor.index.min(list_metrics.len() - 1))
                            })
                            .unwrap_or_else(|| {
                                previous
                                    .metrics
                                    .visible_range(f64::from(current_motion.offset), 1.0, 0)
                                    .start
                                    .min(list_metrics.len() - 1)
                            });
                        let within_row = previous_anchor.map_or_else(
                            || current_motion.offset - previous.metrics.offset_of(index) as f32,
                            |anchor| anchor.within_row,
                        );
                        Some(list_metrics.offset_of(index) as f32 + within_row)
                    })
                } else {
                    None
                };
                let requested_offset = if command_changed {
                    let requested_index = scroll_to.unwrap_or_default() as usize;
                    columns.map_or(list_metrics.offset_of(requested_index) as f32, |columns| {
                        (requested_index / columns) as f32 * row_pitch
                    })
                } else {
                    anchored_offset.unwrap_or(current_motion.offset)
                };
                let offset = finite_scroll_offset(requested_offset, max_offset);
                let next_motion = ScrollMotion {
                    offset,
                    velocity: if command_changed {
                        0.0
                    } else {
                        current_motion.velocity
                    },
                    overscroll: if command_changed {
                        0.0
                    } else {
                        current_motion.overscroll
                    },
                    spring_velocity: if command_changed {
                        0.0
                    } else {
                        current_motion.spring_velocity
                    },
                    overscroll_held: !command_changed && current_motion.overscroll_held,
                    last_max_offset: max_offset,
                    last_command: scroll_to
                        .map(|command| command as i64)
                        .or(current_motion.last_command),
                    animation_target: if command_changed {
                        None
                    } else {
                        current_motion.animation_target
                    },
                    animation_started: if command_changed {
                        None
                    } else {
                        current_motion.animation_started
                    },
                    animation_from: current_motion.animation_from,
                    animation_duration_ms: current_motion.animation_duration_ms,
                };
                if next_motion != current_motion {
                    motion.set(next_motion);
                }
                if grid.is_none() {
                    let anchor_index = (!list_metrics.is_empty()).then(|| {
                        list_metrics
                            .visible_range(f64::from(offset), 1.0, 0)
                            .start
                            .min(list_metrics.len() - 1)
                    });
                    let anchor = anchor_index.map(|index| VirtualRowAnchor {
                        index,
                        within_row: offset - list_metrics.offset_of(index) as f32,
                        identity: node
                            .children
                            .get(index.saturating_sub(*start_index))
                            .map_or_else(|| node.identity.clone(), |child| child.identity.clone()),
                    });
                    let heights = if row_heights_unchanged {
                        previous_snapshot.and_then(|snapshot| snapshot.heights.clone())
                    } else {
                        row_heights.as_ref().cloned()
                    };
                    row_height_snapshots.insert(
                        node.identity.clone(),
                        VirtualRowHeightSnapshot {
                            heights,
                            heights_revision: *row_heights_revision,
                            metrics: list_metrics.clone(),
                            anchor,
                        },
                    );
                }
                let (global_start, global_end) = if let Some(columns) = columns {
                    let first_row = (offset / row_pitch).floor() as usize;
                    let end_row = ((offset + *height as f32) / row_pitch).ceil() as usize;
                    let first_row = first_row.saturating_sub(*overscan as usize);
                    let end_row = end_row.saturating_add(*overscan as usize).min(total_rows);
                    (
                        first_row.saturating_mul(columns).min(*total_count),
                        end_row.saturating_mul(columns).min(*total_count),
                    )
                } else {
                    let visible = list_metrics.visible_range(
                        f64::from(offset),
                        f64::from(*height),
                        *overscan as usize,
                    );
                    (visible.start, visible.end)
                };
                if let Some(source_id) = source_id {
                    requested.insert(source_id.clone(), global_start..global_end);
                }
                let local_start = global_start
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                let local_end = global_end
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                let visible = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[visible] {
                    collect(
                        renderer,
                        child,
                        states,
                        ranges,
                        requested,
                        row_height_snapshots,
                        active_metrics,
                    )?;
                }
                return Ok(());
            }
            for child in &node.children {
                collect(
                    renderer,
                    child,
                    states,
                    ranges,
                    requested,
                    row_height_snapshots,
                    active_metrics,
                )?;
            }
            Ok(())
        }

        let mut ranges = HashMap::new();
        let mut requested = HashMap::new();
        let mut row_height_snapshots = HashMap::new();
        let mut active_metrics = HashMap::new();
        collect(
            self,
            root,
            states,
            &mut ranges,
            &mut requested,
            &mut row_height_snapshots,
            &mut active_metrics,
        )?;
        let changed = ranges != self.last_virtual_ranges;
        self.virtual_ranges = ranges.clone();
        self.last_virtual_ranges = ranges;
        self.requested_virtual_ranges = requested;
        self.virtual_row_height_snapshots = row_height_snapshots;
        self.active_virtual_list_metrics = active_metrics;
        Ok(changed)
    }
}
