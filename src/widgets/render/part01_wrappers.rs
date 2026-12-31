use super::*;
use crate::widgets::render::part02::PaintNodeRequest;

pub(super) struct WrapperBranchArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) layout: &'a LayoutTree,
    pub(super) node: &'a ViewNode,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
    pub(super) assets: &'a AssetStore,
    pub(super) state_context: &'a StateContext,
    pub(super) parent_x: f32,
    pub(super) parent_y: f32,
    pub(super) canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    pub(super) fn paint_node_wrapper_branch(
        &mut self,
        args: WrapperBranchArgs<'_>,
    ) -> Option<Result<(), String>> {
        let WrapperBranchArgs {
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
        } = args;
        let mut paint = || -> Result<(), String> {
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
                let boundary_hits_before = self.repaint_boundary_stats.boundary_hits;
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
                if self.repaint_boundary_stats.boundary_hits > boundary_hits_before {
                    self.repaint_boundary_stats.opacity_isolated_replays += 1;
                }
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
                    return self.paint_node_uncached(PaintNodeRequest {
                        scene,
                        layout,
                        node,
                        cached_bounds: None,
                        states,
                        theme,
                        assets,
                        state_context,
                        parent_x,
                        parent_y,
                        canvas,
                    });
                }
                let mut child_scene = Scene::new();
                let center_transform = Affine::translate((f64::from(x + cx), f64::from(y + cy)))
                    * Affine::scale(f64::from(factor))
                    * Affine::translate((-f64::from(x + cx), -f64::from(y + cy)));
                if let Some(rid) = self.retained_tree.node_for_view(node.id) {
                    self.retained_tree
                        .set_node_visual_transform(rid, center_transform);
                }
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
            if let ViewKind::BottomSheetPanel { dismiss_action_id } = &node.kind {
                let child = node
                    .children
                    .first()
                    .ok_or_else(|| "bottom sheet panel is missing its child".to_owned())?;
                let layout_node = *self
                    .layout_nodes
                    .get(&node.id)
                    .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
                let bounds = layout.layout(layout_node)?;
                let x = parent_x + bounds.location.x;
                let y = parent_y + bounds.location.y;
                let offset = self.bottom_sheet_offset(node, bounds.size.height);
                if !self.preserve_interaction_metadata {
                    self.bottom_sheet_bounds.push(
                        crate::widgets::bottom_sheet::BottomSheetPanelBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            x,
                            y: y + offset,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            dismiss_action: dismiss_action_id.clone(),
                            clips: self.active_clips.clone(),
                        },
                    );
                }
                let mut child_scene = Scene::new();
                let transform = Affine::translate((0.0, f64::from(offset)));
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
            if matches!(node.kind, ViewKind::AutoHide) {
                let child = node
                    .children
                    .first()
                    .ok_or_else(|| "auto-hide view is missing its child".to_owned())?;
                let layout_node = *self
                    .layout_nodes
                    .get(&node.id)
                    .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
                let bounds = layout.layout(layout_node)?;
                let x = parent_x + bounds.location.x;
                let y = parent_y + bounds.location.y;
                self.advance_auto_hide_animation();
                if self.auto_hide_target != self.auto_hide_progress {
                    self.active_time_animations.set(true);
                    self.followup_redraw_requested = true;
                }
                let shift = f64::from(bounds.size.height + 12.0)
                    * f64::from(self.auto_hide_progress.clamp(0.0, 1.0));
                if shift.abs() > 0.01 {
                    let mut child_scene = Scene::new();
                    let transform = Affine::translate((0.0, shift));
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
                } else {
                    self.paint_node(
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
                    )?;
                }
                return Ok(());
            }
            if let ViewKind::Spin { duration_ms } = &node.kind {
                let child = node
                    .children
                    .first()
                    .ok_or_else(|| "spin view is missing its child".to_owned())?;
                let layout_node = *self
                    .layout_nodes
                    .get(&node.id)
                    .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
                let bounds = layout.layout(layout_node)?;
                let x = parent_x + bounds.location.x;
                let y = parent_y + bounds.location.y;
                self.active_time_animations.set(true);
                self.followup_redraw_requested = true;
                let duration = f64::from((*duration_ms).max(1));
                let elapsed_ms = self
                    .animation_now()
                    .duration_since(crate::widgets::spin_epoch())
                    .as_secs_f64()
                    * 1000.0;
                let degrees = if self.reduced_motion {
                    0.0
                } else {
                    (elapsed_ms / duration * 360.0) % 360.0
                };
                let center = (
                    f64::from(x + bounds.size.width * 0.5),
                    f64::from(y + bounds.size.height * 0.5),
                );
                let transform = Affine::translate(center)
                    * Affine::rotate(degrees.to_radians())
                    * Affine::translate((-center.0, -center.1));
                let mut child_scene = Scene::new();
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
                if let Some(rid) = self.retained_tree.node_for_view(node.id) {
                    self.retained_tree.set_node_visual_transform(rid, transform);
                }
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
                let layout_node = *self.layout_nodes.get(&node.id).ok_or_else(|| {
                    "missing computed layout node for hover-scaled Card".to_owned()
                })?;
                let bounds = layout.layout(layout_node)?;
                let x = parent_x + bounds.location.x;
                let y = parent_y + bounds.location.y;
                let progress = self.sample_card_hover(&node.identity);
                let sampled_scale = 1.0 + (*hover_scale - 1.0) * progress;

                // Keep the card's layout and pointer bounds stable; only the painted
                // subtree follows the hover tween, matching the standalone Scale API.
                let mut card_scene = Scene::new();
                self.paint_node_uncached(PaintNodeRequest {
                    scene: &mut card_scene, // card hover scale must not double-wrap reentry alpha; uncached is correct here
                    layout,
                    node,
                    cached_bounds: None,
                    states,
                    theme,
                    assets,
                    state_context,
                    parent_x,
                    parent_y,
                    canvas,
                })?;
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
            unreachable!()
        };
        match &node.kind {
            ViewKind::AccessibleHitArea { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Spin { .. }
            | ViewKind::AutoHide
            | ViewKind::BottomSheetPanel { .. }
            | ViewKind::CardStyled {
                hover_scale: Some(_),
                ..
            } => Some(paint()),
            _ => None,
        }
    }
}
