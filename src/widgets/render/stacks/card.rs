use super::super::*;
use super::DEFAULT_CARD_CORNER_SMOOTHING;

impl WidgetRenderer {
    pub(super) fn paint_card_surface(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) -> (Option<(f32, f32)>, Option<vello::kurbo::BezPath>) {
        // REQ-440: set only by a card that declared an explicit radius;
        // carried past the paint block so children can be pushed/popped
        // around their paint loops.
        let mut concentric_context: Option<(f32, f32)> = None;
        let mut card_clip_shape: Option<vello::kurbo::BezPath> = None;
        if matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. }) {
            let declared_radius: Option<f32> = match &node.kind {
                ViewKind::CardStyled { radius, .. } => *radius,
                _ => None,
            };
            let mut effective_radius: f32 = declared_radius.unwrap_or(theme.panel_radius as f32);
            // A nested card whose ancestor declared an explicit radius
            // shrinks its corners by that ancestor's padding so the two
            // stay concentric. Gate on the *parent* context being present
            // (we only push for explicit-radius cards) so default-themed
            // nested cards keep their original radius.
            if declared_radius.is_none()
                && let Some(&(parent_radius, parent_padding)) = self.concentric_parents.last()
            {
                effective_radius =
                    super::concentric::concentric_child_radius(parent_radius, parent_padding);
            }
            if let Some(crate::design_tokens::PropertyValue::Radius(radius)) = self
                .sample_property_transition(
                    &node.identity,
                    crate::design_tokens::TransitionProperty::Radius,
                )
            {
                effective_radius = radius.top_left.max(0.0);
            }
            if declared_radius.is_some() {
                let this_card_padding: f32 = match &node.kind {
                    ViewKind::CardStyled {
                        padding: Some(padding),
                        ..
                    } => *padding as f32,
                    _ => theme.panel_padding_x as f32,
                };
                concentric_context = Some((effective_radius, this_card_padding));
            }
            // Paint the hover cue between the surface and children so
            // it cannot tint text, icons, or other card content.
            let (
                hover_color_override,
                hover_border_color_override,
                hover_strength,
                mut background,
                mut border_color,
                radius,
                border_enabled,
                mut border_width,
                hover_elevation,
            ) = match &node.kind {
                ViewKind::CardStyled {
                    hover_color,
                    hover_border_color,
                    hover_elevation,
                    hover_strength,
                    background_color,
                    border_color,
                    border,
                    border_width,
                    ..
                } => (
                    card_hover_color(hover_color.as_deref()),
                    card_hover_color(hover_border_color.as_deref()),
                    // Kagari-style quiet default (see the pinned
                    // constant): a plain `View::Card` is a static
                    // container, so focusing a child cannot flood the
                    // whole panel with the selection color.
                    hover_strength
                        .unwrap_or(super::DEFAULT_CARD_HOVER_STRENGTH)
                        .clamp(0.0, 1.0),
                    card_hover_color(background_color.as_deref()).unwrap_or(theme.surface),
                    card_hover_color(border_color.as_deref()).unwrap_or(theme.surface_border),
                    effective_radius as f64,
                    border.unwrap_or(true),
                    border_width.unwrap_or(1.0).clamp(0.0, 32.0),
                    hover_elevation.unwrap_or(3.0).clamp(0.0, 64.0),
                ),
                _ => (
                    None,
                    None,
                    1.0,
                    theme.surface,
                    theme.surface_border,
                    effective_radius as f64,
                    true,
                    1.0,
                    3.0,
                ),
            };
            let background_gradient = match &node.kind {
                ViewKind::CardStyled {
                    background_color: Some(value),
                    ..
                } => crate::view::parse_background_gradient_css(value),
                _ => None,
            };
            if let Some(gradient) = &background_gradient {
                let first_color = match gradient {
                    crate::view::BackgroundGradient::Linear { stops, .. }
                    | crate::view::BackgroundGradient::Radial { stops } => {
                        stops.first().map(|stop| stop.color.as_str())
                    }
                };
                if let Some(color) = card_hover_color(first_color) {
                    background = color;
                }
            }
            if let Some(crate::design_tokens::PropertyValue::Color(color)) = self
                .sample_property_transition(
                    &node.identity,
                    crate::design_tokens::TransitionProperty::FillColor,
                )
            {
                background = color.to_peniko();
            }
            if let Some(crate::design_tokens::PropertyValue::Color(color)) = self
                .sample_property_transition(
                    &node.identity,
                    crate::design_tokens::TransitionProperty::BorderColor,
                )
            {
                border_color = color.to_peniko();
            }
            if let Some(crate::design_tokens::PropertyValue::Number(width)) = self
                .sample_property_transition(
                    &node.identity,
                    crate::design_tokens::TransitionProperty::BorderWidth,
                )
            {
                border_width = (width as f32).clamp(0.0, 32.0);
            }
            // Cards are layout containers, not tab stops. Reflect focus
            // from an interactive descendant on the containing surface —
            // but a static surface (strength and elevation both zero,
            // matching the `.ame` `Surface` default) stays quiet and
            // avoids recording CardBounds metadata so repaint boundaries
            // can replay its cached scene (#719).
            let static_surface = hover_strength <= 0.0 && hover_elevation <= 0.0;
            if !static_surface && !self.preserve_interaction_metadata {
                self.card_bounds.push(CardBounds {
                    id: node.id,
                    identity: node.identity.clone(),
                    radius: effective_radius,
                    hover_duration_ms: match &node.kind {
                        ViewKind::CardStyled {
                            hover_duration_ms, ..
                        } => hover_duration_ms.unwrap_or(140),
                        _ => 140,
                    },
                    hover_easing: match &node.kind {
                        ViewKind::CardStyled { hover_easing, .. } => {
                            hover_easing.unwrap_or(crate::view::Easing::EaseOut)
                        }
                        _ => crate::view::Easing::EaseOut,
                    },
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    clips: self.active_clips.clone(),
                    paint_transform: self.paint_transform,
                });
            }
            // Apply one multiplier to all three hover cues so a softer
            // setting does not leave a disproportionately strong rim.
            let hover_alpha = if static_surface {
                0.0
            } else {
                self.sample_card_hover(&node.identity) * hover_strength
            };
            let focused_within = !static_surface
                && [
                    self.focused_text_field.as_ref(),
                    self.focused_button.as_ref(),
                    self.focused_slider.as_ref(),
                    self.focused_split_pane.as_ref(),
                    self.focused_drag_source.as_ref(),
                    self.focused_pagination.as_ref(),
                ]
                .into_iter()
                .flatten()
                .any(|focused| {
                    focused.segments.len() > node.identity.segments.len()
                        && focused.segments.starts_with(&node.identity.segments)
                });
            let feedback_alpha = if focused_within { 1.0 } else { hover_alpha };
            // Surface overrides only the base paint; Card and Surface share layout and hover behavior.
            let border_enabled = border_enabled && border_width > 0.0;
            let inset: f32 = if border_enabled { border_width } else { 0.0 };
            // REQ-441 + default squircle: a smoothing factor of 0
            // reproduces the circular corner exactly (same kappa cubic
            // vello uses for a RoundedRect); larger values interpolate
            // the corner toward a G2-continuous superellipse-like shape.
            // A plain `View::Card` now defaults to a subtle smoothing so
            // its corners are gently continuous; an explicit
            // `CardStyled.corner_smoothing` always overrides it.
            // The generated BezPath feeds every fill/stroke of this
            // surface so the border, fill, hover glow and focus ring
            // stay aligned.
            let corner_smoothing: f32 = match &node.kind {
                ViewKind::CardStyled {
                    corner_smoothing, ..
                } => corner_smoothing.unwrap_or(0.0),
                ViewKind::Card => DEFAULT_CARD_CORNER_SMOOTHING,
                _ => 0.0,
            };
            let corner_radii: Option<[f64; 4]> = match &node.kind {
                ViewKind::CardStyled {
                    corner_radii: Some(radii),
                    ..
                } => Some([
                    f64::from(radii[0]),
                    f64::from(radii[1]),
                    f64::from(radii[2]),
                    f64::from(radii[3]),
                ]),
                _ => None,
            };
            let (border_shape, card) = if let Some(radii) = corner_radii {
                let inset_f64 = f64::from(inset);
                (
                    super::squircle::rounded_rect_path_radii(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        radii,
                        corner_smoothing,
                    ),
                    super::squircle::rounded_rect_path_radii(
                        f64::from(x) + inset_f64,
                        f64::from(y) + inset_f64,
                        f64::from(x + bounds.size.width) - inset_f64,
                        f64::from(y + bounds.size.height) - inset_f64,
                        [
                            (radii[0] - inset_f64).max(0.0),
                            (radii[1] - inset_f64).max(0.0),
                            (radii[2] - inset_f64).max(0.0),
                            (radii[3] - inset_f64).max(0.0),
                        ],
                        corner_smoothing,
                    ),
                )
            } else {
                (
                    super::squircle::smooth_rounded_rect_path(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        radius,
                        corner_smoothing,
                    ),
                    super::squircle::smooth_rounded_rect_path(
                        f64::from(x + inset),
                        f64::from(y + inset),
                        f64::from(x + bounds.size.width - inset),
                        f64::from(y + bounds.size.height - inset),
                        (radius - f64::from(inset)).max(0.0),
                        corner_smoothing,
                    ),
                )
            };
            card_clip_shape = Some(card.clone());
            // REQ-449: shadow effects are an optional Rust view option
            // on CardStyled; absent means the original paint path.
            let shadows = match &node.kind {
                ViewKind::CardStyled { shadows, .. } => shadows.as_ref(),
                _ => None,
            };
            // The key/ambient layers go behind the surface so only
            // their blurred halo is visible outside the border.
            let default_card_shadow = if shadows.is_none() && matches!(&node.kind, ViewKind::Card) {
                let bg = theme.background.to_rgba8();
                let dark_mode = bg.r < 64 && bg.g < 64 && bg.b < 64;
                Some(crate::view::SoftShadowSpec::new(
                    [0.0, 2.0],
                    10.0,
                    if dark_mode { 52 } else { 14 },
                    20.0,
                    if dark_mode { 26 } else { 8 },
                ))
            } else {
                None
            };
            if let Some(soft) = shadows
                .and_then(|e| e.soft.as_ref())
                .or(default_card_shadow.as_ref())
            {
                shadow_paint::paint_soft_shadow(
                    scene,
                    soft,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    radius as f32,
                );
            }
            if border_enabled {
                // Fill ONLY the rim. Painting the whole border_shape
                // first would leave an opaque plate under the inset
                // background, so a translucent `#RRGGBBAA` fill would
                // blend against that plate instead of the real scene
                // behind the card — the panel would look opaque even
                // though its alpha reached `scene.fill`. Concatenating
                // the two closed paths and filling EvenOdd cancels the
                // interior (winding 2) and paints only the 1px frame
                // (winding 1), pixel-identical to the old fill+inset
                // for opaque cards but transparent in the middle.
                let mut rim = border_shape.clone();
                rim.extend(card.elements().iter().copied());
                scene.fill(Fill::EvenOdd, Affine::IDENTITY, border_color, None, &rim);
            }
            if let Some(gradient) = &background_gradient {
                let paint_gradient = |stops: &[crate::view::GradientStop]| {
                    stops
                        .iter()
                        .map(|stop| {
                            let color = card_hover_color(Some(&stop.color))
                                .unwrap_or_else(|| Color::from_rgba8(0, 0, 0, 255));
                            ((stop.position.clamp(0.0, 100.0) / 100.0) as f32, color)
                        })
                        .collect::<Vec<(f32, Color)>>()
                };
                match gradient {
                    crate::view::BackgroundGradient::Linear {
                        angle_degrees,
                        stops,
                    } => {
                        let radians = f64::from(*angle_degrees).to_radians();
                        let (dir_x, dir_y) = (radians.sin(), -radians.cos());
                        let cx = f64::from(x) + f64::from(bounds.size.width) * 0.5;
                        let cy = f64::from(y) + f64::from(bounds.size.height) * 0.5;
                        let half = (f64::from(bounds.size.width) * dir_x.abs()
                            + f64::from(bounds.size.height) * dir_y.abs())
                            * 0.5;
                        let gradient = vello::peniko::Gradient::new_linear(
                            (cx - dir_x * half, cy - dir_y * half),
                            (cx + dir_x * half, cy + dir_y * half),
                        )
                        .with_stops(paint_gradient(stops).as_slice());
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &card);
                    }
                    crate::view::BackgroundGradient::Radial { stops } => {
                        let cx = f64::from(x) + f64::from(bounds.size.width) * 0.5;
                        let cy = f64::from(y) + f64::from(bounds.size.height) * 0.5;
                        let radius = bounds.size.width.max(bounds.size.height) * 0.5;
                        let gradient = vello::peniko::Gradient::new_radial((cx, cy), radius)
                            .with_stops(paint_gradient(stops).as_slice());
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &card);
                    }
                }
            } else {
                scene.fill(Fill::NonZero, Affine::IDENTITY, background, None, &card);
            }
            // Pointer-following radial specular highlight on translucent frosted/glass
            // CardStyled surfaces (such as `View::frosted`), matching the
            // backdrop/glass specular treatment while staying quiet on opaque cards.
            let bg_alpha = background.to_rgba8().a;
            if matches!(&node.kind, ViewKind::CardStyled { .. })
                && bg_alpha > 0
                && bg_alpha < 255
                && !self.high_contrast
                && self.quality_tier().allows_specular()
                && let Some((pointer_x, pointer_y)) = self.pointer_position
            {
                let (local_px, local_py) =
                    paint_local_point(self.paint_transform, pointer_x, pointer_y);
                let px = local_px as f32;
                let py = local_py as f32;
                if px >= x && py >= y && px <= x + bounds.size.width && py <= y + bounds.size.height
                {
                    let spec_r =
                        (bounds.size.width.max(bounds.size.height) * 0.45).clamp(64.0, 220.0);
                    let spec = vello::peniko::Gradient::new_radial((px, py), spec_r).with_stops([
                        (0.0, Color::from_rgba8(255, 255, 255, 36)),
                        (0.55, Color::from_rgba8(255, 255, 255, 12)),
                        (1.0, Color::from_rgba8(255, 255, 255, 0)),
                    ]);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, &spec, None, &card);
                }
            }
            // REQ-449: the inset shadow darkens pixels just inside the
            // border. It is painted before children so content stays
            // untouched, and the luminance falloff is observable in
            // the border band of the rendered frame.
            if let Some(effects) = shadows
                && let Some(inner) = &effects.inner
            {
                shadow_paint::paint_inner_shadow(
                    scene,
                    inner,
                    [x, y, bounds.size.width, bounds.size.height],
                    radius as f32,
                    corner_smoothing,
                );
            }
            if feedback_alpha > 0.0 && hover_elevation > 0.0 {
                // Keep the old 3px shadow as the omitted-value default;
                // scale offset, opacity, and blur together for explicit elevations.
                let shadow_offset = f64::from(hover_elevation * 0.5);
                let shadow_alpha =
                    (36.0 * (hover_elevation / 3.0).min(2.0) * feedback_alpha).round() as u8;
                let shadow = Rect::new(
                    f64::from(x),
                    f64::from(y) + shadow_offset,
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height) + shadow_offset,
                );
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    shadow,
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                    theme.panel_radius,
                    f64::from(hover_elevation),
                );
                let selection = if focused_within {
                    theme.focus_ring
                } else {
                    hover_color_override.unwrap_or(theme.selection)
                }
                .to_rgba8();
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(
                        selection.r,
                        selection.g,
                        selection.b,
                        (f32::from(selection.a) * feedback_alpha * 0.35).round() as u8,
                    ),
                    None,
                    &card,
                );
                let outline = if focused_within {
                    theme.focus_ring
                } else {
                    hover_border_color_override.unwrap_or(theme.accent)
                }
                .to_rgba8();
                scene.stroke(
                    &vello::kurbo::Stroke::new(if focused_within { 2.0 } else { 1.25 }),
                    Affine::IDENTITY,
                    Color::from_rgba8(
                        outline.r,
                        outline.g,
                        outline.b,
                        (f32::from(outline.a)
                            * if focused_within { 1.0 } else { 150.0 / 255.0 }
                            * feedback_alpha)
                            .round() as u8,
                    ),
                    None,
                    &border_shape,
                );
            }
        }
        (concentric_context, card_clip_shape)
    }
}

#[cfg(test)]
mod frosted_specular_tests {
    use super::*;
    use crate::frosted_panel::{FrostedSpec, FrostedTheme};
    use crate::state::StateContext;
    use crate::view::View;

    #[test]
    fn frosted_surface_adds_radial_specular_when_pointer_inside() {
        let view = View::frosted(
            FrostedSpec::default(),
            FrostedTheme::Dark,
            View::Text("Launcher".to_string()),
        )
        .frame(Some(320), Some(180));
        let built = view.build().expect("valid frosted tree");
        let viewport = Viewport {
            width: 400,
            height: 300,
        };
        let theme = Theme::dark();

        let mut without_pointer = WidgetRenderer::new();
        let mut scene_idle = Scene::new();
        let mut state_idle = StateContext::default().view_state_store();
        without_pointer
            .draw(
                &mut scene_idle,
                &built.tree,
                viewport,
                &mut state_idle,
                &theme,
                1.0,
            )
            .expect("idle draw");

        let mut with_pointer = WidgetRenderer::new();
        with_pointer.pointer_position = Some((80.0, 60.0));
        let mut scene_hover = Scene::new();
        let mut state_hover = StateContext::default().view_state_store();
        with_pointer
            .draw(
                &mut scene_hover,
                &built.tree,
                viewport,
                &mut state_hover,
                &theme,
                1.0,
            )
            .expect("hover draw");

        assert!(
            scene_hover.encoding().n_paths > scene_idle.encoding().n_paths,
            "pointer inside frosted surface should emit radial specular fill"
        );

        let mut high_contrast = WidgetRenderer::new();
        high_contrast.set_high_contrast(true);
        high_contrast.pointer_position = Some((80.0, 60.0));
        let mut scene_hc = Scene::new();
        let mut state_hc = StateContext::default().view_state_store();
        high_contrast
            .draw(
                &mut scene_hc,
                &built.tree,
                viewport,
                &mut state_hc,
                &theme,
                1.0,
            )
            .expect("high contrast draw");
        assert_eq!(
            scene_hc.encoding().n_paths,
            scene_idle.encoding().n_paths,
            "high contrast mode must suppress radial specular highlight"
        );
    }
}
