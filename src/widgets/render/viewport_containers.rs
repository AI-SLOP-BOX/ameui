// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;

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
                eprintln!(
                    "BackdropBlur arm reached, skip_pass={} bounds_len={}",
                    self.backdrop_skip_pass,
                    self.backdrop_blur_bounds.len()
                );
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
            ViewKind::Tilt { amplitude_rad } => {
                // Card leans toward the pointer — a print-emulated 3D tilt.
                let tilt = match self.pointer_position {
                    Some((pointer_x, pointer_y)) => {
                        let cx = x + bounds.size.width * 0.5;
                        let cy = y + bounds.size.height * 0.5;
                        let dx = (pointer_x as f32 - cx)
                            .clamp(-bounds.size.width * 0.5, bounds.size.width * 0.5);
                        let dy = (pointer_y as f32 - cy)
                            .clamp(-bounds.size.height * 0.5, bounds.size.height * 0.5);
                        (
                            dx / bounds.size.width * 0.5 * *amplitude_rad,
                            dy / bounds.size.height * 0.5 * *amplitude_rad,
                        )
                    }
                    None => (0.0_f32, 0.0_f32),
                };
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::new([1.0, tilt.1 as f64, tilt.0 as f64, 1.0, 0.0, 0.0])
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
            ViewKind::Orbit {
                revolutions_per_second,
            } => {
                // Ferris wheel: the subtree revolves around its own center.
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                static ORBIT_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = ORBIT_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let angle = 2.0 * std::f64::consts::PI * *revolutions_per_second as f64 * elapsed;
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::rotate(angle)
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
            ViewKind::Radiate { duration_ms } => {
                // Children fly out from the center toward their layout slots.
                static RADIATE_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = RADIATE_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - progress).powi(3);
                let cx = x + bounds.size.width * 0.5;
                let cy = y + bounds.size.height * 0.5;
                for child in &node.children {
                    let layout_node = *self
                        .layout_nodes
                        .get(&child.id)
                        .expect("layout node for radiated child");
                    let child_bounds = layout.layout(layout_node)?;
                    let child_center_x = f64::from(x)
                        + child_bounds.location.x as f64
                        + child_bounds.size.width as f64 * 0.5;
                    let child_center_y = f64::from(y)
                        + child_bounds.location.y as f64
                        + child_bounds.size.height as f64 * 0.5;
                    let offset_x = (cx as f64 - child_center_x) * (1.0 - eased as f64);
                    let offset_y = (cy as f64 - child_center_y) * (1.0 - eased as f64);
                    let transform = vello::kurbo::Affine::translate((offset_x, offset_y));
                    let mut scene_child = Scene::new();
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
                    scene.append(&scene_child, Some(transform));
                }
                Ok(true)
            }
            ViewKind::Typewriter { chars_per_second } => {
                // Char-by-char left-to-right reveal, stepped by elapsed time.
                static TYPEWRITER_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = TYPEWRITER_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let width = bounds.size.width.max(1.0);
                let chars_done = (elapsed * *chars_per_second as f64).floor() as i32;
                let pixels_per_char = 10.0_f32;
                let reveal_width = (chars_done.max(0) as f32) * pixels_per_char;
                let progress = (reveal_width / width).clamp(0.0, 1.0);
                if progress < 1.0 {
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x) + f64::from(width * progress),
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
                    let caret = vello::kurbo::RoundedRect::new(
                        f64::from(x) + f64::from(width * progress) - 1.0,
                        f64::from(y + bounds.size.height * 0.5) - 8.0,
                        f64::from(x) + f64::from(width * progress) + 1.0,
                        f64::from(y + bounds.size.height * 0.5) + 8.0,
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
            ViewKind::MotionBlur { spread } => {
                // Ghost blur: paint the subtree several times offset by a
                // few pixels with diminishing alpha — reads as speed.
                static MB_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = MB_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let phase = (elapsed * 2.1).fract();
                let offset = ((phase - 0.5) * 2.0) as f32 * *spread;
                let mut ghost_scene = Scene::new();
                for child in &node.children {
                    self.paint_node(
                        &mut ghost_scene,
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
                // Vello's Scene::append cannot modulate alpha, so the smear is
                // two reduced-offset ghost copies under a crisp front copy.
                for scale in [0.45_f32, 0.22, 0.0] {
                    let transform =
                        vello::kurbo::Affine::translate((f64::from(offset * scale), 0.0));
                    scene.append(&ghost_scene, Some(transform));
                }
                Ok(true)
            }
            ViewKind::PageCurl { peel_deg } => {
                // A corner folds inward across the top-left of the card.
                static PC_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = PC_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let oscillation = (elapsed * 0.9).sin() * 0.5 + 0.5;
                // Deeper peel (larger peel_deg) reaches further into the card.
                let reach = 0.35 + (f64::from(*peel_deg) / 80.0).clamp(0.05, 1.0) * 0.65;
                let size = (bounds.size.width.max(bounds.size.height)
                    * 0.28
                    * (0.55 + (0.45 * oscillation * reach) as f32))
                    .clamp(24.0, 240.0);
                let fold_x = x + size;
                let fold_y = y + size;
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
                let triangle = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((f64::from(x), f64::from(y)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(fold_x), f64::from(y)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x), f64::from(fold_y)).into()),
                    vello::kurbo::PathEl::ClosePath,
                ]);
                let gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(x), f64::from(y)),
                    (f64::from(fold_x), f64::from(fold_y)),
                )
                .with_stops([
                    (0.0_f32, Color::from_rgba8(40, 44, 54, 230)),
                    (0.55_f32, Color::from_rgba8(210, 215, 228, 240)),
                    (1.0_f32, Color::from_rgba8(150, 156, 178, 190)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &triangle);
                let shadow = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((f64::from(x + 6.0), f64::from(y + 6.0)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x + size), f64::from(y + 6.0)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x + 6.0), f64::from(y + size)).into()),
                    vello::kurbo::PathEl::ClosePath,
                ]);
                let shadow_gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(x + 6.0), f64::from(y + 6.0)),
                    (f64::from(x + size), f64::from(y + size)),
                )
                .with_stops([
                    (0.0_f32, Color::from_rgba8(0, 0, 0, 120)),
                    (1.0_f32, Color::from_rgba8(0, 0, 0, 0)),
                ]);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    &shadow_gradient,
                    None,
                    &shadow,
                );
                Ok(true)
            }
            ViewKind::Chain { frequency_hz } => {
                // Each linked child swings under the influence of its parent.
                static CHAIN_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = CHAIN_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let omega = 2.0 * std::f64::consts::PI * f64::from(*frequency_hz);
                for (index, child) in node.children.iter().enumerate() {
                    let phase = index as f64 * 0.55;
                    let theta = 0.16 * (omega * elapsed - phase).sin();
                    let child_bounds_node = self.layout_nodes.get(&child.id).copied();
                    if let Some(layout_node) = child_bounds_node {
                        let child_bounds = layout.layout(layout_node)?;
                        let anchor_x = f64::from(x)
                            + child_bounds.location.x as f64
                            + child_bounds.size.width as f64 * 0.5;
                        let anchor_y = f64::from(y) + child_bounds.location.y as f64;
                        let transform = vello::kurbo::Affine::translate((anchor_x, anchor_y))
                            * vello::kurbo::Affine::rotate(theta)
                            * vello::kurbo::Affine::translate((-anchor_x, -anchor_y));
                        let mut child_scene = Scene::new();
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
                }
                Ok(true)
            }
            ViewKind::Collision { frequency_hz } => {
                // A child bounces against the container floor with squash on impact.
                static COL_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = COL_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let omega = 2.0 * std::f64::consts::PI * f64::from(*frequency_hz);
                let bounce = (omega * elapsed).sin().abs();
                let fall = (1.0 - bounce) * f64::from(bounds.size.height) * 0.25;
                let squash = 1.0 - bounce * 0.12;
                for child in &node.children {
                    let mut child_scene = Scene::new();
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
                    let transform = vello::kurbo::Affine::translate((0.0, fall))
                        * vello::kurbo::Affine::scale_non_uniform(1.0 / squash, squash);
                    scene.append(&child_scene, Some(transform));
                }
                Ok(true)
            }
            ViewKind::Flocking {} => {
                // A wandering flock of dots: four particles share one wander
                // target, each leading the next free flight.
                static FLOCK_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = FLOCK_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let center_x = x + bounds.size.width * 0.5;
                let center_y = y + bounds.size.height * 0.5;
                let target_x = (elapsed * 0.5).sin() * f64::from(bounds.size.width * 0.34);
                let target_y = (elapsed * 0.8).cos() * f64::from(bounds.size.height * 0.28);
                let particle_offsets =
                    [(0.0_f64, 0.0_f64), (26.0, 8.0), (-22.0, 14.0), (8.0, -18.0)];
                for child in &node.children {
                    let mut child_scene = Scene::new();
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
                    scene.append(&child_scene, None);
                }
                for (offset_x, offset_y) in particle_offsets {
                    let dot = vello::kurbo::Circle::new(
                        (
                            f64::from(center_x) + target_x + offset_x,
                            f64::from(center_y) + target_y + offset_y,
                        ),
                        4.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(160, 210, 255, 220),
                        None,
                        &dot,
                    );
                }
                Ok(true)
            }
            ViewKind::HeightReveal { duration_ms } => {
                // Top-to-bottom wipe — matches Expanding accordion panel edges.
                static HR_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = HR_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let visible_height = bounds.size.height * progress;
                if progress < 1.0 {
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y) + f64::from(visible_height),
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
            ViewKind::Minimize { duration_ms } => {
                // The subtree shrinks into the bottom-centre dock slot and
                // fades out.
                static MIN_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = MIN_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - progress).powi(3);
                let scale = 1.0 - eased * 0.82;
                let cy = y + bounds.size.height;
                let tx = f64::from(x) + f64::from(bounds.size.width) * 0.5;
                let transform = vello::kurbo::Affine::translate((tx, f64::from(cy)))
                    * vello::kurbo::Affine::scale(scale as f64)
                    * vello::kurbo::Affine::translate((-tx, -f64::from(cy)));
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
            ViewKind::RollingNumber { value, duration_ms } => {
                // Counts from 0 toward `value` on mount with an ease-out
                // curve, painted as an odometer-style pill badge in the
                // top-right corner. A live binding source is not plumbed yet —
                // `.ame` cannot express one, so the value is fixed per view.
                static RN_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = RN_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let eased = f64::from(1.0 - (1.0 - progress).powi(3));
                let shown = ((*value as f64) * eased).round() as i64;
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
                let pill_height = 20.0_f32;
                let pill_width = bounds.size.width.clamp(48.0, 120.0);
                let pill_x = f64::from(x + bounds.size.width - pill_width);
                let pill_y = f64::from(y);
                let pill = vello::kurbo::RoundedRect::new(
                    pill_x,
                    pill_y,
                    pill_x + f64::from(pill_width),
                    pill_y + f64::from(pill_height),
                    f64::from(pill_height) * 0.5,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(24, 28, 38, 235),
                    None,
                    &pill,
                );
                let text = shown.to_string();
                let (text_width, text_height) = self.measure_text(&text, 11.0);
                let inset = (pill_width - text_width).max(2.0) * 0.5;
                let text_x = pill_x as f32 + inset;
                let text_y = pill_y as f32 + (pill_height - text_height).max(0.0) * 0.5;
                self.draw_text(
                    scene,
                    &text,
                    text_x,
                    text_y,
                    text_width + 2.0,
                    pill_height,
                    11.0,
                    Color::from_rgba8(140, 235, 185, 255),
                    Wrap::None,
                );
                Ok(true)
            }
            ViewKind::ChartLine { duration_ms } => {
                // A glowing polyline that draws itself left-to-right on mount.
                static CL_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = CL_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let width_f = bounds.size.width * progress;
                let base_y = y + bounds.size.height * 0.7;
                let points: Vec<(f64, f64)> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let px = f64::from(x) + f64::from(bounds.size.width) * f64::from(t);
                        let py = f64::from(base_y)
                            - (f64::from(bounds.size.height) * 0.55)
                                * f64::from((t * 3.4 * std::f32::consts::PI).sin()).abs();
                        (px, py)
                    })
                    .collect();
                let path = vello::kurbo::BezPath::from_vec({
                    let mut commands = Vec::with_capacity(points.len() + 1);
                    for (i, (px, py)) in points.into_iter().enumerate() {
                        if i == 0 {
                            commands.push(vello::kurbo::PathEl::MoveTo((px, py).into()));
                        } else {
                            commands.push(vello::kurbo::PathEl::LineTo((px, py).into()));
                        }
                    }
                    commands
                });
                let gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(x), f64::from(base_y)),
                    (
                        f64::from(x) + f64::from(bounds.size.width),
                        f64::from(base_y),
                    ),
                )
                .with_stops([
                    (0.0_f32, Color::from_rgba8(90, 220, 160, 230)),
                    (1.0_f32, Color::from_rgba8(90, 220, 255, 200)),
                ]);
                if width_f < bounds.size.width {
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x) - 4.0,
                        f64::from(y) - 16.0,
                        f64::from(x + width_f) + 4.0,
                        f64::from(y + bounds.size.height) + 16.0,
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.5),
                        Affine::IDENTITY,
                        &gradient,
                        None,
                        &path,
                    );
                    scene.pop_layer();
                } else {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.5),
                        Affine::IDENTITY,
                        &gradient,
                        None,
                        &path,
                    );
                }
                Ok(true)
            }
            ViewKind::ProgressMorph { duration_ms } => {
                // Bar fills to full, then morphs into a confirmation check.
                static PM_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = PM_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress = (elapsed / *duration_ms as f32).clamp(0.0, 1.0);
                let bar_height = 8.0_f64;
                let bar_y = f64::from(y + bounds.size.height * 0.5) - bar_height * 0.5;
                if progress < 1.0 {
                    let bg = vello::kurbo::RoundedRect::new(
                        f64::from(x),
                        bar_y,
                        f64::from(x + bounds.size.width),
                        bar_y + bar_height,
                        4.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(255, 255, 255, 30),
                        None,
                        &bg,
                    );
                    let fill_width = f64::from(bounds.size.width) * (progress as f64);
                    let fg = vello::kurbo::RoundedRect::new(
                        f64::from(x),
                        bar_y,
                        f64::from(x) + fill_width,
                        bar_y + bar_height,
                        4.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(80, 220, 140, 240),
                        None,
                        &fg,
                    );
                } else {
                    let check_size = bounds.size.height.min(bounds.size.width).max(28.0) * 0.55;
                    let cx = f64::from(x + bounds.size.width * 0.5);
                    let cy = f64::from(y + bounds.size.height * 0.5);
                    let s = check_size as f64;
                    let path = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((cx - s * 0.42, cy + s * 0.05).into()),
                        vello::kurbo::PathEl::LineTo((cx - s * 0.1, cy + s * 0.36).into()),
                        vello::kurbo::PathEl::LineTo((cx + s * 0.46, cy - s * 0.28).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(4.5),
                        Affine::IDENTITY,
                        Color::from_rgba8(80, 220, 140, 255),
                        None,
                        &path,
                    );
                }
                Ok(true)
            }
            ViewKind::Shimmer { duration_ms } => {
                // A translucent diagonal band sweeps across the subtree for
                // as long as the widget exists. The sweep is purely visual,
                // so layout and hit-testing are untouched.
                static SHIMMER_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = SHIMMER_EPOCH.get_or_init(Instant::now);
                let now = self.animation_now();
                let elapsed = (now.saturating_duration_since(*epoch)).as_millis() as f32;
                let phase = (elapsed % *duration_ms as f32) / *duration_ms as f32;
                // Center travels slightly beyond the node on both sides.
                let cx = x + bounds.size.width * (phase * 1.6 - 0.3);
                let band = bounds.size.width * 0.34;
                let gradient = vello::peniko::Gradient::new_linear(
                    (cx - band, y),
                    (cx + band, y + bounds.size.height),
                )
                .with_stops([
                    (0.0, Color::from_rgba8(255, 255, 255, 0)),
                    (0.5, Color::from_rgba8(255, 255, 255, 110)),
                    (1.0, Color::from_rgba8(255, 255, 255, 0)),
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
                let panel = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    12.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
                Ok(true)
            }
            ViewKind::PointerLighting { enabled } => {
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
                if *enabled && let Some((pointer_x, pointer_y)) = self.pointer_position {
                    let px = pointer_x as f32;
                    let py = pointer_y as f32;
                    if px >= x
                        && py >= y
                        && px <= x + bounds.size.width
                        && py <= y + bounds.size.height
                    {
                        let radius =
                            (bounds.size.width.max(bounds.size.height) * 0.45).clamp(80.0, 260.0);
                        let gradient = vello::peniko::Gradient::new_radial((px, py), radius)
                            .with_stops([
                                (0.0, Color::from_rgba8(255, 244, 214, 92)),
                                (0.45, Color::from_rgba8(255, 240, 205, 34)),
                                (1.0, Color::from_rgba8(255, 240, 205, 0)),
                            ]);
                        let panel = RoundedRect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                            theme.panel_radius.min(24.0),
                        );
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
