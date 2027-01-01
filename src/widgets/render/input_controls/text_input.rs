use super::super::*;
use super::CARET_MOTION_DURATION_MS;
use crate::layout::LayoutBox;
use crate::widgets::caret_motion::CaretMotion;
use crate::widgets::state_types::CaretPaintMotion;

pub(super) struct TextInputPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) value: &'a str,
    pub(super) placeholder: &'a str,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_text_input_control(
        &mut self,
        args: TextInputPaintArgs<'_>,
    ) -> Result<bool, String> {
        let TextInputPaintArgs {
            scene,
            node,
            bounds,
            x,
            y,
            value,
            placeholder,
            states,
            theme,
        } = args;
        let multiline = matches!(&node.kind, ViewKind::TextArea { .. });
        let password = matches!(&node.kind, ViewKind::TextField { password: true, .. });
        let invalid = matches!(&node.kind, ViewKind::TextField { invalid: true, .. });
        let disabled = matches!(&node.kind, ViewKind::TextField { disabled: true, .. });
        let borderless = matches!(
            &node.kind,
            ViewKind::TextField {
                borderless: true,
                ..
            }
        );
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
        let effective_value = editor.with(|state| state.effective_value(value).to_owned());
        let value = effective_value.as_str();
        let focused = !disabled && self.focused_text_field.as_ref() == Some(&node.identity);
        // REQ-525: on first focus, select the filename stem so inline
        // rename replaces the base name but keeps the extension.
        let select_all_on_focus = matches!(
            &node.kind,
            ViewKind::TextField {
                select_all_on_focus: true,
                ..
            }
        );
        let select_stem = matches!(
            &node.kind,
            ViewKind::TextField {
                select_stem: true,
                ..
            }
        );
        if focused && select_all_on_focus {
            editor.update(|state| state.apply_initial_select_all(value));
        } else if focused && select_stem {
            editor.update(|state| state.apply_initial_stem_selection(value));
        }
        let field_rect = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + bounds.size.width),
            f64::from(y + bounds.size.height),
            theme.input_radius,
        );
        if focused && !borderless {
            let ring = RoundedRect::new(
                f64::from(x - 2.0),
                f64::from(y - 2.0),
                f64::from(x + bounds.size.width + 2.0),
                f64::from(y + bounds.size.height + 2.0),
                theme.input_radius + 2.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                {
                    let rgba = theme.focus_ring.to_rgba8();
                    vello::peniko::Color::from_rgba8(rgba.r, rgba.g, rgba.b, 82)
                },
                None,
                &ring,
            );
        }
        if !borderless {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.input_background,
                None,
                &field_rect,
            );
        }
        let border_color = if invalid {
            theme.destructive_text
        } else if focused {
            theme.focus_ring
        } else if disabled {
            theme.disabled_button
        } else {
            theme.input_border
        };
        let border_rect = RoundedRect::new(
            f64::from(x) + 0.5,
            f64::from(y) + 0.5,
            f64::from(x + bounds.size.width) - 0.5,
            f64::from(y + bounds.size.height) - 0.5,
            (theme.input_radius - 0.5).max(0.0),
        );
        if !borderless {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                border_color,
                None,
                &border_rect,
            );
        }
        let mut editor_value = editor.get();
        let (raw_display_value, raw_caret) = compose_preedit(value, &editor_value);
        let visible_secret = password && editor_value.password_revealed;
        let masked = password && !visible_secret;
        let (display_value, caret_index) = if masked {
            let prefix = &raw_display_value[..clamp_boundary(&raw_display_value, raw_caret)];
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
            self,
            scene,
            node,
            x,
            y,
            bounds.size.height,
            theme,
        );
        let text_x = x + 12.0 + icon_reserve;
        let content_width = (bounds.size.width - 24.0 - icon_reserve).max(1.0);
        let preedit_affinity = if !editor_value.preedit.is_empty()
            && raw_caret > selection_range(&editor_value, value).0
        {
            Affinity::After
        } else {
            editor_value.cursor_affinity
        };
        let caret_layout = multiline
            .then(|| {
                self.text_area_cursor_position(
                    &display_value,
                    content_width,
                    caret_index,
                    editor_font_size,
                    preedit_affinity,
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
                preedit_affinity,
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
        let mut vertical_scroll = if editor_value.vertical_scroll.is_finite() {
            editor_value.vertical_scroll.clamp(0.0, max_vertical_scroll)
        } else {
            0.0
        };
        if multiline && focused {
            let caret_top = caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1);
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
            let duration_ms = if self.reduced_motion || !editor_value.preedit.is_empty() {
                0
            } else {
                self.caret_motion_duration_stack
                    .last()
                    .copied()
                    .unwrap_or(CARET_MOTION_DURATION_MS)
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
                                now.saturating_duration_since(current.started).as_millis() as u64;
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
                let elapsed = now.saturating_duration_since(current.started).as_millis() as u64;
                sampled = current.motion.sample(elapsed);
                settled_now =
                    current.motion.is_settled(elapsed) || sampled.to_bits() == caret_x.to_bits();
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
            placeholder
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
        let effective_clip_rect = self.intersect_with_active_clips(clip_rect);
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
        let (selection_start, selection_end) = selection_range(&editor_value, value);
        // Keep the single-line caret, selection and composition underline
        // centered on the same theme-sized line box as the rendered text.
        let single_line_top = y + (bounds.size.height - editor_line_height) * 0.5;
        if focused && (selection_start != selection_end || editor_value.block_selection.is_some()) {
            if multiline {
                let ranges = editor_value
                    .block_selection
                    .clone()
                    .unwrap_or_else(|| std::iter::once(selection_start..selection_end).collect());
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
                    value,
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
                content_width,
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
                (content_width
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
                    })
                .max(1.0),
                (bounds.size.height - 24.0).max(editor_line_height * 1.3),
                editor_font_size,
                text_color,
                Wrap::None,
            );
        }
        if !multiline && !password && !disabled && !value.is_empty() && !self.backdrop_skip_pass {
            for issue in crate::platform::check_spelling_cached(value, None) {
                for (start_x, span_width) in self.text_field_selection_spans(
                    value,
                    issue.start,
                    issue.end,
                    editor_font_size,
                    content_width,
                ) {
                    let sx = text_x + start_x - horizontal_scroll;
                    let underline_y = single_line_top + editor_line_height - 1.0;
                    let rect = Rect::new(
                        f64::from(sx),
                        f64::from(underline_y),
                        f64::from(sx + span_width),
                        f64::from(underline_y + 1.0),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.destructive_text,
                        None,
                        &rect,
                    );
                }
            }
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
        let caret_y = if multiline {
            y + 12.0 + caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1)
                - vertical_scroll
        } else {
            single_line_top
        };
        // Keep both the 1.0px caret and the 1.5px IME preedit caret inside
        // `clip_rect` when text/preedit reaches the trailing edge of the field.
        let caret_min_x = clip_rect.x0 as f32;
        let caret_max_x = (clip_rect.x1 as f32 - 1.5).max(caret_min_x);
        let visible_caret_x = painted_caret_x.clamp(caret_min_x, caret_max_x);
        let caret_rect = Rect::new(
            f64::from(visible_caret_x),
            f64::from(caret_y),
            f64::from(visible_caret_x + 1.0),
            f64::from(caret_y + editor_line_height),
        );
        if focused && !editor_value.preedit.is_empty() && !self.backdrop_skip_pass {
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
            let mut preedit_scene = Scene::new();
            preedit_scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &effective_clip_rect);
            super::input_controls_preedit::draw_ime_preedit_segments(
                self,
                &mut preedit_scene,
                &super::input_controls_preedit::PreeditSegmentsRequest {
                    theme,
                    editor_value: &editor_value,
                    display_value: &display_value,
                    comp_start,
                    comp_end,
                    masked,
                    multiline,
                    text_x,
                    y,
                    single_line_top,
                    content_width,
                    editor_font_size,
                    editor_line_height,
                    horizontal_scroll,
                    vertical_scroll,
                },
            );
            let preedit_caret = Rect::new(
                caret_rect.x0,
                caret_rect.y0,
                caret_rect.x0 + 1.5,
                caret_rect.y1,
            );
            preedit_scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent,
                None,
                &preedit_caret,
            );
            preedit_scene.pop_layer();
            self.active_text_overlay_scene
                .append(&preedit_scene, Some(self.paint_transform));
            self.active_text_overlay_clip_rect = Some(
                self.paint_transform
                    .transform_rect_bbox(effective_clip_rect),
            );
        }
        if focused && !self.backdrop_skip_pass {
            // Covering rects recorded before this field (e.g. a modal scrim behind a
            // foreground modal's input) cannot occlude this field in painter's order.
            self.active_text_covering_rects.clear();
            self.last_focused_caret_overlay = Some(crate::widgets::FocusedCaretOverlay {
                clip_rect: effective_clip_rect,
                caret_rect,
                color: theme.text,
                transform: self.paint_transform,
            });
        }
        scene.pop_layer();
        self.register_text_input_metadata(super::input_caret_motion::TextInputMetadata {
            node,
            value,
            multiline,
            disabled,
            read_only,
            password,
            editor_font_size,
            editor,
            x,
            y,
            bounds,
        });
        Ok(true)
    }
}
