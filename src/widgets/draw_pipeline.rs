use super::*;

// Live-paint dispatch modules; declaring them here keeps `widgets.rs` untouched.
#[path = "render/effect_dispatch.rs"]
pub mod effect_dispatch;
#[path = "render/media_dispatch.rs"]
pub mod media_dispatch;
// Live draw path -> renderer-held animation paint override. Kept in a new file
// so this module stays within its size budget.
#[path = "render/anim_active_override.rs"]
mod anim_active_override;

impl WidgetRenderer {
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
        let mut no_canvas = NoCanvasDispatch;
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

    /// Number of canvas slots whose cached scene was replayed in the last
    /// paint instead of re-recording the host callback.
    pub fn canvas_scene_reuse_count(&self) -> usize {
        self.canvas_scenes_reused
    }

    /// The canvas slots recorded by the last paint, as `(id, bounds)` pairs.
    pub(crate) fn canvas_slots(&self) -> &[(String, crate::app::CanvasBounds)] {
        &self.canvas_bounds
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
        canvas_painter: impl FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let mut dispatch = crate::app::ClosureCanvasDispatch::new(canvas_painter);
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
            &mut dispatch,
        )
    }

    /// Layout and paint widgets while invoking the canvas dispatch at each
    /// visible Canvas slot, in tree order and under Ame's effective clip.
    /// Slots whose dispatch reports a clean scene replay the cached scene
    /// instead of calling back into the host.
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
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        // A host that owns an animation clock installs its per-frame override
        // on the renderer; this is the single live draw entry point the
        // window uses, so the override reaches real Vello output here. `None`
        // and identity overrides skip the helper entirely and keep the
        // existing frame byte-for-byte.
        if let Some(paint_override) = self.active_paint_override {
            if !paint_override.is_identity() {
                return anim_active_override::paint_override_pass(
                    self,
                    scene,
                    tree,
                    viewport,
                    states,
                    theme,
                    scale_factor,
                    reuse_layout,
                    assets,
                    state_context,
                    canvas,
                    paint_override,
                );
            }
        }
        // Vanished subtree roots are detected before any work happens so the
        // presence ghost can be painted once per frame until it fades out.
        self.prune_presence_records();
        self.detect_presence_residues(tree);
        self.reconcile_reentry_records(tree);

        // Renderer entry points are public and can receive trees without going
        // through the app runtime. Validate changed snapshots before recursive
        // layout/paint walks; the bounded iterative comparison also protects
        // this check from malformed depth and node counts.
        let (tree_unchanged, _) = tree.compare_with_limits(self.last_painted_tree.as_ref())?;
        if !tree_unchanged {
            tree.validate()?;
        }
        if !self.layout_tree_valid {
            self.layout_tree = LayoutTree::new();
            self.layout_nodes.clear();
            self.retained_layout_nodes.clear();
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
        let animation_active = self.has_active_animations();
        // Recomputed while painting the visible tree so removed/offscreen GIFs
        // stop requesting frames instead of keeping the window awake forever.
        self.active_animated_images = false;
        let reuse_layout = reuse_layout && !virtual_range_changed && !animation_active;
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
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        self.pending_asset_requests
            .retain(|key| active_assets.contains(key));
        self.asset_image_bytes = self
            .asset_images
            .keys()
            .map(|key| key.width as usize * key.height as usize * 4)
            .sum();
        let mut asset_drained = false;
        while let Ok((key, result)) = self.asset_decode_receiver.try_recv() {
            asset_drained = true;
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
        // A decode result frees one of the four pool slots, but the leaves
        // skipped by the first batch are retained as placeholder node scenes
        // and would never re-enter the paint arm to submit another job. Clear
        // those pending scenes and schedule a follow-up paint so the pool keeps
        // draining until every visible asset is decoded (or fails/caps out).
        if asset_drained
            && self.asset_decode_in_flight.len() < 4
            && self.invalidate_pending_asset_scene_caches(tree, usable_scale_factor(scale_factor))
        {
            self.scene_cache_valid = false;
            self.asset_only_invalidation = true;
            self.followup_redraw_requested = true;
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
        // Keep caches only for canvases that existed in the previous paint;
        // dropped slots must not leak their recorded scenes.
        let previous_canvas_ids: HashSet<String> = self.canvas_by_id.keys().cloned().collect();
        self.canvas_scene_cache
            .retain(|canvas_id, _| previous_canvas_ids.contains(canvas_id));
        self.canvas_scenes_reused = 0;
        self.canvas_bounds.clear();
        self.canvas_by_id.clear();
        self.canvas_hit_index.invalidate();
        if !has_custom_canvas
            && !self.inspector_enabled
            && !self.accessibility_enabled
            && self.scene_cache_valid
            && !animation_active
            && tree_unchanged
            && self.last_painted_viewport == Some(viewport)
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme)
        {
            scene.append(&self.cached_scene, None);
            self.draw_pointer_drag_ghost(scene, viewport);
            self.draw_row_reorder_indicator(scene);
            return Ok(());
        }
        if !tree_unchanged {
            self.retain_text_caches_for_tree(tree);
        }
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        self.prepare_accordions(&tree.root, states);
        let mut prologue_done: Option<Instant> = None;
        let profile_start = Instant::now();
        self.table_virtual_list_paths.clear();
        self.table_cell_paths.clear();
        render::collect_table_focus_paths(
            &tree.root,
            false,
            &mut self.table_virtual_list_paths,
            &mut self.table_cell_paths,
        );
        self.cacheable_scene_paths =
            collect_cacheable_scene_paths(&tree.root, &self.virtual_ranges);
        // Nodes re-entering from a presence ghost are animating paint-time
        // opacity; their subtrees — and any ancestor that would replay that
        // subtree from the scene cache — must be excluded from scene reuse
        // until the fade settles.
        if !self.reentry_records.is_empty() {
            let reentry = self.reentry_records.keys().cloned().collect::<Vec<_>>();
            self.cacheable_scene_paths.retain(|path| {
                !reentry.iter().any(|reentry_path| {
                    path.is_ancestor_of(reentry_path) || reentry_path.is_ancestor_of(path)
                })
            });
        }
        // Cell leaves register focus geometry during paint. Reusing their
        // cached scene would skip the live cell-level focus metadata.
        self.cacheable_scene_paths
            .retain(|path| !self.table_cell_paths.contains(path));
        self.node_scene_cache
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        if profile {
            prologue_done = Some(Instant::now());
        }
        self.preserve_interaction_metadata = asset_only_frame;
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        let mut tail_started: Option<Instant> = None;
        if !asset_only_frame {
            self.painted_modal_paths.clear();
            self.button_bounds.clear();
            self.zoom_lod_hidden_details.clear();
            self.hover_action_bounds.clear();
            self.cursor_bounds.clear();
            self.card_bounds.clear();
            self.concentric_parents.clear();
            self.button_hit_index.invalidate();
            self.text_field_hit_index.invalidate();
            self.scroll_hit_index.invalidate();
            self.scroll_identity_index.invalidate();
            self.overlay_hit_index.invalidate();
            self.split_pane_hit_index.invalidate();
            self.split_pane_identity_index.invalidate();
            self.drag_source_hit_index.invalidate();
            self.drag_source_identity_index.invalidate();
            self.drop_target_hit_index.invalidate();
            self.drop_target_identity_index.invalidate();
            self.text_field_identity_index.invalidate();
            self.slider_hit_index.invalidate();
            self.color_picker_hit_index.invalidate();
            self.color_picker_identity_index.invalidate();
            self.date_picker_hit_index.invalidate();
            self.stepper_hit_index.invalidate();
            self.pagination_hit_index.invalidate();
            self.pagination_identity_index.invalidate();
            self.slider_identity_index.invalidate();
            self.select_hit_index.invalidate();
            self.select_identity_index.invalidate();
            self.selection_hit_index.invalidate();
            self.overlay_dismiss_bounds.clear();
            self.slider_bounds.clear();
            self.select_bounds.clear();
            self.context_menu_bounds.clear();
            self.palette_bounds.clear();
            self.font_picker_bounds.clear();
            self.gradient_picker_bounds.clear();
            self.curve_editor_bounds.clear();
            self.curve_preset_bounds.clear();
            self.selection_bounds.clear();
            self.table_cell_bounds.clear();
            self.table_column_resize_bounds.clear();
            self.split_pane_bounds.clear();
            self.drag_source_bounds.clear();
            self.drop_target_bounds.clear();
            self.gesture_surface_bounds.clear();
            self.backdrop_blur_bounds.clear();
            self.text_field_bounds.clear();
            self.focus_order.clear();
            self.scroll_bounds.clear();
            self.sync_groups.clear();
        }
        self.active_clips.clear();
        self.active_scroll_paths.clear();
        self.paint_transform = Affine::IDENTITY;
        if self.inspector_enabled || self.accessibility_enabled {
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
        }
        self.layout_nodes.clear();
        let mut layout = std::mem::take(&mut self.layout_tree);
        self.layout_tree_valid = false;
        let insets = self.viewport_insets;
        let horizontal_chrome = if self.full_bleed { 0.0 } else { 48.0 };
        let top_chrome = if self.full_bleed { 0.0 } else { 28.0 };
        let available_width =
            (viewport.width as f32 - insets.left as f32 - insets.right as f32 - horizontal_chrome)
                .max(1.0);
        let content_width = self
            .max_content_width
            .map_or(available_width, |max_width| available_width.min(max_width));
        let wrap_chrome = if self.full_bleed { 0.0 } else { 48.0 };
        self.text_wrap_width = (content_width - wrap_chrome).max(1.0);
        let content = if reuse_layout {
            self.map_retained_layout_nodes(&tree.root)?;
            if viewport_changed {
                self.refresh_text_measurements(&mut layout, &tree.root)?;
            }
            None
        } else {
            self.layout_walk_generation += 1;
            // REQ-442: baseline shifts are derived from this layout walk; the
            // reuse path keeps the previous frame's values (same ViewIds).
            self.baseline_offsets.clear();
            Some(self.create_layout_node(&mut layout, &tree.root)?)
        };
        let content = content
            .or_else(|| self.layout_nodes.get(&tree.root.id).copied())
            .ok_or("missing retained root layout node")?;
        let profile_nodes = Instant::now();
        // Built-in window chrome reserves 28 logical pixels above app content.
        // Give the layout tree the true client height so root scroll views can
        // shrink to the visible viewport instead of trapping their scroll range
        // behind the window edge.
        let content_height =
            (viewport.height as f32 - insets.top as f32 - insets.bottom as f32 - top_chrome)
                .max(1.0);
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
            &[shell],
        )?;
        self.layout_root = Some(root);
        if !reuse_layout || viewport_changed {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
            // Responsive branches are selected from their parent-constrained
            // width, which is only known after the first layout pass.
            for _ in 0..3 {
                if !self.finalize_responsive_branches(&tree.root, &mut layout)? {
                    break;
                }
                layout.compute(root, viewport.width as f32, viewport.height as f32)?;
            }
        }
        if (!reuse_layout || viewport_changed)
            && self.remeasure_constrained_text(&mut layout, &tree.root)?
        {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        let profile_layout = Instant::now();
        let shell_box = layout.layout(shell)?;
        let top_offset = if self.full_bleed { 0.0 } else { 28.0 };
        self.update_layout_motion(&layout, tree, shell_box, top_offset)?;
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
            shell_box.location.y + top_offset,
            canvas,
        )?;
        // REQ-445: derive the selected tab from the freshly painted buttons and
        // draw its eased indicator pill into this frame's widget scene. Must
        // happen before the scene is cached so the cached frame carries the
        // settled pill too.
        self.paint_tab_indicators(&mut widget_scene, theme);
        self.draw_open_select_menu(
            &mut widget_scene,
            theme,
            viewport.height as f32 - top_offset,
        );
        self.draw_open_context_menu(
            &mut widget_scene,
            theme,
            viewport.width as f32,
            viewport.height as f32 - top_offset,
        );
        // A palette removed from the current tree releases keyboard focus so
        // typing never edits a query whose panel is gone.
        if let Some(identity) = &self.active_palette
            && !self
                .palette_bounds
                .iter()
                .any(|bounds| &bounds.identity == identity)
        {
            self.active_palette = None;
            self.palette_preedit.clear();
        }
        let profile_paint = Instant::now();
        if !reuse_layout {
            let generation = self.layout_walk_generation;
            let removed_paths: Vec<_> = self
                .retained_layout_nodes
                .iter()
                .filter(|(_, (_, stamp))| *stamp != generation)
                .map(|(path, _)| path.clone())
                .collect();
            for path in removed_paths {
                if let Some((node, _)) = self.retained_layout_nodes.remove(&path) {
                    layout.remove(node)?;
                }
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
        let painted_cards = self
            .card_bounds
            .iter()
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        self.card_hover_tweens
            .retain(|identity, _| painted_cards.contains(identity));
        if self
            .hovered_card
            .as_ref()
            .is_some_and(|identity| !painted_cards.contains(identity))
        {
            self.hovered_card = None;
        }
        // Hover-action targets that disappeared from the painted tree keep
        // their exit deadline so a delayed exit action still fires once.
        let painted_hover_actions = self
            .hover_action_bounds
            .iter()
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        self.active_hover_actions
            .retain(|identity, _| painted_hover_actions.contains(identity));
        if profile {
            tail_started = Some(Instant::now());
        }
        // Paint into `widget_scene` so declarative effects ride along in the cached frame.
        self.paint_declarative_effects(&mut widget_scene, tree);
        self.paint_declarative_media(&mut widget_scene, tree);
        // Toasts paint on top of the widget tree (window-resident overlay).
        // REQ-382: exit-animation ghosts (`exit_retention`) draw on top of the
        // widget scene too so a closing modal's fading copy stays z-ordered
        // above background content instead of vanishing behind it.
        scene.append(&widget_scene, None);
        self.paint_presence_residues(scene, theme, states, assets, state_context, canvas);
        self.draw_toast_overlay(scene, viewport, theme);
        self.draw_notification_center(scene, viewport, theme);
        self.draw_pointer_drag_ghost(scene, viewport);
        self.draw_row_reorder_indicator(scene);
        self.cached_scene = widget_scene;
        self.scene_cache_valid = true;
        self.last_painted_tree = Some(tree.clone());
        self.last_painted_viewport = Some(viewport);
        self.last_painted_scale_bits = Some(scale_bits);
        self.last_painted_theme = Some(*theme);
        self.preserve_interaction_metadata = false;
        self.asset_only_invalidation = false;
        self.last_frame_stages = FrameStages {
            nodes_ms: profile_nodes.duration_since(profile_start).as_secs_f64() * 1000.0,
            layout_ms: profile_layout.duration_since(profile_nodes).as_secs_f64() * 1000.0,
            paint_ms: profile_paint.duration_since(profile_layout).as_secs_f64() * 1000.0,
        };
        if profile {
            if let Some(done) = prologue_done {
                eprintln!(
                    "stage prologue(pre-walks): {:.2}ms",
                    done.duration_since(profile_start).as_secs_f64() * 1000.0
                );
            }
            if let Some(started) = tail_started {
                eprintln!(
                    "stage tail(hit-index/scene-commit): {:.2}ms",
                    profile_paint.duration_since(started).as_secs_f64() * 1000.0
                );
            }
            eprintln!(
                "ame-ui frame {:?} nodes={:.2}ms layout={:.2}ms paint={:.2}ms",
                viewport,
                self.last_frame_stages.nodes_ms,
                self.last_frame_stages.layout_ms,
                self.last_frame_stages.paint_ms,
            );
        }
        // A modal disappearing removes its interaction tree before focus
        // metadata is validated. Restore the nearest still-mounted checkpoint
        // first, so a nested modal returns to its parent instead of losing the
        // original background focus target.
        if self
            .modal_focus_returns
            .iter()
            .any(|(identity, _)| !self.painted_modal_paths.contains(identity))
        {
            let mut restore_target = None;
            self.modal_focus_returns.retain(|(identity, target)| {
                if self.painted_modal_paths.contains(identity) {
                    return true;
                }
                if let Some(target) = target
                    && self
                        .focus_order
                        .iter()
                        .any(|visible| visible.identity == target.identity)
                {
                    // If several layers disappear at once, the last usable
                    // checkpoint is the deepest one whose owner still exists.
                    restore_target = Some(target.clone());
                }
                false
            });
            if let Some(target) = restore_target {
                self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
                self.focused_button = (!target.is_text_field
                    && !target.is_slider
                    && !target.is_timeline
                    && !target.is_split_pane
                    && !target.is_drag_source)
                    .then(|| target.identity.clone());
                self.focused_slider = target.is_slider.then(|| target.identity.clone());
                self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
                self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
                self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
                self.caret_visible = true;
                self.invalidate_paint_cache();
                self.followup_redraw_requested = true;
            }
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
                // SelectionItem focus geometry is tracked separately from
                // ordinary buttons and dropdown Select controls.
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
        if self.focused_timeline.as_ref().is_some_and(|path| {
            !self
                .timeline_bounds
                .iter()
                .any(|timeline| &timeline.identity == path && !timeline.disabled)
        }) {
            self.focused_timeline = None;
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
        Ok(())
    }
}

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_paint_override(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        paint_override: anim_paint::PaintOverride,
    ) -> Result<(), String> {
        // One-shot host API. Delegate to the same bake-and-append helper the
        // live window path uses, so the two paths cannot drift apart. The
        // helper suspends any renderer-held override while drawing the plain
        // subtree, so an explicit call never applies its override twice.
        let mut no_canvas = NoCanvasDispatch;
        anim_active_override::paint_override_pass(
            self,
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            false,
            &AssetStore::default(),
            &StateContext::default(),
            &mut no_canvas,
            paint_override,
        )
    }

    /// Opt into backdrop-blur capture mode: panels paint nothing (their
    /// subtrees are skipped) so the scratch scene holds everything behind
    /// them. The caller then renders that scene offscreen and re-registers
    /// the blurred panel regions with `set_backdrop_blur_images`.
    pub(crate) fn set_backdrop_skip_pass(&mut self, skip: bool) {
        self.backdrop_skip_pass = skip;
    }

    /// Drains the blur bounds recorded during a capture-mode pass.
    pub(crate) fn take_backdrop_blur_bounds(&mut self) -> Vec<BackdropBlurBounds> {
        std::mem::take(&mut self.backdrop_blur_bounds)
    }

    /// Registers the blurred panel images produced for a capture pass. The
    /// caller must re-create them after every registered pass.
    pub(crate) fn set_backdrop_blur_images(
        &mut self,
        images: Vec<(crate::view::ViewId, vello::peniko::ImageData)>,
    ) {
        self.backdrop_blur_images = images.into_iter().collect();
    }

    /// Looks up the blurred image registered for a panel.
    pub(super) fn backdrop_blur_image(
        &self,
        id: crate::view::ViewId,
    ) -> Option<&vello::peniko::ImageData> {
        self.backdrop_blur_images.get(&id)
    }
}
