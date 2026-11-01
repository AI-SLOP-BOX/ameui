use super::*;

pub(super) fn paint_material(
    scene: &mut Scene,
    spec: &crate::view::MaterialSpec,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let (r, g, b, source_alpha) = match spec.tint {
        Some([r, g, b, alpha]) => (r, g, b, alpha),
        None => match spec.kind {
            crate::view::MaterialKind::Iridescent => (0.37, 0.44, 0.67, 0.14),
            crate::view::MaterialKind::MeshGradient => (0.36, 0.48, 0.78, 0.34),
            crate::view::MaterialKind::Bloom => (0.71, 0.47, 0.82, 0.28),
            _ => (1.0, 1.0, 1.0, 0.10),
        },
    };
    let intensity = spec.intensity.clamp(0.0, 1.0);
    let tint = (
        (r.clamp(0.0, 1.0) * 255.0) as u8,
        (g.clamp(0.0, 1.0) * 255.0) as u8,
        (b.clamp(0.0, 1.0) * 255.0) as u8,
        (source_alpha.clamp(0.0, 1.0) * intensity * 255.0) as u8,
    );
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
    let valid_geometry = x.is_finite()
        && y.is_finite()
        && width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0;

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
        Color::from_rgba8(tint.0, tint.1, tint.2, tint.3),
        None,
        &panel,
    );
    if valid_geometry && matches!(spec.kind, crate::view::MaterialKind::MeshGradient) {
        let spots = [
            (0.22_f32, 0.25_f32, [255_u8, 111_u8, 170_u8]),
            (0.78, 0.23, [82, 220, 238]),
            (0.31, 0.78, [181, 126, 255]),
            (0.82, 0.76, [255, 190, 96]),
        ];
        let radius = width.max(height) * 0.78;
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
                (f64::from(x + width * cx), f64::from(y + height * cy)),
                radius,
            )
            .with_stops([
                (0.0, color),
                (0.62, Color::from_rgba8(tint.0, tint.1, tint.2, alpha / 3)),
                (1.0, Color::from_rgba8(tint.0, tint.1, tint.2, 0)),
            ]);
            scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
        }
    }
    if spec.specular_border > 0.0 || spec.border_width > 0.0 {
        let alpha = (spec.specular_border.clamp(15.0, 100.0) / 100.0 * 180.0) as u8;
        let roughness = if spec.roughness.is_finite() {
            spec.roughness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let iridescence = if spec.iridescence.is_finite() {
            spec.iridescence.clamp(0.0, 1.0)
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
        let left_edge = edge_color(111, 203, 255);
        let right_edge = edge_color(255, 142, 218);
        let center_alpha = (f32::from(alpha) * (1.0 - roughness * 0.35)) as u8;
        let highlight = vello::peniko::Gradient::new_linear(
            (center.0 - direction.0, center.1 - direction.1),
            (center.0 + direction.0, center.1 + direction.1),
        )
        .with_stops([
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
        ]);
        scene.stroke(
            &vello::kurbo::Stroke::new(spec.border_width.max(1.0) as f64),
            Affine::IDENTITY,
            &highlight,
            None,
            &panel,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::low_level::vello_encoding::DrawTag;

    #[test]
    fn positive_material_elevation_records_a_gpu_blurred_shadow() {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            elevation: 16.0,
            ..Default::default()
        };
        paint_material(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert!(scene.encoding().draw_tags.contains(&DrawTag::BLUR_RECT));
    }

    #[test]
    fn bloom_material_records_a_colored_blurred_glow() {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            kind: crate::view::MaterialKind::Bloom,
            ..Default::default()
        };
        paint_material(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert_eq!(
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == DrawTag::BLUR_RECT)
                .count(),
            1,
            "Bloom must add a blurred glow behind its panel"
        );
    }

    #[test]
    fn mesh_gradient_material_layers_four_radial_color_fields() {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            kind: crate::view::MaterialKind::MeshGradient,
            ..Default::default()
        };
        paint_material(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert_eq!(
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == DrawTag::RADIAL_GRADIENT)
                .count(),
            4,
            "the mesh-like material must be composed from four radial color fields"
        );
    }

    #[test]
    fn neumorphic_material_records_opposing_light_and_shadow_layers() {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            kind: crate::view::MaterialKind::Neumorphic,
            elevation: 16.0,
            light_angle: 45.0,
            ..Default::default()
        };
        paint_material(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert_eq!(
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == DrawTag::BLUR_RECT)
                .count(),
            2,
            "Neumorphic elevation must draw both a light and a dark shadow"
        );
    }

    #[test]
    fn zero_or_invalid_material_elevation_records_no_shadow() {
        for elevation in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut scene = Scene::new();
            let spec = crate::view::MaterialSpec {
                elevation,
                ..Default::default()
            };
            paint_material(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

            assert!(!scene.encoding().draw_tags.contains(&DrawTag::BLUR_RECT));
        }
    }

    #[test]
    fn zero_material_radius_encodes_square_corners_instead_of_default_rounding() {
        let mut square_scene = Scene::new();
        let square = crate::view::MaterialSpec {
            radius: 0.0,
            ..Default::default()
        };
        paint_material(&mut square_scene, &square, 10.0, 20.0, 120.0, 64.0);

        let mut rounded_scene = Scene::new();
        let rounded = crate::view::MaterialSpec::default();
        paint_material(&mut rounded_scene, &rounded, 10.0, 20.0, 120.0, 64.0);

        assert_ne!(
            square_scene.encoding().path_data,
            rounded_scene.encoding().path_data,
            "radius zero should produce a different square path than the default 16px radius"
        );
    }

    #[test]
    fn material_intensity_zero_is_transparent_and_default_is_full_strength() {
        let mut full_scene = Scene::new();
        let full = crate::view::MaterialSpec {
            tint: Some([1.0, 0.0, 0.0, 0.8]),
            ..Default::default()
        };
        assert_eq!(full.intensity, 1.0);
        paint_material(&mut full_scene, &full, 10.0, 20.0, 120.0, 64.0);

        let mut transparent_scene = Scene::new();
        let transparent = crate::view::MaterialSpec {
            tint: full.tint,
            intensity: 0.0,
            ..Default::default()
        };
        paint_material(
            &mut transparent_scene,
            &transparent,
            10.0,
            20.0,
            120.0,
            64.0,
        );

        assert_ne!(
            full_scene.encoding().draw_data,
            transparent_scene.encoding().draw_data,
            "explicit zero intensity must not fall back to full opacity"
        );
    }

    #[test]
    fn light_angle_changes_the_material_specular_gradient() {
        let mut horizontal_scene = Scene::new();
        let horizontal = crate::view::MaterialSpec {
            specular_border: 70.0,
            light_angle: 0.0,
            ..Default::default()
        };
        paint_material(&mut horizontal_scene, &horizontal, 10.0, 20.0, 120.0, 64.0);

        let mut vertical_scene = Scene::new();
        let vertical = crate::view::MaterialSpec {
            specular_border: 70.0,
            light_angle: 90.0,
            ..Default::default()
        };
        paint_material(&mut vertical_scene, &vertical, 10.0, 20.0, 120.0, 64.0);

        assert!(
            horizontal_scene
                .encoding()
                .draw_tags
                .contains(&DrawTag::LINEAR_GRADIENT)
        );
        assert_ne!(
            horizontal_scene.encoding().draw_data,
            vertical_scene.encoding().draw_data
        );
    }

    #[test]
    fn roughness_changes_the_material_highlight_profile() {
        let mut smooth_scene = Scene::new();
        let smooth = crate::view::MaterialSpec {
            specular_border: 70.0,
            roughness: 0.0,
            ..Default::default()
        };
        paint_material(&mut smooth_scene, &smooth, 10.0, 20.0, 120.0, 64.0);

        let mut rough_scene = Scene::new();
        let rough = crate::view::MaterialSpec {
            specular_border: 70.0,
            roughness: 1.0,
            ..Default::default()
        };
        paint_material(&mut rough_scene, &rough, 10.0, 20.0, 120.0, 64.0);

        assert_ne!(
            smooth_scene.encoding().resources.color_stops,
            rough_scene.encoding().resources.color_stops
        );
    }

    #[test]
    fn iridescence_changes_the_material_highlight_colors() {
        let mut neutral_scene = Scene::new();
        let neutral = crate::view::MaterialSpec {
            specular_border: 70.0,
            iridescence: 0.0,
            ..Default::default()
        };
        paint_material(&mut neutral_scene, &neutral, 10.0, 20.0, 120.0, 64.0);

        let mut iridescent_scene = Scene::new();
        let iridescent = crate::view::MaterialSpec {
            specular_border: 70.0,
            iridescence: 1.0,
            ..Default::default()
        };
        paint_material(&mut iridescent_scene, &iridescent, 10.0, 20.0, 120.0, 64.0);

        assert_ne!(
            neutral_scene.encoding().resources.color_stops,
            iridescent_scene.encoding().resources.color_stops
        );
    }
}
