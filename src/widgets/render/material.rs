use super::*;

impl WidgetRenderer {
    /// elevation shadows. Splitting the effect keeps child surfaces crisp
    /// while tint and border highlights read on top of the content.
    pub fn paint_material_backdrop(
        &mut self,
        scene: &mut Scene,
        spec: &crate::view::MaterialSpec,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        self.paint_material_backdrop_with_theme(scene, spec, x, y, width, height, None);
    }

    pub(crate) fn paint_material_backdrop_with_theme(
        &mut self,
        scene: &mut Scene,
        spec: &crate::view::MaterialSpec,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        theme: Option<&Theme>,
    ) {
        let valid_geometry = x.is_finite()
            && y.is_finite()
            && width.is_finite()
            && height.is_finite()
            && width > 0.0
            && height > 0.0;
        let radius = if spec.radius.is_finite() {
            spec.radius.clamp(0.0, 128.0)
        } else {
            0.0
        };
        let elevation = if spec.elevation.is_finite() {
            spec.elevation.clamp(0.0, 256.0)
        } else {
            0.0
        };
        let intensity = spec.intensity.clamp(0.0, 1.0);
        let (r, g, b, source_alpha) = match spec.tint {
            Some([r, g, b, alpha]) => (r, g, b, alpha),
            None => match spec.kind {
                crate::view::MaterialKind::Bloom => (0.71, 0.47, 0.82, 0.28),
                _ => (1.0, 1.0, 1.0, 0.10),
            },
        };
        let tint = (
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (source_alpha.clamp(0.0, 1.0) * intensity * 255.0) as u8,
        );
        if valid_geometry && matches!(spec.kind, crate::view::MaterialKind::Bloom) {
            let glow_alpha = (f32::from(tint.3) * 1.8).clamp(0.0, 180.0) as u8;
            if glow_alpha > 0 {
                let glow = vello::kurbo::Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                );
                let glow_sigma = f64::from((width.min(height) * 0.12).clamp(8.0, 28.0));
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    glow,
                    Color::from_rgba8(tint.0, tint.1, tint.2, glow_alpha),
                    f64::from(radius),
                    glow_sigma,
                );
            }
        }
        if valid_geometry && elevation > 0.0 {
            let elevation_scale = elevation.sqrt();
            let standard_deviation = (0.25 + elevation_scale * 0.75).clamp(0.5, 12.25);
            let shadow_offset = elevation_scale * 0.35;
            let shadow_alpha = (elevation_scale * 5.0).clamp(1.0, 72.0) as u8;
            let light_angle = if spec.light_angle.is_finite() {
                f64::from(spec.light_angle.rem_euclid(360.0)).to_radians()
            } else {
                0.0
            };
            let offset = (
                light_angle.cos() * f64::from(shadow_offset),
                light_angle.sin() * f64::from(shadow_offset),
            );
            let draw_shadow = |scene: &mut Scene, dx: f64, dy: f64, color: Color| {
                let shadow_rect = vello::kurbo::Rect::new(
                    f64::from(x) + dx,
                    f64::from(y) + dy,
                    f64::from(x + width) + dx,
                    f64::from(y + height) + dy,
                );
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    shadow_rect,
                    color,
                    f64::from(radius),
                    f64::from(standard_deviation),
                );
            };
            if matches!(spec.kind, crate::view::MaterialKind::Neumorphic) {
                draw_shadow(
                    scene,
                    offset.0,
                    offset.1,
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                );
                draw_shadow(
                    scene,
                    -offset.0,
                    -offset.1,
                    Color::from_rgba8(255, 255, 255, shadow_alpha),
                );
            } else {
                draw_shadow(
                    scene,
                    0.0,
                    f64::from(shadow_offset),
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                );
            }
        }
        // REQ-750: Paint a high-opacity theme surface backing behind untinted
        // liquid_glass panels so background text behind modal/dialog cards
        // cannot bleed through and degrade foreground legibility.
        if valid_geometry
            && matches!(spec.kind, crate::view::MaterialKind::LiquidGlass)
            && spec.tint.is_none()
            && let Some(theme) = theme
        {
            let surf = theme.surface.to_rgba8();
            let panel = RoundedRect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + width),
                f64::from(y + height),
                f64::from(radius),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(surf.r, surf.g, surf.b, 230),
                None,
                &panel,
            );
        }
    }

    /// Draws the on-top half of a material: translucent panel tint, mesh
    /// gradient color fields, and the specular (optionally iridescent) border.
    pub fn paint_material_overlay(
        &self,
        scene: &mut Scene,
        spec: &crate::view::MaterialSpec,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        let valid_geometry = x.is_finite()
            && y.is_finite()
            && width.is_finite()
            && height.is_finite()
            && width > 0.0
            && height > 0.0;
        let radius = if spec.radius.is_finite() {
            spec.radius.clamp(0.0, 128.0)
        } else {
            0.0
        };
        let intensity = spec.intensity.clamp(0.0, 1.0);
        let (r, g, b, source_alpha) = match spec.tint {
            Some([r, g, b, alpha]) => (r, g, b, alpha),
            None => match spec.kind {
                crate::view::MaterialKind::Iridescent => (0.37, 0.44, 0.67, 0.14),
                crate::view::MaterialKind::MeshGradient => {
                    if let Some(first) = spec.colors.first() {
                        (first[0], first[1], first[2], 0.34)
                    } else {
                        (0.36, 0.48, 0.78, 0.34)
                    }
                }
                _ => (1.0, 1.0, 1.0, 0.10),
            },
        };
        let tint = (
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (source_alpha.clamp(0.0, 1.0) * intensity * 255.0) as u8,
        );
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            f64::from(radius),
        );
        let is_gradient_border = matches!(spec.kind, crate::view::MaterialKind::GradientBorder);
        if !is_gradient_border || spec.tint.is_some() {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(tint.0, tint.1, tint.2, tint.3),
                None,
                &panel,
            );
        }
        if valid_geometry && matches!(spec.kind, crate::view::MaterialKind::MeshGradient) {
            // Control points orbit the surface slowly with the renderer's
            // animation clock when `drift` is non-zero; `drift` scales both
            // the rotation arc and a gentle breathing radius so subtle values
            // feel organic rather than busy.
            let mut spots = if spec.colors.is_empty() {
                [
                    (0.22_f32, 0.25_f32, [255_u8, 111_u8, 170_u8]),
                    (0.78, 0.23, [82, 220, 238]),
                    (0.31, 0.78, [181, 126, 255]),
                    (0.82, 0.76, [255, 190, 96]),
                ]
            } else {
                let to_rgb = |rgba: [f32; 4]| {
                    [
                        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                    ]
                };
                [
                    (0.22_f32, 0.25_f32, to_rgb(spec.colors[0])),
                    (0.78, 0.23, to_rgb(spec.colors[1 % spec.colors.len()])),
                    (0.31, 0.78, to_rgb(spec.colors[2 % spec.colors.len()])),
                    (0.82, 0.76, to_rgb(spec.colors[3 % spec.colors.len()])),
                ]
            };
            if spec.drift > 0.0 {
                self.active_time_animations.set(true);
                static MESH_GRADIENT_EPOCH: std::sync::OnceLock<Instant> =
                    std::sync::OnceLock::new();
                let epoch = MESH_GRADIENT_EPOCH.get_or_init(Instant::now);
                let now = self.animation_now();
                let elapsed = now.saturating_duration_since(*epoch).as_secs_f32();
                let drift = spec.drift.clamp(0.0, 1.0);
                let angle = drift * 0.55 * (elapsed * 0.45).sin();
                let wobble = 1.0 + 0.08 * drift * (elapsed * 0.7).cos();
                let (sin_a, cos_a) = angle.sin_cos();
                // Rotate all spots around the panel centre.
                for spot in &mut spots {
                    let dx = spot.0 - 0.5;
                    let dy = spot.1 - 0.5;
                    let rx = dx * cos_a - dy * sin_a;
                    let ry = dx * sin_a + dy * cos_a;
                    spot.0 = 0.5 + rx * wobble;
                    spot.1 = 0.5 + ry * wobble;
                }
            }
            let spot_radius = width.max(height) * 0.78;
            let alpha = (source_alpha.clamp(0.0, 1.0) * intensity * 255.0).round() as u8;
            for (cx, cy, accent) in spots {
                let point = |channel: u8, base: u8| {
                    (f32::from(channel) * 0.58 + f32::from(base) * 0.42).round() as u8
                };
                let color = Color::from_rgba8(
                    point(accent[0], tint.0),
                    point(accent[1], tint.1),
                    point(accent[2], tint.2),
                    alpha,
                );
                let gradient = vello::peniko::Gradient::new_radial(
                    (x + width * cx, y + height * cy),
                    spot_radius,
                )
                .with_stops([
                    (0.0, color),
                    (0.62, Color::from_rgba8(tint.0, tint.1, tint.2, alpha / 3)),
                    (1.0, Color::from_rgba8(tint.0, tint.1, tint.2, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
            }
        }
        if spec.specular_border > 0.0 || spec.border_width > 0.0 || is_gradient_border {
            let effective_specular = if spec.specular_border > 0.0 {
                spec.specular_border
            } else if is_gradient_border {
                80.0
            } else {
                0.0
            };
            let alpha = (effective_specular.clamp(15.0, 100.0) / 100.0 * 180.0) as u8;
            let roughness = if spec.roughness.is_finite() {
                spec.roughness.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let iridescence = if spec.iridescence.is_finite() && spec.iridescence > 0.0 {
                spec.iridescence.clamp(0.0, 1.0)
            } else if is_gradient_border {
                1.0
            } else {
                0.0
            };
            let angle = if spec.light_angle.is_finite() {
                f64::from(spec.light_angle.rem_euclid(360.0)).to_radians()
            } else {
                0.0_f64
            };
            let half_extent = f64::from(width.hypot(height) * 0.5);
            let direction = (angle.cos() * half_extent, angle.sin() * half_extent);
            let center = (f64::from(x + width * 0.5), f64::from(y + height * 0.5));
            let highlight_spread = 0.08 + f64::from(roughness) * 0.32;
            let edge_color = |red: u8, green: u8, blue: u8| {
                let blend = iridescence;
                let channel = |white: u8, color: u8| {
                    (f32::from(white) + (f32::from(color) - f32::from(white)) * blend).round() as u8
                };
                Color::from_rgba8(
                    channel(255, red),
                    channel(255, green),
                    channel(255, blue),
                    alpha / 3,
                )
            };
            let center_alpha = (f32::from(alpha) * (1.0 - roughness * 0.35)) as u8;
            let base_highlight = vello::peniko::Gradient::new_linear(
                (center.0 - direction.0, center.1 - direction.1),
                (center.0 + direction.0, center.1 + direction.1),
            );
            let highlight = if is_gradient_border && !spec.colors.is_empty() {
                let stop_color = |rgba: [f32; 4]| {
                    let stop_alpha = (rgba[3].clamp(0.0, 1.0) * f32::from(alpha)).round() as u8;
                    Color::from_rgba8(
                        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        stop_alpha,
                    )
                };
                if spec.colors.len() == 1 {
                    let edge = stop_color(spec.colors[0]);
                    base_highlight.with_stops([
                        (0.0, edge),
                        (0.5, Color::from_rgba8(255, 255, 255, center_alpha)),
                        (1.0, edge),
                    ])
                } else {
                    let last = (spec.colors.len() - 1) as f32;
                    let stops: Vec<(f32, Color)> = spec
                        .colors
                        .iter()
                        .enumerate()
                        .map(|(idx, rgba)| (idx as f32 / last, stop_color(*rgba)))
                        .collect();
                    base_highlight.with_stops(stops.as_slice())
                }
            } else {
                let left_edge = edge_color(111, 203, 255);
                let right_edge = edge_color(255, 142, 218);
                base_highlight.with_stops([
                    (0.0, left_edge),
                    (
                        (0.5 - highlight_spread) as f32,
                        Color::from_rgba8(255, 255, 255, center_alpha / 2),
                    ),
                    (0.5, Color::from_rgba8(255, 255, 255, center_alpha)),
                    (
                        (0.5 + highlight_spread) as f32,
                        Color::from_rgba8(255, 255, 255, center_alpha / 2),
                    ),
                    (1.0, right_edge),
                ])
            };
            let stroke_width = if spec.border_width > 0.0 {
                spec.border_width
            } else if is_gradient_border {
                1.5
            } else {
                1.0
            };
            scene.stroke(
                &vello::kurbo::Stroke::new(f64::from(stroke_width)),
                Affine::IDENTITY,
                &highlight,
                None,
                &panel,
            );
        }
    }
}
