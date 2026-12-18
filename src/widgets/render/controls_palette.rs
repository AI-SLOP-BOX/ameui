// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;
use crate::layout::LayoutBox;

impl WidgetRenderer {
    pub(super) fn paint_select_or_palette(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Select {
                selected,
                options,
                disabled,
                searchable: select_searchable,
                ..
            } => {
                let width = bounds.size.width.max(1.0);
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + bounds.size.height),
                    7.0,
                );
                let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        theme.secondary_button
                    },
                    None,
                    &rect,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if focused { 1.5 } else { 1.0 }),
                    Affine::IDENTITY,
                    if focused {
                        theme.focus_ring
                    } else {
                        theme.input_border
                    },
                    None,
                    &rect,
                );
                let label = options
                    .iter()
                    .find(|option| &option.id == selected)
                    .map_or("", |option| option.label.as_str());
                let font_size = theme.body_font_size;
                let (text_width, text_height) = self.measure_text(label, font_size);
                self.draw_text(
                    scene,
                    label,
                    x + 12.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    (width - 40.0).max(1.0),
                    text_height + 2.0,
                    font_size,
                    if *disabled {
                        theme.disabled_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
                let arrow_x = x + width - 18.0;
                let arrow_y = y + bounds.size.height / 2.0;
                let arrow = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((arrow_x - 4.0, arrow_y - 2.0).into()),
                    vello::kurbo::PathEl::LineTo((arrow_x, arrow_y + 2.0).into()),
                    vello::kurbo::PathEl::LineTo((arrow_x + 4.0, arrow_y - 2.0).into()),
                ]);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.5),
                    Affine::IDENTITY,
                    theme.secondary_text,
                    None,
                    &arrow,
                );
                if !self.preserve_interaction_metadata {
                    self.select_bounds.push(SelectBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        selected: selected.clone(),
                        options: options.clone(),
                        disabled: *disabled,
                        searchable: *select_searchable,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                        menu_x: x,
                        menu_y: y + bounds.size.height + 4.0,
                        menu_width: width,
                        menu_scale: 1.0,
                        menu_start: 0,
                        visible_count: options.len(),
                        menu_filtered: (0..options.len()).collect(),
                        search_ime_cursor_rect: None,
                    });
                    if !disabled {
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
                }
                let _ = text_width;
                Ok(true)
            }
            ViewKind::CommandPalette {
                commands,
                placeholder,
                autofocus,
                ..
            } => {
                // REQ-481: paint from the clamped layout bounds. The old
                // 320px floor made the panel (and its rows) spill past a
                // narrow parent even after layout was capped to 100%.
                let width = bounds.size.width.max(1.0);
                let height = bounds.size.height;
                let state = states
                    .state_for(&node.identity, crate::view::CommandPaletteState::default())
                    .ok();
                let (query, selected, recent) = state
                    .map(|state| {
                        let value = state.get();
                        (value.query, value.selected, value.recent)
                    })
                    .unwrap_or_default();
                let filtered = crate::widgets::palette_filter(commands, &query, &recent);
                let preview_text =
                    crate::widgets::palette_preview_text(commands, &filtered, selected);
                let preview_height = if preview_text.is_some() {
                    crate::widgets::PALETTE_PREVIEW_ROW_HEIGHT
                } else {
                    0.0
                };
                let rows_area =
                    height - crate::widgets::PALETTE_QUERY_ROW_HEIGHT - 12.0 - preview_height;
                let visible_rows = ((rows_area / crate::widgets::PALETTE_ROW_HEIGHT).floor()
                    as usize)
                    .min(crate::widgets::PALETTE_MAX_ROWS);

                let panel_radius = 12.0;
                let panel = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    panel_radius,
                );
                let pal_shadow = crate::view::SoftShadowSpec::new([0.0, 10.0], 24.0, 64, 40.0, 28);
                shadow_paint::paint_soft_shadow(
                    scene,
                    &pal_shadow,
                    x,
                    y,
                    width,
                    height,
                    panel_radius as f32,
                );
                // REQ-751: translucent surface lets backdrop/liquid_glass tint
                // bleed subtly through while keeping text legible.
                let surf = theme.surface.to_rgba8();
                let panel_fill = Color::from_rgba8(surf.r, surf.g, surf.b, 224);
                scene.fill(Fill::NonZero, Affine::IDENTITY, panel_fill, None, &panel);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &panel,
                );

                let focused = self.active_palette.as_ref() == Some(&node.identity);
                // REQ-751: seamless borderless search header with magnifying glass
                // icon and a 1px bottom divider instead of a heavy focus box.
                let header_h = crate::widgets::PALETTE_QUERY_ROW_HEIGHT;
                let icon_cx = f64::from(x + 18.0);
                let icon_cy = f64::from(y + header_h * 0.5 - 1.0);
                let icon_color = if focused {
                    theme.text.with_alpha(0.85)
                } else {
                    theme.secondary_text
                };
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.5),
                    Affine::IDENTITY,
                    icon_color,
                    None,
                    &vello::kurbo::Circle::new((icon_cx, icon_cy), 5.0),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.5),
                    Affine::IDENTITY,
                    icon_color,
                    None,
                    &vello::kurbo::Line::new(
                        (icon_cx + 3.6, icon_cy + 3.6),
                        (icon_cx + 7.2, icon_cy + 7.2),
                    ),
                );
                let divider_y = f64::from(y + header_h);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &Rect::new(f64::from(x), divider_y - 1.0, f64::from(x + width), divider_y),
                );
                let text_left = x + 36.0;
                let empty_query = query.is_empty() && self.palette_preedit.is_empty();
                let query_text = crate::widgets::palette_query_display_text(
                    &query,
                    &self.palette_preedit,
                    placeholder.as_deref(),
                );
                let font_size = theme.body_font_size;
                let query_width = (width - 48.0).max(1.0);
                let query_text = self.fit_text_with_overflow(
                    &query_text,
                    query_width,
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let (_, query_text_height) = self.measure_text(&query_text, font_size);
                let query_top = y + (header_h - query_text_height) / 2.0;
                self.draw_text(
                    scene,
                    &query_text,
                    text_left,
                    query_top,
                    query_width,
                    query_text_height + 2.0,
                    font_size,
                    if empty_query {
                        theme.secondary_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
                let (caret_rect, ime_cursor_rect) = if focused {
                    let full_query = format!("{query}{}", self.palette_preedit);
                    let caret_local_x = if full_query.is_empty() {
                        0.0
                    } else {
                        self.single_line_caret_x(
                            &full_query,
                            font_size,
                            query_width,
                            full_query.len(),
                            Affinity::Before,
                        )
                        .unwrap_or_else(|| self.measure_text(&full_query, font_size).0)
                    };
                    let ime_anchor_local_x = if self.palette_preedit.is_empty() {
                        caret_local_x
                    } else if query.is_empty() {
                        0.0
                    } else {
                        self.single_line_caret_x(
                            &full_query,
                            font_size,
                            query_width,
                            query.len(),
                            Affinity::Before,
                        )
                        .unwrap_or_else(|| self.measure_text(&query, font_size).0)
                    };
                    let h = query_text_height.max(font_size * 1.35);
                    (
                        Some((
                            (text_left + caret_local_x).min(text_left + query_width),
                            query_top,
                            1.0,
                            h,
                        )),
                        Some((
                            (text_left + ime_anchor_local_x).min(text_left + query_width),
                            query_top,
                            1.0,
                            h,
                        )),
                    )
                } else {
                    (None, None)
                };
                if let Some((caret_x, caret_y, _caret_w, caret_h)) = caret_rect
                    && (self.caret_visible || !self.palette_preedit.is_empty())
                {
                    let caret_color = if self.palette_preedit.is_empty() {
                        theme.text
                    } else {
                        theme.ime_underline
                    };
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        caret_color,
                        None,
                        &Rect::new(
                            f64::from(caret_x),
                            f64::from(caret_y),
                            f64::from(caret_x + 1.5),
                            f64::from(caret_y + caret_h),
                        ),
                    );
                }
                if focused && !self.palette_preedit.is_empty() {
                    let full_query = format!("{query}{}", self.palette_preedit);
                    let start_x = if query.is_empty() {
                        0.0
                    } else {
                        self.single_line_caret_x(
                            &full_query,
                            font_size,
                            query_width,
                            query.len(),
                            Affinity::Before,
                        )
                        .unwrap_or_else(|| self.measure_text(&query, font_size).0)
                    };
                    let end_x = self
                        .single_line_caret_x(
                            &full_query,
                            font_size,
                            query_width,
                            full_query.len(),
                            Affinity::Before,
                        )
                        .unwrap_or_else(|| self.measure_text(&full_query, font_size).0);
                    let underline_left = text_left + start_x.min(end_x).min(query_width);
                    let underline_right =
                        (text_left + start_x.max(end_x).min(query_width)).max(underline_left + 1.0);
                    let underline_top = query_top + query_text_height - 2.0;
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.ime_underline,
                        None,
                        &Rect::new(
                            f64::from(underline_left),
                            f64::from(underline_top),
                            f64::from(underline_right),
                            f64::from(underline_top + 2.0),
                        ),
                    );
                }

                if filtered.is_empty() && !empty_query {
                    let empty_width = (width - 24.0).max(1.0);
                    let message = self.fit_text_with_overflow(
                        "No matching commands",
                        empty_width,
                        font_size,
                        crate::view::TextOverflow::Ellipsis,
                    );
                    self.draw_text(
                        scene,
                        &message,
                        x + 12.0,
                        y + crate::widgets::PALETTE_QUERY_ROW_HEIGHT + 6.0,
                        empty_width,
                        crate::widgets::PALETTE_ROW_HEIGHT,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                if let Some(preview) = &preview_text {
                    let preview_y = y + height - crate::widgets::PALETTE_PREVIEW_ROW_HEIGHT - 4.0;
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.input_background,
                        None,
                        &RoundedRect::new(
                            f64::from(x + 8.0),
                            f64::from(preview_y),
                            f64::from(x + width - 8.0),
                            f64::from(preview_y + crate::widgets::PALETTE_PREVIEW_ROW_HEIGHT - 4.0),
                            5.0,
                        ),
                    );
                    let preview_width = (width - 32.0).max(1.0);
                    let preview = self.fit_text_with_overflow(
                        preview,
                        preview_width,
                        theme.caption_font_size,
                        crate::view::TextOverflow::Ellipsis,
                    );
                    self.draw_text(
                        scene,
                        &preview,
                        x + 16.0,
                        preview_y + 2.0,
                        preview_width,
                        crate::widgets::PALETTE_PREVIEW_ROW_HEIGHT - 6.0,
                        theme.caption_font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                let selected_clamped = selected.min(filtered.len().saturating_sub(1));
                let scroll_offset = if visible_rows == 0 || selected_clamped < visible_rows {
                    0
                } else {
                    selected_clamped + 1 - visible_rows
                };
                for (visible_row, (filtered_index, &command_index)) in filtered
                    .iter()
                    .enumerate()
                    .skip(scroll_offset)
                    .take(visible_rows)
                    .enumerate()
                {
                    let Some(command) = commands.get(command_index) else {
                        continue;
                    };
                    let row_y = y
                        + crate::widgets::PALETTE_QUERY_ROW_HEIGHT
                        + crate::widgets::PALETTE_ROW_HEIGHT * visible_row as f32;
                    if filtered_index == selected_clamped && !command.disabled {
                        let highlight = RoundedRect::new(
                            f64::from(x + 6.0),
                            f64::from(row_y + 1.0),
                            f64::from(x + width - 6.0),
                            f64::from(row_y + crate::widgets::PALETTE_ROW_HEIGHT - 1.0),
                            7.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.secondary_button,
                            None,
                            &highlight,
                        );
                    }
                    // REQ-481: reserve at most 30% for the hint, then fit the
                    // command label into the space that remains. Both are
                    // ellipsized so neither paints outside the clamped panel.
                    let hint_budget = width * 0.3;
                    let hint_text = command.hint.as_deref().map(|hint| {
                        self.fit_text_with_overflow(
                            hint,
                            hint_budget,
                            font_size,
                            crate::view::TextOverflow::Ellipsis,
                        )
                    });
                    let hint_width = hint_text
                        .as_deref()
                        .map(|hint| self.measure_text(hint, font_size).0)
                        .unwrap_or(0.0);
                    let has_icon = command
                        .icon
                        .as_deref()
                        .is_some_and(|icon| !icon.is_empty());
                    let icon_offset = if has_icon { 22.0 } else { 0.0 };
                    if let Some(icon) = command.icon.as_deref().filter(|i| !i.is_empty()) {
                        let (_, icon_h) = self.measure_text(icon, font_size);
                        self.draw_text(
                            scene,
                            icon,
                            x + 12.0,
                            row_y + (crate::widgets::PALETTE_ROW_HEIGHT - icon_h) / 2.0,
                            18.0,
                            icon_h + 2.0,
                            font_size,
                            if command.disabled {
                                theme.disabled_text
                            } else {
                                theme.secondary_text
                            },
                            Wrap::None,
                        );
                    }
                    let label_width = (width - hint_width - 24.0 - icon_offset).max(1.0);
                    let display_label = match command.category.as_deref() {
                        Some(cat) if !cat.is_empty() => format!("{cat}: {}", command.label),
                        _ => command.label.clone(),
                    };
                    let label = self.fit_text_with_overflow(
                        &display_label,
                        label_width,
                        font_size,
                        crate::view::TextOverflow::Ellipsis,
                    );
                    let (_, label_height) = self.measure_text(&label, font_size);
                    self.draw_text(
                        scene,
                        &label,
                        x + 12.0 + icon_offset,
                        row_y + (crate::widgets::PALETTE_ROW_HEIGHT - label_height) / 2.0,
                        label_width,
                        label_height + 2.0,
                        font_size,
                        if command.disabled {
                            theme.disabled_text
                        } else {
                            theme.text
                        },
                        Wrap::None,
                    );
                    if let Some(hint) = &hint_text {
                        let (_, hint_height) = self.measure_text(hint, font_size);
                        self.draw_text(
                            scene,
                            hint,
                            x + width - hint_width - 12.0,
                            row_y + (crate::widgets::PALETTE_ROW_HEIGHT - hint_height) / 2.0,
                            (hint_width + 2.0).max(1.0),
                            hint_height + 2.0,
                            font_size,
                            theme.secondary_text,
                            Wrap::None,
                        );
                    }
                }

                if !self.preserve_interaction_metadata {
                    self.palette_bounds.push(CommandPaletteBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        commands: commands.clone(),
                        autofocus: *autofocus,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                        ime_cursor_rect,
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
