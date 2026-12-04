use super::*;
use crate::layout::LayoutBox;
use crate::widgets::caret_motion::CaretMotion;
use crate::widgets::state_types::CaretPaintMotion;
/// REQ-456: how long the painted caret bar takes to glide to its new x. The
/// logical caret position and selection always update on the same frame; only
/// this paint-time interpolation spans multiple frames.
const CARET_MOTION_DURATION_MS: u64 = 120;
impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_input_controls(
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
            ViewKind::Checkbox {
                label,
                checked,
                indeterminate,
                disabled,
                ..
            } => {
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x - 3.0),
                        f64::from(y - 3.0),
                        f64::from(x + bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height + 3.0),
                        theme.control_radius,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let box_y = y + (bounds.size.height - 20.0) / 2.0;
                let box_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(box_y),
                    f64::from(x + 20.0),
                    f64::from(box_y + 20.0),
                    5.0,
                );
                let fill = if *disabled {
                    theme.disabled_button
                } else if pressed.get() {
                    if *checked {
                        theme.accent_pressed
                    } else {
                        theme.secondary_button_pressed
                    }
                } else if *checked {
                    if hovered.get() {
                        theme.accent_hover
                    } else {
                        theme.accent
                    }
                } else if hovered.get() {
                    theme.secondary_button_hover
                } else {
                    theme.surface
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &box_rect);
                if !checked && !indeterminate {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.4),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.surface_border
                        },
                        None,
                        &box_rect,
                    );
                } else if *indeterminate {
                    let mixed = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 15.5, box_y + 10.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent_text
                        },
                        None,
                        &mixed,
                    );
                } else {
                    let check = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.5).into()),
                        vello::kurbo::PathEl::LineTo((x + 8.5, box_y + 14.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 16.0, box_y + 6.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent_text
                        },
                        None,
                        &check,
                    );
                }
                if !self.preserve_interaction_metadata {
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: *disabled,
                        tooltip: None,
                        selection_group: None,
                        selection_key: None,
                        action_id: None,
                        action_value: None,
                        tone: ButtonTone::Primary,
                        selected: false,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if !disabled && !self.preserve_interaction_metadata {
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
                let font_size = theme.body_font_size;
                // Keep the label inside the checkbox bounds.
                let label_width = (bounds.size.width - 30.0).max(1.0);
                let fitted = self.fit_text_with_overflow(
                    label,
                    label_width,
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let (text_width, text_height) = self.measure_text(&fitted, font_size);
                self.draw_text(
                    scene,
                    &fitted,
                    x + 30.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    if *disabled {
                        theme.disabled_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
                Ok(true)
            }
            ViewKind::Switch {
                label,
                checked,
                disabled,
                ..
            } => self.paint_switch_control(
                scene, node, bounds, x, y, label, *checked, *disabled, states, theme,
            ),
            ViewKind::TextField {
                value, placeholder, ..
            }
            | ViewKind::TextArea {
                value, placeholder, ..
            } => {
                let multiline = matches!(&node.kind, ViewKind::TextArea { .. });
                let password = matches!(&node.kind, ViewKind::TextField { password: true, .. });
                let invalid = matches!(&node.kind, ViewKind::TextField { invalid: true, .. });
                let disabled = matches!(&node.kind, ViewKind::TextField { disabled: true, .. });
                // Read-only fields focus for selection but stay non-editable.
                let read_only = matches!(
                    &node.kind,
                    ViewKind::TextField {
                        read_only: true,
                        ..
                    } | ViewKind::TextArea {
                        read_only: true,
                        ..
                    }
                );
                let editor = states
                    .state_for(&node.identity, TextEditorState::default())
                    .map_err(|error| error.to_string())?;
                editor.update(|state| state.synchronize_controlled_value(value));
                let focused = !disabled && self.focused_text_field.as_ref() == Some(&node.identity);
                // REQ-525: on first focus, select the filename stem so inline
                // rename replaces the base name but keeps the extension.
                let select_stem = matches!(
                    &node.kind,
                    ViewKind::TextField {
                        select_stem: true,
                        ..
                    }
                );
                if focused && select_stem {
                    editor.update(|state| state.apply_initial_stem_selection(value));
                }
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x - 2.0),
                        f64::from(y - 2.0),
                        f64::from(x + bounds.size.width + 2.0),
                        f64::from(y + bounds.size.height + 2.0),
                        10.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let field_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.input_radius,
                );
                let field_border = RoundedRect::new(
                    f64::from(x - 1.0),
                    f64::from(y - 1.0),
                    f64::from(x + bounds.size.width + 1.0),
                    f64::from(y + bounds.size.height + 1.0),
                    theme.input_radius + 1.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if invalid {
                        theme.destructive_text
                    } else if disabled {
                        theme.disabled_button
                    } else {
                        theme.input_border
                    },
                    None,
                    &field_border,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &field_rect,
                );
                let mut editor_value = editor.get();
                let (raw_display_value, raw_caret) = compose_preedit(value, &editor_value);
                let visible_secret = password && editor_value.password_revealed;
                let masked = password && !visible_secret;
                let (display_value, caret_index) = if masked {
                    let prefix =
                        &raw_display_value[..clamp_boundary(&raw_display_value, raw_caret)];
                    let masked = crate::widgets::mask_password_value(&raw_display_value);
                    (masked, "•".repeat(prefix.graphemes(true).count()).len())
                } else {
                    let caret = clamp_boundary(&raw_display_value, raw_caret);
                    (raw_display_value, caret)
                };
                let (caret_line, caret_line_start) = line_at_byte(&display_value, caret_index);
                let editor_font_size = theme.body_font_size;
                let editor_line_height = editor_font_size * 1.35;
                // REQ: leading icon occupies the same rounded field as the
                // text; reserve its slot for paint, caret and hit mapping.
                let icon_reserve = super::leading_icon::paint_leading_icon(
                    self, scene, node, x, y, bounds.size.height, theme,
                );
                let text_x = x + 12.0 + icon_reserve;
                let content_width = (bounds.size.width - 24.0 - icon_reserve).max(1.0);
                let caret_layout = multiline
                    .then(|| {
                        self.text_area_cursor_position(
                            &display_value,
                            content_width,
                            caret_index,
                            editor_font_size,
                            editor_value.cursor_affinity,
                        )
                    })
                    .flatten();
                let caret_x = if multiline {
                    caret_layout.map_or_else(
                        || {
                            self.measure_text(
                                &display_value[caret_line_start..caret_index],
                                editor_font_size,
                            )
                            .0
                        },
                        |position| position.0,
                    )
                } else {
                    // BiDi-aware caret placement; the old prefix measure
                    // painted RTL carets at the wrong side of the line.
                    self.single_line_caret_x(
                        &display_value,
                        editor_font_size,
                        content_width,
                        caret_index,
                        editor_value.cursor_affinity,
                    )
                    .unwrap_or_else(|| {
                        self.measure_text(
                            &display_value[caret_line_start..caret_index],
                            editor_font_size,
                        )
                        .0
                    })
                };
                let full_text_width = self.measure_text(&display_value, editor_font_size).0;
                let content_height = if multiline {
                    self.text_area_content_height(&display_value, content_width, editor_font_size)
                        .max((bounds.size.height - 24.0).max(editor_line_height * 1.3))
                } else {
                    (bounds.size.height - 24.0).max(editor_line_height * 1.3)
                };
                let max_vertical_scroll = if multiline {
                    (content_height - (bounds.size.height - 24.0).max(1.0)).max(0.0)
                } else {
                    0.0
                };
                let mut vertical_scroll =
                    editor_value.vertical_scroll.clamp(0.0, max_vertical_scroll);
                if multiline && focused {
                    let caret_top =
                        caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1);
                    let viewport_height = (bounds.size.height - 24.0).max(1.0);
                    if caret_top < vertical_scroll {
                        vertical_scroll = caret_top.max(0.0);
                    } else if caret_top + editor_line_height > vertical_scroll + viewport_height {
                        vertical_scroll = (caret_top + editor_line_height - viewport_height)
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
                    visible_text_scroll_dir(
                        editor_value.horizontal_scroll,
                        caret_x,
                        full_text_width,
                        content_width,
                        focused,
                        paragraph_level_is_rtl(&display_value),
                    )
                };
                if horizontal_scroll != editor_value.horizontal_scroll {
                    editor.update(|state| state.horizontal_scroll = horizontal_scroll);
                    editor_value = editor.get();
                }
                // REQ-456: the logical caret (and therefore selection, scroll
                // and layout) is already at the new position. Only the painted
                // bar eases from the previously drawn x to that new x.
                let painted_caret_x = {
                    let now = self.animation_now();
                    let duration_ms = if self.reduced_motion {
                        0
                    } else {
                        CARET_MOTION_DURATION_MS
                    };
                    let origin_x = text_x - horizontal_scroll;
                    let mut sampled = caret_x;
                    let mut settled_now = true;
                    editor.update(|state| {
                        let needs_retarget = match &state.caret_paint_motion {
                            None => true,
                            Some(current) => {
                                current.target_x.to_bits() != caret_x.to_bits()
                                    || current.duration_ms != duration_ms
                                    || current.origin_x.to_bits() != origin_x.to_bits()
                            }
                        };
                        if needs_retarget {
                            // Continue from the x the previous frame painted,
                            // so two quick caret moves never snap backwards.
                            let from_x = match state.caret_paint_motion.as_ref() {
                                Some(current) => {
                                    let elapsed =
                                        now.saturating_duration_since(current.started).as_millis()
                                            as u64;
                                    current.motion.sample(elapsed)
                                }
                                None => caret_x,
                            };
                            let mut motion = CaretMotion::new();
                            motion.retarget(from_x, caret_x, 0, duration_ms);
                            state.caret_paint_motion = Some(CaretPaintMotion {
                                motion,
                                started: now,
                                target_x: caret_x,
                                duration_ms,
                                origin_x,
                                painted_settled: true,
                            });
                        }
                        let current = state
                            .caret_paint_motion
                            .as_ref()
                            .expect("caret paint motion initialized above");
                        let elapsed =
                            now.saturating_duration_since(current.started).as_millis() as u64;
                        sampled = current.motion.sample(elapsed);
                        settled_now = current.motion.is_settled(elapsed)
                            || sampled.to_bits() == caret_x.to_bits();
                    });
                    // Persist landing so the pump knows when to stop.
                    let settled_changed = editor.with(|state| {
                        state
                            .caret_paint_motion
                            .as_ref()
                            .is_some_and(|motion| motion.painted_settled != settled_now)
                    });
                    if settled_changed {
                        editor.update(|state| {
                            if let Some(motion) = state.caret_paint_motion.as_mut() {
                                motion.painted_settled = settled_now;
                            }
                        });
                    }
                    if !settled_now {
                        self.followup_redraw_requested = true;
                    }
                    origin_x + sampled
                };
                let shown = if value.is_empty() && editor_value.preedit.is_empty() {
                    placeholder.as_str()
                } else {
                    display_value.as_str()
                };
                let text_color = if disabled {
                    theme.disabled_text
                } else if value.is_empty() && editor_value.preedit.is_empty() {
                    theme.placeholder_text
                } else {
                    theme.text
                };
                let clip_rect = Rect::new(
                    f64::from(text_x),
                    f64::from(y + if multiline { 12.0 } else { 2.0 }),
                    f64::from((x + bounds.size.width - 12.0).max(text_x)),
                    f64::from(y + bounds.size.height - if multiline { 12.0 } else { 2.0 }),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                let (selection_start, selection_end) = selection_range(&editor_value, value);
                // Keep the single-line caret, selection and composition underline
                // centered on the same theme-sized line box as the rendered text.
                let single_line_top = y + (bounds.size.height - editor_line_height) * 0.5;
                if focused
                    && (selection_start != selection_end || editor_value.block_selection.is_some())
                {
                    if multiline {
                        let ranges = editor_value.block_selection.clone().unwrap_or_else(|| {
                            std::iter::once(selection_start..selection_end).collect()
                        });
                        for range in ranges.into_iter().filter(|range| range.start < range.end) {
                            for (start_x, line_top, span_width, line_height) in self
                                .text_area_selection_spans(
                                    value,
                                    content_width,
                                    range.start,
                                    range.end,
                                    editor_font_size,
                                )
                            {
                                let rect = Rect::new(
                                    f64::from(text_x + start_x),
                                    f64::from(y + 12.0 + line_top - vertical_scroll),
                                    f64::from(text_x + start_x + span_width),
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
                        }
                    } else if password {
                        // Masked string stays on the LTR prefix path: bullets
                        // are directionally neutral.
                        let left = "•".repeat(value[..selection_start].graphemes(true).count());
                        let right = "•".repeat(value[..selection_end].graphemes(true).count());
                        let visual_selection = (
                            self.measure_text(&left, editor_font_size).0,
                            self.measure_text(&right, editor_font_size).0,
                        );
                        let start_x = text_x + visual_selection.0 - horizontal_scroll;
                        let end_x = text_x + visual_selection.1 - horizontal_scroll;
                        let selection_rect = Rect::new(
                            f64::from(start_x),
                            f64::from(y + (bounds.size.height - editor_line_height) * 0.5),
                            f64::from(end_x),
                            f64::from(y + (bounds.size.height + editor_line_height) * 0.5),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &selection_rect,
                        );
                    } else {
                        // BiDi-aware selection spans via layout; the old LTR
                        // prefix measure painted RTL selections on the wrong
                        // side of the line for mixed-direction content.
                        let spans = self.text_field_selection_spans(
                            &value,
                            selection_start,
                            selection_end,
                            editor_font_size,
                            content_width,
                        );
                        for (start_x, span_width) in spans {
                            let start_x = text_x + start_x - horizontal_scroll;
                            let end_x = start_x + span_width;
                            let selection_rect = Rect::new(
                                f64::from(start_x),
                                f64::from(y + (bounds.size.height - editor_line_height) * 0.5),
                                f64::from(end_x),
                                f64::from(y + (bounds.size.height + editor_line_height) * 0.5),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.selection,
                                None,
                                &selection_rect,
                            );
                        }
                    }
                }
                if multiline {
                    // REQ-414: snap the text viewport to whole lines so the
                    // last visible line is never rendered half-cut at the
                    // TextArea's bottom border.
                    let viewport_height = super::text::snap_text_viewport_to_lines(
                        (bounds.size.height - 24.0).max(editor_line_height * 1.3),
                        editor_line_height,
                    );
                    self.draw_text_with_scroll(
                        scene,
                        shown,
                        text_x,
                        y + 12.0,
                        bounds.size.width - 24.0,
                        viewport_height,
                        editor_font_size,
                        text_color,
                        Wrap::WordOrGlyph,
                        Scroll::new(0, vertical_scroll * self.scale_factor, 0.0),
                    );
                } else {
                    self.draw_text(
                        scene,
                        shown,
                        text_x - horizontal_scroll,
                        single_line_top,
                        bounds.size.width
                            - 24.0
                            - if password
                                && matches!(
                                    &node.kind,
                                    ViewKind::TextField {
                                        allow_reveal: true,
                                        ..
                                    }
                                )
                            {
                                30.0
                            } else {
                                0.0
                            },
                        (bounds.size.height - 24.0).max(editor_line_height * 1.3),
                        editor_font_size,
                        text_color,
                        Wrap::None,
                    );
                }
                if password
                    && matches!(
                        &node.kind,
                        ViewKind::TextField {
                            allow_reveal: true,
                            ..
                        }
                    )
                {
                    // Draw a compact, font-independent reveal affordance in the reserved trailing slot.
                    self.draw_text(
                        scene,
                        if editor_value.password_revealed {
                            "◉"
                        } else {
                            "◎"
                        },
                        x + bounds.size.width - 29.0,
                        single_line_top,
                        20.0,
                        editor_line_height,
                        editor_font_size,
                        theme.text,
                        Wrap::None,
                    );
                }
                if focused && !editor_value.preedit.is_empty() {
                    let (raw_comp_start, _) = selection_range(&editor_value, value);
                    let raw_comp_end = raw_comp_start + editor_value.preedit.len();
                    let (comp_start, comp_end) = if masked {
                        let start = "•"
                            .repeat(
                                value[..clamp_boundary(value, raw_comp_start)]
                                    .graphemes(true)
                                    .count(),
                            )
                            .len();
                        let end = start
                            + "•"
                                .repeat(editor_value.preedit.graphemes(true).count())
                                .len();
                        (start, end)
                    } else {
                        (
                            clamp_boundary(&display_value, raw_comp_start),
                            clamp_boundary(&display_value, raw_comp_end),
                        )
                    };
                    if multiline {
                        for (span_x, line_top, span_width, span_line_height) in self
                            .text_area_selection_spans(
                                &display_value,
                                content_width,
                                comp_start,
                                comp_end,
                                editor_font_size,
                            )
                        {
                            let underline_top = y + 12.0 + line_top + span_line_height - vertical_scroll - 0.5;
                            let underline = Rect::new(
                                f64::from(text_x + span_x),
                                f64::from(underline_top),
                                f64::from(text_x + span_x + span_width.max(1.0)),
                                f64::from(underline_top + 2.0),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.accent,
                                None,
                                &underline,
                            );
                        }
                    } else {
                        let measure_offset = |this: &mut Self, byte_index: usize| -> f32 {
                            this.single_line_caret_x(
                                &display_value,
                                editor_font_size,
                                content_width,
                                byte_index,
                                editor_value.cursor_affinity,
                            )
                            .unwrap_or_else(|| {
                                if byte_index == 0 {
                                    0.0
                                } else {
                                    this.measure_text(&display_value[..byte_index], editor_font_size)
                                        .0
                                }
                            })
                        };
                        let start_local_x = measure_offset(self, comp_start);
                        let end_local_x = measure_offset(self, comp_end);
                        let start_x = text_x + start_local_x.min(end_local_x) - horizontal_scroll;
                        let end_x = text_x + start_local_x.max(end_local_x) - horizontal_scroll;
                        let underline_top = single_line_top + editor_line_height - 0.5;
                        let underline = Rect::new(
                            f64::from(start_x),
                            f64::from(underline_top),
                            f64::from(end_x.max(start_x + 1.0)),
                            f64::from(underline_top + 2.0),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.accent,
                            None,
                            &underline,
                        );
                    }
                }
                if focused && self.caret_visible {
                    let caret_x = painted_caret_x;
                    // `single_line_top` already includes `y` (see above).
                    let caret_y = if multiline {
                        y + 12.0
                            + caret_layout
                                .map_or(caret_line as f32 * editor_line_height, |p| p.1)
                            - vertical_scroll
                    } else {
                        single_line_top
                    };
                    let caret_rect = Rect::new(
                        f64::from(caret_x),
                        f64::from(caret_y),
                        f64::from(caret_x + 1.0),
                        f64::from(caret_y + editor_line_height),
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
                if !self.preserve_interaction_metadata {
                    super::drag_value::register_scrub_target(self, node, value, x, y, &bounds.size);
                    self.text_field_bounds.push(TextFieldBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: value.clone(),
                        multiline,
                        editable: !disabled && !read_only,
                        password,
                        allow_reveal: password
                            && matches!(
                                &node.kind,
                                ViewKind::TextField {
                                    allow_reveal: true,
                                    ..
                                }
                            ),
                        font_size: editor_font_size,
                        editor,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                    if !disabled {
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
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

impl WidgetRenderer {
    /// REQ-456: last painted caret-bar x (headless pins observe glides here).
    #[doc(hidden)]
    pub fn painted_caret_x(&self, id: ViewId) -> Option<f32> {
        let field = self
            .text_field_bounds
            .iter()
            .find(|bounds| bounds.id == id)?;
        let now = self.animation_now();
        field.editor.with(|state| {
            let motion = state.caret_paint_motion.as_ref()?;
            let elapsed = now.saturating_duration_since(motion.started).as_millis() as u64;
            Some(motion.origin_x + motion.motion.sample(elapsed))
        })
    }

    /// Whether a text field still has a painted caret glide to finish. The
    /// harness uses this to bypass scene caching while the bar is moving.
    pub(crate) fn caret_motion_is_active(&self) -> bool {
        self.text_field_bounds.iter().any(|field| {
            field.editor.with(|state| {
                state
                    .caret_paint_motion
                    .as_ref()
                    .is_some_and(|motion| !motion.painted_settled)
            })
        })
    }
}
