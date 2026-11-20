// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;
#[path = "viewport_containers/tail.rs"]
mod tail;

impl WidgetRenderer {
    pub(super) fn paint_viewport_container(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Canvas { canvas_id } => {
                let (clip_x, clip_y, clip_width, clip_height) = self.active_clips.iter().fold(
                    (x, y, bounds.size.width, bounds.size.height),
                    |(left, top, width, height), clip| {
                        let right = (left + width).min(clip.x + clip.width);
                        let bottom = (top + height).min(clip.y + clip.height);
                        let next_left = left.max(clip.x);
                        let next_top = top.max(clip.y);
                        (
                            next_left,
                            next_top,
                            (right - next_left).max(0.0),
                            (bottom - next_top).max(0.0),
                        )
                    },
                );
                if clip_width > 0.0 && clip_height > 0.0 {
                    let canvas_bounds = crate::app::CanvasBounds {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clip_x,
                        clip_y,
                        clip_width,
                        clip_height,
                        scale_factor: self.scale_factor,
                    };
                    let index = self.canvas_bounds.len();
                    self.canvas_by_id.insert(canvas_id.clone(), index);
                    self.canvas_bounds.push((canvas_id.clone(), canvas_bounds));
                    let clip_rect = Rect::new(
                        f64::from(clip_x),
                        f64::from(clip_y),
                        f64::from(clip_x + clip_width),
                        f64::from(clip_y + clip_height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    let dirty = canvas.scene_dirty(canvas_id);
                    let cache_hit = !dirty
                        && self
                            .canvas_scene_cache
                            .get(canvas_id)
                            .is_some_and(|(cached_bounds, _)| cached_bounds == &canvas_bounds);
                    if cache_hit {
                        let (_, cached_scene) = &self.canvas_scene_cache[canvas_id];
                        scene.append(cached_scene, None);
                        self.canvas_scenes_reused += 1;
                    } else {
                        let mut slot_scene = vello::Scene::new();
                        canvas.draw(canvas_id, &mut slot_scene, canvas_bounds);
                        if self.canvas_scene_cache.len() >= MAX_CACHED_CANVAS_SCENES
                            && !self.canvas_scene_cache.contains_key(canvas_id)
                        {
                            // Bound the cache; drop one arbitrary stale entry.
                            if let Some(stale) = self.canvas_scene_cache.keys().next().cloned() {
                                self.canvas_scene_cache.remove(&stale);
                            }
                        }
                        self.canvas_scene_cache
                            .insert(canvas_id.clone(), (canvas_bounds, slot_scene.clone()));
                        scene.append(&slot_scene, None);
                    }
                    scene.pop_layer();
                }
                Ok(true)
            }
            ViewKind::Ledger { .. } => {
                // Paints the header band, then recursively paints every child
                // (rows) using the ordinary pipeline — same escape route as
                // Canvas/Overlay containers.
                let header_width = bounds.size.width.max(1.0);
                let header_height = 34.0_f32;
                let is_backup = matches!(
                    node.kind,
                    ViewKind::Ledger {
                        kind: crate::view::LedgerKind::Backup,
                        ..
                    }
                );
                let band = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + header_width),
                    f64::from(y + header_height),
                    8.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if is_backup {
                        Color::from_rgba8(30, 42, 58, 240)
                    } else {
                        Color::from_rgba8(34, 44, 52, 240)
                    },
                    None,
                    &band,
                );
                let caption = if is_backup {
                    "PRE-RESTORE SAFETY"
                } else {
                    "SAVED SEARCHES"
                };
                let (_caption_w, caption_h) = self.measure_text(caption, 10.0);
                self.draw_text_with_scroll(
                    scene,
                    caption,
                    x + 12.0,
                    y + (header_height - caption_h) * 0.5,
                    header_width,
                    header_height,
                    10.0,
                    Color::from_rgba8(187, 204, 224, 255),
                    Wrap::None,
                    Scroll::default(),
                );
                let ViewKind::Ledger { title, .. } = &node.kind else {
                    unreachable!()
                };
                let (title_w, title_h) = self.measure_text(title, 13.0);
                self.draw_text_with_scroll(
                    scene,
                    title,
                    x + header_width - 16.0 - title_w,
                    y + (header_height - title_h) * 0.5,
                    header_width,
                    header_height,
                    13.0,
                    Color::from_rgb8(243, 246, 252),
                    Wrap::None,
                    Scroll::default(),
                );
                // Children share the same origin as the Ledger; their own
                // layout boxes (accounting for the Ledger's top padding) place
                // them below the header band.
                for child in &node.children {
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
                Ok(true)
            }
            ViewKind::Overlay { dismiss_action_id } => {
                let [base, foreground] = node.children.as_slice() else {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                };
                if dismiss_action_id.is_some() {
                    self.painted_modal_paths.push(node.identity.clone());
                    if !self
                        .modal_focus_returns
                        .iter()
                        .any(|(identity, _)| identity == &node.identity)
                    {
                        let focused_target = self
                            .focused_text_field
                            .as_ref()
                            .map(|identity| (identity, 0_u8))
                            .or_else(|| self.focused_button.as_ref().map(|identity| (identity, 1)))
                            .or_else(|| self.focused_slider.as_ref().map(|identity| (identity, 2)))
                            .or_else(|| {
                                self.focused_split_pane
                                    .as_ref()
                                    .map(|identity| (identity, 3))
                            })
                            .or_else(|| {
                                self.focused_drag_source
                                    .as_ref()
                                    .map(|identity| (identity, 4))
                            })
                            .or_else(|| {
                                self.focused_pagination
                                    .as_ref()
                                    .map(|identity| (identity, 5))
                            })
                            .map(|(identity, kind)| crate::widgets::ModalFocusTarget {
                                identity: identity.clone(),
                                is_text_field: kind == 0,
                                is_slider: kind == 2,
                                is_split_pane: kind == 3,
                                is_drag_source: kind == 4,
                                is_timeline: false,
                            });
                        self.modal_focus_returns
                            .push((node.identity.clone(), focused_target));
                    }
                }
                self.paint_node(
                    scene,
                    layout,
                    base,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
                let scrim = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    // Keep the modal scrim at the documented 55% dim level so
                    // foreground contrast stays consistent across dialogs.
                    Color::from_rgba8(0, 0, 0, 140),
                    None,
                    &scrim,
                );
                // A modal layer replaces the base layer's hit targets and tab
                // order, so clicks and keyboard navigation cannot pass behind it.
                if !self.preserve_interaction_metadata {
                    self.canvas_bounds.clear();
                    self.canvas_by_id.clear();
                    self.canvas_hit_index.invalidate();
                    self.button_bounds.clear();
                    self.slider_bounds.clear();
                    self.select_bounds.clear();
                    self.open_select = None;
                    self.context_menu_bounds.clear();
                    self.open_context_menu = None;
                    self.text_field_bounds.clear();
                    self.focus_order.clear();
                    self.scroll_bounds.clear();
                    self.overlay_dismiss_bounds.clear();
                    if dismiss_action_id.is_some() {
                        // The centered foreground wraps the dialog in an auto
                        // scroll region so long content stays scrollable; the
                        // dismiss target must be the dialog itself, not the
                        // full-width scroll row.
                        let mut content = foreground.children.first().ok_or_else(|| {
                            "overlay foreground is missing its centered content".to_owned()
                        })?;
                        // Walk past the scroll region and the centering grow
                        // spacers to the dialog itself.
                        loop {
                            let next = match &content.kind {
                                crate::view::ViewKind::ScrollView { .. }
                                | crate::view::ViewKind::HorizontalScrollView { .. } => content
                                    .children
                                    .iter()
                                    .find(|child| {
                                        !matches!(
                                            child.kind,
                                            crate::view::ViewKind::Grow { .. }
                                                | crate::view::ViewKind::Spacer
                                        )
                                    })
                                    .or_else(|| content.children.first()),
                                crate::view::ViewKind::Grow { .. }
                                | crate::view::ViewKind::Aligned { .. } => {
                                    content.children.iter().find(|child| {
                                        !matches!(child.kind, crate::view::ViewKind::Spacer)
                                    })
                                }
                                _ => None,
                            };
                            let Some(next) = next else {
                                break;
                            };
                            content = next;
                        }
                        let content_node =
                            *self.layout_nodes.get(&content.id).ok_or_else(|| {
                                format!("missing overlay content layout node for {:?}", content.id)
                            })?;
                        let content_bounds = layout.layout(content_node)?;
                        // Layout locations are parent-relative; the descent
                        // above crosses nested wrappers, so accumulate the
                        // ancestor offsets to reach absolute dialog bounds.
                        fn descend_offset(
                            renderer: &mut WidgetRenderer,
                            node: &crate::view::ViewNode,
                            layout: &crate::layout::LayoutTree,
                            target: crate::view::ViewId,
                            offset: (f32, f32),
                        ) -> Option<(f32, f32)> {
                            let node_id = *renderer.layout_nodes.get(&node.id)?;
                            let bounds = layout.layout(node_id).ok()?;
                            let next = (offset.0 + bounds.location.x, offset.1 + bounds.location.y);
                            if node.id == target {
                                return Some(next);
                            }
                            for child in &node.children {
                                if let Some(found) =
                                    descend_offset(renderer, child, layout, target, next)
                                {
                                    return Some(found);
                                }
                            }
                            None
                        }
                        let (offset_x, offset_y) =
                            descend_offset(self, foreground, layout, content.id, (0.0, 0.0))
                                .ok_or_else(|| {
                                    "overlay content node is missing from the foreground tree"
                                        .to_owned()
                                })?;
                        self.overlay_dismiss_bounds.push(OverlayDismissBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            content_x: x + offset_x,
                            content_y: y + offset_y,
                            content_width: content_bounds.size.width,
                            content_height: content_bounds.size.height,
                        });
                    }
                }
                self.paint_node(
                    scene,
                    layout,
                    foreground,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
                Ok(true)
            }
            ViewKind::SplitPane { axis, .. } => {
                let first = node
                    .children
                    .first()
                    .ok_or_else(|| "split pane is missing its first pane".to_owned())?;
                let first_bounds = layout.layout(self.layout_nodes[&first.id])?;
                if !self.preserve_interaction_metadata
                    && let ViewKind::SplitPane { ratio, .. } = &node.kind
                {
                    self.split_pane_bounds.push(super::SplitPaneBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        axis: *axis,
                        ratio: *ratio,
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
                        is_split_pane: true,
                        is_drag_source: false,

                        is_pagination: false,
                        is_timeline: false,
                    });
                }
                for child in &node.children {
                    let child_bounds = layout.layout(self.layout_nodes[&child.id])?;
                    let clip = ClipBounds {
                        x: x + child_bounds.location.x,
                        y: y + child_bounds.location.y,
                        width: child_bounds.size.width,
                        height: child_bounds.size.height,
                    };
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    self.active_clips.push(clip);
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
                    self.active_clips.pop();
                    scene.pop_layer();
                }
                let divider = if *axis == StackAxis::Horizontal {
                    Rect::new(
                        f64::from(x + first_bounds.location.x + first_bounds.size.width - 3.0),
                        f64::from(y),
                        f64::from(x + first_bounds.location.x + first_bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height),
                    )
                } else {
                    Rect::new(
                        f64::from(x),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height - 3.0),
                        f64::from(x + bounds.size.width),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height + 3.0),
                    )
                };
                let divider_color = if self.focused_split_pane.as_ref() == Some(&node.identity) {
                    theme.accent
                } else {
                    theme.surface_border
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    divider_color,
                    None,
                    &divider,
                );
                Ok(true)
            }
            ViewKind::BackdropBlur { radius } => {
                let corner = theme.panel_radius.min(18.0);
                if self.backdrop_skip_pass {
                    // Capture pass: record this panel's physical bounds and
                    // paint nothing (children are skipped too, so the
                    // scratch blurred crop only holds what lies behind).
                    self.backdrop_blur_bounds.push(super::BackdropBlurBounds {
                        id: node.id,
                        radius: *radius,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                    });
                    return Ok(true);
                }
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    corner,
                );
                if let Some(image) = self.backdrop_blur_image(node.id).cloned() {
                    // The panel blurs everything painted behind it on the
                    // capture pass; here it composites that blur clipped to
                    // its rounded bounds before painting its children.
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
                    let scale_x = f64::from(bounds.size.width) / f64::from(image.width);
                    let scale_y = f64::from(bounds.size.height) / f64::from(image.height);
                    scene.draw_image(
                        &vello::peniko::ImageBrush::new(image),
                        Affine::translate((f64::from(x), f64::from(y)))
                            * Affine::scale_non_uniform(scale_x, scale_y),
                    );
                    scene.pop_layer();
                } else {
                    // Frosted fallback when no capture pass registered an image.
                    let backdrop = vello::peniko::Color::from_rgba8(255, 255, 255, 116);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, backdrop, None, &rect);
                }
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &rect,
                );
                // Children are unclipped here: overlays past the panel edge
                // still paint (they are not double-counted in this blur since
                // this subtree was skipped during capture).
                for child in &node.children {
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
                Ok(true)
            }
            ViewKind::Material { spec } => {
                let child = node
                    .children
                    .first()
                    .ok_or_else(|| "material view is missing its child".to_owned())?;
                // Shadows and glow sit behind the child so its own surface
                // stays crisp; tint, mesh, and border highlights read on top.
                self.paint_material_backdrop(
                    scene,
                    spec,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                );
                for child in &node.children {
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
                self.paint_material_overlay(
                    scene,
                    spec,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                );
                let _ = child;
                Ok(true)
            }
            ViewKind::Liquid {} => {
                // Organic gooey liquid surface: three same-hue, heavily
                // blurred blobs drift slowly with the animation clock. Same
                // colour + heavy blur makes neighbouring circles fuse into a
                // single liquid puddle.
                static LIQUID_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = LIQUID_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let panel_width = f64::from(bounds.size.width);
                let panel_height = f64::from(bounds.size.height);
                let blob_radius = (panel_width.min(panel_height) * 0.19).clamp(24.0, 180.0);
                let sigma = blob_radius * 0.62;
                let cx = f64::from(x) + panel_width * 0.5;
                let cy = f64::from(y) + panel_height * 0.5;
                let amplitude = panel_width.min(panel_height) * 0.16;
                // Metaball oscillation: each blob slides around a different
                // orbit and swells periodically. The middle blob is the
                // merger: it swells widest as its orbit crosses the others,
                // borrowing amplitude to create the "fusing/splitting" look.
                let shared = elapsed * 0.32;
                let merger = (shared * 1.35).sin();
                let seeds = [
                    (0.0_f64, 1.0_f64, Color::from_rgba8(86, 145, 255, 150)),
                    (2.1, 3.7, Color::from_rgba8(151, 95, 255, 155)),
                    (4.2, 6.6, Color::from_rgba8(64, 214, 208, 150)),
                ];
                for (index, (phase, radius_offset, color)) in seeds.into_iter().enumerate() {
                    let t = shared + phase;
                    let merge_boost = if index == 1 { 1.0 + 0.38 * merger } else { 1.0 };
                    let bx = cx + amplitude * t.sin();
                    let by = cy + amplitude * 0.72 * t.cos();
                    let r =
                        blob_radius * merge_boost * (1.0 + 0.17 * (t * 0.9 + radius_offset).sin());
                    let rect = vello::kurbo::Rect::new(bx - r, by - r, bx + r, by + r);
                    scene.draw_blurred_rounded_rect(Affine::IDENTITY, rect, color, r, sigma);
                }
                for child in &node.children {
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
                Ok(true)
            }
            ViewKind::Pendulum {
                frequency_hz,
                amplitude_rad,
                damping_seconds,
            } => {
                // Hanging pendulum: the subtree rotates around its top-centre
                // with a damped cosine, settling at rest.
                static PENDULUM_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = PENDULUM_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let envelope = (-elapsed / *damping_seconds as f64).exp();
                let theta = *amplitude_rad as f64
                    * envelope
                    * (2.0 * std::f64::consts::PI * *frequency_hz as f64 * elapsed).cos();
                let anchor_x = f64::from(x + bounds.size.width * 0.5);
                let anchor_y = f64::from(y);
                let transform = vello::kurbo::Affine::translate((anchor_x, anchor_y))
                    * vello::kurbo::Affine::rotate(theta)
                    * vello::kurbo::Affine::translate((-anchor_x, -anchor_y));
                let mut child_scene = Scene::new();
                for child in &node.children {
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
                }
                scene.append(&child_scene, Some(transform));
                Ok(true)
            }
            ViewKind::BorderTracer { speed } => {
                // A bright band runs clockwise around the rounded rectangle
                // outline continuously — the “light chases the border” look.
                static TRACER_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = TRACER_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let cycle = std::f64::consts::TAU;
                let phase = (*speed as f64 * cycle * elapsed).rem_euclid(cycle) / cycle;
                let bright = Color::from_rgba8(190, 235, 255, 220);
                let soft = Color::from_rgba8(130, 205, 255, 0);
                let dim = Color::from_rgba8(70, 130, 220, 80);
                let gradient = vello::peniko::Gradient::new_linear(
                    (
                        f64::from(x) - f64::from(bounds.size.width) * 0.4,
                        f64::from(y),
                    ),
                    (
                        f64::from(x) + f64::from(bounds.size.width) * 1.4,
                        f64::from(y) + f64::from(bounds.size.height) * 0.6,
                    ),
                )
                .with_stops([
                    (0.0_f32, dim),
                    (0.20_f32, soft),
                    ((phase as f32).min(0.81), bright),
                    (((phase + 0.09) as f32).min(0.9), soft),
                    (1.0_f32, dim),
                ]);
                for child in &node.children {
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
                let radius = theme.panel_radius.min(18.0);
                let ring = vello::kurbo::RoundedRect::new(
                    f64::from(x) + 1.0,
                    f64::from(y) + 1.0,
                    f64::from(x) + f64::from(bounds.size.width) - 1.0,
                    f64::from(y) + f64::from(bounds.size.height) - 1.0,
                    radius,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    &gradient,
                    None,
                    &ring,
                );
                Ok(true)
            }
            ViewKind::Reveal { duration_ms } => {
                // Left-to-right wipe reveal. All content paints on the first
                // frame after mount; the clip reveals it gradually.
                static REVEAL_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = REVEAL_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let reveal_width = bounds.size.width * progress;
                if progress < 1.0 {
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x) + f64::from(reveal_width),
                        f64::from(y + bounds.size.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    for child in &node.children {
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
                    scene.pop_layer();
                    // Caret at the reveal edge.
                    let caret_height = bounds.size.height.min(24.0);
                    let caret = vello::kurbo::RoundedRect::new(
                        f64::from(x) + f64::from(reveal_width) - 1.0,
                        f64::from(y) + (f64::from(bounds.size.height) - caret_height as f64) * 0.5,
                        f64::from(x) + f64::from(reveal_width) + 1.0,
                        f64::from(y) + (f64::from(bounds.size.height) + caret_height as f64) * 0.5,
                        1.0,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &caret);
                } else {
                    for child in &node.children {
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
                }
                Ok(true)
            }
            ViewKind::Haze {
                amplitude_rad,
                frequency_hz,
            } => {
                // Heat-haze displacement: skew the subtree back and forth by a
                // small angle following a slow sinusoid, the "heat rising"
                // distortion.
                static HAZE_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = HAZE_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let theta = *amplitude_rad as f64
                    * (2.0 * std::f64::consts::PI * *frequency_hz as f64 * elapsed).sin();
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::new([1.0, theta.tan(), 0.0, 1.0, 0.0, 0.0])
                    * vello::kurbo::Affine::translate((-cx, -cy));
                let mut scene_child = Scene::new();
                for child in &node.children {
                    self.paint_node(
                        &mut scene_child,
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
                scene.append(&scene_child, Some(transform));
                Ok(true)
            }
            ViewKind::Glow {} => {
                // Pulsing halo behind the subtree — a "breathing glow".
                static GLOW_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = GLOW_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let pulse = 0.55 + 0.45 * (2.0 * std::f64::consts::PI * 0.9 * elapsed).sin();
                let alpha = (140.0 * pulse).round() as u8;
                let card_rect = vello::kurbo::Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    card_rect,
                    Color::from_rgba8(125, 175, 255, alpha),
                    theme.panel_radius.min(18.0),
                    22.0,
                );
                for child in &node.children {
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
                Ok(true)
            }
            ViewKind::Float { amplitude } => {
                // A hovering-card float: shadow breaths, content lifts a few px.
                static FLOAT_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = FLOAT_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let period = 2.6;
                let phase = (elapsed % period) / period;
                let lift = *amplitude as f64 * (phase * 2.0 * std::f64::consts::PI).sin();
                let shadow_alpha =
                    (90.0 + 70.0 * (phase * 2.0 * std::f64::consts::PI).cos().abs()) as u8;
                let dy = (-lift).round() as i32;
                let shadow_rect = vello::kurbo::Rect::new(
                    f64::from(x),
                    f64::from(y) + 6.0,
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height) + 6.0,
                );
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    shadow_rect,
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                    theme.panel_radius.min(18.0),
                    14.0,
                );
                let y_shift = y + dy as f32;
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y_shift,
                        canvas,
                    )?;
                }
                Ok(true)
            }
            _ => self.paint_viewport_container_tail(
                scene,
                layout,
                node,
                bounds,
                x,
                y,
                states,
                theme,
                assets,
                state_context,
                canvas,
            ),
        }
    }
}
