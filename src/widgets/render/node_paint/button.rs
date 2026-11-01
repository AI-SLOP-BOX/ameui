use super::*;
use crate::view::ButtonIconPlacement;

pub(super) struct ButtonPaintContext<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) theme: &'a Theme,
    pub(super) states: &'a mut ViewStateStore,
}

impl WidgetRenderer {
    pub(super) fn paint_button_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        context: ButtonPaintContext<'_>,
    ) -> Result<(), String> {
        let ButtonPaintContext {
            x,
            y,
            width,
            height,
            theme,
            states,
        } = context;
        match &node.kind {
            ViewKind::Button {
                label,
                bold,
                icon_name,
                icon_stroke_width,
                icon_gap,
                corner_radius: custom_corner_radius,
                border_width,
                icon_placement,
                tone,
                size,
                tooltip,
                disabled,
                loading,
                selection_group,
                selection_key,
                selected,
                ..
            } => {
                // Busy or recently activated buttons keep their layout slot,
                // but share the same disabled hit-testing and visual state.
                let interaction_disabled =
                    *disabled || *loading || self.button_debounce_active(&node.identity);
                let (font_size, default_corner_radius) = match size {
                    ButtonSize::Small => (
                        theme.typography.button_small_size as f32,
                        theme.control_radius,
                    ),
                    ButtonSize::Regular => (
                        theme.typography.button_regular_size as f32,
                        theme.control_radius,
                    ),
                    ButtonSize::Large => (
                        theme.typography.button_large_size as f32,
                        theme.control_radius,
                    ),
                };
                let corner_radius = custom_corner_radius
                    .map_or(default_corner_radius, |radius| radius as f64)
                    .min(f64::from(height.max(0.0) / 2.0))
                    .min(f64::from(width.max(0.0) / 2.0));
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    corner_radius,
                );
                let focused =
                    !interaction_disabled && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    paint_focus_ring(scene, x, y, width, height, corner_radius, theme.focus_ring);
                }
                let fill = if interaction_disabled {
                    Some(theme.disabled_button)
                } else if pressed.get() {
                    Some(match tone {
                        ButtonTone::Primary => theme.accent_pressed,
                        ButtonTone::Secondary => theme.secondary_button_pressed,
                        ButtonTone::Destructive => theme.destructive_button_pressed,
                        ButtonTone::Ghost => Color::from_rgba8(0, 0, 0, 112),
                        ButtonTone::Overlay => Color::from_rgba8(0, 0, 0, 112),
                    })
                } else {
                    let (base, hover_fill) = if selection_group.is_some() {
                        match *selected {
                            true => (theme.accent, theme.accent_hover),
                            false => (theme.secondary_button, theme.secondary_button_hover),
                        }
                    } else {
                        match tone {
                            ButtonTone::Primary => (theme.accent, theme.accent_hover),
                            ButtonTone::Secondary => {
                                (theme.secondary_button, theme.secondary_button_hover)
                            }
                            ButtonTone::Destructive => {
                                (theme.destructive_button, theme.destructive_button_hover)
                            }
                            ButtonTone::Ghost | ButtonTone::Overlay => (
                                Color::from_rgba8(0, 0, 0, 0),
                                Color::from_rgba8(0, 0, 0, 76),
                            ),
                        }
                    };
                    let hover = self.sample_button_hover(&node.identity, hovered.get());
                    Some(interpolate_color(base, hover_fill, hover))
                };
                if let Some(fill) = fill {
                    scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
                }
                if let Some(border_width) = border_width.filter(|width| *width > 0) {
                    let inset = border_width as f32 / 2.0;
                    let border_rect = RoundedRect::new(
                        f64::from(x + inset),
                        f64::from(y + inset),
                        f64::from(x + width - inset),
                        f64::from(y + height - inset),
                        (corner_radius - f64::from(inset)).max(0.0),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(border_width as f64),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &border_rect,
                    );
                }
                if self.should_record_interaction_metadata() {
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered: hovered.clone(),
                        pressed: pressed.clone(),
                        disabled: interaction_disabled,
                        tooltip: tooltip.clone(),
                        selection_group: selection_group.clone(),
                        selection_key: selection_key.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
                if !interaction_disabled && self.should_record_interaction_metadata() {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                let label_color = if interaction_disabled {
                    theme.disabled_text
                } else {
                    match tone {
                        ButtonTone::Primary => theme.accent_text,
                        ButtonTone::Secondary => theme.secondary_button_text,
                        ButtonTone::Destructive => theme.destructive_text,
                        ButtonTone::Ghost => theme.text,
                        ButtonTone::Overlay => Color::from_rgb8(255, 255, 255),
                    }
                };
                let show_overlay_content =
                    *tone != ButtonTone::Overlay || hovered.get() || pressed.get() || focused;
                if *loading {
                    let center_x = x + width * 0.5;
                    let center_y = y + height * 0.5;
                    let dot_radius = (height * 0.055).clamp(1.0, 1.6);
                    let ring_radius = (height * 0.22).clamp(4.0, 6.0);
                    let elapsed = self
                        .animation_now()
                        .saturating_duration_since(self.spinner_epoch)
                        .as_secs_f32();
                    let phase = if self.reduced_motion {
                        0
                    } else {
                        ((elapsed / 0.9 * 8.0).floor() as usize) % 8
                    };
                    let ink = label_color.to_rgba8();
                    for index in 0..8 {
                        let age = (index + 8 - phase) % 8;
                        let alpha = (55 + (200 * (8 - age)) / 8) as u8;
                        let angle = std::f64::consts::TAU * index as f64 / 8.0;
                        let dot = Circle::new(
                            (
                                f64::from(center_x + ring_radius * angle.cos() as f32),
                                f64::from(center_y + ring_radius * angle.sin() as f32),
                            ),
                            f64::from(dot_radius),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgba8(ink.r, ink.g, ink.b, alpha),
                            None,
                            &dot,
                        );
                    }
                } else {
                    let icon_size = (height * 0.58).clamp(15.0, 24.0);
                    let icon_color = if *tone == ButtonTone::Overlay {
                        Color::from_rgb8(28, 30, 31)
                    } else {
                        label_color
                    };
                    let icon_image = icon_name
                        .as_ref()
                        .filter(|_| show_overlay_content)
                        .and_then(|icon_name| {
                            let source = crate::icons::svg_with_color_and_stroke(
                                icon_name,
                                20,
                                icon_color,
                                icon_stroke_width.unwrap_or(crate::icons::DEFAULT_STROKE_WIDTH),
                            )?;
                            let pixel_size = (icon_size * self.scale_factor).ceil() as u32;
                            self.svg_rasterizer
                                .rasterize(
                                    &source,
                                    pixel_size.max(1),
                                    pixel_size.max(1),
                                    crate::view::ImageFit::Contain,
                                )
                                .ok()
                        });
                    // IconButton stores its accessible name in `label` as well as
                    // the icon ID; only distinct labels take horizontal space.
                    let has_visible_label =
                        !label.is_empty() && icon_name.as_deref() != Some(label.as_str());
                    if icon_image.is_some() && *tone == ButtonTone::Overlay {
                        // The overlay disc belongs to the rendered icon; a missing
                        // asset falls through to the label instead of hiding it.
                        let center = (f64::from(x + width * 0.5), f64::from(y + height * 0.5));
                        let shadow = Circle::new(center, 19.0);
                        let disc = Circle::new(center, 16.5);
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgba8(0, 0, 0, 110),
                            None,
                            &shadow,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgb8(255, 255, 255),
                            None,
                            &disc,
                        );
                    }
                    let label_width = self.measure_text(label, font_size).0;
                    if let Some(image) = icon_image {
                        let has_label = has_visible_label;
                        let gap = if has_label {
                            icon_gap.unwrap_or(8) as f32
                        } else {
                            0.0
                        };
                        let content_width =
                            icon_size + gap + if has_label { label_width } else { 0.0 };
                        let content_x = x + (width - content_width) * 0.5;
                        let icon_x = if has_label {
                            match icon_placement {
                                ButtonIconPlacement::Leading => content_x,
                                ButtonIconPlacement::Trailing => content_x + label_width + gap,
                            }
                        } else {
                            x + (width - icon_size) * 0.5
                        };
                        let transform = Affine::translate((
                            f64::from(icon_x),
                            f64::from(y + (height - icon_size) * 0.5),
                        )) * Affine::scale(1.0 / f64::from(self.scale_factor));
                        scene.draw_image(&ImageBrush::new(image), transform);
                        if has_label {
                            let (_, text_height) = self.measure_text(label, font_size);
                            let draw_label = if *bold {
                                WidgetRenderer::draw_bold_text
                            } else {
                                WidgetRenderer::draw_text
                            };
                            draw_label(
                                self,
                                scene,
                                label,
                                match icon_placement {
                                    ButtonIconPlacement::Leading => content_x + icon_size + gap,
                                    ButtonIconPlacement::Trailing => content_x,
                                },
                                y + (height - text_height) / 2.0,
                                label_width + 2.0,
                                text_height + 2.0,
                                font_size,
                                label_color,
                                Wrap::None,
                            );
                        }
                    } else if show_overlay_content && has_visible_label {
                        let (text_width, text_height) = self.measure_text(label, font_size);
                        let fallback_color = if *tone == ButtonTone::Overlay {
                            Color::from_rgb8(255, 255, 255)
                        } else {
                            label_color
                        };
                        let draw_label = if *bold {
                            WidgetRenderer::draw_bold_text
                        } else {
                            WidgetRenderer::draw_text
                        };
                        draw_label(
                            self,
                            scene,
                            label,
                            x + (width - text_width) / 2.0,
                            y + (height - text_height) / 2.0,
                            text_width + 2.0,
                            text_height + 2.0,
                            font_size,
                            fallback_color,
                            Wrap::None,
                        );
                    }
                }
                if self.visible_tooltip.as_ref() == Some(&node.identity)
                    && let Some(tooltip_text) = tooltip.as_ref()
                {
                    let viewport = self.last_painted_viewport.unwrap_or(crate::app::Viewport {
                        width: u32::MAX,
                        height: u32::MAX,
                    });
                    self.paint_tooltip_bubble(
                        scene,
                        tooltip_text,
                        [x, y, width, height],
                        viewport,
                        theme,
                    );
                }
            }
            _ => return Err("paint_button_node called for a non-button view".to_owned()),
        }
        Ok(())
    }
}
