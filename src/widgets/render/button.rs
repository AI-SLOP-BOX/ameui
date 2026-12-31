use super::*;
use crate::layout::LayoutBox;

pub(super) struct ButtonPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) layout: &'a LayoutTree,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
    pub(super) assets: &'a AssetStore,
    pub(super) state_context: &'a StateContext,
    pub(super) canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    pub(super) fn paint_button(&mut self, args: ButtonPaintArgs<'_>) -> Result<bool, String> {
        let ButtonPaintArgs {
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
            ViewKind::Button {
                label,
                icon_name,
                tone,
                size,
                tooltip,
                disabled,
                selection_group,
                selection_key,
                action_id,
                action_value,
                selected,
                swatch_color,
                loading,
                press_scale,
                custom_radius,
                custom_padding,
                custom_background,
                custom_border,
                custom_text_color,
                ..
            } => {
                let is_icon_only = icon_name.is_some()
                    && (label.is_empty() || icon_name.as_deref() == Some(label.as_str()))
                    && node.children.is_empty();
                let (font_size, base_radius) = match size {
                    ButtonSize::Small => (theme.body_font_size * 0.75, theme.control_radius),
                    ButtonSize::Regular => (theme.body_font_size * 0.875, theme.control_radius),
                    ButtonSize::Large => (theme.body_font_size, theme.control_radius),
                };
                let mut corner_radius = if let Some(radius) = custom_radius {
                    f64::from(*radius)
                } else if is_icon_only {
                    f64::from(bounds.size.width.min(bounds.size.height) * 0.5)
                } else {
                    base_radius
                };
                if let Some(crate::design_tokens::PropertyValue::Radius(radius)) = self
                    .sample_property_transition(
                        &node.identity,
                        crate::design_tokens::TransitionProperty::Radius,
                    )
                {
                    corner_radius = f64::from(radius.top_left.max(0.0));
                }
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    corner_radius,
                );
                let locked = *disabled || *loading;
                let theme_mode =
                    crate::widgets::interaction_polish::interactive_theme_mode_for(theme);
                let pressed_tokens = crate::widgets::interaction_polish::interactive_state_tokens(
                    crate::widgets::interaction_polish::InteractiveSurfaceKind::Button,
                    crate::widgets::interaction_polish::InteractiveStateKind::Pressed,
                    theme_mode,
                );
                let focused_tokens = crate::widgets::interaction_polish::interactive_state_tokens(
                    crate::widgets::interaction_polish::InteractiveSurfaceKind::Button,
                    crate::widgets::interaction_polish::InteractiveStateKind::Focused,
                    theme_mode,
                );
                let now = self.animation_now();
                let entry = self
                    .button_state_motions
                    .entry(node.identity.clone())
                    .or_insert_with(|| {
                        (
                            crate::widgets::control_motion::ButtonStateMotion::new(),
                            now,
                        )
                    });
                entry.0.set_interaction(
                    !locked && hovered.get(),
                    !locked && pressed.get(),
                    self.reduced_motion,
                );
                let mut remaining = now
                    .saturating_duration_since(entry.1)
                    .as_secs_f32()
                    .min(1.0);
                entry.1 = now;
                let mut animating = !entry.0.is_settled();
                while remaining > 0.0 {
                    let step = remaining.min(1.0 / 60.0);
                    animating = entry.0.advance(step);
                    remaining -= step;
                    if !animating {
                        break;
                    }
                }
                let hover_t = entry.0.hover_factor();
                let press_t = entry.0.press_factor();
                if animating && !entry.0.is_settled() {
                    self.active_time_animations.set(true);
                }
                // REQ-430: the pure press-scale math drives a presentation-only
                // transform of the button body; hit bounds stay at full size.
                let effective_press_scale = press_scale.unwrap_or(pressed_tokens.scale);
                let body_transform =
                    press_transform_progress(Some(effective_press_scale), press_t, x, y, bounds);
                let focused = !locked && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    if swatch_color.is_some() {
                        let ring = vello::kurbo::Circle::new(
                            (
                                f64::from(x + bounds.size.width * 0.5),
                                f64::from(y + bounds.size.height * 0.5),
                            ),
                            f64::from(bounds.size.width * 0.5 + 3.0),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if self.high_contrast {
                                3.5
                            } else {
                                f64::from(focused_tokens.focus_ring_width_px)
                            }),
                            Affine::IDENTITY,
                            theme.focus_ring,
                            None,
                            &ring,
                        );
                    } else {
                        let ring = RoundedRect::new(
                            f64::from(x - 3.0),
                            f64::from(y - 3.0),
                            f64::from(x + bounds.size.width + 3.0),
                            f64::from(y + bounds.size.height + 3.0),
                            corner_radius + 2.0,
                        );
                        let fc = theme.focus_ring.to_rgba8();
                        scene.stroke(
                            &vello::kurbo::Stroke::new(3.0),
                            Affine::IDENTITY,
                            Color::from_rgba8(fc.r, fc.g, fc.b, 80),
                            None,
                            &ring,
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(1.5),
                            Affine::IDENTITY,
                            theme.focus_ring,
                            None,
                            &rect,
                        );
                    }
                }
                let mut fill = if *disabled {
                    theme.disabled_button
                } else {
                    let (idle_fill, hover_fill, pressed_fill) = if selection_group.is_some() {
                        if *selected {
                            (theme.accent, theme.accent_hover, theme.accent_pressed)
                        } else {
                            (
                                theme.secondary_button,
                                theme.secondary_button_hover,
                                theme.secondary_button_pressed,
                            )
                        }
                    } else {
                        match tone {
                            ButtonTone::Primary => {
                                (theme.accent, theme.accent_hover, theme.accent_pressed)
                            }
                            ButtonTone::Secondary => (
                                theme.secondary_button,
                                theme.secondary_button_hover,
                                theme.secondary_button_pressed,
                            ),
                            ButtonTone::Destructive => (
                                theme.destructive_button,
                                theme.destructive_button_hover,
                                theme.destructive_button_pressed,
                            ),
                            ButtonTone::Ghost | ButtonTone::Overlay => {
                                let t = theme.text.to_rgba8();
                                (
                                    vello::peniko::Color::from_rgba8(t.r, t.g, t.b, 0),
                                    vello::peniko::Color::from_rgba8(t.r, t.g, t.b, 20),
                                    vello::peniko::Color::from_rgba8(t.r, t.g, t.b, 36),
                                )
                            }
                        }
                    };
                    let hovered_mix = super::color::lerp_color(idle_fill, hover_fill, hover_t);
                    super::color::lerp_color(hovered_mix, pressed_fill, press_t)
                };
                if let Some(color) = custom_background.as_deref() {
                    if let Some([r, g, b]) = crate::view::hex_to_rgb(color) {
                        fill = Color::from_rgba8(r, g, b, 255);
                    }
                }
                if let Some(crate::design_tokens::PropertyValue::Color(color)) = self
                    .sample_property_transition(
                        &node.identity,
                        crate::design_tokens::TransitionProperty::FillColor,
                    )
                {
                    fill = color.to_peniko();
                }
                let rating_preview = !self.hovered_rating_values.is_empty()
                    && tooltip
                        .as_deref()
                        .and_then(parse_rating_tooltip)
                        .and_then(|(rating, _)| {
                            let mut group = node.identity.clone();
                            group.segments.pop();
                            self.hovered_rating_values
                                .get(&group)
                                .map(|hovered| rating <= *hovered)
                        })
                        .unwrap_or(false);
                if rating_preview && !disabled {
                    fill = theme.accent_hover;
                }
                if let Some(swatch_color) = swatch_color.as_deref() {
                    let Some(color) = card_hover_color(Some(swatch_color)) else {
                        return Err("invalid ColorSwatches color in view tree".to_owned());
                    };
                    let center = (
                        f64::from(x + bounds.size.width * 0.5),
                        f64::from(y + bounds.size.height * 0.5),
                    );
                    let dot = vello::kurbo::Circle::new(center, 10.0);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &dot);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.0),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &dot,
                    );
                    if *selected {
                        // Keep selection distinguishable from the swatch hue,
                        // including colors that are already close to the accent.
                        let outer = vello::kurbo::Circle::new(center, 14.0);
                        let inner = vello::kurbo::Circle::new(center, 12.0);
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                            Affine::IDENTITY,
                            theme.surface,
                            None,
                            &outer,
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                            Affine::IDENTITY,
                            theme.accent,
                            None,
                            &inner,
                        );
                    } else if hovered.get() && !disabled {
                        let hover_ring = vello::kurbo::Circle::new(center, 14.0);
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                            Affine::IDENTITY,
                            theme.accent_hover,
                            None,
                            &hover_ring,
                        );
                    }
                } else {
                    let is_primary_like = matches!(tone, ButtonTone::Primary)
                        || (selection_group.is_some() && *selected);
                    if !*disabled && is_primary_like {
                        let btn_shadow =
                            crate::view::SoftShadowSpec::new([0.0, 1.5], 4.0, 22, 8.0, 10);
                        shadow_paint::paint_soft_shadow(
                            scene,
                            &btn_shadow,
                            x,
                            y,
                            bounds.size.width,
                            bounds.size.height,
                            corner_radius as f32,
                        );
                    }
                    scene.fill(Fill::NonZero, body_transform, fill, None, &rect);
                    let bg_rgba = theme.background.to_rgba8();
                    let bg_luma = 0.299 * f64::from(bg_rgba.r)
                        + 0.587 * f64::from(bg_rgba.g)
                        + 0.114 * f64::from(bg_rgba.b);
                    let primary_hairline = if bg_luma > 128.0 {
                        theme.input_border
                    } else {
                        Color::from_rgba8(255, 255, 255, 92)
                    };
                    let border_color = if let Some(color) = custom_border.as_deref() {
                        crate::view::hex_to_rgb(color)
                            .map(|[r, g, b]| Color::from_rgba8(r, g, b, 255))
                    } else if *disabled {
                        Some(theme.surface_border)
                    } else if selection_group.is_some() && *selected {
                        Some(primary_hairline)
                    } else {
                        match tone {
                            ButtonTone::Secondary => Some(theme.input_border),
                            ButtonTone::Destructive => {
                                let d = theme.destructive_text.to_rgba8();
                                Some(Color::from_rgba8(d.r, d.g, d.b, 72))
                            }
                            ButtonTone::Primary => Some(primary_hairline),
                            ButtonTone::Ghost | ButtonTone::Overlay => None,
                        }
                    };

                    if let Some(border) = border_color {
                        scene.stroke(
                            &vello::kurbo::Stroke::new(1.0),
                            body_transform,
                            border,
                            None,
                            &rect,
                        );
                    }
                    // REQ-430: pointer-as-light-source reveal. The falloff
                    // comes from the shared pure glow math; no layout changes.
                    if hover_t > 0.0
                        && !locked
                        && node.children.is_empty()
                        && let Some((pointer_x, pointer_y)) = self.pointer_position
                    {
                        let cx = f64::from(x) + f64::from(bounds.size.width) * 0.5;
                        let cy = f64::from(y) + f64::from(bounds.size.height) * 0.5;
                        let glow_spec = crate::micro_interaction::PointerGlow::new(120.0, 0.16);
                        let (local_px, local_py) =
                            paint_local_point(self.paint_transform, pointer_x, pointer_y);
                        let alpha = glow_spec.intensity_at(
                            crate::micro_interaction::Point::new(local_px as f32, local_py as f32),
                            crate::micro_interaction::Point::new(cx as f32, cy as f32),
                        ) * hover_t;
                        if alpha > 0.0 {
                            let rgba = fill.to_rgba8();
                            let (r, g, b) = (rgba.r, rgba.g, rgba.b);
                            let glow = Color::from_rgba8(
                                r,
                                g,
                                b,
                                (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                            );
                            scene.fill(Fill::NonZero, body_transform, glow, None, &rect);
                        }
                    }
                }
                if !self.preserve_interaction_metadata {
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: locked,
                        tooltip: tooltip.clone(),
                        selection_group: selection_group.clone(),
                        selection_key: selection_key.clone(),
                        action_id: action_id.clone(),
                        action_value: action_value.clone(),
                        tone: *tone,
                        selected: *selected,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if !locked && !self.preserve_interaction_metadata {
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
                let preview_label = if *loading {
                    ""
                } else if rating_preview {
                    "★"
                } else {
                    label
                };
                let has_visible_label = !label.is_empty()
                    && icon_name.as_deref() != Some(label.as_str())
                    && !rating_preview;
                // REQ-419: ellipsize the label to the button's (possibly
                // parent-clamped) width so it never paints over a neighbor.
                let fit_inset = custom_padding.unwrap_or(16.0);
                let fitted_label = self.fit_text_with_overflow(
                    preview_label,
                    (bounds.size.width - fit_inset).max(1.0),
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let preview_label = fitted_label.as_str();
                let (text_width, text_height) = self.measure_text(preview_label, font_size);
                let custom_label_color = custom_text_color.as_deref().and_then(|color| {
                    crate::view::hex_to_rgb(color).map(|[r, g, b]| Color::from_rgba8(r, g, b, 255))
                });
                let label_color = if let Some(color) = custom_label_color {
                    color
                } else if *loading || *disabled {
                    theme.disabled_text
                } else {
                    match tone {
                        ButtonTone::Primary => theme.accent_text,
                        ButtonTone::Secondary => theme.secondary_button_text,
                        ButtonTone::Destructive => theme.destructive_text,
                        ButtonTone::Ghost | ButtonTone::Overlay => theme.text,
                    }
                };
                if *loading {
                    self.active_time_animations.set(true);
                    // Indeterminate spinner rotating with time; the measured
                    // size (and therefore layout) is unchanged. Interaction
                    // already locks because ButtonBounds reports disabled.
                    static LOADING_EPOCH: std::sync::OnceLock<crate::wasm_time::Instant> =
                        std::sync::OnceLock::new();
                    let epoch = LOADING_EPOCH.get_or_init(crate::wasm_time::Instant::now);
                    let elapsed = crate::wasm_time::Instant::now()
                        .saturating_duration_since(*epoch)
                        .as_secs_f32();
                    let center = (
                        f64::from(x + bounds.size.width * 0.5),
                        f64::from(y + bounds.size.height * 0.5),
                    );
                    let radius = f64::from((bounds.size.height * 0.21).clamp(7.0, 13.0));
                    let circle = vello::kurbo::Circle::new(center, radius);
                    let circumference = std::f64::consts::TAU * radius;
                    let stroke = vello::kurbo::Stroke::new(2.5).with_dashes(
                        f64::from(elapsed * 60.0),
                        [circumference * 0.22, circumference * 0.78],
                    );
                    scene.stroke(
                        &stroke,
                        Affine::IDENTITY,
                        theme.disabled_text,
                        None,
                        &circle,
                    );
                }
                if node.children.is_empty() && swatch_color.is_none() && !*loading {
                    if let Some(icon_name) = icon_name.as_deref().filter(|_| !rating_preview) {
                        // Icon-only buttons use the glyph as the whole content;
                        // icon+label buttons center both as one row.
                        let button_width = bounds.size.width;
                        let logical_icon_size = (bounds.size.height * 0.58)
                            .clamp(15.0, 24.0)
                            .min(bounds.size.width.max(0.0))
                            .min(bounds.size.height.max(0.0));
                        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                            self.scale_factor
                        } else {
                            1.0
                        };
                        let icon_pixel_size = ((logical_icon_size * scale).ceil() as u32).max(1);
                        let icon_rendered = crate::icons::svg_tinted(
                            icon_name,
                            icon_pixel_size,
                            label_color.to_rgba8().to_u8_array(),
                        )
                        .and_then(|source| {
                            self.svg_rasterizer
                                .render_vector_or_raster(
                                    &source,
                                    logical_icon_size,
                                    logical_icon_size,
                                    scale,
                                    crate::view::ImageFit::Contain,
                                    None,
                                    None,
                                )
                                .ok()
                        });
                        let gap = 8.0;
                        let content_width = logical_icon_size
                            + if has_visible_label {
                                gap + text_width
                            } else {
                                0.0
                            };
                        let content_x = x + (button_width - content_width) * 0.5;
                        let needs_clip = bounds.size.width > 0.0
                            && bounds.size.height > 0.0
                            && (content_width > bounds.size.width
                                || logical_icon_size > bounds.size.width
                                || text_width > bounds.size.width);
                        if needs_clip {
                            scene.push_clip_layer(Fill::NonZero, body_transform, &rect);
                        }
                        let ix = f64::from(content_x);
                        let iy = f64::from(y + (bounds.size.height - logical_icon_size) * 0.5);
                        match icon_rendered {
                            Some(crate::svg::SvgVectorOrRaster::Vector(vscene)) => {
                                scene.append(
                                    &vscene,
                                    Some(body_transform * Affine::translate((ix, iy))),
                                );
                            }
                            Some(crate::svg::SvgVectorOrRaster::Raster(image)) => {
                                let logical = f64::from(logical_icon_size);
                                let transform = body_transform
                                    * Affine::translate((ix, iy))
                                    * Affine::scale_non_uniform(
                                        logical / f64::from(image.width),
                                        logical / f64::from(image.height),
                                    );
                                scene.draw_image(
                                    &ImageBrush::new(image)
                                        .with_quality(vello::peniko::ImageQuality::Medium),
                                    transform,
                                );
                            }
                            None => {}
                        }
                        if has_visible_label {
                            self.set_text_ink_centering(true);
                            self.draw_text(
                                scene,
                                preview_label,
                                content_x + logical_icon_size + gap,
                                y + (bounds.size.height - text_height) / 2.0,
                                text_width + 2.0,
                                text_height + 2.0,
                                font_size,
                                label_color,
                                Wrap::None,
                            );
                            self.set_text_ink_centering(false);
                        }
                        if needs_clip {
                            scene.pop_layer();
                        }
                    } else {
                        self.set_text_ink_centering(true);
                        self.draw_text(
                            scene,
                            preview_label,
                            x + (bounds.size.width - text_width) / 2.0,
                            y + (bounds.size.height - text_height) / 2.0,
                            text_width + 2.0,
                            text_height + 2.0,
                            font_size,
                            label_color,
                            Wrap::None,
                        );
                        self.set_text_ink_centering(false);
                    }
                } else {
                    // The button owns the background and hit target; the child
                    // view supplies only the visual content inside its padding.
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
                // Shared bubble painter: Button and generic `.tooltip()` nodes
                // must render identically (colour, rounding, placement).
                if let Some(tooltip_text) = tooltip
                    && self.machines.hover.shown_target() == Some(&node.identity)
                {
                    crate::widgets::tooltip::paint_tooltip_bubble(
                        self,
                        scene,
                        theme,
                        tooltip_text,
                        [x, y, bounds.size.width, bounds.size.height],
                    );
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
mod button_tooltip_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn button_tooltip_still_paints_after_sharing_the_bubble_helper() {
        let tree = View::Button(crate::view::ButtonView::new("Target").tooltip("Button hint"))
            .build()
            .expect("button tree builds")
            .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let viewport = crate::app::Viewport {
            width: 480,
            height: 200,
        };
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("frame draws");
        let identity = renderer
            .button_bounds
            .iter()
            .find(|bounds| bounds.tooltip.as_deref() == Some("Button hint"))
            .expect("button tooltip bound")
            .identity
            .clone();
        assert_eq!(
            renderer.painted_tooltip_rect(),
            None,
            "not shown before hover"
        );
        renderer.machines.hover = crate::hover_machine::HoverMachine::Shown { target: identity };
        renderer.invalidate_paint_cache();
        let mut scene = Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("hovered frame draws");
        let rect = renderer
            .painted_tooltip_rect()
            .expect("bubble rect retained");
        assert!(rect[0] >= 4.0 && rect[1] >= 4.0 && rect[2] <= 476.0 && rect[3] <= 196.0);
        assert!(
            !scene.encoding().draw_tags.is_empty(),
            "button bubble emitted real paint ops"
        );
    }
}

/// Presentation-only transform for a pressed button body. The scale is taken
/// from the pure `micro_interaction::press_scale` helper; the rest state is
/// always an identity transform.
#[cfg(test)]
pub(crate) fn press_transform(
    min_scale: Option<f32>,
    is_pressed: bool,
    x: f32,
    y: f32,
    bounds: &crate::layout::LayoutBox,
) -> vello::kurbo::Affine {
    press_transform_progress(min_scale, if is_pressed { 1.0 } else { 0.0 }, x, y, bounds)
}

pub(crate) fn press_transform_progress(
    min_scale: Option<f32>,
    progress: f32,
    x: f32,
    y: f32,
    bounds: &crate::layout::LayoutBox,
) -> vello::kurbo::Affine {
    use vello::kurbo::Affine;
    let Some(min_scale) = min_scale else {
        return Affine::IDENTITY;
    };
    let state = if progress <= 0.0 {
        crate::micro_interaction::PressState::idle()
    } else {
        crate::micro_interaction::PressState::pressing(progress)
    };
    let scale = crate::micro_interaction::press_transform_scale(
        state,
        &crate::micro_interaction::PressScale::new(min_scale),
    );
    if (scale - 1.0).abs() < 1e-6 {
        return Affine::IDENTITY;
    }
    let cx = f64::from(x + bounds.size.width * 0.5);
    let cy = f64::from(y + bounds.size.height * 0.5);
    Affine::translate((cx, cy)) * Affine::scale(f64::from(scale)) * Affine::translate((-cx, -cy))
}

#[cfg(test)]
mod press_scale_tests {
    use super::*;

    #[test]
    fn pressed_button_uses_the_configured_scale_about_its_centre() {
        let bounds = crate::layout::LayoutBox {
            location: taffy::Point { x: 0.0, y: 0.0 },
            size: taffy::Size {
                width: 100.0,
                height: 40.0,
            },
        };
        let pressed = press_transform(Some(0.97), true, 0.0, 0.0, &bounds);
        let rest = press_transform(Some(0.97), false, 0.0, 0.0, &bounds);
        assert_eq!(rest, vello::kurbo::Affine::IDENTITY);
        assert!(
            (pressed * vello::kurbo::Point::new(50.0, 20.0) - vello::kurbo::Point::new(50.0, 20.0))
                .length()
                < 1e-6
        );
        let scaled = pressed * vello::kurbo::Point::new(100.0, 20.0);
        assert!((scaled.y - 20.0).abs() < 1e-6);
        assert!(scaled.x < 100.0, "pressed body shrinks: {scaled:?}");
    }

    #[test]
    fn no_config_or_non_finite_scale_is_a_noop() {
        let bounds = crate::layout::LayoutBox {
            location: taffy::Point { x: 0.0, y: 0.0 },
            size: taffy::Size {
                width: 100.0,
                height: 40.0,
            },
        };
        assert_eq!(
            press_transform(None, true, 0.0, 0.0, &bounds),
            vello::kurbo::Affine::IDENTITY
        );
        assert_eq!(
            press_transform(Some(f32::NAN), true, 0.0, 0.0, &bounds),
            vello::kurbo::Affine::IDENTITY
        );
    }

    #[test]
    fn squished_icon_button_clips_content_to_layout_bounds() {
        use crate::view::View;
        let tree = View::HStack(vec![
            View::Button(crate::view::ButtonView::new("").icon("link")),
            View::Button(crate::view::ButtonView::new("Browse")),
        ])
        .frame(Some(56), None)
        .build()
        .expect("squished row builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 200,
                    height: 48,
                },
                &mut states,
                &Theme::dark(),
                2.0,
            )
            .expect("squished icon button paints without error");
        assert_eq!(renderer.button_bounds.len(), 2);
        assert!(renderer.button_bounds[0].width < 42.0);
    }
}
