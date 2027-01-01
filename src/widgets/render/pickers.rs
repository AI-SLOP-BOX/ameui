use super::*;
use crate::layout::LayoutBox;
use crate::widgets::render::text::StyledTextDrawRequest;

impl WidgetRenderer {
    pub(super) fn paint_pickers_and_sliders(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Slider {
                value,
                min,
                max,
                disabled,
                thumb_color,
                active_color,
                track_color,
                track_thickness,
                ..
            } => {
                let width = bounds.size.width.max(32.0);
                // REQ-714: the shipped bar is 6px with an 8px thumb. A caller
                // that asks for a thicker bar gets a thumb that still stands
                // proud of it; the default stays byte-identical.
                let half_track =
                    track_thickness.map_or(3.0, |thickness| (thickness.clamp(2.0, 24.0)) / 2.0);
                let thumb_radius = if track_thickness.is_some() {
                    (half_track + 5.0).clamp(8.0, 14.0)
                } else {
                    8.0
                };
                let center_y = y + bounds.size.height / 2.0;
                let track_x = x + 8.0;
                let track_width = (width - 16.0).max(1.0);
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
                let rtl = self.text_direction.is_rtl();
                let thumb_x = if rtl {
                    track_x + track_width * (1.0 - fraction)
                } else {
                    track_x + track_width * fraction
                };
                let focused = !disabled && self.focused_slider.as_ref() == Some(&node.identity);
                if focused {
                    let focus = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        7.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &focus,
                    );
                }
                let track = RoundedRect::new(
                    f64::from(track_x),
                    f64::from(center_y - half_track),
                    f64::from(track_x + track_width),
                    f64::from(center_y + half_track),
                    f64::from(half_track),
                );
                let bg_rgba = theme.background.to_rgba8();
                let is_light_theme = (u32::from(bg_rgba.r) * 299
                    + u32::from(bg_rgba.g) * 587
                    + u32::from(bg_rgba.b) * 114)
                    > 128_000;
                let accent_rgba = theme.accent.to_rgba8();
                let accent_is_light = (u32::from(accent_rgba.r) * 299
                    + u32::from(accent_rgba.g) * 587
                    + u32::from(accent_rgba.b) * 114)
                    > 180_000;
                let default_track = if is_light_theme {
                    Color::from_rgba8(20, 24, 31, 36)
                } else {
                    theme.secondary_button
                };
                let default_active = if is_light_theme && accent_is_light {
                    theme.secondary_text
                } else {
                    theme.accent
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        track_color
                            .as_deref()
                            .and_then(parse_slider_hex_color)
                            .unwrap_or(default_track)
                    },
                    None,
                    &track,
                );
                if !*disabled {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.75),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &track,
                    );
                }
                if fraction > 0.0 {
                    let (active_left, active_right) = if rtl {
                        (
                            thumb_x.min(track_x + track_width - 1.0),
                            track_x + track_width,
                        )
                    } else {
                        (track_x, thumb_x.max(track_x + 1.0))
                    };
                    let active = RoundedRect::new(
                        f64::from(active_left),
                        f64::from(center_y - half_track),
                        f64::from(active_right),
                        f64::from(center_y + half_track),
                        f64::from(half_track),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            active_color
                                .as_deref()
                                .and_then(parse_slider_hex_color)
                                .unwrap_or(default_active)
                        },
                        None,
                        &active,
                    );
                }
                let slider_hovered = !*disabled
                    && self.pointer_position.is_some_and(|(px, py)| {
                        px >= f64::from(x)
                            && px <= f64::from(x + width)
                            && py >= f64::from(y)
                            && py <= f64::from(y + bounds.size.height)
                    });
                let cue_t = self.sample_control_transition(
                    crate::widgets::animation_sampling::TweenMap::ControlHover,
                    &node.identity,
                    if slider_hovered || focused { 1.0 } else { 0.0 },
                    110,
                );
                let visual_thumb_radius = thumb_radius + 1.5 * cue_t;
                if !*disabled && cue_t > 0.02 {
                    let halo_radius = visual_thumb_radius + 5.0 * cue_t;
                    let halo = RoundedRect::new(
                        f64::from(thumb_x - halo_radius),
                        f64::from(center_y - halo_radius),
                        f64::from(thumb_x + halo_radius),
                        f64::from(center_y + halo_radius),
                        f64::from(halo_radius),
                    );
                    let ac = theme.accent.to_rgba8();
                    let halo_alpha = (44.0 * cue_t).round().clamp(0.0, 255.0) as u8;
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(ac.r, ac.g, ac.b, halo_alpha),
                        None,
                        &halo,
                    );
                }
                let thumb = RoundedRect::new(
                    f64::from(thumb_x - visual_thumb_radius),
                    f64::from(center_y - visual_thumb_radius),
                    f64::from(thumb_x + visual_thumb_radius),
                    f64::from(center_y + visual_thumb_radius),
                    f64::from(visual_thumb_radius),
                );
                if !*disabled {
                    let thumb_shadow = RoundedRect::new(
                        f64::from(thumb_x - visual_thumb_radius),
                        f64::from(center_y - visual_thumb_radius + 1.0),
                        f64::from(thumb_x + visual_thumb_radius),
                        f64::from(center_y + visual_thumb_radius + 1.0),
                        f64::from(visual_thumb_radius),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(0, 0, 0, 52),
                        None,
                        &thumb_shadow,
                    );
                }
                let custom_thumb = thumb_color.as_deref().and_then(parse_slider_hex_color);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        custom_thumb.unwrap_or(Color::from_rgb8(255, 255, 255))
                    },
                    None,
                    &thumb,
                );
                if !*disabled && custom_thumb.is_none() {
                    let ring_color = if is_light_theme && accent_is_light {
                        Color::from_rgba8(20, 24, 31, 64)
                    } else {
                        theme.accent
                    };
                    let ring_width = if is_light_theme && accent_is_light {
                        1.25
                    } else {
                        2.0
                    };
                    scene.stroke(
                        &vello::kurbo::Stroke::new(ring_width),
                        Affine::IDENTITY,
                        ring_color,
                        None,
                        &thumb,
                    );
                }
                if !self.preserve_interaction_metadata {
                    self.slider_bounds.push(SliderBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: *value,
                        min: *min,
                        max: *max,
                        disabled: *disabled,
                        scrub: None,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: true,
                            is_split_pane: false,
                            is_drag_source: false,

                            is_pagination: false,
                            is_timeline: false,
                        });
                    }
                }
                Ok(true)
            }
            ViewKind::GradientPicker { angle, stops, .. } => {
                let width = bounds.size.width.max(220.0);
                let height = bounds
                    .size
                    .height
                    .max(crate::widgets::GRADIENT_PICKER_HEIGHT);
                let track_x = x + 12.0;
                let track_w = (width - 24.0).max(1.0);
                let track_h = 24.0_f32;
                let track_y = y + (height - track_h) / 2.0;
                // Paint the gradient as interpolated slices; Vello brush
                // gradients would work too, but slices also visualize stops.
                let slices = 64usize;
                let slice_w = track_w / slices as f32;
                for slice in 0..slices {
                    let t = (slice as f32 + 0.5) / slices as f32;
                    let color = gradient_color_at(stops, f64::from(t));
                    let rect = RoundedRect::new(
                        f64::from(track_x + slice_w * slice as f32),
                        f64::from(track_y),
                        f64::from(track_x + slice_w * (slice + 1) as f32 + 0.5),
                        f64::from(track_y + track_h),
                        0.0,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &rect);
                }
                let track_frame = RoundedRect::new(
                    f64::from(track_x),
                    f64::from(track_y),
                    f64::from(track_x + track_w),
                    f64::from(track_y + track_h),
                    6.0,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &track_frame,
                );
                for stop in stops {
                    let handle_x = track_x + track_w * (stop.position / 100.0);
                    let handle = RoundedRect::new(
                        f64::from(handle_x - 5.0),
                        f64::from(track_y - 5.0),
                        f64::from(handle_x + 5.0),
                        f64::from(track_y + track_h + 5.0),
                        4.0,
                    );
                    let rgba = crate::widgets::gradient_stop_rgba(&stop.color)
                        .unwrap_or([128, 128, 128, 255]);
                    let (r, g, b, a) = (rgba[0], rgba[1], rgba[2], rgba[3]);
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(r, g, b, a),
                        None,
                        &handle,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &handle,
                    );
                }
                let _ = angle;
                if self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + height - 1.0),
                        6.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                if !self.preserve_interaction_metadata {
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
                    self.gradient_picker_bounds.push(GradientPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        angle: *angle,
                        stops: stops.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            ViewKind::CurveEditor { points, .. } => {
                let width = bounds.size.width.max(220.0);
                let height = bounds
                    .size
                    .height
                    .max(crate::widgets::CURVE_EDITOR_MIN_HEIGHT);
                let (plot_x, plot_y, plot_w, plot_h) =
                    crate::widgets::interaction_helpers::curve_plot_rect(x, y, width, height);
                let to_px = |point: &crate::view::CurvePoint| {
                    (
                        f64::from(plot_x + plot_w * point.x),
                        f64::from(plot_y + plot_h * (1.0 - point.y)),
                    )
                };
                // The plot area: border frame plus quarter grid lines.
                let frame = RoundedRect::new(
                    f64::from(plot_x),
                    f64::from(plot_y),
                    f64::from(plot_x + plot_w),
                    f64::from(plot_y + plot_h),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &frame,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &frame,
                );
                for fraction in [0.25_f32, 0.5, 0.75] {
                    let gx = f64::from(plot_x + plot_w * fraction);
                    let gy = f64::from(plot_y + plot_h * fraction);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (gx, f64::from(plot_y)),
                            (gx, f64::from(plot_y + plot_h)),
                        ),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(plot_x), gy),
                            (f64::from(plot_x + plot_w), gy),
                        ),
                    );
                }
                // A Catmull-Rom spline through the points, emitted as cubic
                // beziers so the drawn curve is smooth without a tension knob.
                if points.len() >= 2 {
                    let mut path = vello::kurbo::BezPath::new();
                    let (x0, y0) = to_px(&points[0]);
                    path.move_to((x0, y0));
                    for window in points.windows(3) {
                        let (px, py) = to_px(&window[0]);
                        let (cx, cy) = to_px(&window[1]);
                        let (nx, ny) = to_px(&window[2]);
                        let c1 = (px + (nx - px) / 6.0, py + (ny - py) / 6.0);
                        let c2 = (cx - (nx - px) / 6.0, cy - (ny - py) / 6.0);
                        path.curve_to(c1, c2, (cx, cy));
                    }
                    let last = points.len() - 1;
                    let (px, py) = to_px(&points[last - 1]);
                    let (ex, ey) = to_px(&points[last]);
                    path.curve_to(
                        (px + (ex - px) / 6.0, py + (ey - py) / 6.0),
                        (ex - (ex - px) / 6.0, ey - (ey - py) / 6.0),
                        (ex, ey),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &path,
                    );
                }
                for point in points {
                    let (px, py) = to_px(point);
                    let handle = vello::kurbo::Circle::new((px, py), 4.5);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &handle);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.surface,
                        None,
                        &handle,
                    );
                }
                // Easing preset row: flat pills along the bottom edge of the
                // editor slot. Clicking a pill replaces the editor's points
                // with the preset curve and emits them through the usual
                // CurveChange action path.
                let preset_row_y = y + height
                    - crate::widgets::interaction_helpers::CURVE_EDITOR_PRESET_ROW_HEIGHT;
                let preset_row_height =
                    crate::widgets::interaction_helpers::CURVE_EDITOR_PRESET_ROW_HEIGHT;
                let pill_y = preset_row_y + 3.0;
                let pill_h = (preset_row_height - 6.0).max(10.0);
                let gap = 8.0_f32;
                let presets = crate::view::CurvePreset::ALL;
                // REQ-422: size pills to the widest label so no text is cut.
                let widest_label_w = presets
                    .iter()
                    .map(|p| self.measure_text(p.label(), 8.5).0)
                    .fold(0.0_f32, f32::max);
                let pill_w = crate::widgets::curve_preset_pill_width(
                    plot_w,
                    presets.len(),
                    widest_label_w,
                    gap,
                    8.0,
                );
                let mut pill_x = plot_x;
                for preset in presets {
                    let pill = RoundedRect::new(
                        f64::from(pill_x),
                        f64::from(pill_y),
                        f64::from(pill_x + pill_w),
                        f64::from(pill_y + pill_h),
                        f64::from(pill_h * 0.5),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.input_background,
                        None,
                        &pill,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.0),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &pill,
                    );
                    let label = preset.label();
                    let (label_w, label_h) = self.measure_text(label, 8.5);
                    self.draw_text_with_scroll(
                        scene,
                        label,
                        pill_x + (pill_w - label_w) * 0.5,
                        pill_y + (pill_h - label_h) * 0.5,
                        pill_w,
                        pill_h,
                        8.5,
                        theme.text,
                        Wrap::None,
                        Scroll::default(),
                    );
                    if !self.preserve_interaction_metadata {
                        self.curve_preset_bounds.push(CurvePresetBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            preset: *preset,
                            x: pill_x,
                            y: pill_y,
                            width: pill_w,
                            height: pill_h,
                            clips: self.active_clips.clone(),
                            paint_transform: self.paint_transform,
                        });
                    }
                    pill_x += pill_w + gap;
                }
                if self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + height - 1.0),
                        8.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                if !self.preserve_interaction_metadata {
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
                    self.curve_editor_bounds.push(CurveEditorBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        points: points.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            ViewKind::FontPicker { selected, .. } => {
                let width = bounds.size.width.max(220.0);
                let row_height = crate::widgets::FONT_PICKER_ROW_HEIGHT;
                if self.font_picker_cache.is_none() {
                    self.font_picker_cache = Some(crate::widgets::font_picker_families(
                        &mut self.parley_font_cx,
                    ));
                }
                let families = self.font_picker_cache.clone().unwrap_or_default();
                let font_size = theme.body_font_size;
                let (_, name_height) = self.measure_text("Ag", font_size);
                for (row, family) in families.iter().enumerate() {
                    let row_y = y + row_height * row as f32;
                    if row_y + row_height > y + bounds.size.height {
                        break;
                    }
                    let selected_row = family == selected;
                    if selected_row {
                        let highlight = RoundedRect::new(
                            f64::from(x + 2.0),
                            f64::from(row_y + 2.0),
                            f64::from(x + width - 2.0),
                            f64::from(row_y + row_height - 2.0),
                            5.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.secondary_button_hover,
                            None,
                            &highlight,
                        );
                    }
                    let (_, family_height) = self.measure_text(family, font_size);
                    self.draw_text(
                        scene,
                        family,
                        x + 12.0,
                        row_y + (row_height - family_height) / 2.0,
                        (width * 0.45).max(1.0),
                        family_height + 2.0,
                        font_size,
                        if selected_row {
                            theme.text
                        } else {
                            theme.secondary_text
                        },
                        Wrap::None,
                    );
                    // The preview is drawn with the row's own family through
                    // the styled-text pipeline's per-span family support.
                    let preview = "AaBb あ漢 123";
                    let preview_spans = [TextSpan {
                        text: preview.to_owned(),
                        style: TextSpanStyle::Plain,
                        role: None,
                        target: None,
                        letter_spacing: None,
                        letter_spacing_milli: None,
                        font_family: Some(family.clone()),
                        font_scale_per_mille: None,
                        font_feature: None,
                        color: None,
                    }];
                    let preview_x = x + (width * 0.5).floor();
                    let preview_width = (x + width - preview_x - 12.0).max(1.0);
                    let preview_y = row_y + 4.0;
                    let preview_height = row_height - 8.0;
                    let clipped = row_y + row_height <= y + bounds.size.height;
                    if clipped {
                        self.draw_styled_text_with_scroll(StyledTextDrawRequest {
                            scene,
                            spans: &preview_spans,
                            x: preview_x,
                            y: preview_y,
                            width: preview_width,
                            height: preview_height,
                            font_size,
                            color: theme.text,
                            wrap: Wrap::None,
                            scroll: Scroll::default(),
                            theme: Some(theme),
                            ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                                preview_height * self.scale_factor,
                            ))),
                            line_height: None,
                            paint: None,
                        });
                    }
                    let _ = name_height;
                    if !self.preserve_interaction_metadata {
                        // Register rows lazily: the bounds push below carries
                        // the full family list, not per-row rectangles.
                    }
                }
                if self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        6.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                if !self.preserve_interaction_metadata {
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
                    self.font_picker_bounds.push(FontPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        selected: selected.clone(),
                        families,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn parse_slider_hex_color(value: &str) -> Option<vello::peniko::Color> {
    let hex = value.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(vello::peniko::Color::from_rgb8(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(vello::peniko::Color::from_rgba8(r, g, b, a))
        }
        _ => None,
    }
}

#[cfg(test)]
mod slider_color_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn slider_custom_colors_paint_and_serialize_cleanly() {
        let tree = View::Slider(
            crate::view::SliderView::new(0.4, 0.0, 1.0)
                .thumb_color("#ffffff")
                .active_color("#38bdf8")
                .track_color("#334155"),
        )
        .build()
        .expect("slider builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                crate::app::Viewport {
                    width: 280,
                    height: 60,
                },
                &mut states,
                &Theme::dark(),
                1.0,
            )
            .expect("custom-colored slider paints");
        assert!(!scene.encoding().draw_tags.is_empty());
        assert_eq!(
            parse_slider_hex_color("#38bdf8"),
            Some(vello::peniko::Color::from_rgb8(0x38, 0xbd, 0xf8))
        );
    }
}
