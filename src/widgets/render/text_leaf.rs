use super::*;
use crate::widgets::render::text::{MarkdownDrawRequest, StyledTextDrawRequest, TextDrawRequest};

/// Convert a declarative text decoration into the renderer's paint style.
fn paint_from_decoration(
    decoration: &crate::view::TextDecoration,
) -> crate::text_style::TextPaintStyle {
    use crate::text_style::{
        GradientFill, GradientGeometry, ShadowStyle, StrokeStyle, TextPaintStyle,
    };
    let gradient = decoration.gradient.map(|(from, to)| GradientFill {
        geometry: if decoration.radial {
            GradientGeometry::Radial
        } else {
            GradientGeometry::Linear
        },
        stops: vec![(0.0, from), (1.0, to)],
    });
    let stroke = decoration
        .stroke
        .map(|(color, width_px)| StrokeStyle { color, width_px });
    let shadow = decoration.shadow.map(|(color, offset)| ShadowStyle {
        color,
        offset: (offset[0], offset[1]),
    });
    TextPaintStyle {
        gradient,
        stroke,
        shadow,
    }
}

fn parse_text_color_override(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        6 => Some(Color::from_rgba8(
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            255,
        )),
        8 => Some(Color::from_rgba8(
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        )),
        _ => None,
    }
}

impl WidgetRenderer {
    pub(super) fn paint_text_or_progress(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        origin: [f32; 2],
        states: &mut ViewStateStore,
        theme: &Theme,
    ) -> Result<bool, String> {
        let [x, y] = origin;
        match &node.kind {
            ViewKind::Markdown { spans } => {
                self.draw_markdown(MarkdownDrawRequest {
                    scene,
                    spans,
                    x: x + 1.0,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    font_size: markdown_font_size(spans, theme),
                    theme,
                });
                Ok(true)
            }
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                let (font_size, color) = match &node.kind {
                    ViewKind::Title(_) => (theme.title_font_size, theme.text),
                    ViewKind::Caption(_) => (theme.caption_font_size, theme.secondary_text),
                    ViewKind::TextSized { size, role, .. } => (
                        *size as f32,
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Low => theme.placeholder_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    ViewKind::TextWeighted { size, role, .. } => (
                        *size as f32,
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Low => theme.placeholder_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    _ => (theme.body_font_size, theme.text),
                };
                let color_override = match &node.kind {
                    ViewKind::TextSized { color, .. } | ViewKind::TextWeighted { color, .. } => {
                        color.as_deref()
                    }
                    _ => None,
                };
                let color = color_override
                    .and_then(parse_text_color_override)
                    .unwrap_or(color);
                let selectable = matches!(node.kind, ViewKind::SelectableText(_));
                let is_table_cell_text = !self.table_cell_paths.is_empty()
                    && self.table_cell_paths.contains(&node.identity);
                let table_cell = is_table_cell_text
                    && self
                        .active_scroll_paths
                        .iter()
                        .any(|path| self.table_virtual_list_paths.contains(path));
                // REQ-561: centre a short cell label inside its fixed-height
                // row. Presentation-only: layout and hit bounds are unchanged.
                let cell_y_offset = if is_table_cell_text {
                    let row_height = self
                        .table_cell_row_heights
                        .get(&node.identity)
                        .copied()
                        .unwrap_or(bounds.size.height);
                    table_cell_y_offset(row_height, bounds.size.height)
                } else {
                    0.0
                };
                if selectable && !self.preserve_interaction_metadata {
                    let editor = states
                        .state_for(&node.identity, TextEditorState::default())
                        .map_err(|error| error.to_string())?;
                    editor.update(|state| state.synchronize_controlled_value(text));
                    let editor_value = editor.get();
                    let (start, end) = selection_range(&editor_value, text);
                    if self.focused_text_field.as_ref() == Some(&node.identity) && start < end {
                        let left = self.measure_text(&text[..start], theme.body_font_size).0;
                        let selected = self
                            .measure_text(&text[start..end], theme.body_font_size)
                            .0
                            .max(1.0);
                        let line_height = theme.body_font_size * 1.35;
                        let line_top = y + (bounds.size.height - line_height) * 0.5;
                        let rect = Rect::new(
                            f64::from(x + 1.0 + left),
                            f64::from(line_top),
                            f64::from(x + 1.0 + left + selected),
                            f64::from(line_top + line_height),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &rect,
                        );
                    }
                    self.text_field_bounds.push(TextFieldBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: text.clone(),
                        multiline: false,
                        editable: false,
                        autofocus: false,
                        password: false,
                        allow_reveal: false,
                        font_size: theme.body_font_size,
                        editor,
                        x: x - 11.0,
                        y,
                        width: bounds.size.width + 22.0,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: true,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,

                        is_pagination: false,
                        is_timeline: false,
                    });
                }
                if table_cell && !self.preserve_interaction_metadata {
                    self.table_cell_bounds.push(TableCellBounds {
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                    });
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
                let text_line_height = match &node.kind {
                    ViewKind::TextSized {
                        line_height: Some(n),
                        ..
                    }
                    | ViewKind::TextWeighted {
                        line_height: Some(n),
                        ..
                    } => Some(*n as f32),
                    _ => None,
                };
                let decoration = match &node.kind {
                    ViewKind::TextSized { decoration, .. }
                    | ViewKind::TextWeighted { decoration, .. } => decoration.clone(),
                    _ => None,
                };
                let (text_overflow, max_lines) = match &node.kind {
                    ViewKind::TextSized {
                        text_overflow,
                        max_lines,
                        ..
                    }
                    | ViewKind::TextWeighted {
                        text_overflow,
                        max_lines,
                        ..
                    } => (*text_overflow, *max_lines),
                    _ => (None, None),
                };
                let single_line_overflow = text_overflow
                    .filter(|o| *o != crate::view::TextOverflow::Visible)
                    .filter(|o| {
                        max_lines == Some(1)
                            || matches!(
                                o,
                                crate::view::TextOverflow::StartEllipsis
                                    | crate::view::TextOverflow::CenterEllipsis
                            )
                    });
                if let Some(decoration) = decoration {
                    let paint = paint_from_decoration(&decoration);
                    let weight = match &node.kind {
                        ViewKind::TextWeighted { weight, .. } => *weight,
                        _ => TextWeight::Regular,
                    };
                    let fitted_text = single_line_overflow.map(|overflow| {
                        self.fit_text_with_overflow_weighted(
                            text,
                            bounds.size.width.max(1.0),
                            font_size,
                            weight,
                            overflow,
                        )
                    });
                    let wrap = if fitted_text.is_some()
                        || max_lines == Some(1)
                        || selectable
                        || bounds.size.width <= font_size * 4.0
                    {
                        Wrap::None
                    } else {
                        Wrap::WordOrGlyph
                    };
                    let clip = text_overflow == Some(crate::view::TextOverflow::Clip);
                    if clip {
                        let rect = vello::kurbo::Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                        );
                        scene.push_clip_layer(
                            vello::peniko::Fill::NonZero,
                            vello::kurbo::Affine::IDENTITY,
                            &rect,
                        );
                    }
                    self.draw_text_with_paint(TextDrawRequest {
                        scene,
                        text: fitted_text.as_deref().unwrap_or(text.as_str()),
                        x: x + 1.0,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap,
                        line_height: text_line_height,
                        paint: Some(&paint),
                    });
                    if clip {
                        scene.pop_layer();
                    }
                } else if let ViewKind::TextWeighted { weight, .. } = &node.kind {
                    let style = match *weight {
                        TextWeight::Regular => TextSpanStyle::Plain,
                        TextWeight::Medium => TextSpanStyle::Medium,
                        TextWeight::Semibold => TextSpanStyle::Semibold,
                        TextWeight::Bold => TextSpanStyle::Strong,
                    };
                    let fitted_text = single_line_overflow.map(|overflow| {
                        self.fit_text_with_overflow_weighted(
                            text,
                            bounds.size.width.max(1.0),
                            font_size,
                            *weight,
                            overflow,
                        )
                    });
                    let wrap = if fitted_text.is_some() || max_lines == Some(1) {
                        Wrap::None
                    } else {
                        Wrap::WordOrGlyph
                    };
                    let ellipsize = if fitted_text.is_some()
                        || matches!(
                            text_overflow,
                            Some(
                                crate::view::TextOverflow::Visible
                                    | crate::view::TextOverflow::Clip
                            )
                        ) {
                        None
                    } else {
                        Some(Ellipsize::End(match max_lines {
                            Some(n) => EllipsizeHeightLimit::Lines(n as usize),
                            None => {
                                EllipsizeHeightLimit::Height(bounds.size.height * self.scale_factor)
                            }
                        }))
                    };
                    let clip = text_overflow == Some(crate::view::TextOverflow::Clip);
                    if clip {
                        let rect = vello::kurbo::Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                        );
                        scene.push_clip_layer(
                            vello::peniko::Fill::NonZero,
                            vello::kurbo::Affine::IDENTITY,
                            &rect,
                        );
                    }
                    self.draw_styled_text_with_scroll(StyledTextDrawRequest {
                        scene,
                        spans: &[TextSpan {
                            text: fitted_text.unwrap_or_else(|| text.clone()),
                            style,
                            role: None,
                            target: None,
                            letter_spacing: None,
                            // Linear's optical tracking: headlines tighten
                            // (~-0.6px at 20px), body stays near-neutral
                            // (~-0.05px), captions/eyebrows open slightly.
                            // This is the difference between "just recoloured"
                            // and a display face that reads as crafted.
                            letter_spacing_milli: Some(i32::from(
                                crate::view::tracking_for_font_size(font_size),
                            )),
                            font_family: None,
                            font_scale_per_mille: None,
                            font_feature: None,
                            color: None,
                        }],
                        x: x + 1.0,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap,
                        scroll: Scroll::default(),
                        theme: None,
                        ellipsize,
                        line_height: text_line_height,
                        paint: None,
                    });
                    if clip {
                        scene.pop_layer();
                    }
                } else if table_cell {
                    // REQ-478: a Table cell is a fixed-height row carved out of
                    // the panel width. Ellipsize the label into that clamped
                    // width instead of wrapping into (and clipping against)
                    // the row's height. REQ-561: centre the short text box in
                    // the row without changing layout or hit bounds.
                    let fitted = self.fit_text_with_overflow(
                        text,
                        bounds.size.width.max(1.0),
                        font_size,
                        crate::view::TextOverflow::Ellipsis,
                    );
                    self.draw_text_with_line_height(TextDrawRequest {
                        scene,
                        text: &fitted,
                        x: x + 1.0,
                        y: y + cell_y_offset,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap: Wrap::None,
                        line_height: text_line_height,
                        paint: None,
                    });
                } else if let Some(overflow) = single_line_overflow {
                    let fitted = self.fit_text_with_overflow(
                        text,
                        bounds.size.width.max(1.0),
                        font_size,
                        overflow,
                    );
                    self.draw_text_with_line_height(TextDrawRequest {
                        scene,
                        text: &fitted,
                        x: x + 1.0,
                        y: y + cell_y_offset,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap: Wrap::None,
                        line_height: text_line_height,
                        paint: None,
                    });
                } else if !selectable
                    && (text_overflow == Some(crate::view::TextOverflow::Ellipsis)
                        || (max_lines.is_some()
                            && !matches!(
                                text_overflow,
                                Some(
                                    crate::view::TextOverflow::Visible
                                        | crate::view::TextOverflow::Clip
                                )
                            )))
                {
                    self.draw_styled_text_with_scroll(StyledTextDrawRequest {
                        scene,
                        spans: &[TextSpan {
                            text: text.clone(),
                            style: TextSpanStyle::Plain,
                            role: None,
                            target: None,
                            letter_spacing: None,
                            letter_spacing_milli: None,
                            font_family: None,
                            font_scale_per_mille: None,
                            font_feature: None,
                            color: None,
                        }],
                        x: x + 1.0,
                        y: y + cell_y_offset,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap: if max_lines == Some(1) {
                            Wrap::None
                        } else {
                            Wrap::WordOrGlyph
                        },
                        scroll: Scroll::default(),
                        theme: None,
                        ellipsize: Some(Ellipsize::End(match max_lines {
                            Some(n) => EllipsizeHeightLimit::Lines(n as usize),
                            None => {
                                EllipsizeHeightLimit::Height(bounds.size.height * self.scale_factor)
                            }
                        })),
                        line_height: text_line_height,
                        paint: None,
                    });
                } else if let Some(run) = self.active_text_stagger {
                    let chars: Vec<char> = text.chars().collect();
                    let starts = crate::widgets::animated_number::stagger_delays(
                        chars.len(),
                        run.interval_ms,
                        0,
                    );
                    let mut revealed = 0usize;
                    let mut animating = false;
                    let mut cursor_x = 0.0_f32;
                    let slide = run.slide_px.max(0.0);
                    for (index, ch) in chars.iter().enumerate() {
                        let start = starts.get(index).copied().unwrap_or(u64::MAX);
                        let alpha = if run.reduced_motion || (run.elapsed_ms >= start && run.duration_ms == 0) {
                            1.0
                        } else if run.elapsed_ms < start {
                            0.0
                        } else {
                            let t = (run.elapsed_ms - start) as f64 / run.duration_ms as f64;
                            t.clamp(0.0, 1.0) as f32
                        };
                        if alpha > 0.0 {
                            revealed += 1;
                        }
                        if alpha < 1.0 {
                            animating = true;
                        }
                        let mut char_string = String::new();
                        char_string.push(*ch);
                        let char_width = self.measure_text(&char_string, font_size).0;
                        if alpha > 0.0 {
                            let offset_y = (1.0 - alpha) * slide;
                            if alpha < 1.0 {
                                let clip = Rect::new(
                                    f64::from(x),
                                    f64::from(y),
                                    f64::from(x + bounds.size.width + char_width + 4.0),
                                    f64::from(y + bounds.size.height + slide + 4.0),
                                );
                                scene.push_layer(
                                    Fill::NonZero,
                                    vello::peniko::BlendMode::default(),
                                    alpha,
                                    Affine::IDENTITY,
                                    &clip,
                                );
                                self.draw_text(
                                    scene,
                                    &char_string,
                                    x + 1.0 + cursor_x,
                                    y + cell_y_offset + offset_y,
                                    char_width + 2.0,
                                    bounds.size.height,
                                    font_size,
                                    color,
                                    Wrap::None,
                                );
                                scene.pop_layer();
                            } else {
                                self.draw_text(
                                    scene,
                                    &char_string,
                                    x + 1.0 + cursor_x,
                                    y + cell_y_offset,
                                    char_width + 2.0,
                                    bounds.size.height,
                                    font_size,
                                    color,
                                    Wrap::None,
                                );
                            }
                        }
                        cursor_x += char_width;
                    }
                    if animating {
                        self.active_time_animations.set(true);
                    }
                    self.last_text_stagger_revealed = revealed;
                } else {
                    let clip = text_overflow == Some(crate::view::TextOverflow::Clip);
                    if clip {
                        let rect = vello::kurbo::Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                        );
                        scene.push_clip_layer(
                            vello::peniko::Fill::NonZero,
                            vello::kurbo::Affine::IDENTITY,
                            &rect,
                        );
                    }
                    self.draw_text_with_line_height(TextDrawRequest {
                        scene,
                        text,
                        x: x + 1.0,
                        y: y + cell_y_offset,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        font_size,
                        color,
                        wrap: if selectable
                            || max_lines == Some(1)
                            || bounds.size.width <= font_size * 4.0
                        {
                            Wrap::None
                        } else {
                            Wrap::WordOrGlyph
                        },
                        line_height: text_line_height,
                        paint: None,
                    });
                    if clip {
                        scene.pop_layer();
                    }
                }
                if table_cell && self.focused_button.as_ref() == Some(&node.identity) {
                    paint_table_cell_focus_ring(
                        scene,
                        x,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        theme.focus_ring,
                    );
                }
                Ok(true)
            }
            ViewKind::ProgressBar { value } => {
                let width = bounds.size.width.max(0.0);
                let height = bounds.size.height.max(1.0);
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
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    theme.surface_border,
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
                    let a = theme.accent.to_rgba8();
                    let s = theme.secondary_button.to_rgba8();
                    let dr = (i16::from(a.r) - i16::from(s.r)).abs();
                    let dg = (i16::from(a.g) - i16::from(s.g)).abs();
                    let db = (i16::from(a.b) - i16::from(s.b)).abs();
                    let progress_fill = if dr + dg + db < 48 {
                        let bg = theme.background.to_rgba8();
                        let dark_mode = bg.r < 64 && bg.g < 64 && bg.b < 64;
                        if dark_mode {
                            Color::from_rgb8(52, 211, 153)
                        } else {
                            Color::from_rgb8(16, 185, 129)
                        }
                    } else {
                        theme.accent
                    };
                    scene.fill(Fill::NonZero, Affine::IDENTITY, progress_fill, None, &fill);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

/// Vertical presentation offset that centres a short text box inside a
/// fixed-height table row. Layout and hit bounds are never changed.
/// Whether this identity receives the presentation-only vertical centring
/// offset inside a fixed-height table row.
pub(crate) fn is_table_cell_paint_centered(
    renderer: &WidgetRenderer,
    identity: &crate::view::NodePath,
) -> bool {
    renderer.table_cell_row_heights.contains_key(identity)
}

pub(crate) fn table_cell_y_offset(row_height: f32, text_height: f32) -> f32 {
    if !row_height.is_finite() || !text_height.is_finite() {
        return 0.0;
    }
    ((row_height - text_height) * 0.5).max(0.0)
}

#[cfg(test)]
mod table_cell_center_tests {
    use super::table_cell_y_offset;

    #[test]
    fn short_label_is_centred_in_a_fixed_row() {
        assert_eq!(table_cell_y_offset(34.0, 21.0), 6.5);
        assert_eq!(table_cell_y_offset(40.0, 20.0), 10.0);
    }

    #[test]
    fn tall_or_invalid_input_is_a_noop() {
        assert_eq!(table_cell_y_offset(20.0, 34.0), 0.0);
        assert_eq!(table_cell_y_offset(f32::NAN, 21.0), 0.0);
    }
}

#[cfg(test)]
mod decorated_line_height_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn decorated_text_honours_explicit_line_height() {
        let tree = View::TextSized {
            text: "decorated line height probe".to_owned(),
            size: 16,
            role: TextRole::Body,
            line_height: Some(40),
            decoration: Some(crate::view::TextDecoration {
                gradient: Some(([255, 0, 0, 255], [0, 0, 255, 255])),
                stroke: None,
                shadow: None,
                radial: false,
            }),
            text_overflow: None,
            max_lines: None,
            color: None,
        }
        .build()
        .expect("decorated TextSized builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 320,
                    height: 80,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("decorated TextSized paints");
        assert!(
            renderer
                .text_images
                .keys()
                .any(|key| key.text.contains("|lh:")),
            "decorated text dropped its explicit line_height from the layout cache key"
        );
    }
}
