use super::*;

impl WidgetRenderer {
    pub(crate) fn paint_viewport_container_tail0(
        &mut self,
        args: ContainerPaintArgs<'_>,
    ) -> Result<bool, String> {
        let ContainerPaintArgs {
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
        } = args;
        match &node.kind {
            ViewKind::SplitPane { axis, .. } => {
                let first = node
                    .children
                    .first()
                    .ok_or_else(|| "split pane is missing its first pane".to_owned())?;
                let first_node = *self.layout_nodes.get(&first.id).ok_or_else(|| {
                    format!("missing layout node for split pane child {:?}", first.id)
                })?;
                let first_bounds = layout.layout(first_node)?;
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
                    let child_node = *self.layout_nodes.get(&child.id).ok_or_else(|| {
                        format!("missing layout node for split pane child {:?}", child.id)
                    })?;
                    let child_bounds = layout.layout(child_node)?;
                    let clip = ClipBounds {
                        x: x + child_bounds.location.x,
                        y: y + child_bounds.location.y,
                        width: child_bounds.size.width,
                        height: child_bounds.size.height,
                        paint_transform: self.paint_transform,
                    };
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    self.active_clips.push(clip);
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
                    self.active_clips.pop();
                    scene.pop_layer();
                    result?;
                }
                let focused = self.focused_split_pane.as_ref() == Some(&node.identity);
                let (divider, handle) = if *axis == StackAxis::Horizontal {
                    let cx = f64::from(x + first_bounds.location.x + first_bounds.size.width);
                    let cy = f64::from(y + bounds.size.height * 0.5);
                    let half_h = (f64::from(bounds.size.height) * 0.12).clamp(8.0, 16.0);
                    (
                        Rect::new(
                            cx - 0.5,
                            f64::from(y),
                            cx + 0.5,
                            f64::from(y + bounds.size.height),
                        ),
                        RoundedRect::new(cx - 1.5, cy - half_h, cx + 1.5, cy + half_h, 1.5),
                    )
                } else {
                    let cx = f64::from(x + bounds.size.width * 0.5);
                    let cy = f64::from(y + first_bounds.location.y + first_bounds.size.height);
                    let half_w = (f64::from(bounds.size.width) * 0.12).clamp(8.0, 16.0);
                    (
                        Rect::new(
                            f64::from(x),
                            cy - 0.5,
                            f64::from(x + bounds.size.width),
                            cy + 0.5,
                        ),
                        RoundedRect::new(cx - half_w, cy - 1.5, cx + half_w, cy + 1.5, 1.5),
                    )
                };
                let divider_color = if focused {
                    theme.accent
                } else {
                    theme.surface_border
                };
                let handle_color = if focused {
                    theme.accent
                } else {
                    theme.secondary_text.with_alpha(0.45)
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    divider_color,
                    None,
                    &divider,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, handle_color, None, &handle);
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
                        radius: ((*radius as f32 * self.quality_tier().blur_radius_scale()).round()
                            as u32)
                            .max(1),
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
                if let Some(image) = self
                    .backdrop_blur_image(node.id)
                    .filter(|img| img.width > 0 && img.height > 0)
                    .cloned()
                {
                    // The panel blurs everything painted behind it on the
                    // capture pass; here it composites that blur clipped to
                    // its rounded bounds before painting its children.
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
                    let scale_x = f64::from(bounds.size.width) / f64::from(image.width);
                    let scale_y = f64::from(bounds.size.height) / f64::from(image.height);
                    scene.draw_image(
                        &vello::peniko::ImageBrush::new(image)
                            .with_quality(vello::peniko::ImageQuality::Medium),
                        Affine::translate((f64::from(x), f64::from(y)))
                            * Affine::scale_non_uniform(scale_x, scale_y),
                    );
                    // Frosted glass veil so the blurred backdrop reads as milky/tinted glass
                    // even over low-contrast or dark backgrounds.
                    let bg_luma = theme.background.components[0] * 0.2126
                        + theme.background.components[1] * 0.7152
                        + theme.background.components[2] * 0.0722;
                    let glass_veil = if bg_luma < 0.5 {
                        vello::peniko::Color::from_rgba8(245, 248, 255, 22)
                    } else {
                        vello::peniko::Color::from_rgba8(255, 255, 255, 118)
                    };
                    scene.fill(Fill::NonZero, Affine::IDENTITY, glass_veil, None, &rect);
                    scene.pop_layer();
                } else {
                    // Frosted fallback when no capture pass registered an image.
                    let backdrop = vello::peniko::Color::from_rgba8(255, 255, 255, 116);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, backdrop, None, &rect);
                }
                if !self.high_contrast
                    && self.quality_tier().allows_specular()
                    && let Some((pointer_x, pointer_y)) = self.pointer_position
                {
                    let px = pointer_x as f32;
                    let py = pointer_y as f32;
                    if px >= x
                        && py >= y
                        && px <= x + bounds.size.width
                        && py <= y + bounds.size.height
                    {
                        let spec_r =
                            (bounds.size.width.max(bounds.size.height) * 0.45).clamp(64.0, 220.0);
                        let spec = vello::peniko::Gradient::new_radial((px, py), spec_r)
                            .with_stops([
                                (0.0, vello::peniko::Color::from_rgba8(255, 255, 255, 42)),
                                (0.55, vello::peniko::Color::from_rgba8(255, 255, 255, 14)),
                                (1.0, vello::peniko::Color::from_rgba8(255, 255, 255, 0)),
                            ]);
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &spec, None, &rect);
                    }
                }
                let rim = vello::peniko::Gradient::new_linear((x, y), (x, y + bounds.size.height))
                    .with_stops([
                        (0.0, vello::peniko::Color::from_rgba8(255, 255, 255, 72)),
                        (0.35, theme.surface_border),
                        (1.0, vello::peniko::Color::from_rgba8(255, 255, 255, 24)),
                    ]);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    &rim,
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
                self.paint_material_backdrop_with_theme(
                    scene,
                    spec,
                    [x, y, bounds.size.width, bounds.size.height],
                    Some(theme),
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
                self.active_time_animations.set(true);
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
                self.active_time_animations.set(true);
                // Hanging pendulum: the subtree rotates around its top-centre
                // with a damped cosine, settling at rest.
                static PENDULUM_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = PENDULUM_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let damping = f64::from(*damping_seconds);
                let envelope = if damping.is_finite() && damping > 0.0 {
                    (-elapsed / damping).exp()
                } else {
                    0.0
                };
                let amplitude = finite_or_zero(f64::from(*amplitude_rad));
                let frequency = finite_or_zero(f64::from(*frequency_hz));
                let theta =
                    amplitude * envelope * (2.0 * std::f64::consts::PI * frequency * elapsed).cos();
                let anchor_x = f64::from(x + bounds.size.width * 0.5);
                let anchor_y = f64::from(y);
                let transform = vello::kurbo::Affine::translate((anchor_x, anchor_y))
                    * vello::kurbo::Affine::rotate(theta)
                    * vello::kurbo::Affine::translate((-anchor_x, -anchor_y));
                let previous_transform = self.paint_transform;
                self.paint_transform = previous_transform * transform;
                let painted = (|| {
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
                    Ok::<_, String>(child_scene)
                })();
                self.paint_transform = previous_transform;
                let child_scene = painted?;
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
                let speed = finite_or_zero(f64::from(*speed));
                if speed > 0.0 {
                    self.active_time_animations.set(true);
                }
                let phase = (speed * cycle * elapsed).rem_euclid(cycle) / cycle;
                let bright = Color::from_rgba8(190, 235, 255, 220);
                let soft = Color::from_rgba8(130, 205, 255, 0);
                let dim = Color::from_rgba8(70, 130, 220, 80);
                let mut stops = [
                    (0.0_f32, dim),
                    (0.20_f32, soft),
                    ((phase as f32).min(0.81), bright),
                    (((phase + 0.09) as f32).min(0.9), soft),
                    (1.0_f32, dim),
                ];
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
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
                .with_stops(stops);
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
                let progress = animation_progress(elapsed, *duration_ms);
                let reveal_width = bounds.size.width * progress;
                if progress < 1.0 {
                    self.active_time_animations.set(true);
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x) + f64::from(reveal_width),
                        f64::from(y + bounds.size.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    let mut result = Ok(());
                    for child in &node.children {
                        if let Err(error) = self.paint_node(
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
                        ) {
                            result = Err(error);
                            break;
                        }
                    }
                    scene.pop_layer();
                    result?;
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
                let amplitude = finite_or_zero(f64::from(*amplitude_rad));
                let frequency = finite_or_zero(f64::from(*frequency_hz));
                if amplitude != 0.0 && frequency != 0.0 {
                    self.active_time_animations.set(true);
                }
                let theta = amplitude * (2.0 * std::f64::consts::PI * frequency * elapsed).sin();
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::new([1.0, theta.tan(), 0.0, 1.0, 0.0, 0.0])
                    * vello::kurbo::Affine::translate((-cx, -cy));
                let previous_transform = self.paint_transform;
                self.paint_transform = previous_transform * transform;
                let painted = (|| {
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
                    Ok::<_, String>(child_scene)
                })();
                self.paint_transform = previous_transform;
                let child_scene = painted?;
                scene.append(&child_scene, Some(transform));
                Ok(true)
            }
            ViewKind::Glow {} => {
                self.active_time_animations.set(true);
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
                self.active_time_animations.set(true);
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
            _ => self.paint_viewport_container_tail(ContainerPaintArgs {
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
            }),
        }
    }
}
