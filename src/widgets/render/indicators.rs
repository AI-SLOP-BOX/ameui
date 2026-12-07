use super::*;
use crate::layout::LayoutBox;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_interactive_indicators(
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
            ViewKind::DatePicker { date, action_id: _ } => {
                let Some((year, month, _day)) = crate::view::parse_iso_date(date) else {
                    return Err("date picker state must use a valid YYYY-MM-DD date".to_owned());
                };
                let displayed_state = states
                    .state_for(&node.identity, DisplayedMonth::new(year, month))
                    .map_err(|error| error.to_string())?;
                let displayed = displayed_state.get();
                let origin_x = x + 4.0;
                let header_y = y + 4.0;
                let header_height = 26.0;
                let grid_y = header_y + header_height + 2.0;
                // REQ-470: the layout now caps the picker at its parent's
                // content width. Derive the seven-column pitch from the
                // measured bounds so the painted grid follows that cap
                // instead of spilling past it. At the intrinsic 232px width
                // this is exactly 32px, so normal-width rendering is
                // unchanged.
                let cell = ((bounds.size.width - 8.0) / 7.0).min(32.0).max(1.0);

                // Header: ◀ / month label / ▶
                let nav_color = theme.secondary_text;
                let prev_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x),
                    f64::from(header_y),
                    f64::from(origin_x + 24.0),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &prev_arrow,
                );
                scene.stroke(&vello::kurbo::Stroke::new(0.75), Affine::IDENTITY, theme.surface_border, None, &prev_arrow);
                self.draw_text(
                    scene,
                    "◀",
                    origin_x + 7.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let next_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x + 7.0 * cell - 24.0),
                    f64::from(header_y),
                    f64::from(origin_x + 7.0 * cell),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &next_arrow,
                );
                scene.stroke(&vello::kurbo::Stroke::new(0.75), Affine::IDENTITY, theme.surface_border, None, &next_arrow);
                self.draw_text(
                    scene,
                    "▶",
                    origin_x + 7.0 * cell - 17.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let label = format!("{} {}", displayed.month_name(), displayed.year);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    origin_x + (7.0 * cell - label_width) * 0.5,
                    header_y + (header_height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );

                // Weekday header: Mon..Sun.
                for (index, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
                    let (text_width, text_height) =
                        self.measure_text(name, theme.caption_font_size);
                    let cell_x = origin_x + index as f32 * cell;
                    self.draw_text(
                        scene,
                        name,
                        cell_x + (cell - text_width) * 0.5,
                        grid_y + (22.0 - text_height) * 0.5,
                        text_width + 2.0,
                        text_height + 2.0,
                        theme.caption_font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                // Day grid: leading blanks + 1..=days.
                let first_weekday = displayed.first_weekday_index();
                let days = crate::view::days_in_month(displayed.year, displayed.month);
                for day in 1..=days {
                    let slot = first_weekday + day - 1;
                    let column = slot % 7;
                    let week = slot / 7;
                    let cell_x = origin_x + column as f32 * cell;
                    let cell_y = grid_y + 22.0 + week as f32 * 30.0;
                    let is_selected =
                        date == &crate::view::iso_date(displayed.year, displayed.month, day);
                    let (cell_width, cell_height) =
                        self.measure_text(&day.to_string(), theme.body_font_size * 0.85);
                    let background = if is_selected {
                        Some(theme.accent)
                    } else {
                        None
                    };
                    if let Some(background) = background {
                        let highlight = RoundedRect::new(
                            f64::from(cell_x + 2.0),
                            f64::from(cell_y),
                            f64::from(cell_x + cell - 2.0),
                            f64::from(cell_y + 28.0),
                            4.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            background,
                            None,
                            &highlight,
                        );
                    }
                    let color = if is_selected {
                        theme.accent_text
                    } else {
                        theme.text
                    };
                    self.draw_text(
                        scene,
                        &day.to_string(),
                        cell_x + (cell - cell_width) * 0.5,
                        cell_y + (28.0 - cell_height) * 0.5,
                        cell_width + 2.0,
                        cell_height + 2.0,
                        theme.body_font_size * 0.85,
                        color,
                        Wrap::None,
                    );
                }

                if !self.preserve_interaction_metadata {
                    self.date_picker_bounds.push(DatePickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        displayed: displayed_state.clone(),
                        origin_x,
                        header_y,
                        header_height,
                        grid_y,
                        cell,
                        first_weekday,
                        days,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            ViewKind::Badge { text, tone } => {
                let font_size = self.theme.caption_font_size;
                // REQ-419: ellipsize to the badge's (parent-clamped) width.
                let fitted = self.fit_text_with_overflow(
                    text,
                    (bounds.size.width - 16.0).max(1.0),
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let text = fitted.as_str();
                let (text_width, text_height) = self.measure_text(text, font_size);
                let pill = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    f64::from(bounds.size.height * 0.5),
                );
                let (fill, text_color) = match tone {
                    BadgeTone::Neutral => (theme.secondary_button, theme.secondary_button_text),
                    BadgeTone::Primary => (theme.accent, theme.accent_text),
                    BadgeTone::Destructive => (theme.destructive_button, theme.destructive_text),
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &pill);
                let badge_border = match tone {
                    BadgeTone::Neutral => Some(theme.surface_border),
                    BadgeTone::Primary => Some(Color::from_rgba8(255, 255, 255, 36)),
                    BadgeTone::Destructive => {
                        let d = theme.destructive_text.to_rgba8();
                        Some(Color::from_rgba8(d.r, d.g, d.b, 72))
                    }
                };
                if let Some(border) = badge_border {
                    scene.stroke(&vello::kurbo::Stroke::new(0.75), Affine::IDENTITY, border, None, &pill);
                }
                self.draw_text(
                    scene,
                    text,
                    x + (bounds.size.width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    text_color,
                    Wrap::None,
                );
                Ok(true)
            }
            ViewKind::Stepper {
                value,
                step,
                min,
                max,
                disabled,
                ..
            } => {
                let button_size = 28.0;
                let value_x = x + button_size + 6.0;
                let value_width = (bounds.size.width - 2.0 * button_size - 12.0).max(8.0);
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.input_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &row,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.input_border,
                    None,
                    &row,
                );
                let minus = vello::kurbo::RoundedRect::new(
                    f64::from(x + 2.0),
                    f64::from(y + 2.0),
                    f64::from(x + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let plus = vello::kurbo::RoundedRect::new(
                    f64::from(value_x + value_width + 6.0 + 2.0),
                    f64::from(y + 2.0),
                    f64::from(value_x + value_width + 6.0 + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let (button_fill, glyph_color) = if *disabled {
                    (theme.disabled_button, theme.disabled_text)
                } else {
                    (theme.secondary_button, theme.secondary_button_text)
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &minus);
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &plus);
                if !*disabled {
                    scene.stroke(&vello::kurbo::Stroke::new(0.75), Affine::IDENTITY, theme.surface_border, None, &minus);
                    scene.stroke(&vello::kurbo::Stroke::new(0.75), Affine::IDENTITY, theme.surface_border, None, &plus);
                }
                let (minus_width, minus_height) = self.measure_text("−", theme.body_font_size);
                self.draw_text(
                    scene,
                    "−",
                    x + (button_size - minus_width) * 0.5,
                    y + (bounds.size.height - minus_height) * 0.5,
                    minus_width + 2.0,
                    minus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let (plus_width, plus_height) = self.measure_text("+", theme.body_font_size);
                let plus_center = value_x + value_width + 6.0 + button_size * 0.5;
                self.draw_text(
                    scene,
                    "+",
                    plus_center - plus_width * 0.5,
                    y + (bounds.size.height - plus_height) * 0.5,
                    plus_width + 2.0,
                    plus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let formatted = if value.fract() == 0.0 {
                    format!("{}", *value as i64)
                } else {
                    format!("{value:.2}")
                };
                // REQ-486: when the row is clamped to a narrow panel the
                // value segment shrinks; ellipsize the number to that segment
                // so it never paints over the −/+ glyphs.
                let fitted = self.fit_text_with_overflow(
                    &formatted,
                    value_width,
                    theme.body_font_size * 0.9,
                    crate::view::TextOverflow::Ellipsis,
                );
                let (text_width, text_height) =
                    self.measure_text(&fitted, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &fitted,
                    value_x + (value_width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.stepper_bounds.push(StepperBounds {
                        id: node.id,
                        value: *value,
                        step: *step,
                        min: *min,
                        max: *max,
                        disabled: *disabled,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if !*disabled && self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(&vello::kurbo::Stroke::new(1.5), Affine::IDENTITY, theme.focus_ring, None, &ring);
                }
                if !*disabled && !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id, identity: node.identity.clone(),
                        is_text_field: false, is_slider: false, is_split_pane: false,
                        is_drag_source: false, is_pagination: false, is_timeline: false,
                    });
                }
                Ok(true)
            }
            ViewKind::Pagination {
                page, total_pages, ..
            } => {
                let button_width = 32.0;
                let focused = self.focused_pagination.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.control_radius,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &row);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &row,
                );
                let draw_nav = |renderer: &mut Self, scene: &mut Scene, glyph: &str, cx: f32| {
                    let (glyph_width, glyph_height) =
                        renderer.measure_text(glyph, theme.body_font_size);
                    renderer.draw_text(
                        scene,
                        glyph,
                        cx - glyph_width * 0.5,
                        y + (bounds.size.height - glyph_height) * 0.5,
                        glyph_width + 2.0,
                        glyph_height + 2.0,
                        theme.body_font_size,
                        theme.secondary_button_text,
                        Wrap::None,
                    );
                };
                draw_nav(self, scene, "◀", x + button_width * 0.5);
                draw_nav(self, scene, "▶", x + bounds.size.width - button_width * 0.5);
                let label = format!("{} / {}", page, total_pages);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    x + (bounds.size.width - label_width) * 0.5,
                    y + (bounds.size.height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.pagination_bounds.push(PaginationBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        page: *page,
                        total_pages: *total_pages,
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
                        is_split_pane: false,
                        is_drag_source: false,
                        is_pagination: true,
                        is_timeline: false,
                    });
                }
                Ok(true)
            }
            ViewKind::Accordion {
                header,
                expanded: initial_expanded,
                ..
            } => {
                let expanded = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*initial_expanded);
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let header_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + 36.0),
                    theme.control_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if hovered.get() { theme.secondary_button_hover } else { theme.surface },
                    None,
                    &header_rect,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &header_rect,
                );
                let chevron = if expanded { "⌄" } else { "›" };
                let (chevron_width, chevron_height) =
                    self.measure_text(chevron, theme.body_font_size);
                self.draw_text(
                    scene,
                    chevron,
                    x + 10.0,
                    y + (36.0 - chevron_height) * 0.5,
                    chevron_width + 2.0,
                    chevron_height + 2.0,
                    theme.body_font_size,
                    theme.secondary_text,
                    Wrap::None,
                );
                let (label_width, label_height) = self.measure_text(header, theme.body_font_size);
                self.draw_text(
                    scene,
                    header,
                    x + 34.0,
                    y + (36.0 - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.accordion_bounds.push(AccordionBounds {
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        header_height: 36.0,
                        hovered,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if expanded {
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
                            y + 36.0,
                            canvas,
                        )?;
                    }
                }
                Ok(true)
            }
            ViewKind::ColorPicker {
                color,
                action_id: _,
            } => {
                let Some(rgb) = crate::view::hex_to_rgb(color) else {
                    return Err("color picker state must use #RRGGBB".to_owned());
                };
                let (hue, saturation, value_channel) = rgb_to_hsv(rgb);
                let area_x = x + 4.0;
                let area_y = y + 4.0;
                let area_width = (bounds.size.width - 8.0).max(1.0);
                let area_height = 148.0_f32.min(bounds.size.height - 24.0).max(1.0);
                let hue_y = area_y + area_height + 8.0;
                let hue_height = 12.0;
                let hue_width = (bounds.size.width - 8.0).max(1.0);

                // Saturation/value field: hue base, white overlay left-to-right,
                // black overlay top-to-bottom.
                let hue_color = hsv_to_rgb(hue, 1.0, 1.0);
                let base =
                    vello::peniko::Color::from_rgb8(hue_color[0], hue_color[1], hue_color[2]);
                let field = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(area_y),
                    f64::from(area_x + area_width),
                    f64::from(area_y + area_height),
                    4.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, base, None, &field);
                let white = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x + area_width), f64::from(area_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(255, 255, 255, 255)),
                    (1.0, vello::peniko::Color::from_rgba8(255, 255, 255, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &white, None, &field);
                let black = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x), f64::from(area_y + area_height)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(0, 0, 0, 0)),
                    (1.0, vello::peniko::Color::from_rgba8(0, 0, 0, 255)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &black, None, &field);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &field,
                );
                // SV cursor. Clamp the center by its radius so the white
                // handle never spills past the field's top/right edges for
                // highly saturated/bright colors (REQ-417).
                let cursor_radius = 5.0_f32;
                let (cursor_x, cursor_y) = crate::widgets::clamp_picker_cursor_position(
                    area_x + saturation * area_width,
                    area_y + (1.0 - value_channel) * area_height,
                    area_x,
                    area_y,
                    area_width,
                    area_height,
                    cursor_radius,
                );
                let cursor = vello::kurbo::Circle::new(
                    (f64::from(cursor_x), f64::from(cursor_y)),
                    f64::from(cursor_radius),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &cursor,
                );
                // Hue rainbow bar.
                let hue_bar = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(hue_y),
                    f64::from(area_x + hue_width),
                    f64::from(hue_y + hue_height),
                    4.0,
                );
                let rainbow = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(hue_y)),
                    (f64::from(area_x + hue_width), f64::from(hue_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                    (1.0 / 6.0, vello::peniko::Color::from_rgb8(255, 255, 0)),
                    (2.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 0)),
                    (3.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 255)),
                    (4.0 / 6.0, vello::peniko::Color::from_rgb8(0, 0, 255)),
                    (5.0 / 6.0, vello::peniko::Color::from_rgb8(255, 0, 255)),
                    (1.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &rainbow, None, &hue_bar);
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &hue_bar,
                );
                let hue_x = area_x + (hue / 360.0) * hue_width;
                let hue_cursor = vello::kurbo::RoundedRect::new(
                    f64::from(hue_x - 2.5),
                    f64::from(hue_y - 2.0),
                    f64::from(hue_x + 2.5),
                    f64::from(hue_y + hue_height + 2.0),
                    2.0,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &hue_cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &hue_cursor,
                );
                if !self.preserve_interaction_metadata {
                    self.color_picker_bounds.push(ColorPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        color: color.clone(),
                        area_x,
                        area_y,
                        area_width,
                        area_height,
                        hue_x: area_x,
                        hue_y,
                        hue_width,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x - 3.0),
                        f64::from(y - 3.0),
                        f64::from(x + bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height + 3.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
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
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
