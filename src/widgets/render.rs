// Renderer phase helpers receive explicit per-frame context from their caller.
#![allow(clippy::too_many_arguments)]

use super::*;

fn card_hover_color(value: Option<&str>) -> Option<Color> {
    let hex = value?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(Color::from_rgb8(
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ))
}

fn markdown_font_size(spans: &[TextSpan], theme: &Theme) -> f32 {
    match spans.iter().find_map(|span| span.role) {
        Some(TextRole::Title) => theme.title_font_size,
        Some(TextRole::Caption) => theme.caption_font_size,
        Some(TextRole::Body | TextRole::Low | TextRole::Accent) | None => theme.body_font_size,
    }
}

fn compact_control_height(font_size: f32) -> f32 {
    // Keep text controls dense at the default 16px body size while allowing
    // larger theme typography enough room for its full line box. CJK glyphs
    // measure ~1em ascent + descent; the extra padding keeps their ink clear
    // of the clip rect at the default size (REQ-366).
    (font_size * 1.35 + 10.0).max(28.0)
}

fn text_weight(kind: &ViewKind) -> TextWeight {
    match kind {
        ViewKind::TextWeighted { weight, .. } => *weight,
        _ => TextWeight::Regular,
    }
}

fn vertical_flex_grow_weight(node: &ViewNode) -> f32 {
    match &node.kind {
        ViewKind::Grow { weight } => *weight as f32,
        ViewKind::VStack
        | ViewKind::Stack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::AlignedStack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::Card
        | ViewKind::CardStyled { .. }
        | ViewKind::DragSource { .. }
        | ViewKind::DropTarget { .. }
        | ViewKind::GestureSurface { .. }
        | ViewKind::BackdropBlur { .. }
        | ViewKind::ContextMenu { .. }
        | ViewKind::SelectionItem { .. }
        | ViewKind::ForEach
        | ViewKind::Conditional { .. } => node.children.iter().map(vertical_flex_grow_weight).sum(),
        // Responsive branches are alternatives, not simultaneous children.
        // Reserve the largest branch weight so changing width does not leave
        // a selected branch's Grow without the height it was declared to use.
        ViewKind::Responsive { .. } | ViewKind::KeepAlive { .. } | ViewKind::AnimatedVisibility => {
            node.children
                .iter()
                .map(vertical_flex_grow_weight)
                .fold(0.0, f32::max)
        }
        ViewKind::Center => 1.0,
        // These wrappers have no fixed height of their own. Passing the
        // weight through lets an inner Grow receive the ancestor's free space.
        ViewKind::Padding { .. }
        | ViewKind::LayoutLimits { .. }
        | ViewKind::Opacity { .. }
        | ViewKind::Cursor { .. }
        | ViewKind::Offset { .. }
        | ViewKind::Material { .. }
        | ViewKind::PointerLighting { .. }
        | ViewKind::HoverAction { .. }
        | ViewKind::AccessibleHitArea { .. }
        | ViewKind::Frame { height: None, .. } => {
            node.children.first().map_or(0.0, vertical_flex_grow_weight)
        }
        _ => 0.0,
    }
}

impl WidgetRenderer {
    /// REQ-357 phase 2: the paint wrapper used by the tree walk. When a
    /// node's identity is re-entering from a presence ghost, paint its
    /// subtree into a scratch scene and composite it under a fading alpha
    /// layer whose value comes from the ghost's last appearance.
    pub(super) fn paint_node(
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
        self.paint_depth -= 1;
        result
    }

    fn paint_node_inner(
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

    fn touch_node_scene_cache(&mut self, path: &crate::view::NodePath) {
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
    fn layout_node_absolute(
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_node_uncached(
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
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        // Taffy reports each node's location relative to its parent. Convert
        // once here so paint coordinates and pointer hit regions share the
        // same viewport-space origin.
        let x = parent_x + bounds.location.x;
        let y = parent_y + bounds.location.y;
        // Nodes with zero layout size paint nothing and register no hit/focus
        // targets (hidden KeepAlive / Responsive branches are mounted but hidden).
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return Ok(());
        }
        self.record_inspector_node(node, &bounds, x, y);
        match &node.kind {
            ViewKind::Canvas { .. } | ViewKind::Overlay { .. } => {
                self.paint_viewport_container(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::HorizontalScrollView { .. }
            | ViewKind::ScrollView { .. }
            | ViewKind::VirtualList { .. }
            | ViewKind::HorizontalVirtualList { .. } => {
                self.paint_scroll_or_virtual_list(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::Ledger { .. }
            | ViewKind::SplitPane { .. }
            | ViewKind::Material { .. }
            | ViewKind::PointerLighting { .. }
            | ViewKind::BackdropBlur { .. } => {
                self.paint_viewport_container(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::ZStack
            | ViewKind::Positioned { .. }
            | ViewKind::Grid { .. }
            | ViewKind::GridSpan { .. }
            | ViewKind::Responsive { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::Spacer
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::RelativeWidth { .. }
            | ViewKind::Grow { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::Cursor { .. }
            | ViewKind::KeepAlive { .. }
            | ViewKind::AnimatedVisibility
            | ViewKind::Offset { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::Shimmer { .. }
            | ViewKind::Liquid { .. }
            | ViewKind::Pendulum { .. }
            | ViewKind::BorderTracer { .. }
            | ViewKind::MotionBlur { .. }
            | ViewKind::PageCurl { .. }
            | ViewKind::Chain { .. }
            | ViewKind::Collision { .. }
            | ViewKind::Flocking { .. }
            | ViewKind::HeightReveal { .. }
            | ViewKind::Minimize { .. }
            | ViewKind::RollingNumber { .. }
            | ViewKind::ChartLine { .. }
            | ViewKind::ProgressMorph { .. }
            | ViewKind::Haze { .. }
            | ViewKind::Glow { .. }
            | ViewKind::Float { .. }
            | ViewKind::Tilt { .. }
            | ViewKind::Orbit { .. }
            | ViewKind::Radiate { .. }
            | ViewKind::Typewriter { .. }
            | ViewKind::Reveal { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::SyncScroll { .. }
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::GestureSurface { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::AccessibleHitArea { .. }
            | ViewKind::Conditional { .. } => {
                self.paint_stack_or_flow(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::Markdown { .. }
            | ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::ProgressBar { .. } => {
                self.paint_text_or_progress(scene, node, &bounds, x, y, states, theme)?;
            }
            ViewKind::DatePicker { .. }
            | ViewKind::Badge { .. }
            | ViewKind::Stepper { .. }
            | ViewKind::Pagination { .. }
            | ViewKind::Accordion { .. }
            | ViewKind::ColorPicker { .. } => {
                self.paint_interactive_indicators(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::Slider { .. }
            | ViewKind::GradientPicker { .. }
            | ViewKind::CurveEditor { .. }
            | ViewKind::FontPicker { .. } => {
                self.paint_pickers_and_sliders(scene, node, &bounds, x, y, theme)?;
            }
            ViewKind::Diff { rows, mode } => {
                self.paint_diff_node(scene, &bounds, x, y, theme, rows, mode);
            }
            ViewKind::Timeline { .. } => {
                self.paint_timeline_node(scene, node, bounds, x, y, states, theme);
            }
            ViewKind::Select { .. } | ViewKind::CommandPalette { .. } => {
                self.paint_select_or_palette(scene, node, &bounds, x, y, states, theme)?;
            }
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                self.paint_image_or_svg(scene, node, x, y, &bounds, assets, state_context, theme)?;
            }
            ViewKind::Button { .. } => {
                self.paint_button(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
            ViewKind::Checkbox { .. }
            | ViewKind::Switch { .. }
            | ViewKind::TextField { .. }
            | ViewKind::TextArea { .. } => {
                self.paint_input_controls(scene, node, &bounds, x, y, states, theme)?;
            }
            ViewKind::TableColumnTrack {
                width,
                index,
                header,
            } => {
                if *header
                    && !self.preserve_interaction_metadata
                    && let Some(layout_node) = self.layout_nodes.get(&node.id)
                    && let Ok(track) = layout.layout(*layout_node)
                {
                    // Only the fixed header slot registers a resize bound: the
                    // right edge of the track is the column's divider. Body
                    // rows keep ordinary selection-drag semantics.
                    let width = width
                        .map(|value| value as f32)
                        .filter(|value| value.is_finite() && *value > 0.0)
                        .unwrap_or_else(|| track.size.width.clamp(1.0, 32_768.0));
                    self.table_column_resize_bounds
                        .push(TableColumnResizeBounds {
                            id: node.id,
                            column: *index,
                            x,
                            y,
                            width,
                            height: track.size.height,
                            clips: self.active_clips.clone(),
                            paint_transform: self.paint_transform,
                        });
                }
                self.paint_stack_or_flow(
                    scene,
                    layout,
                    node,
                    &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )?;
            }
        }
        Ok(())
    }
}

fn grid_item_placement(
    start: Option<u32>,
    span: u32,
) -> taffy::prelude::Line<taffy::prelude::GridPlacement> {
    if let Some(start) = start {
        let mut placement = taffy::prelude::line::<
            taffy::prelude::Line<taffy::prelude::GridPlacement>,
        >(start as i16);
        placement.end = taffy::prelude::GridPlacement::Span(span as u16);
        placement
    } else {
        taffy::prelude::span(span as u16)
    }
}

#[path = "render/material.rs"]
pub(super) mod material;

#[path = "render/content_bounds.rs"]
pub(crate) mod content_bounds;

#[path = "render/responsive.rs"]
pub(crate) mod responsive;

#[path = "render/timeline.rs"]
pub(crate) mod timeline;

#[path = "render/layout_nodes.rs"]
pub(crate) mod layout_nodes;

#[path = "render/measure.rs"]
pub(crate) mod measure;

#[path = "render/remeasure.rs"]
pub(super) mod remeasure;

#[path = "render/text.rs"]
pub(crate) mod text;

#[path = "render/table.rs"]
pub(crate) mod table;
pub(crate) use table::{collect_table_focus_paths, paint_table_cell_focus_ring};

#[path = "render/menu.rs"]
pub(super) mod menu;

#[path = "render/color.rs"]
pub(crate) mod color;
pub(crate) use color::{hsv_to_rgb, rgb_to_hsv};

#[path = "render/drop_preview.rs"]
pub(super) mod drop_preview;
pub(super) use drop_preview::paint_drop_preview;

#[path = "render/diagnostics.rs"]
pub(crate) mod diagnostics;

#[path = "render/button.rs"]
pub(super) mod button;
#[path = "render/controls_palette.rs"]
pub(super) mod controls_palette;
#[path = "render/diff.rs"]
pub(super) mod diff;
#[path = "render/images.rs"]
pub(super) mod images;
#[path = "render/indicators.rs"]
pub(super) mod indicators;
#[path = "render/input_controls.rs"]
pub(super) mod input_controls;
#[path = "render/pickers.rs"]
pub(super) mod pickers;
#[path = "render/scroll.rs"]
pub(super) mod scroll;
#[path = "render/stacks.rs"]
pub(super) mod stacks;
#[path = "render/text_leaf.rs"]
pub(super) mod text_leaf;
#[path = "render/viewport_containers.rs"]
pub(super) mod viewport_containers;

impl WidgetRenderer {
    /// Push the inspector/a11y record for a painted node. Shared by every
    /// paint path so AccessibleHitArea (an early-paint shortcut) and the
    /// generic uncached path record identical metadata.
    fn record_inspector_node(
        &mut self,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
    ) {
        if !(self.inspector_enabled || self.accessibility_enabled) {
            return;
        }
        let (clip_left, clip_top, clip_right, clip_bottom) = self.active_clips.iter().fold(
            (x, y, x + bounds.size.width, y + bounds.size.height),
            |rect, clip| {
                (
                    rect.0.max(clip.x),
                    rect.1.max(clip.y),
                    rect.2.min(clip.x + clip.width),
                    rect.3.min(clip.y + clip.height),
                )
            },
        );
        let clip_width = (clip_right - clip_left).max(0.0);
        let clip_height = (clip_bottom - clip_top).max(0.0);
        let corners = [
            (f64::from(x), f64::from(y)),
            (f64::from(x + bounds.size.width), f64::from(y)),
            (f64::from(x), f64::from(y + bounds.size.height)),
            (
                f64::from(x + bounds.size.width),
                f64::from(y + bounds.size.height),
            ),
        ];
        let transformed = corners.map(|(corner_x, corner_y)| {
            let mapped = self.paint_transform * vello::kurbo::Point::new(corner_x, corner_y);
            (mapped.x as f32, mapped.y as f32)
        });
        let paint_left = transformed
            .iter()
            .map(|point| point.0)
            .fold(f32::INFINITY, f32::min);
        let paint_top = transformed
            .iter()
            .map(|point| point.1)
            .fold(f32::INFINITY, f32::min);
        let paint_right = transformed
            .iter()
            .map(|point| point.0)
            .fold(f32::NEG_INFINITY, f32::max);
        let paint_bottom = transformed
            .iter()
            .map(|point| point.1)
            .fold(f32::NEG_INFINITY, f32::max);
        self.inspector_nodes.push(super::InspectorNodeBounds {
            id: node.id,
            identity: node.identity.clone(),
            kind: inspector_kind_name(&node.kind),
            label: inspector_node_label(node),
            layout: inspector_layout_summary(&node.kind),
            accessibility: node.accessibility.as_ref().and_then(|properties| {
                let values = [
                    properties.role.map(|role| format!("role: {role:?}")),
                    properties.name.as_ref().map(|name| format!("name: {name}")),
                    properties
                        .description
                        .as_ref()
                        .map(|description| format!("description: {description}")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
                (!values.is_empty()).then(|| values.join("  ·  "))
            }),
            depth: node.identity.segments.len().saturating_sub(1),
            x,
            y,
            width: bounds.size.width,
            height: bounds.size.height,
            paint_x: paint_left,
            paint_y: paint_top,
            paint_width: paint_right - paint_left,
            paint_height: paint_bottom - paint_top,
            clip_x: clip_left,
            clip_y: clip_top,
            clip_width,
            clip_height,
            is_clipped: clip_left > x
                || clip_top > y
                || clip_right < x + bounds.size.width
                || clip_bottom < y + bounds.size.height,
            clips: self.active_clips.clone(),
        });
    }
}
