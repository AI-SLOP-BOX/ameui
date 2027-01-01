use super::*;
use crate::widgets::render::part02::PaintNodeRequest;

#[path = "part01_wrappers.rs"]
mod part01_wrappers;

impl WidgetRenderer {
    /// REQ-357 phase 2: the paint wrapper used by the tree walk. When a
    /// node's identity is re-entering from a presence ghost, paint its
    /// subtree into a scratch scene and composite it under a fading alpha
    /// layer whose value comes from the ghost's last appearance.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_node(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        parent_x: f32,
        parent_y: f32,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        static REENTRY_TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *REENTRY_TRACE.get_or_init(|| std::env::var_os("AME_REENTRY_TRACE").is_some()) {
            eprintln!("paint_node trace {:?}", node.identity);
        }
        if !self.preserve_interaction_metadata
            && node.modifiers.as_deref().is_some_and(|modifiers| modifiers.inert)
        {
            // Inert subtrees (for example a navigation page that has faded
            // out) paint for the transition but register no hit or focus
            // targets, so clicks and Tab never reach an invisible page.
            self.preserve_interaction_metadata = true;
            let result = self.paint_node(
                scene,
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            );
            self.preserve_interaction_metadata = false;
            return result;
        }
        self.paint_depth += 1;
        // REQ-363: only the outermost real paint drives the hero layer.
        // Presence ghosts paint with metadata preservation on and must not
        // publish a scene snapshot or advance a flight.
        let is_frame_root = self.paint_depth == 1 && !self.preserve_interaction_metadata;
        if self.paint_depth > 128 {
            self.paint_depth -= 1;
            return Err(format!(
                "paint depth exceeded 128 at {:?} — possible infinite layout or paint recursion",
                node.identity
            ));
        }
        let reentry = if self.reentry_records.is_empty() {
            None
        } else {
            self.layout_node_absolute(layout, node, parent_x, parent_y)
                .and_then(|_| self.reentry_alpha(&node.identity))
        };
        if let Some(alpha) = reentry {
            let clip_bounds = self
                .layout_node_absolute(layout, node, parent_x, parent_y)
                .expect("bounds were present above");
            let clip_rect = Rect::new(
                f64::from(clip_bounds[0]),
                f64::from(clip_bounds[1]),
                f64::from(clip_bounds[0] + clip_bounds[2]),
                f64::from(clip_bounds[1] + clip_bounds[3]),
            );
            let mut reentry_scene = Scene::new();
            let result = self.paint_node_inner(
                &mut reentry_scene,
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            );
            if let Err(error) = &result {
                self.paint_depth -= 1;
                return Err(error.clone());
            }
            scene.push_layer(
                Fill::NonZero,
                vello::peniko::BlendMode::default(),
                alpha,
                Affine::IDENTITY,
                &clip_rect,
            );
            scene.append(&reentry_scene, Some(Affine::IDENTITY));
            scene.pop_layer();
            if is_frame_root {
                self.drive_hero_flights(scene, node, layout, parent_x, parent_y);
            }
            self.paint_depth -= 1;
            return result;
        }
        // REQ-259: a drag source released with velocity gets a brief, bounded
        // pseudo-stretch on its next paint, spring-decaying back toward 1.0.
        // Mirror the Scale view: paint the subtree in isolation under a
        // centered scale so every primitive (including text) stretches, and
        // keep paint_transform in sync so hit bounds follow the visual.
        if self.drag_release_stretch.is_some()
            && let Some(factor) = self.sample_drag_release_stretch(&node.identity)
            && let Some([bx, by, bw, bh]) =
                self.layout_node_absolute(layout, node, parent_x, parent_y)
        {
            let center = (f64::from(bx + bw * 0.5), f64::from(by + bh * 0.5));
            let transform = Affine::translate(center)
                * Affine::scale(f64::from(factor))
                * Affine::translate((-center.0, -center.1));
            let mut stretched_scene = Scene::new();
            let previous_transform = self.paint_transform;
            self.paint_transform = previous_transform * transform;
            let result = self.paint_node_inner(
                &mut stretched_scene,
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            );
            self.paint_transform = previous_transform;
            if let Err(error) = &result {
                self.paint_depth -= 1;
                return Err(error.clone());
            }
            scene.append(&stretched_scene, Some(transform));
            if is_frame_root {
                self.drive_hero_flights(scene, node, layout, parent_x, parent_y);
            }
            self.paint_depth -= 1;
            return result;
        }
        let result = self.paint_node_inner(
            scene,
            layout,
            node,
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas,
        );
        // Draw the flight layer after the widget children, so matches lifted
        // out of clips/z-orders composite above the normal scene.
        if is_frame_root {
            self.drive_hero_flights(scene, node, layout, parent_x, parent_y);
        }
        self.paint_depth -= 1;
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_node_inner(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        mut parent_x: f32,
        mut parent_y: f32,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        // Nodes with zero layout size paint nothing and register no hit/focus
        // targets (hidden KeepAlive / Responsive branches stay mounted but hidden).
        let cached_bounds = if let Some(layout_node) = self.layout_nodes.get(&node.id).copied() {
            if layout.is_display_none(layout_node) {
                return Ok(());
            }
            match layout.layout(layout_node) {
                Ok(box_bounds) if box_bounds.size.width <= 0.0 || box_bounds.size.height <= 0.0 => {
                    return Ok(());
                }
                Ok(box_bounds) => Some(box_bounds),
                Err(_) => None,
            }
        } else {
            None
        };
        // REQ-358 layout-move interpolation. The node paints at an eased
        // position between its laid-out back pinned position and where it
        // drew last frame. Layout stays final; only paint shifts.
        let (motion_x, motion_y) = self.layout_motion_offset(&node.identity);
        parent_x += motion_x;
        parent_y += motion_y;
        // Viewport culling: a subtree whose layout box sits entirely outside
        // the visible viewport (plus a margin for shadows and glow) paints
        // nothing and cannot be interacted with, so skip the whole walk. Long
        // scroll contents keep their frame cost proportional to the visible
        // rows, not the document size. Diagnostics passes need every node, so
        // culling is disabled while recording metadata.
        // Inside a ScrollView, a container's Taffy box may be shorter than its
        // overflowing children (e.g. a VStack shrunk to viewport height whose
        // rows extend below). Only cull leaf nodes inside active scroll views so
        // scrolled-in descendants still paint and register hit/focus bounds.
        if !self.preserve_interaction_metadata
            && !self.accessibility_enabled
            && !self.inspector_enabled
            && !matches!(node.kind, ViewKind::Canvas { .. })
            && (self.active_scroll_paths.is_empty() || node.children.is_empty())
            && let Some(viewport) = self.last_painted_viewport
            && let Some(box_bounds) = cached_bounds
        {
            const CULL_MARGIN: f32 = 64.0;
            let x = parent_x + box_bounds.location.x;
            let y = parent_y + box_bounds.location.y;
            let outside = x > viewport.width as f32 + CULL_MARGIN
                || y > viewport.height as f32 + CULL_MARGIN
                || x + box_bounds.size.width < -CULL_MARGIN
                || y + box_bounds.size.height < -CULL_MARGIN;
            if outside {
                return Ok(());
            }
        }
        if let ViewKind::Offset { x, y } = node.kind {
            let bounds = cached_bounds
                .ok_or_else(|| "missing computed layout node for Offset".to_owned())?;
            let child = node
                .children
                .first()
                .ok_or_else(|| "Offset requires a child".to_owned())?;
            return self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                parent_x + bounds.location.x + x as f32,
                parent_y + bounds.location.y + y as f32,
                canvas,
            );
        }
        // REQ-463: a ZoomLOD container paints exactly one branch. When the
        // current zoom scale is outside [min_scale, max_scale] the detailed
        // child is skipped entirely (no ink, no hit targets) and the cheap
        // simplified placeholder is painted instead. Both decisions come from
        // the same pure `lod_allows` predicate the hit-test path consults.
        if let ViewKind::ZoomLod {
            min_scale,
            max_scale,
        } = node.kind
        {
            let bounds = cached_bounds
                .ok_or_else(|| "missing computed layout node for ZoomLOD".to_owned())?;
            let show_detail =
                crate::widgets::zoom_lod::lod_allows(min_scale, max_scale, self.zoom_lod_scale);
            self.record_zoom_lod_branch(&node.identity, show_detail);
            // Slot 0 carries `detail`, slot 1 the `simplified` placeholder.
            let child_index = usize::from(!show_detail);
            let child = node
                .children
                .get(child_index)
                .ok_or_else(|| "ZoomLOD is missing its selected branch".to_owned())?;
            return self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                parent_x + bounds.location.x,
                parent_y + bounds.location.y,
                canvas,
            );
        }
        if let ViewKind::Responsive {
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
        } = node.kind
        {
            let bounds = cached_bounds
                .ok_or_else(|| "missing computed layout node for Responsive".to_owned())?;
            let selected = crate::view::responsive_selected_child_index(
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
                node.children.len(),
                bounds.size.width,
            );
            let child = node
                .children
                .get(selected)
                .ok_or_else(|| "Responsive selected a missing branch".to_owned())?;
            return self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                parent_x + bounds.location.x,
                parent_y + bounds.location.y,
                canvas,
            );
        }
        if let Some(result) = self.paint_node_wrapper_branch(part01_wrappers::WrapperBranchArgs {
            scene,
            layout,
            node,
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas,
        }) {
            return result;
        }
        if !self.inspector_enabled
            && !self.accessibility_enabled
            && !self.preserve_interaction_metadata
            && !self.backdrop_skip_pass
            && !self.property_transition_blocks_cache(&node.identity)
            && !self.cacheable_scene_paths.contains(&node.identity)
            && let Some(boundary_id) = self.retained_tree.node_for_view(node.id).filter(|&rid| {
                self.retained_tree
                    .get(rid)
                    .is_some_and(|n| n.is_repaint_boundary)
            })
            && let Some(bounds) = cached_bounds
        {
            let meta = crate::retained_tree::BoundaryCacheMeta {
                parent_origin: (parent_x.to_bits(), parent_y.to_bits()),
                layout_location: (bounds.location.x.to_bits(), bounds.location.y.to_bits()),
                size: (bounds.size.width.to_bits(), bounds.size.height.to_bits()),
                scale_bits: self.scale_factor.to_bits(),
                theme: *theme,
                has_interaction_metadata: false,
            };
            if let Some(cached) = self
                .retained_tree
                .clean_boundary_scene_matching(boundary_id, &meta)
            {
                scene.append(cached, None);
                self.repaint_boundary_stats.boundary_hits += 1;
                #[cfg(test)]
                {
                    self.retained_scene_hits += 1;
                }
                return Ok(());
            }
            let meta_before = self.interaction_metadata_counts();
            let anim_before = self.active_time_animations.get();
            let mut boundary_scene = Scene::new();
            self.paint_node_uncached_with_bounds(PaintNodeRequest {
                scene: &mut boundary_scene,
                layout,
                node,
                cached_bounds: Some(bounds),
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            })?;
            scene.append(&boundary_scene, None);
            let has_interaction_metadata = self.interaction_metadata_counts() != meta_before
                || (!anim_before && self.active_time_animations.get());
            let mut stored_meta = meta;
            stored_meta.has_interaction_metadata = has_interaction_metadata;
            self.retained_tree.store_boundary_scene_with_meta(
                boundary_id,
                boundary_scene,
                stored_meta,
            );
            self.repaint_boundary_stats.boundary_misses += 1;
            return Ok(());
        }
        if self.inspector_enabled
            || self.accessibility_enabled
            || self.property_transition_blocks_cache(&node.identity)
            || !self.cacheable_scene_paths.contains(&node.identity)
        {
            // Paint bypassing the scene cache entirely; the outer paint_node
            // wrapper still applies presence re-entry fades around this body.
            return self.paint_node_uncached_with_bounds(PaintNodeRequest {
                scene,
                layout,
                node,
                cached_bounds,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            });
        }
        let bounds = cached_bounds
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let tree_generation = self.tree_generation;
        let parent_origin = (parent_x.to_bits(), parent_y.to_bits());
        let layout_location = (bounds.location.x.to_bits(), bounds.location.y.to_bits());
        let size = (bounds.size.width.to_bits(), bounds.size.height.to_bits());
        let scale_bits = self.scale_factor.to_bits();
        let mut clock_wrapped = false;
        if let Some(entry) = self.node_scene_cache.get_mut(&node.identity)
            && (entry.tree_generation == tree_generation || entry.node == *node)
            && entry.parent_origin == parent_origin
            // Cached scenes contain absolute paint coordinates. A resize can
            // move a centered child without changing its parent origin or size,
            // so its local layout position is part of the cache identity too
            // (notably for SVG leaves).
            && entry.layout_location == layout_location
            && entry.size == size
            && entry.theme == *theme
            && entry.scale_bits == scale_bits
        {
            entry.tree_generation = tree_generation;
            entry.pinned_epoch = self.scene_cache_epoch;
            if let Some(next) = self.node_scene_clock.checked_add(1) {
                self.node_scene_clock = next;
                entry.last_used = next;
            } else {
                clock_wrapped = true;
            }
            scene.append(&entry.scene, None);
            if self.node_outside_dirty_region(parent_x, parent_y, &bounds) {
                self.dirty_region_skipped_nodes += 1;
            }
            #[cfg(test)]
            {
                self.retained_scene_hits += 1;
            }
            if clock_wrapped {
                let next = self.next_node_scene_clock();
                if let Some(entry) = self.node_scene_cache.get_mut(&node.identity) {
                    entry.last_used = next;
                }
            }
            return Ok(());
        }
        let mut node_scene = Scene::new();
        self.paint_node_uncached_with_bounds(PaintNodeRequest {
            scene: &mut node_scene,
            layout,
            node,
            cached_bounds: Some(bounds),
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas,
        })?;
        scene.append(&node_scene, None);
        const NODE_SCENE_CACHE_BUDGET: crate::memory_budget::Budget =
            crate::memory_budget::Budget {
                max_entries: 128,
                max_bytes: 4 * 1024 * 1024,
            };
        let estimated_bytes = estimate_scene_bytes(&node_scene);
        let current_epoch = self.scene_cache_epoch;
        self.node_scene_cache.remove(&node.identity);
        let mut resident_bytes: usize = self
            .node_scene_cache
            .values()
            .map(|entry| entry.estimated_bytes)
            .sum();
        let over_entries =
            self.node_scene_cache.len().saturating_add(1) > NODE_SCENE_CACHE_BUDGET.max_entries;
        let over_bytes =
            resident_bytes.saturating_add(estimated_bytes) > NODE_SCENE_CACHE_BUDGET.max_bytes;
        if over_entries || over_bytes {
            // Fast path for the common steady-state case where evicting the
            // single oldest unpinned entry restores budget without allocating
            // or sorting a usage Vec. If every entry is pinned, skip eviction.
            let oldest_unpinned = self
                .node_scene_cache
                .iter()
                .filter(|(_, entry)| entry.pinned_epoch != current_epoch)
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(path, _)| path.clone());
            if let Some(victim) = oldest_unpinned
                && let Some(removed) = self.node_scene_cache.remove(&victim)
            {
                resident_bytes = resident_bytes.saturating_sub(removed.estimated_bytes);
                self.repaint_boundary_stats.scene_cache_evictions += 1;
                let still_over_entries = self.node_scene_cache.len().saturating_add(1)
                    > NODE_SCENE_CACHE_BUDGET.max_entries;
                let still_over_bytes = resident_bytes.saturating_add(estimated_bytes)
                    > NODE_SCENE_CACHE_BUDGET.max_bytes;
                if still_over_entries || still_over_bytes {
                    let usage: Vec<crate::memory_budget::PinnedUsage<&crate::view::NodePath>> =
                        self.node_scene_cache
                            .iter()
                            .map(|(path, entry)| {
                                (
                                    path,
                                    entry.estimated_bytes,
                                    entry.last_used,
                                    entry.pinned_epoch == current_epoch,
                                )
                            })
                            .collect();
                    let evicted: Vec<crate::view::NodePath> =
                        crate::memory_budget::evict_until_budget_with_pin(
                            &usage,
                            NODE_SCENE_CACHE_BUDGET,
                            estimated_bytes,
                        )
                        .into_iter()
                        .cloned()
                        .collect();
                    if !evicted.is_empty() {
                        self.repaint_boundary_stats.scene_cache_evictions += evicted.len();
                        for path in evicted {
                            self.node_scene_cache.remove(&path);
                        }
                    }
                }
            }
        }
        let last_used = self.next_node_scene_clock();
        self.node_scene_cache.insert(
            node.identity.clone(),
            NodeSceneCacheEntry {
                last_used,
                tree_generation,
                node: node.clone(),
                parent_origin,
                layout_location,
                size,
                theme: *theme,
                scale_bits,
                estimated_bytes,
                pinned_epoch: current_epoch,
                scene: node_scene,
            },
        );
        Ok(())
    }

    pub(crate) fn next_node_scene_clock(&mut self) -> u64 {
        self.node_scene_clock = self.node_scene_clock.wrapping_add(1);
        if self.node_scene_clock == 0 {
            for entry in self.node_scene_cache.values_mut() {
                entry.last_used = 0;
            }
            self.node_scene_clock = 1;
        }
        self.node_scene_clock
    }

    /// Absolute layout bounds for a node, same accumulation rule as the
    /// viewport culling pass. Used for presence re-entry clip rects.
    pub(crate) fn layout_node_absolute(
        &self,
        layout: &LayoutTree,
        node: &ViewNode,
        parent_x: f32,
        parent_y: f32,
    ) -> Option<[f32; 4]> {
        let layout_node = *self.layout_nodes.get(&node.id)?;
        let bounds = layout.layout(layout_node).ok()?;
        Some([
            parent_x + bounds.location.x,
            parent_y + bounds.location.y,
            bounds.size.width,
            bounds.size.height,
        ])
    }
}

impl WidgetRenderer {
    /// Host bridge: push the app's current zoom scale (`App::zoom_scale()`)
    /// into the renderer once per frame. The stored value is what both the
    /// paint walk (`lod_allows` in `paint_node`) and the hit-test path consult,
    /// so an infinite-canvas host no longer leaves `ZoomLod` comparing against
    /// the constant `1.0`. Non-finite input falls back to the neutral `1.0`.
    ///
    /// Delegating to `set_zoom_lod_scale` keeps the existing cache invalidation
    /// semantics: a repeated identical scale is a no-op, a changed scale drops
    /// both layout and paint caches so the visible branch is re-selected.
    pub fn set_host_zoom_scale(&mut self, scale: f32) {
        let scale = if scale.is_finite() { scale } else { 1.0 };
        self.set_zoom_lod_scale(scale);
    }
}

#[cfg(test)]
#[path = "part01_tests.rs"]
mod host_zoom_bridge_tests;

pub(crate) fn estimate_scene_bytes(scene: &Scene) -> usize {
    let enc = scene.encoding();
    std::mem::size_of_val(enc.path_tags.as_slice())
        + std::mem::size_of_val(enc.path_data.as_slice())
        + std::mem::size_of_val(enc.draw_tags.as_slice())
        + std::mem::size_of_val(enc.draw_data.as_slice())
        + std::mem::size_of_val(enc.transforms.as_slice())
}
