use super::*;

pub(super) struct ProgressSliderContext<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_progress_slider_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        context: ProgressSliderContext<'_>,
    ) {
        let ProgressSliderContext {
            x,
            y,
            width,
            height,
            theme,
        } = context;
        match &node.kind {
            ViewKind::ProgressBar { value } => {
                let width = width.max(0.0);
                let height = height.max(1.0);
                let radius = f64::from(height.min(width) / 2.0);
                let track = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &track,
                );
                let fill_width = width * f32::from((*value).min(100)) / 100.0;
                if fill_width > 0.0 {
                    let fill = RoundedRect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + fill_width),
                        f64::from(y + height),
                        f64::from(height.min(fill_width) / 2.0),
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &fill);
                }
            }
            ViewKind::Spinner { size } => {
                let diameter = (*size as f32).min(width.max(0.0)).min(height.max(0.0));
                if diameter > 0.0 {
                    let center = (x + width * 0.5, y + height * 0.5);
                    let radius = diameter * 0.27;
                    let length = (diameter * 0.18).max(1.5);
                    let thickness = (diameter * 0.075).max(1.0);
                    let elapsed = self
                        .animation_now()
                        .saturating_duration_since(self.spinner_epoch)
                        .as_secs_f32();
                    let phase = if self.reduced_motion {
                        0
                    } else {
                        ((elapsed / 1.0 * 12.0).floor() as usize) % 12
                    };
                    let shape = RoundedRect::new(
                        f64::from(radius),
                        f64::from(-thickness * 0.5),
                        f64::from(radius + length),
                        f64::from(thickness * 0.5),
                        f64::from(thickness * 0.5),
                    );
                    let accent = theme.accent.to_rgba8();
                    for index in 0..12 {
                        let age = (index + 12 - phase) % 12;
                        let alpha = (40 + (215 * (12 - age)) / 12) as u8;
                        let angle = std::f64::consts::TAU * index as f64 / 12.0;
                        let transform =
                            Affine::translate((f64::from(center.0), f64::from(center.1)))
                                * Affine::rotate(angle);
                        scene.fill(
                            Fill::NonZero,
                            transform,
                            Color::from_rgba8(accent.r, accent.g, accent.b, alpha),
                            None,
                            &shape,
                        );
                    }
                }
            }
            ViewKind::Slider {
                value,
                min,
                max,
                step,
                disabled,
                ..
            } => {
                let track_geometry = SliderTrackGeometry::new(x, width);
                let width = track_geometry.frame_width;
                let center_y = y + height / 2.0;
                let track_x = track_geometry.start;
                let track_width = track_geometry.length;
                let range = *max - *min;
                let distance = *value - *min;
                let fraction = if value.is_finite()
                    && min.is_finite()
                    && max.is_finite()
                    && range.is_finite()
                    && range > 0.0
                    && distance.is_finite()
                {
                    (distance / range).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_x = track_geometry.position_at(fraction);
                let focused = self.focused_slider.as_ref() == Some(&node.identity);
                if focused {
                    paint_focus_ring(scene, x, y, width, height, 7.0, theme.focus_ring);
                }
                let track = RoundedRect::new(
                    f64::from(track_x),
                    f64::from(center_y - 3.0),
                    f64::from(track_x + track_width),
                    f64::from(center_y + 3.0),
                    3.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &track,
                );
                if fraction > 0.0 {
                    let active = RoundedRect::new(
                        f64::from(track_x),
                        f64::from(center_y - 3.0),
                        f64::from(thumb_x.max(track_x + 1.0)),
                        f64::from(center_y + 3.0),
                        3.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent
                        },
                        None,
                        &active,
                    );
                }
                let thumb = RoundedRect::new(
                    f64::from(thumb_x - 8.0),
                    f64::from(center_y - 8.0),
                    f64::from(thumb_x + 8.0),
                    f64::from(center_y + 8.0),
                    8.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        theme.accent
                    },
                    None,
                    &thumb,
                );
                if self.active_slider.as_ref() == Some(&node.identity) {
                    let value_label = format_slider_value(*value, *step);
                    let viewport = self.last_painted_viewport.unwrap_or(crate::app::Viewport {
                        width: u32::MAX,
                        height: u32::MAX,
                    });
                    // Anchor the shared tooltip bubble to the thumb so it
                    // follows the value while dragging and stays viewport-clamped.
                    self.paint_tooltip_bubble(
                        scene,
                        &value_label,
                        [thumb_x - 8.0, y, 16.0, height],
                        viewport,
                        theme,
                    );
                }
                if self.should_record_interaction_metadata() {
                    self.slider_bounds.push(SliderBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: *value,
                        min: *min,
                        max: *max,
                        step: *step,
                        disabled: *disabled,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: true,
                            is_split_pane: false,
                            is_drag_source: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

fn format_slider_value(value: f32, step: Option<f32>) -> String {
    let decimals = step
        .filter(|step| step.is_finite() && *step > 0.0)
        .map(|step| {
            (0..=6)
                .find(|digits| {
                    let scaled = step * 10.0_f32.powi(*digits);
                    (scaled - scaled.round()).abs() < 1e-5
                })
                .unwrap_or(6) as usize
        })
        .unwrap_or(2);
    let formatted = format!("{value:.decimals$}");
    if formatted.contains('.') {
        formatted
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        formatted
    }
}
