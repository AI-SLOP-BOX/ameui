use super::*;
use crate::layout::LayoutBox;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_button(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        bounds: &LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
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
                ..
            } => {
                let (font_size, corner_radius) = match size {
                    ButtonSize::Small => (theme.body_font_size * 0.75, theme.control_radius),
                    ButtonSize::Regular => (theme.body_font_size * 0.875, theme.control_radius),
                    ButtonSize::Large => (theme.body_font_size, theme.control_radius),
                };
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
                            &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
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
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.focus_ring,
                            None,
                            &ring,
                        );
                    }
                }
                let mut fill = if *disabled {
                    theme.disabled_button
                } else if pressed.get() {
                    match tone {
                        ButtonTone::Primary => theme.accent_pressed,
                        ButtonTone::Secondary => theme.secondary_button_pressed,
                        ButtonTone::Destructive => theme.destructive_button_pressed,
                        ButtonTone::Ghost | ButtonTone::Overlay => {
                            vello::peniko::Color::from_rgba8(0, 0, 0, 112)
                        }
                    }
                } else {
                    if selection_group.is_some() {
                        match (*selected, hovered.get()) {
                            (true, false) => theme.accent,
                            (true, true) => theme.accent_hover,
                            (false, false) => theme.secondary_button,
                            (false, true) => theme.secondary_button_hover,
                        }
                    } else {
                        match (tone, hovered.get()) {
                            (ButtonTone::Primary, false) => theme.accent,
                            (ButtonTone::Primary, true) => theme.accent_hover,
                            (ButtonTone::Secondary, false) => theme.secondary_button,
                            (ButtonTone::Secondary, true) => theme.secondary_button_hover,
                            (ButtonTone::Destructive, false) => theme.destructive_button,
                            (ButtonTone::Destructive, true) => theme.destructive_button_hover,
                            (ButtonTone::Ghost, false) | (ButtonTone::Overlay, false) => {
                                vello::peniko::Color::from_rgba8(0, 0, 0, 0)
                            }
                            (ButtonTone::Ghost, true) | (ButtonTone::Overlay, true) => {
                                vello::peniko::Color::from_rgba8(0, 0, 0, 76)
                            }
                        }
                    }
                };
                let rating_preview = tooltip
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
                    scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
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
                let fitted_label = self.fit_text_with_overflow(
                    preview_label,
                    (bounds.size.width - 16.0).max(1.0),
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let preview_label = fitted_label.as_str();
                let (text_width, text_height) = self.measure_text(preview_label, font_size);
                let label_color = if *loading {
                    theme.disabled_text
                } else if *disabled {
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
                        &[circumference * 0.22, circumference * 0.78],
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
                        let icon_size = ((bounds.size.height * 0.58).clamp(15.0, 24.0)
                            * self.scale_factor)
                            .ceil() as u32;
                        let icon_image = crate::icons::svg_tinted(
                            icon_name,
                            icon_size.max(1),
                            label_color.to_rgba8().to_u8_array(),
                        )
                        .and_then(|source| {
                            self.svg_rasterizer
                                .rasterize(
                                    &source,
                                    icon_size.max(1),
                                    icon_size.max(1),
                                    crate::view::ImageFit::Contain,
                                )
                                .ok()
                        });
                        let gap = 8.0;
                        let content_width = icon_size as f32
                            + if has_visible_label {
                                gap + text_width
                            } else {
                                0.0
                            };
                        let content_x = x + (button_width - content_width) * 0.5;
                        if let Some(image) = icon_image {
                            let transform = Affine::translate((
                                f64::from(content_x),
                                f64::from(y + (bounds.size.height - icon_size as f32) * 0.5),
                            )) * Affine::scale(1.0 / f64::from(self.scale_factor));
                            scene.draw_image(&ImageBrush::new(image), transform);
                        }
                        if has_visible_label {
                            self.draw_text(
                                scene,
                                preview_label,
                                content_x + icon_size as f32 + gap,
                                y + (bounds.size.height - text_height) / 2.0,
                                text_width + 2.0,
                                text_height + 2.0,
                                font_size,
                                label_color,
                                Wrap::None,
                            );
                        }
                    } else {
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
                if tooltip.is_some()
                    && self.machines.hover.shown_target() == Some(&node.identity)
                    && let Some(tooltip_text) = tooltip
                {
                    let font_size = theme.caption_font_size;
                    let (text_width, _) = self.measure_text(tooltip_text, font_size);
                    let bubble_width = (text_width + 20.0).clamp(96.0, 320.0);
                    let viewport = self.last_painted_viewport.unwrap_or(crate::app::Viewport {
                        width: u32::MAX,
                        height: u32::MAX,
                    });
                    // Wrapping is determined by the clamped bubble width, so
                    // measure the content at that same width before sizing the
                    // bubble; the intrinsic one-line height clips long hints.
                    let (_, wrapped_text_height) = self.measure_text_wrapped(
                        tooltip_text,
                        font_size,
                        (bubble_width - 20.0).max(1.0),
                    );
                    let max_bubble_height = (viewport.height as f32 - 8.0).max(1.0);
                    let bubble_height = (wrapped_text_height + 14.0).min(max_bubble_height);
                    // REQ-446: resolve placement from the control and viewport,
                    // flipping above / shifting inside when the bubble would
                    // overflow an edge, and retain the rect for headless pins.
                    let rect = crate::widgets::tooltip::resolve_tooltip_rect(
                        [x, y, bounds.size.width, bounds.size.height],
                        bubble_width,
                        bubble_height,
                        viewport.width as f32,
                        viewport.height as f32,
                    );
                    self.painted_tooltip_rect_value = Some(rect);
                    let bubble_x = rect[0];
                    let bubble_y = rect[1];
                    let bubble_width = rect[2] - rect[0];
                    let bubble_height = rect[3] - rect[1];
                    let bubble = RoundedRect::new(
                        f64::from(bubble_x),
                        f64::from(bubble_y),
                        f64::from(bubble_x + bubble_width),
                        f64::from(bubble_y + bubble_height),
                        6.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(30, 32, 36, 248),
                        None,
                        &bubble,
                    );
                    self.draw_text(
                        scene,
                        tooltip_text,
                        bubble_x + 10.0,
                        bubble_y + 7.0,
                        bubble_width - 20.0,
                        bubble_height - 10.0,
                        font_size,
                        theme.text,
                        Wrap::WordOrGlyph,
                    );
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
