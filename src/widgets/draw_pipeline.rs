use super::*;

// Live-paint dispatch and frame-stage modules; declaring them here keeps `widgets.rs` untouched.
#[path = "render/anim_active_override.rs"]
mod anim_active_override;
#[path = "draw_frame_prep.rs"]
mod draw_frame_prep;
#[path = "draw_post_paint.rs"]
mod draw_post_paint;
#[path = "render/effect_dispatch/mod.rs"]
pub mod effect_dispatch;
#[path = "render/media_dispatch.rs"]
pub mod media_dispatch;

/// Maps one recorded clip rectangle into the coordinate space of the node
/// currently being painted. Clips record the paint transform that was active
/// when they were pushed, which can differ from a descendant's transform when
/// an intermediate `.scale()`/`.rotate()` sits between the clip and the node.
pub(crate) fn active_clip_rect_in_node_space(
    clip: &ClipBounds,
    node_transform: vello::kurbo::Affine,
) -> Option<vello::kurbo::Rect> {
    let corners = [
        (f64::from(clip.x), f64::from(clip.y)),
        (
            f64::from(clip.x + clip.width),
            f64::from(clip.y),
        ),
        (
            f64::from(clip.x),
            f64::from(clip.y + clip.height),
        ),
        (
            f64::from(clip.x + clip.width),
            f64::from(clip.y + clip.height),
        ),
    ]
    .map(|(x, y)| {
        let world = clip.paint_transform * vello::kurbo::Point::new(x, y);
        crate::widgets::hit_test::paint_local_point(node_transform, world.x, world.y)
    });
    if corners.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return None;
    }
    let xs = corners.iter().map(|(x, _)| *x);
    let ys = corners.iter().map(|(_, y)| *y);
    Some(vello::kurbo::Rect::new(
        xs.clone().fold(f64::INFINITY, f64::min),
        ys.clone().fold(f64::INFINITY, f64::min),
        xs.fold(f64::NEG_INFINITY, f64::max),
        ys.fold(f64::NEG_INFINITY, f64::max),
    ))
}

impl WidgetRenderer {
    pub(crate) fn intersect_with_active_clips(
        &self,
        rect: vello::kurbo::Rect,
    ) -> vello::kurbo::Rect {
        self.active_clips.iter().fold(rect, |acc, clip| {
            let Some(clip_rect) = active_clip_rect_in_node_space(clip, self.paint_transform)
            else {
                return vello::kurbo::Rect::new(acc.x0, acc.y0, acc.x0, acc.y0);
            };
            let x0 = acc.x0.max(clip_rect.x0);
            let y0 = acc.y0.max(clip_rect.y0);
            let x1 = acc.x1.min(clip_rect.x1).max(x0);
            let y1 = acc.y1.min(clip_rect.y1).max(y0);
            vello::kurbo::Rect::new(x0, y0, x1, y1)
        })
    }

    pub(crate) fn record_covering_overlay_for_text(&mut self, rect: vello::kurbo::Rect) {
        if self.last_focused_caret_overlay.is_some() || self.active_text_overlay_clip_rect.is_some()
        {
            self.active_text_covering_rects.push(rect);
        }
    }

    fn append_active_text_overlay(&self, scene: &mut Scene) {
        if let Some(overlay_clip) = self.active_text_overlay_clip_rect {
            let has_area = overlay_clip.width() > 0.0 && overlay_clip.height() > 0.0;
            let covered_by_modal = self.active_text_covering_rects.iter().any(|covering| {
                covering.x0 <= overlay_clip.x0
                    && covering.y0 <= overlay_clip.y0
                    && covering.x1 >= overlay_clip.x1
                    && covering.y1 >= overlay_clip.y1
            });
            if has_area && !covered_by_modal {
                scene.push_clip_layer(
                    vello::peniko::Fill::NonZero,
                    Affine::IDENTITY,
                    &overlay_clip,
                );
                scene.append(&self.active_text_overlay_scene, None);
                scene.pop_layer();
            }
        } else {
            scene.append(&self.active_text_overlay_scene, None);
        }
        if self.caret_visible
            && let Some(caret) = &self.last_focused_caret_overlay
            && caret.clip_rect.width() > 0.0
            && caret.clip_rect.height() > 0.0
        {
            let caret_world = caret.transform.transform_rect_bbox(caret.caret_rect);
            let occluded = self.active_text_covering_rects.iter().any(|covering| {
                let x0 = caret_world.x0.max(covering.x0);
                let y0 = caret_world.y0.max(covering.y0);
                let x1 = caret_world.x1.min(covering.x1);
                let y1 = caret_world.y1.min(covering.y1);
                x1 > x0 && y1 > y0
            });
            if !occluded {
                scene.push_clip_layer(
                    vello::peniko::Fill::NonZero,
                    caret.transform,
                    &caret.clip_rect,
                );
                scene.fill(
                    vello::peniko::Fill::NonZero,
                    caret.transform,
                    caret.color,
                    None,
                    &caret.caret_rect,
                );
                scene.pop_layer();
            }
        }
    }

    /// Returns the persistent retained node tree reconciled across frames.
    pub fn retained_tree(&self) -> &crate::retained_tree::RetainedTree {
        &self.retained_tree
    }

    /// Mutable access to the persistent retained node tree for leaf-binding fast-path updates.
    pub fn retained_tree_mut(&mut self) -> &mut crate::retained_tree::RetainedTree {
        &mut self.retained_tree
    }

    /// Returns the 4-pass frame pipeline guard.
    pub fn pipeline_guard(&self) -> &crate::retained_tree::FramePipelineGuard {
        &self.pipeline_guard
    }

    /// Returns reconciliation statistics from the most recent drawn frame.
    pub fn last_reconcile_stats(&self) -> crate::retained_tree::ReconcileStats {
        self.last_reconcile_stats
    }

    pub fn repaint_boundary_stats(&self) -> RepaintBoundaryStats {
        self.repaint_boundary_stats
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

    /// Layout and paint with canvas dispatch per visible slot; clean scenes
    /// replay the cached scene instead of calling back into the host.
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
        self.last_frame_reused_scene = false;
        // A host that owns an animation clock installs its per-frame override
        // on the renderer; this is the single live draw entry point the
        // window uses, so the override reaches real Vello output here. `None`
        // and identity overrides skip the helper entirely and keep the
        // existing frame byte-for-byte.
        if let Some(paint_override) = self.active_paint_override
            && !paint_override.is_identity()
        {
            return anim_active_override::paint_override_pass(
                anim_active_override::OverridePassArgs {
                    renderer: self,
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
                },
            );
        }
        // Shared design tokens resolve onto the supplied theme once per draw.
        // Every paint path below already reads the concrete theme fields, so a
        // token change alters the effective Theme and invalidates the caches.
        let resolved_theme = self.resolve_design_theme(theme);
        let theme = &resolved_theme;
        self.sync_property_transition_completion();
        // Renderer entry points are public and can receive trees without going
        // through the app runtime. Validate changed snapshots before recursive
        // layout/paint walks; the bounded iterative comparison also protects
        // this check from malformed depth and node counts.
        if self.pipeline_guard.current_pass() != crate::retained_tree::FramePass::Idle {
            self.pipeline_guard.finish_frame();
        }
        let _ = self.pipeline_guard.begin_update_lifecycle();
        let reconcile_now = self.animation_time_override.unwrap_or_else(Instant::now);
        self.last_reconcile_stats = self.retained_tree.reconcile(&tree.root, reconcile_now);
        let (tree_unchanged, _) = tree.compare_with_limits(self.last_painted_tree.as_ref())?;
        if !tree_unchanged {
            tree.validate()?;
            self.tree_generation = self.tree_generation.wrapping_add(1);
        }

        // Vanished subtree roots are detected before any work happens so the
        // presence ghost can be painted once per frame until it fades out.
        self.prune_presence_records();
        if !tree_unchanged {
            self.detect_presence_residues(tree);
            self.reconcile_reentry_records(tree);
        }
        if !self.layout_tree_valid {
            self.layout_tree = LayoutTree::new();
            self.layout_nodes.clear();
            self.retained_layout_nodes.clear();
            self.virtual_content_nodes.clear();
            self.virtual_grid_nodes.clear();
            self.virtual_leading_nodes.clear();
            self.virtual_trailing_nodes.clear();
            self.layout_shell = None;
            self.layout_root = None;
            self.layout_tree_valid = true;
            reuse_layout = false;
            self.invalidate_paint_cache();
        }
        let precollected_assets = if !self.tree_metadata_valid || !tree_unchanged {
            self.collect_tree_metadata(tree, !tree_unchanged)
        } else {
            None
        };
        // Measured row heights / item widths depend on the wrap width and
        // theme typography. Drop the previous window's measurements so
        // prepare_virtual_ranges recomputes the range from fresh estimates
        // instead of reusing heights from the old viewport.
        let wrap_width_changed = self
            .last_painted_viewport
            .is_some_and(|previous| previous.width != viewport.width);
        if wrap_width_changed || self.last_painted_theme != Some(*theme) {
            self.virtual_row_heights.clear();
            self.virtual_item_widths.clear();
        }
        let virtual_range_changed =
            if self.tree_has_virtual_lists || !self.virtual_ranges.is_empty() {
                self.prepare_virtual_ranges(&tree.root, states, viewport.width as f32)?
            } else {
                false
            };
        let animation_active = self.has_active_animations();
        // Recomputed while painting the visible tree so removed/offscreen GIFs
        // stop requesting frames instead of keeping the window awake forever.
        self.active_animated_images = false;
        if virtual_range_changed {
            // Keep per-node scene cache entries across virtual scroll window
            // shifts so scrolled rows remain reusable and LRU eviction runs.
            self.scene_cache_valid = false;
            self.asset_only_invalidation = false;
            self.retained_tree.invalidate_all_repaint_boundaries();
        }
        let active_assets =
            self.sync_active_assets(tree, tree_unchanged, scale_factor, precollected_assets);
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
        let has_custom_canvas = self.tree_has_canvas;
        self.canvas_scenes_reused = 0;
        self.canvas_frame_dirty_cache.clear();
        self.dirty_region_skipped_nodes = 0;
        self.repaint_boundary_stats = RepaintBoundaryStats::default();
        self.scene_cache_epoch = self.scene_cache_epoch.wrapping_add(1).max(1);
        let can_try_full_scene_cache = !self.inspector_enabled
            && !self.accessibility_enabled
            && self.scene_cache_valid
            && !animation_active
            && tree_unchanged
            && self.last_painted_viewport == Some(viewport)
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme);
        let all_canvases_clean = can_try_full_scene_cache
            && (!has_custom_canvas
                || (!self.canvas_by_id.is_empty()
                    && self.canvas_by_id.keys().all(|canvas_id| {
                        let rev = canvas.scene_revision(canvas_id);
                        let dirty = match rev {
                            Some(r) => self.canvas_revision_cache.get(canvas_id) != Some(&r),
                            None => {
                                let d = canvas.scene_dirty(canvas_id);
                                self.canvas_frame_dirty_cache.insert(canvas_id.clone(), d);
                                d
                            }
                        };
                        !dirty
                    })));
        if all_canvases_clean {
            if has_custom_canvas {
                self.canvas_scenes_reused = self.canvas_by_id.len();
            }
            self.canvas_frame_dirty_cache.clear();
            self.last_frame_reused_scene = true;
            scene.append(&self.cached_scene, None);
            self.append_active_text_overlay(scene);
            self.draw_notification_center(scene, viewport, theme);
            self.draw_pointer_drag_ghost(scene, viewport);
            self.draw_row_reorder_indicator(scene);
            self.last_dirty_region = crate::dirty_region::DirtyRegion::empty();
            self.repaint_boundary_stats.scene_cache_entries = self.node_scene_cache.len();
            self.repaint_boundary_stats.scene_cache_bytes = self
                .node_scene_cache
                .values()
                .map(|entry| entry.estimated_bytes)
                .sum();
            self.pipeline_guard.finish_frame();
            return Ok(());
        }
        // Keep caches only for canvases that existed in the previous paint;
        // dropped slots must not leak their recorded scenes.
        if !self.canvas_scene_cache.is_empty() {
            let previous_canvas_ids: HashSet<String> = self.canvas_by_id.keys().cloned().collect();
            self.canvas_scene_cache
                .retain(|canvas_id, _| previous_canvas_ids.contains(canvas_id));
        }
        self.canvas_bounds.clear();
        self.canvas_paint_transforms.clear();
        self.canvas_by_id.clear();
        self.canvas_hit_index.invalidate();
        if !tree_unchanged {
            self.retain_text_caches_for_tree(tree);
        }
        static UI_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let profile = *UI_PROFILE.get_or_init(|| std::env::var_os("AME_UI_PROFILE").is_some());
        let accordion_changed = if self.tree_has_accordions {
            self.prepare_accordions(&tree.root, states)
        } else {
            false
        };
        let mut reuse_layout = reuse_layout
            && tree_unchanged
            && !virtual_range_changed
            && !animation_active
            && !accordion_changed
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme);
        let mut prologue_done: Option<Instant> = None;
        let profile_start = Instant::now();
        self.active_time_animations.set(false);
        self.painted_effect_media_bounds.clear();
        if !self.prologue_cache_valid
            || !tree_unchanged
            || virtual_range_changed
            || !self.reentry_records.is_empty()
        {
            self.table_virtual_list_paths.clear();
            self.table_cell_paths.clear();
            self.table_cell_row_heights.clear();
            render::collect_table_focus_paths(
                &tree.root,
                false,
                &mut self.table_virtual_list_paths,
                &mut self.table_cell_paths,
                &mut self.table_cell_row_heights,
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
            if !tree_unchanged || !self.reentry_records.is_empty() {
                self.node_scene_cache
                    .retain(|path, _| self.cacheable_scene_paths.contains(path));
            }
            self.prologue_cache_valid = self.reentry_records.is_empty();
        }
        if profile {
            prologue_done = Some(Instant::now());
        }
        self.preserve_interaction_metadata = asset_only_frame;
        if !tree_unchanged && !self.requested_assets.is_empty() {
            self.requested_assets
                .retain(|key| active_assets.contains(key));
        }
        let mut tail_started: Option<Instant> = None;
        if !asset_only_frame {
            self.invalidate_frame_interaction_metadata();
        }
        self.active_clips.clear();
        self.active_scroll_paths.clear();
        self.paint_transform = Affine::IDENTITY;
        if self.inspector_enabled || self.accessibility_enabled {
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
        }
        self.layout_nodes.clear();
        let _ = self.pipeline_guard.begin_layout();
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
        let mapped_retained = if reuse_layout {
            if self.map_retained_layout_nodes(&tree.root).is_ok()
                && (!viewport_changed
                    || self
                        .refresh_text_measurements(&mut layout, &tree.root)
                        .is_ok())
            {
                true
            } else {
                self.layout_nodes.clear();
                reuse_layout = false;
                false
            }
        } else {
            false
        };
        let content = if mapped_retained {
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
        let shell_style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            direction: self.layout_direction(),
            size: LayoutSize {
                width: length(content_width),
                height: length(content_height),
            },
            align_items: taffy::AlignItems::STRETCH,
            justify_content: taffy::JustifyContent::FLEX_START,
            ..Default::default()
        };
        let root_style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            direction: self.layout_direction(),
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
        };
        let shell = layout.upsert(self.layout_shell, shell_style.clone(), &[content])?;
        self.layout_shell = Some(shell);
        let root = layout.upsert(self.layout_root, root_style.clone(), &[shell])?;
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
        if (!reuse_layout || viewport_changed) && self.tree_has_virtual_lists {
            // Virtual windows were resolved from the previous frame's layout
            // widths (grid columns, wrapped row heights). Re-resolve them
            // against this frame's resolved layout and remount the slice when
            // the window moved so a width change never paints a stale range.
            for _ in 0..2 {
                self.layout_tree = layout;
                let ranges_changed =
                    self.prepare_virtual_ranges(&tree.root, states, viewport.width as f32)?;
                layout = std::mem::take(&mut self.layout_tree);
                if !ranges_changed {
                    break;
                }
                self.layout_nodes.clear();
                self.layout_walk_generation += 1;
                self.baseline_offsets.clear();
                let content = self.create_layout_node(&mut layout, &tree.root)?;
                let shell =
                    layout.upsert(Some(shell), shell_style.clone(), &[content])?;
                self.layout_shell = Some(shell);
                let root = layout.upsert(Some(root), root_style.clone(), &[shell])?;
                self.layout_root = Some(root);
                layout.compute(root, viewport.width as f32, viewport.height as f32)?;
                for _ in 0..3 {
                    if !self.finalize_responsive_branches(&tree.root, &mut layout)? {
                        break;
                    }
                    layout.compute(root, viewport.width as f32, viewport.height as f32)?;
                }
                if self.remeasure_constrained_text(&mut layout, &tree.root)? {
                    layout.compute(root, viewport.width as f32, viewport.height as f32)?;
                }
                self.refresh_baseline_offsets(&layout, &tree.root);
                self.invalidate_paint_cache();
            }
        }
        self.refresh_baseline_offsets(&layout, &tree.root);
        let profile_layout = Instant::now();
        let shell_box = layout.layout(shell)?;
        let top_offset = if self.full_bleed { 0.0 } else { 28.0 };
        let compute_dirty = !reuse_layout || viewport_changed;
        if viewport_changed {
            self.layout_motion_tweens.clear();
            self.vanished_motion_tweens.clear();
            self.previous_layout_bounds.clear();
        }
        if reuse_layout && !viewport_changed && !self.previous_layout_bounds.is_empty() {
            self.prune_vanished_motion_tweens();
        } else {
            self.update_layout_motion(&layout, tree, shell_box, top_offset, compute_dirty)?;
        }
        if !reuse_layout {
            self.prune_stale_layout_nodes(&mut layout)?;
        }
        if !compute_dirty {
            self.last_dirty_region = crate::dirty_region::DirtyRegion::empty();
        }
        let _ = self.pipeline_guard.begin_paint();
        self.active_text_overlay_scene.reset();
        self.last_focused_caret_overlay = None;
        self.active_text_overlay_clip_rect = None;
        self.active_text_covering_rects.clear();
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
            viewport.width as f32,
            viewport.height as f32,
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
        self.reconcile_post_paint_hover_and_virtuals(&mut layout, reuse_layout)?;
        self.layout_tree = layout;
        self.layout_tree_valid = true;
        if profile {
            tail_started = Some(Instant::now());
        }
        // Paint into `widget_scene` so declarative effects ride along in the cached frame.
        let cached_effects = std::mem::take(&mut self.cached_declarative_effects);
        self.repaint_boundary_stats.render_pass_boundaries = cached_effects
            .iter()
            .filter(|e| matches!(e.effect, effect_dispatch::ViewPaintEffect::LiquidGlass(_)))
            .count()
            + self.backdrop_blur_bounds.len();
        self.paint_declarative_effects_slice(&mut widget_scene, tree, &cached_effects);
        self.cached_declarative_effects = cached_effects;
        self.paint_declarative_media_slice(&mut widget_scene, tree, &self.cached_declarative_media);
        // Toasts paint on top of the widget tree (window-resident overlay).
        // REQ-382: exit-animation ghosts (`exit_retention`) draw on top of the
        // widget scene too so a closing modal's fading copy stays z-ordered
        // above background content instead of vanishing behind it.
        scene.append(&widget_scene, None);
        self.append_active_text_overlay(scene);
        self.paint_presence_residues(scene, theme, states, assets, state_context, canvas);
        if !tree_unchanged {
            // Presence ghosts are painted before this point so a node that
            // just left the tree still resolves its own widget state for its
            // exit frame; afterwards only mounted nodes keep their state.
            states.retain_paths(&collect_view_state_paths(&tree.root));
            let sheet_paths = collect_view_paths_matching(&tree.root, |kind| {
                matches!(kind, ViewKind::BottomSheetPanel { .. })
            });
            self.bottom_sheet_states
                .retain(|path, _| sheet_paths.contains(path));
            self.bottom_sheet_ticks
                .retain(|path, _| sheet_paths.contains(path));
            if self
                .active_bottom_sheet
                .as_ref()
                .is_some_and(|(path, _, _)| !sheet_paths.contains(path))
            {
                self.active_bottom_sheet = None;
                self.bottom_sheet_pointer_samples.clear();
            }
            let overlay_paths = collect_view_paths_matching(&tree.root, |kind| {
                matches!(kind, ViewKind::Overlay { .. })
            });
            self.overlay_transition_states
                .retain(|path, _| overlay_paths.contains(path));
        }
        self.draw_toast_overlay(scene, viewport, theme);
        self.draw_notification_center(scene, viewport, theme);
        self.draw_pointer_drag_ghost(scene, viewport);
        self.draw_row_reorder_indicator(scene);
        self.cached_scene = widget_scene;
        self.scene_cache_valid = true;
        if !tree_unchanged {
            self.last_painted_tree = Some(tree.clone());
        }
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
        if let Some(tip) = self.dynamic_canvas_tooltip.clone()
            && self.machines.hover.shown_target() == Some(&tip.identity)
        {
            crate::widgets::tooltip::paint_tooltip_bubble(self, scene, theme, &tip.text, tip.rect);
        }
        self.reconcile_post_paint_focus(viewport_changed);
        self.repaint_boundary_stats.scene_cache_entries = self.node_scene_cache.len();
        self.repaint_boundary_stats.scene_cache_bytes = self
            .node_scene_cache
            .values()
            .map(|entry| entry.estimated_bytes)
            .sum();
        self.pipeline_guard.finish_frame();
        Ok(())
    }
}

#[cfg(test)]
mod rtl_layout_tests {
    use super::*;

    #[test]
    fn rtl_root_reverses_hstack_visual_order() {
        let source = r#"
app RtlProbe {
  window { title: "RTL" size: 360, 120 min_size: 240, 80 }
  action first;
  action second;
  view {
    HStack(spacing: 8) {
      Button("First", action: first)
      Button("Second", action: second)
    }
  }
}
"#;
        let runtime = crate::lang::compile("rtl_probe.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("view tree");
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer.set_text_direction(crate::rtl_layout::TextDirection::Rtl);
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 360,
                    height: 120,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.button_bounds.len() >= 2);
        assert!(
            renderer.button_bounds[0].x > renderer.button_bounds[1].x,
            "RTL layout must place the first button on the right"
        );
    }
}

#[cfg(test)]
mod clip_transform_tests {
    use super::*;

    #[test]
    fn active_clips_are_mapped_into_the_current_node_transform_space() {
        let mut renderer = WidgetRenderer::new();
        let transform = vello::kurbo::Affine::translate((50.0, 0.0));
        renderer.paint_transform = transform;
        renderer.active_clips.push(ClipBounds {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            paint_transform: transform,
        });
        let clipped = renderer.intersect_with_active_clips(vello::kurbo::Rect::new(
            0.0, 0.0, 100.0, 100.0,
        ));
        assert_eq!(clipped, vello::kurbo::Rect::new(0.0, 0.0, 10.0, 10.0));
    }

    #[test]
    fn singular_node_transform_yields_empty_clip() {
        let clip = ClipBounds {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            paint_transform: vello::kurbo::Affine::IDENTITY,
        };
        assert!(active_clip_rect_in_node_space(&clip, vello::kurbo::Affine::scale(0.0)).is_none());
    }
}

#[cfg(test)]
mod view_state_pruning_tests {
    use super::*;

    const SOURCE: &str = r#"
app PruneProbe {
  window { title: "Prune" size: 320, 200 min_size: 200, 120 }
  bind show: Bool = true;
  view {
    VStack(spacing: 12) {
      If(show) { Text("branch body") }
    }
  }
}
"#;

    fn path_of_text(tree: &crate::view::ViewTree, text: &str) -> crate::view::NodePath {
        fn walk(
            node: &crate::view::ViewNode,
            text: &str,
            found: &mut Option<crate::view::NodePath>,
        ) {
            if let ViewKind::Text(value) = &node.kind
                && value == text
            {
                *found = Some(node.identity.clone());
            }
            for child in &node.children {
                walk(child, text, found);
            }
        }
        let mut found = None;
        walk(&tree.root, text, &mut found);
        found.expect("text node is in the tree")
    }

    fn draw_tree(
        renderer: &mut WidgetRenderer,
        tree: &crate::view::ViewTree,
        states: &mut crate::state::ViewStateStore,
    ) {
        renderer
            .draw(
                &mut Scene::new(),
                tree,
                crate::app::Viewport {
                    width: 320,
                    height: 200,
                },
                states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("draws");
    }

    #[test]
    fn paint_drops_view_state_for_nodes_that_left_the_tree() {
        let mut runtime = crate::lang::compile("prune_probe.ame", SOURCE).expect("compiles");
        let shown = runtime.view_tree().expect("shown tree");
        let branch_path = path_of_text(&shown, "branch body");
        let pressed_path = button_pressed_path(&branch_path);
        let mut states = crate::state::StateContext::default().view_state_store();
        let mut renderer = WidgetRenderer::default();
        draw_tree(&mut renderer, &shown, &mut states);

        states
            .state_for(&branch_path, 0_u32)
            .unwrap()
            .set(7);
        states
            .state_for(&pressed_path, false)
            .unwrap()
            .set(true);

        runtime
            .set_binding("show", crate::lang::Value::Bool(false))
            .expect("binding updates");
        let hidden = runtime.view_tree().expect("hidden tree");
        draw_tree(&mut renderer, &hidden, &mut states);

        assert!(states.existing::<u32>(&branch_path).is_none());
        assert!(states.existing::<bool>(&pressed_path).is_none());

        // The branch returns with a fresh default, not the stale value.
        runtime
            .set_binding("show", crate::lang::Value::Bool(true))
            .expect("binding updates");
        let shown_again = runtime.view_tree().expect("shown tree again");
        draw_tree(&mut renderer, &shown_again, &mut states);
        assert_eq!(states.state_for(&branch_path, 0_u32).unwrap().get(), 0);
    }

    #[test]
    fn mounted_node_state_survives_an_unrelated_tree_change() {
        let mut runtime = crate::lang::compile("prune_probe.ame", SOURCE).expect("compiles");
        let shown = runtime.view_tree().expect("shown tree");
        let branch_path = path_of_text(&shown, "branch body");
        let mut states = crate::state::StateContext::default().view_state_store();
        let mut renderer = WidgetRenderer::default();
        draw_tree(&mut renderer, &shown, &mut states);
        states
            .state_for(&branch_path, 0_u32)
            .unwrap()
            .set(9);

        // Appending a sibling changes the tree while the branch keeps its
        // structural path (slot 0 under the VStack).
        let sibling = r#"
app PruneProbe {
  window { title: "Prune" size: 320, 200 min_size: 200, 120 }
  bind show: Bool = true;
  view {
    VStack(spacing: 12) {
      If(show) { Text("branch body") }
      Text("new sibling")
    }
  }
}
"#;
        let mut rebuilt = crate::lang::compile("prune_probe.ame", sibling).expect("compiles");
        let tree_with_sibling = rebuilt.view_tree().expect("shown tree");
        draw_tree(&mut renderer, &tree_with_sibling, &mut states);
        assert_eq!(states.state_for(&branch_path, 0_u32).unwrap().get(), 9);
    }
}
