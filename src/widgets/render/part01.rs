use super::*;

impl WidgetRenderer {
    /// REQ-357 phase 2: the paint wrapper used by the tree walk. When a
    /// node's identity is re-entering from a presence ghost, paint its
    /// subtree into a scratch scene and composite it under a fading alpha
    /// layer whose value comes from the ghost's last appearance.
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
        if std::env::var_os("AME_REENTRY_TRACE").is_some() {
            eprintln!("paint_node trace {:?}", node.identity);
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
        let reentry = self
            .layout_node_absolute(layout, node, parent_x, parent_y)
            .and_then(|_| self.reentry_alpha(&node.identity));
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
        if let Some(factor) = self.sample_drag_release_stretch(&node.identity)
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
        if let Some(layout_node) = self.layout_nodes.get(&node.id).copied() {
            if layout.is_display_none(layout_node) {
                return Ok(());
            }
            match layout.layout(layout_node) {
                Ok(box_bounds) if box_bounds.size.width <= 0.0 || box_bounds.size.height <= 0.0 => {
                    return Ok(());
                }
                _ => {}
            }
        }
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
        if !self.preserve_interaction_metadata
            && !self.accessibility_enabled
            && !self.inspector_enabled
            && !matches!(node.kind, ViewKind::Canvas { .. })
            && let Some(viewport) = self.last_painted_viewport
        {
            const CULL_MARGIN: f32 = 64.0;
            if let Some(layout_node) = self.layout_nodes.get(&node.id)
                && let Ok(box_bounds) = layout.layout(*layout_node)
            {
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
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing computed layout node for ZoomLOD".to_owned())?;
            let bounds = layout.layout(layout_node)?;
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
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing computed layout node for Responsive".to_owned())?;
            let bounds = layout.layout(layout_node)?;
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
        if let ViewKind::AccessibleHitArea { action_id } = &node.kind {
            // Ghost button: invisible, still hit-testable and keyboard-focusable.
            // The child (icon, etc.) renders normally; this node paints no material.
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                return Ok(());
            }
            self.record_inspector_node(node, &bounds, x, y);
            if !self.preserve_interaction_metadata {
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                self.button_bounds.push(ButtonBounds {
                    id: node.id,
                    identity: node.identity.clone(),
                    hovered,
                    pressed,
                    disabled: false,
                    tooltip: None,
                    selection_group: None,
                    selection_key: None,
                    action_id: action_id.clone(),
                    action_value: None,
                    tone: ButtonTone::Primary,
                    selected: false,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    clips: self.active_clips.clone(),
                    paint_transform: self.paint_transform,
                });
                self.focus_order.push(FocusTarget {
                    id: node.id,
                    identity: node.identity.clone(),
                    is_text_field: false,
                    is_slider: false,
                    is_split_pane: false,
                    is_drag_source: false,

                    is_pagination: false,
                    is_timeline: false,
                });
            }
            // Paint the child subtree with no self material on top.
            let child = node
                .children
                .first()
                .ok_or_else(|| "accessible hit area is missing its child".to_owned())?;
            return self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            );
        }
        if let ViewKind::Opacity { opacity, animation } = &node.kind {
            let child = node
                .children
                .first()
                .ok_or_else(|| "opacity view is missing its child".to_owned())?;
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let alpha = self.sample_opacity(&node.identity, *opacity, animation.clone());
            // REQ-380: a fully transparent subtree must emit no GPU layer —
            // `push_layer`/`pop_layer` at alpha 0 costs a frame of offscreen
            // blending for zero pixels. Paint into a discarded scratch scene
            // so layout, hit targets and focus order still register, while
            // zero ink reaches the real scene.
            if alpha <= 0.0 {
                let mut detached = Scene::new();
                let result = self.paint_node_inner(
                    &mut detached,
                    layout,
                    child,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                );
                return result;
            }
            let clip = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + bounds.size.width),
                f64::from(y + bounds.size.height),
            );
            scene.push_layer(
                Fill::NonZero,
                vello::peniko::BlendMode::default(),
                alpha,
                Affine::IDENTITY,
                &clip,
            );
            let result = self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            );
            scene.pop_layer();
            return result;
        }
        if let ViewKind::Magnify { max_scale, radius } = &node.kind {
            let child = node
                .children
                .first()
                .ok_or_else(|| "magnify view is missing its child".to_owned())?;
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let cx = bounds.size.width * 0.5;
            let cy = bounds.size.height * 0.5;
            let factor = match self.pointer_position {
                Some((pointer_x, pointer_y)) => {
                    let dx = pointer_x as f32 - (x + cx);
                    let dy = pointer_y as f32 - (y + cy);
                    let distance = (dx * dx + dy * dy).sqrt();
                    if distance >= *radius {
                        1.0
                    } else {
                        let t = (distance / radius.max(f32::EPSILON)).clamp(0.0, 1.0);
                        // Smoothstep-like falloff: 1 at the center, 0 at the edge.
                        let weight = (1.0 - t * t) * (1.0 - t * t);
                        1.0 + (max_scale - 1.0) * weight
                    }
                }
                None => 1.0,
            };
            self.set_magnify_target(&node.identity, factor);
            let factor = self.magnify_value(&node.identity, factor);
            if (factor - 1.0).abs() < f32::EPSILON {
                // No magnification to apply — reuse the unscaled paint path so
                // the child scene is not composited twice.
                return self.paint_node_uncached(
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
            }
            let mut child_scene = Scene::new();
            let center_transform = Affine::translate((f64::from(x + cx), f64::from(y + cy)))
                * Affine::scale(f64::from(factor))
                * Affine::translate((-f64::from(x + cx), -f64::from(y + cy)));
            let previous_transform = self.paint_transform;
            self.paint_transform = previous_transform * center_transform;
            self.paint_node(
                &mut child_scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            )?;
            self.paint_transform = previous_transform;
            scene.append(&child_scene, Some(center_transform));
            return Ok(());
        }
        if let ViewKind::Scale { factor, animation } = &node.kind {
            let child = node
                .children
                .first()
                .ok_or_else(|| "scale view is missing its child".to_owned())?;
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let sampled_factor = self.sample_scale(&node.identity, *factor, animation.clone());

            // Paint the subtree in isolation so one affine transform covers every
            // primitive (including text and custom canvas output) consistently.
            let mut child_scene = Scene::new();
            let center = (
                f64::from(x + bounds.size.width * 0.5),
                f64::from(y + bounds.size.height * 0.5),
            );
            let transform = Affine::translate(center)
                * Affine::scale(f64::from(sampled_factor))
                * Affine::translate((-center.0, -center.1));
            // Keep the presentation transform available to recording paths so
            // headless reports can distinguish layout slots from visual bounds.
            let previous_transform = self.paint_transform;
            self.paint_transform = previous_transform * transform;
            let painted = self.paint_node(
                &mut child_scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            );
            self.paint_transform = previous_transform;
            painted?;
            scene.append(&child_scene, Some(transform));
            return Ok(());
        }
        if let ViewKind::CardStyled {
            hover_scale: Some(hover_scale),
            ..
        } = &node.kind
        {
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing computed layout node for hover-scaled Card".to_owned())?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let progress = self.sample_card_hover(&node.identity);
            let sampled_scale = 1.0 + (*hover_scale - 1.0) * progress;

            // Keep the card's layout and pointer bounds stable; only the painted
            // subtree follows the hover tween, matching the standalone Scale API.
            let mut card_scene = Scene::new();
            self.paint_node_uncached(
                &mut card_scene, // card hover scale must not double-wrap reentry alpha; uncached is correct here
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            )?;
            let center = (
                f64::from(x + bounds.size.width * 0.5),
                f64::from(y + bounds.size.height * 0.5),
            );
            let transform = Affine::translate(center)
                * Affine::scale(f64::from(sampled_scale))
                * Affine::translate((-center.0, -center.1));
            scene.append(&card_scene, Some(transform));
            return Ok(());
        }
        if self.inspector_enabled
            || self.accessibility_enabled
            || !self.cacheable_scene_paths.contains(&node.identity)
        {
            // Paint bypassing the scene cache entirely; the outer paint_node
            // wrapper still applies presence re-entry fades around this body.
            return self.paint_node_uncached(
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
        }
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        let entry_matches = self
            .node_scene_cache
            .get(&node.identity)
            .is_some_and(|entry| {
                entry.node == *node
                    && entry.parent_origin == (parent_x.to_bits(), parent_y.to_bits())
                    // Cached scenes contain absolute paint coordinates. A
                    // resize can move a centered child without changing its
                    // parent origin or size, so its local layout position is
                    // part of the cache identity too (notably for SVG leaves).
                    && entry.layout_location
                        == (bounds.location.x.to_bits(), bounds.location.y.to_bits())
                    && entry.size == (bounds.size.width.to_bits(), bounds.size.height.to_bits())
                    && entry.theme == *theme
                    && entry.scale_bits == self.scale_factor.to_bits()
            });
        if entry_matches {
            if self.node_outside_dirty_region(parent_x, parent_y, &bounds) {
                self.dirty_region_skipped_nodes += 1;
            }
            #[cfg(test)]
            {
                self.retained_scene_hits += 1;
            }
            self.touch_node_scene_cache(&node.identity);
            scene.append(&self.node_scene_cache[&node.identity].scene, None);
            return Ok(());
        }
        let mut node_scene = Scene::new();
        self.paint_node_uncached(
            &mut node_scene,
            layout,
            node,
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas,
        )?;
        scene.append(&node_scene, None);
        const MAX_RETAINED_NODE_SCENES: usize = 512;
        if self.node_scene_cache.len() >= MAX_RETAINED_NODE_SCENES
            && !self.node_scene_cache.contains_key(&node.identity)
            && let Some(oldest_path) = self
                .node_scene_recency
                .iter()
                .min_by_key(|(_, last_used)| *last_used)
                .map(|(path, _)| path.clone())
        {
            self.node_scene_cache.remove(&oldest_path);
            self.node_scene_recency.remove(&oldest_path);
        }
        self.touch_node_scene_cache(&node.identity);
        self.node_scene_cache.insert(
            node.identity.clone(),
            NodeSceneCacheEntry {
                node: node.clone(),
                parent_origin: (parent_x.to_bits(), parent_y.to_bits()),
                layout_location: (bounds.location.x.to_bits(), bounds.location.y.to_bits()),
                size: (bounds.size.width.to_bits(), bounds.size.height.to_bits()),
                theme: *theme,
                scale_bits: self.scale_factor.to_bits(),
                scene: node_scene,
            },
        );
        Ok(())
    }

    pub(crate) fn touch_node_scene_cache(&mut self, path: &crate::view::NodePath) {
        self.node_scene_clock = self.node_scene_clock.wrapping_add(1);
        if self.node_scene_clock == 0 {
            // A wrap is practically unreachable, but resetting timestamps
            // keeps ordering well-defined if the renderer lives that long.
            self.node_scene_recency.clear();
            self.node_scene_clock = 1;
        }
        self.node_scene_recency
            .insert(path.clone(), self.node_scene_clock);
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
mod host_zoom_bridge_tests {
    use super::*;

    /// The bridge stores the value read by `lod_allows`, so the host's zoom
    /// actually selects the `ZoomLod` branch instead of the `1.0` default.
    #[test]
    fn host_zoom_bridge_stores_scale_used_by_lod() {
        let mut renderer = WidgetRenderer::new();
        assert_eq!(renderer.zoom_lod_scale(), 1.0);

        renderer.set_host_zoom_scale(0.25);
        assert_eq!(renderer.zoom_lod_scale(), 0.25);
        renderer.set_host_zoom_scale(3.5);
        assert_eq!(renderer.zoom_lod_scale(), 3.5);

        // The stored scale is the exact one the LOD predicate consults.
        assert!(!crate::widgets::zoom_lod::lod_allows(
            0.5,
            2.0,
            renderer.zoom_lod_scale()
        ));
        renderer.set_host_zoom_scale(1.0);
        assert!(crate::widgets::zoom_lod::lod_allows(
            0.5,
            2.0,
            renderer.zoom_lod_scale()
        ));
    }

    /// A non-finite host scale must fail closed to `1.0`, never reach paint.
    #[test]
    fn host_zoom_bridge_falls_back_to_one_for_non_finite() {
        let mut renderer = WidgetRenderer::new();
        renderer.set_host_zoom_scale(f32::NAN);
        assert_eq!(renderer.zoom_lod_scale(), 1.0);
        renderer.set_host_zoom_scale(f32::INFINITY);
        assert_eq!(renderer.zoom_lod_scale(), 1.0);
        renderer.set_host_zoom_scale(f32::NEG_INFINITY);
        assert_eq!(renderer.zoom_lod_scale(), 1.0);
    }
}
