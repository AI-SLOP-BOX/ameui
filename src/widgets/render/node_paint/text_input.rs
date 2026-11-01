use super::*;

fn selection_line_rect(start_x: f32, end_x: f32, line_top: f32, line_height: f32) -> Rect {
    Rect::new(
        f64::from(start_x),
        f64::from(line_top),
        f64::from(end_x),
        f64::from(line_top + line_height.max(1.0)),
    )
}

fn ime_underline_rect(
    start_x: f32,
    end_x: f32,
    line_top: f32,
    line_height: f32,
    font_size: f32,
) -> Rect {
    let bottom = line_top + line_height.max(1.0);
    let thickness = (font_size * 0.08).clamp(1.0, 2.0);
    Rect::new(
        f64::from(start_x),
        f64::from(bottom - thickness),
        f64::from(end_x.max(start_x + 1.0)),
        f64::from(bottom),
    )
}

pub(super) struct TextInputPaintContext<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) theme: &'a Theme,
    pub(super) states: &'a mut ViewStateStore,
}

impl WidgetRenderer {
    pub(super) fn paint_text_input(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        context: TextInputPaintContext<'_>,
    ) -> Result<(), String> {
        let TextInputPaintContext {
            x,
            y,
            width,
            height,
            theme,
            states,
        } = context;
        let font_size = theme.typography.input_size as f32;
        let line_height = font_size * TEXT_LINE_HEIGHT_FACTOR;
        let single_line_origin_y = y + ((height - line_height) * 0.5).max(4.0);
        let single_line_content_height = (height - 12.0).max(line_height + 2.0);
        let (prefix, suffix, clearable, allow_reveal, underline) = match &node.kind {
            ViewKind::TextField {
                prefix,
                suffix,
                clearable,
                allow_reveal,
                underline,
                ..
            } => (
                prefix.as_deref(),
                suffix.as_deref(),
                *clearable,
                *allow_reveal,
                *underline,
            ),
            _ => (None, None, false, false, false),
        };
        match &node.kind {
            ViewKind::TextField {
                value, placeholder, ..
            }
            | ViewKind::TextArea {
                value, placeholder, ..
            } => {
                let multiline = matches!(&node.kind, ViewKind::TextArea { .. });
                let invalid = matches!(&node.kind, ViewKind::TextField { invalid: true, .. });
                let password = matches!(&node.kind, ViewKind::TextField { password: true, .. });
                let clearable = clearable && !multiline && !value.is_empty();
                let editor = states
                    .state_for(&node.identity, TextEditorState::default())
                    .map_err(|error| error.to_string())?;
                editor.update(|state| state.synchronize_controlled_value(value));
                // Keep `password` as the security/accessibility policy. Reveal
                // changes only the paint and caret mapping for this field.
                let password_revealed = password && allow_reveal && editor.get().password_revealed;
                let masked = password && !password_revealed;
                let focused = self.focused_text_field.as_ref() == Some(&node.identity);
                if focused && !underline && theme.focus_ring.to_rgba8().a > 0 {
                    paint_focus_ring(
                        scene,
                        x,
                        y,
                        width,
                        height,
                        theme.input_radius,
                        theme.focus_ring,
                    );
                }
                let field_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    theme.input_radius,
                );
                let border_color = if invalid {
                    theme.destructive_text
                } else {
                    theme.input_border
                };
                if underline {
                    let rule_color = if invalid {
                        theme.destructive_text
                    } else if focused {
                        theme.focus_ring
                    } else {
                        theme.input_border
                    };
                    if rule_color.to_rgba8().a > 0 && width > 0.0 && height > 0.0 {
                        let rule = Rect::new(
                            f64::from(x),
                            f64::from(y + height - 1.0),
                            f64::from(x + width),
                            f64::from(y + height),
                        );
                        scene.fill(Fill::NonZero, Affine::IDENTITY, rule_color, None, &rule);
                    }
                } else if border_color.to_rgba8().a > 0 {
                    let field_border = RoundedRect::new(
                        f64::from(x - 1.0),
                        f64::from(y - 1.0),
                        f64::from(x + width + 1.0),
                        f64::from(y + height + 1.0),
                        theme.input_radius + 1.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        border_color,
                        None,
                        &field_border,
                    );
                }
                if !underline && theme.input_background.to_rgba8().a > 0 {
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.input_background,
                        None,
                        &field_rect,
                    );
                }
                let prefix_width =
                    prefix.map_or(0.0, |text| self.measure_text(text, font_size).0 + 8.0);
                let clear_width = if clearable { 28.0 } else { 0.0 };
                let reveal_width = if password && allow_reveal && !multiline {
                    28.0
                } else {
                    0.0
                };
                let content_left = x + 6.0 + prefix_width;
                let reveal_left = x + width - 6.0 - reveal_width;
                let clear_left = reveal_left - if clearable { 4.0 + clear_width } else { 0.0 };
                let suffix_right = if clearable || reveal_width > 0.0 {
                    clear_left - 4.0
                } else {
                    x + width - 6.0
                };
                let content_right = if let Some(suffix) = suffix {
                    suffix_right - self.measure_text(suffix, font_size).0 - 8.0
                } else if clearable || reveal_width > 0.0 {
                    clear_left - 8.0
                } else {
                    x + width - 6.0
                };
                let content_width = (content_right - content_left).max(1.0);
                let clear_button_bounds = clearable.then_some([
                    clear_left,
                    y + ((height - 28.0).max(0.0) * 0.5),
                    28.0_f32.min(width.max(0.0)),
                    28.0_f32.min(height.max(0.0)),
                ]);
                let reveal_button_bounds = (reveal_width > 0.0).then_some([
                    reveal_left,
                    y + ((height - 28.0).max(0.0) * 0.5),
                    28.0_f32.min(width.max(0.0)),
                    28.0_f32.min(height.max(0.0)),
                ]);
                // Prefix and suffix are fixed adornments inside the same field
                // surface; the editable text gets only the space between them.
                if let Some(prefix) = prefix {
                    self.draw_text(
                        scene,
                        prefix,
                        x + 12.0,
                        single_line_origin_y,
                        prefix_width.max(1.0),
                        single_line_content_height,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }
                if let Some(suffix) = suffix {
                    let suffix_text_width = self.measure_text(suffix, font_size).0;
                    self.draw_text(
                        scene,
                        suffix,
                        suffix_right - suffix_text_width,
                        single_line_origin_y,
                        suffix_text_width.max(1.0),
                        single_line_content_height,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }
                if let Some([clear_x, clear_y, clear_width, clear_height]) = clear_button_bounds {
                    let center = (
                        f64::from(clear_x + clear_width * 0.5),
                        f64::from(clear_y + clear_height * 0.5),
                    );
                    let cross = vello::kurbo::Line::new(
                        (center.0 - 4.0, center.1 - 4.0),
                        (center.0 + 4.0, center.1 + 4.0),
                    );
                    let other_cross = vello::kurbo::Line::new(
                        (center.0 + 4.0, center.1 - 4.0),
                        (center.0 - 4.0, center.1 + 4.0),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.8),
                        Affine::IDENTITY,
                        theme.secondary_text,
                        None,
                        &cross,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.8),
                        Affine::IDENTITY,
                        theme.secondary_text,
                        None,
                        &other_cross,
                    );
                }
                if let Some([eye_x, eye_y, eye_width, eye_height]) = reveal_button_bounds {
                    let center = (
                        f64::from(eye_x + eye_width * 0.5),
                        f64::from(eye_y + eye_height * 0.5),
                    );
                    let eye = Circle::new(center, 7.0);
                    let pupil = Circle::new(center, if password_revealed { 2.2 } else { 3.2 });
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.secondary_text,
                        None,
                        &eye,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.secondary_text,
                        None,
                        &pupil,
                    );
                    if !password_revealed {
                        let slash = vello::kurbo::Line::new(
                            (center.0 - 6.0, center.1 + 6.0),
                            (center.0 + 6.0, center.1 - 6.0),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(1.6),
                            Affine::IDENTITY,
                            theme.secondary_text,
                            None,
                            &slash,
                        );
                    }
                }
                let mut editor_value = editor.get();
                let (composed_value, caret) = compose_preedit(value, &editor_value);
                let display_value = if masked {
                    mask_password_text(&composed_value)
                } else {
                    composed_value.clone()
                };
                let visible_value = if masked {
                    mask_password_text(value)
                } else {
                    value.clone()
                };
                let caret_index = if masked {
                    mask_password_offset(&composed_value, caret)
                } else {
                    clamp_boundary(&display_value, caret)
                };
                let (caret_line, caret_line_start) = line_at_byte(&display_value, caret_index);
                let caret_layout = multiline
                    .then(|| {
                        self.text_area_cursor_position(
                            &display_value,
                            content_width,
                            caret_index,
                            font_size,
                            editor_value.cursor_affinity,
                        )
                    })
                    .flatten();
                let caret_line_height = caret_layout.map_or(line_height, |p| p.2);
                let caret_x = caret_layout.map_or_else(
                    || {
                        self.text_field_cursor_position(
                            &display_value,
                            content_width,
                            caret_index,
                            font_size,
                            0.0,
                            editor_value.cursor_affinity,
                        )
                        .unwrap_or_else(|| {
                            self.measure_text(
                                &display_value[caret_line_start..caret_index],
                                font_size,
                            )
                            .0
                        })
                    },
                    |position| position.0,
                );
                let full_text_width = self.measure_text(&display_value, font_size).0;
                let content_height = if multiline {
                    self.text_area_content_height(&display_value, content_width, font_size)
                        .max((height - 24.0).max(24.0))
                } else {
                    single_line_content_height
                };
                let max_vertical_scroll = if multiline {
                    (content_height - (height - 24.0).max(1.0)).max(0.0)
                } else {
                    0.0
                };
                let mut vertical_scroll =
                    editor_value.vertical_scroll.clamp(0.0, max_vertical_scroll);
                if multiline && focused {
                    let caret_top = caret_layout.map_or(caret_line as f32 * line_height, |p| p.1);
                    let viewport_height = (height - 24.0).max(1.0);
                    if caret_top < vertical_scroll {
                        vertical_scroll = caret_top.max(0.0);
                    } else if caret_top + caret_line_height > vertical_scroll + viewport_height {
                        vertical_scroll = (caret_top + caret_line_height - viewport_height)
                            .clamp(0.0, max_vertical_scroll);
                    }
                }
                if vertical_scroll != editor_value.vertical_scroll {
                    editor.update(|state| state.vertical_scroll = vertical_scroll);
                    editor_value = editor.get();
                    vertical_scroll = editor_value.vertical_scroll;
                }
                let horizontal_scroll = if multiline {
                    0.0
                } else {
                    visible_text_scroll(
                        editor_value.horizontal_scroll,
                        caret_x,
                        full_text_width,
                        content_width,
                        focused,
                    )
                };
                if horizontal_scroll != editor_value.horizontal_scroll {
                    editor.update(|state| state.horizontal_scroll = horizontal_scroll);
                    editor_value = editor.get();
                }
                let shown = if display_value.is_empty() {
                    placeholder.as_str()
                } else {
                    display_value.as_str()
                };
                let text_color = if display_value.is_empty() {
                    theme.placeholder_text
                } else {
                    theme.text
                };
                let clip_rect = Rect::new(
                    f64::from(if multiline { x + 6.0 } else { content_left }),
                    f64::from(y + if multiline { 12.0 } else { 5.0 }),
                    f64::from(if multiline {
                        (x + width - 6.0).max(x + 12.0)
                    } else {
                        content_right.max(content_left)
                    }),
                    f64::from(y + height - if multiline { 12.0 } else { 5.0 }),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                let (selection_start, selection_end) = selection_range(&editor_value, value);
                let (selection_start, selection_end) = if masked {
                    (
                        mask_password_offset(value, selection_start),
                        mask_password_offset(value, selection_end),
                    )
                } else {
                    (selection_start, selection_end)
                };
                if focused && selection_start != selection_end {
                    if multiline {
                        for (start_x, line_top, span_width, line_height) in self
                            .text_area_selection_spans(
                                &visible_value,
                                content_width,
                                selection_start,
                                selection_end,
                                font_size,
                            )
                        {
                            let rect = Rect::new(
                                f64::from(
                                    if multiline { x + 6.0 } else { content_left } + start_x,
                                ),
                                f64::from(y + 12.0 + line_top - vertical_scroll),
                                f64::from(
                                    if multiline { x + 6.0 } else { content_left }
                                        + start_x
                                        + span_width,
                                ),
                                f64::from(y + 12.0 + line_top + line_height - vertical_scroll),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.selection,
                                None,
                                &rect,
                            );
                        }
                    } else {
                        let start_x = x
                            + if multiline { 12.0 } else { content_left - x }
                            + self
                                .text_field_cursor_position(
                                    &visible_value,
                                    content_width,
                                    selection_start,
                                    font_size,
                                    0.0,
                                    Affinity::Before,
                                )
                                .unwrap_or_else(|| {
                                    self.measure_text(&visible_value[..selection_start], font_size)
                                        .0
                                })
                            - horizontal_scroll;
                        let end_x = x
                            + if multiline { 12.0 } else { content_left - x }
                            + self
                                .text_field_cursor_position(
                                    &visible_value,
                                    content_width,
                                    selection_end,
                                    font_size,
                                    0.0,
                                    Affinity::Before,
                                )
                                .unwrap_or_else(|| {
                                    self.measure_text(&visible_value[..selection_end], font_size)
                                        .0
                                })
                            - horizontal_scroll;
                        // Use the same font-derived line box as the text and caret so
                        // larger accessibility text does not outgrow its highlight.
                        let selection_rect =
                            selection_line_rect(start_x, end_x, single_line_origin_y, line_height);
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &selection_rect,
                        );
                    }
                }
                if multiline {
                    self.draw_text_with_scroll(
                        scene,
                        shown,
                        x + 12.0,
                        y + 12.0,
                        width - 24.0,
                        (height - 24.0).max(24.0),
                        font_size,
                        text_color,
                        Wrap::WordOrGlyph,
                        Scroll::new(0, vertical_scroll * self.scale_factor, 0.0),
                    );
                } else {
                    self.draw_text(
                        scene,
                        shown,
                        content_left - horizontal_scroll,
                        single_line_origin_y,
                        content_width,
                        single_line_content_height,
                        font_size,
                        text_color,
                        Wrap::None,
                    );
                }
                if focused && !editor_value.preedit.is_empty() {
                    let (composition_start, _) = selection_range(&editor_value, value);
                    let visible_composition_start = if masked {
                        mask_password_offset(value, composition_start)
                    } else {
                        composition_start
                    };
                    let (composition_line, line_start) =
                        line_at_byte(&visible_value, visible_composition_start);
                    let preedit_layout = multiline
                        .then(|| {
                            self.text_area_cursor_position(
                                &visible_value,
                                content_width,
                                visible_composition_start,
                                font_size,
                                Affinity::Before,
                            )
                        })
                        .flatten();
                    let start_x = x
                        + if multiline { 12.0 } else { content_left - x }
                        + preedit_layout.map_or_else(
                            || {
                                self.text_field_cursor_position(
                                    &visible_value,
                                    content_width,
                                    visible_composition_start,
                                    font_size,
                                    0.0,
                                    Affinity::Before,
                                )
                                .unwrap_or_else(|| {
                                    self.measure_text(
                                        &visible_value[line_start..visible_composition_start],
                                        font_size,
                                    )
                                    .0
                                })
                            },
                            |position| position.0,
                        )
                        - horizontal_scroll;
                    let preedit_display = if masked {
                        mask_password_text(&editor_value.preedit)
                    } else {
                        editor_value.preedit.clone()
                    };
                    let end_x = start_x + self.measure_text(&preedit_display, font_size).0;
                    let preedit_line_height =
                        preedit_layout.map_or(line_height, |position| position.2);
                    let line_y = y + if multiline {
                        12.0 + preedit_layout.map_or(composition_line as f32 * line_height, |p| p.1)
                            - vertical_scroll
                    } else {
                        single_line_origin_y - y
                    };
                    let underline =
                        ime_underline_rect(start_x, end_x, line_y, preedit_line_height, font_size);
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &underline,
                    );
                }
                if focused && self.caret_visible {
                    let caret_x = (if multiline { x + 6.0 } else { content_left }) + caret_x
                        - horizontal_scroll;
                    let caret_y = y + if multiline {
                        12.0 + caret_layout.map_or(caret_line as f32 * line_height, |p| p.1)
                            - vertical_scroll
                    } else {
                        single_line_origin_y - y
                    };
                    let caret_rect = Rect::new(
                        f64::from(caret_x),
                        f64::from(caret_y),
                        f64::from(caret_x + 1.0),
                        f64::from(caret_y + caret_line_height),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.text,
                        None,
                        &caret_rect,
                    );
                }
                scene.pop_layer();
                if self.should_record_interaction_metadata() {
                    let has_selection = {
                        let editor_state = editor.get();
                        let (start, end) = selection_range(&editor_state, value);
                        start != end
                    };
                    self.text_field_bounds.push(TextFieldBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: value.clone(),
                        password,
                        masked,
                        clear_button_bounds,
                        reveal_button_bounds,
                        multiline,
                        editable: true,
                        editor,
                        x,
                        y,
                        width,
                        height,
                        content_x: content_left,
                        content_width,
                        ime_bounds: [x, y, width, height],
                        ime_transform: self.paint_transform,
                        clips: self.active_clips.clone(),
                    });
                    // Editable fields get a built-in editing menu so basic
                    // mouse-only clipboard operations do not require each app
                    // to wrap every TextField in a custom ContextMenu.
                    self.context_menu_bounds.push(ContextMenuBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        items: vec![
                            crate::view::ContextMenuItem::new("__ame_text_edit.cut", "Cut")
                                .disabled(!has_selection || password),
                            crate::view::ContextMenuItem::new("__ame_text_edit.copy", "Copy")
                                .disabled(!has_selection || password),
                            crate::view::ContextMenuItem::new("__ame_text_edit.paste", "Paste"),
                            crate::view::ContextMenuItem::separator(),
                            crate::view::ContextMenuItem::new(
                                "__ame_text_edit.select_all",
                                "Select All",
                            ),
                        ],
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: true,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
            }
            _ => return Err("paint_text_input called for a non-text-input view".to_owned()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::{ime_underline_rect, selection_line_rect};

    #[test]
    fn selection_and_ime_decorations_follow_the_font_line_box() {
        let small = selection_line_rect(3.0, 20.0, 11.0, 24.3);
        let large = selection_line_rect(3.0, 20.0, 11.0, 48.6);
        assert!((small.height() - 24.3).abs() < 0.01);
        assert!((large.height() - 48.6).abs() < 0.01);

        let underline = ime_underline_rect(3.0, 20.0, 11.0, 48.6, 32.0);
        assert!((underline.y1 - 59.6).abs() < 0.01);
        assert!((underline.y1 - underline.y0 - 2.0).abs() < 0.01);
    }
}
