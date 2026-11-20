use super::*;

#[derive(Clone, Copy)]
enum TextSelectionUnit {
    Word,
    Line,
}

impl WidgetRenderer {
    pub(super) fn ensure_focus_visible(&mut self, identity: &crate::view::NodePath) -> bool {
        let mut target = self
            .text_field_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()));
        if target.is_none()
            && let Some(index) = self
                .button_hit_index
                .index_of(&self.button_bounds, identity)
        {
            target = self
                .button_bounds
                .get(index)
                .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()));
        }
        target = target.or_else(|| {
            self.drag_source_bounds
                .iter()
                .find(|bounds| &bounds.identity == identity)
                .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()))
        });
        if target.is_none()
            && let Some(index) = self.select_identity_index.index_of(
                self.select_bounds.len(),
                |index| self.select_bounds[index].identity.clone(),
                identity,
            )
        {
            target = self
                .select_bounds
                .get(index)
                .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()));
        }
        if target.is_none()
            && let Some(index) = self.slider_identity_index.index_of(
                self.slider_bounds.len(),
                |index| self.slider_bounds[index].identity.clone(),
                identity,
            )
        {
            target = self
                .slider_bounds
                .get(index)
                .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()));
        }
        if target.is_none()
            && let Some(index) = self.split_pane_identity_index.index_of(
                self.split_pane_bounds.len(),
                |index| self.split_pane_bounds[index].identity.clone(),
                identity,
            )
        {
            target = self
                .split_pane_bounds
                .get(index)
                .map(|bounds| (bounds.x, bounds.y, bounds.height, bounds.clips.clone()));
        }
        let Some((x, mut y, height, clips)) = target else {
            return false;
        };
        let mut changed = false;

        // Process nested scroll regions from the inside out. The clip stack
        // records ancestry, so an unrelated overlapping scroll view is ignored.
        for clip in clips.iter().rev() {
            // A clip rectangle identifies the matching scroll viewport. Query
            // its spatial cell first, then preserve reverse paint order for
            // coincident nested/overlapping regions.
            let center_x = f64::from(clip.x + clip.width * 0.5);
            let center_y = f64::from(clip.y + clip.height * 0.5);
            let scroll_index = self
                .scroll_hit_index
                .candidates(
                    self.scroll_bounds.len(),
                    |index| {
                        let bounds = &self.scroll_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    center_x,
                    center_y,
                )
                .into_iter()
                .rev()
                .find(|index| {
                    self.scroll_bounds.get(*index).is_some_and(|scroll| {
                        scroll.x == clip.x
                            && scroll.y == clip.y
                            && scroll.width == clip.width
                            && scroll.height == clip.height
                            && !scroll.horizontal
                            && x >= scroll.x
                            && x < scroll.x + scroll.width
                    })
                });
            let Some(scroll) = scroll_index.and_then(|index| self.scroll_bounds.get(index)) else {
                continue;
            };
            let top = scroll.y;
            let bottom = scroll.y + scroll.height;
            let mut next = scroll.motion.get().offset;
            if y < top {
                next += y - top;
            } else if y + height > bottom {
                next += y + height - bottom;
            }
            next = finite_scroll_offset(next, scroll.max_offset);
            let current = scroll.motion.get();
            if next != current.offset {
                let delta = next - current.offset;
                scroll.motion.set(ScrollMotion {
                    offset: next,
                    velocity: 0.0,
                    overscroll: 0.0,
                    spring_velocity: 0.0,
                    overscroll_held: false,
                    ..current
                });
                y -= delta;
                changed = true;
            }
        }
        changed
    }

    /// Resolve the focused control ID through the lazily built frame index.
    /// The mutable borrow allows the first query after layout to build it.
    pub fn focused_button_id(&mut self) -> Option<ViewId> {
        let identity = self.focused_button.as_ref()?;
        let index = self
            .button_hit_index
            .index_of(&self.button_bounds, identity);
        index
            .and_then(|index| self.button_bounds.get(index).map(|button| button.id))
            .or_else(|| {
                let index = self.select_identity_index.index_of(
                    self.select_bounds.len(),
                    |index| self.select_bounds[index].identity.clone(),
                    identity,
                )?;
                self.select_bounds.get(index).map(|select| select.id)
            })
            .or_else(|| {
                // Selectable rows (Table/Tree/ForEach) register in selection
                // bounds; keyboard activation resolves through them too.
                self.selection_bounds
                    .iter()
                    .find(|bounds| bounds.identity == *identity)
                    .map(|bounds| bounds.id)
            })
    }

    pub fn select_to(&mut self, x: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        self.select_to_point(x, f64::from(field.y + field.height / 2.0))
    }

    pub fn select_to_point(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let cursor = self.cursor_index_at(&field, x, y);
        let before = field.editor.get();
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.cursor = cursor;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.selection_machine.abort();
        let changed = before.cursor != field.editor.get().cursor;
        if changed {
            // The next frame must repaint to show the new selection.
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Begin a new text selection anchored at `(x, y)`, matching a native
    /// pointer-down: the anchor and caret both move to the clicked boundary.
    pub fn begin_text_selection(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let cursor = self.cursor_index_at(&field, x, y);
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.anchor = cursor;
            editor.cursor = cursor;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.invalidate_paint_cache();
        true
    }

    /// REQ-055 pin: the observed (start, end) byte range of the focused
    /// text field's selection, clamped to the field's current value.
    pub(crate) fn focused_selection_range(&mut self) -> Option<(usize, usize)> {
        let field = self.focused_field()?.clone();
        let (start, end) = selection_range(&field.editor.get(), &field.value);
        Some((start.min(field.value.len()), end.min(field.value.len())))
    }

    pub fn begin_block_selection(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if !field.editable || !field.multiline || field.password {
            return false;
        }
        let cursor = self.cursor_index_at(&field, x, y);
        field.editor.update(|editor| {
            editor.anchor = cursor;
            editor.cursor = cursor;
            editor.block_selection_anchor = Some((x, y));
            editor.block_selection = Some(std::iter::once(cursor..cursor).collect());
        });
        self.selection_machine.begin_at([x, y]);
        self.invalidate_paint_cache();
        true
    }

    pub fn update_block_selection(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let editor = field.editor.get();
        let Some((anchor_x, anchor_y)) = editor.block_selection_anchor else {
            // The editor dropped the selection elsewhere: keep the machine's
            // state timeline in sync (REQ-384 ph2d).
            self.selection_machine.abort();
            return false;
        };
        // Drive the discrete selection timeline; the machine's origin is the
        // anchor pointer (parity with block_selection_anchor).
        if self.selection_machine.is_active() {
            self.selection_machine.extend([x, y]);
        } else {
            self.selection_machine.move_to([x, y]);
        }
        let [anchor_x, anchor_y] = self
            .selection_machine
            .origin()
            .unwrap_or([anchor_x, anchor_y]);
        let cursor = self.cursor_index_at(&field, x, y);
        let row_height = f64::from((field.font_size * 1.35).max(1.0));
        let vertical_scroll = f64::from(field.editor.get().vertical_scroll);
        let content_top = f64::from(field.y + 12.0) - vertical_scroll;
        let max_row = ((vertical_scroll + f64::from(field.height - 24.0).max(1.0)) / row_height)
            .ceil()
            .clamp(0.0, i32::MAX as f64) as i32;
        let row_for = |point_y: f64| {
            ((point_y - content_top) / row_height)
                .floor()
                .clamp(0.0, f64::from(max_row)) as i32
        };
        let first_row = row_for(anchor_y).min(row_for(y));
        let last_row = row_for(anchor_y).max(row_for(y));
        let left_x = anchor_x.min(x);
        let right_x = anchor_x.max(x);
        let mut ranges = Vec::with_capacity((last_row - first_row + 1) as usize);
        for row in first_row..=last_row {
            let row_y = content_top + (f64::from(row) + 0.5) * row_height;
            let start = self.cursor_index_at(&field, left_x, row_y);
            let end = self.cursor_index_at(&field, right_x, row_y);
            ranges.push(start.min(end)..start.max(end));
        }
        field.editor.update(|editor| {
            editor.cursor = cursor;
            editor.block_selection = Some(ranges);
        });
        self.invalidate_paint_cache();
        true
    }

    /// Double-clicking a DragValue's slider switches the composite to direct
    /// numeric entry: focus the adjacent TextField and select its whole
    /// value so the next keystroke replaces it (REQ-400).
    pub(crate) fn focus_drag_value_input(&mut self, x: f64, y: f64) -> bool {
        let slider = self.slider_bounds.iter().find(|bounds| {
            x >= f64::from(bounds.x)
                && x <= f64::from(bounds.x + bounds.width)
                && y >= f64::from(bounds.y)
                && y <= f64::from(bounds.y + bounds.height)
        });
        let Some(slider) = slider else {
            return false;
        };
        // The DragValue composite is an HStack(TextField, Slider): the input
        // sits immediately to the left of the slider on the same row.
        let field = self
            .text_field_bounds
            .iter()
            .filter(|field| {
                let top = f64::from(field.y);
                let bottom = f64::from(field.y + field.height);
                y >= top && y <= bottom
            })
            .filter(|field| f64::from(field.x + field.width) <= f64::from(slider.x) + 4.0)
            .max_by(|a, b| {
                f64::from(a.x + a.width)
                    .partial_cmp(&f64::from(b.x + b.width))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let Some(field) = field.cloned() else {
            return false;
        };
        let center = (
            f64::from(field.x) + f64::from(field.width) / 2.0,
            f64::from(field.y) + f64::from(field.height) / 2.0,
        );
        if !self.set_focus_at(center.0, center.1) {
            return false;
        }
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let end = field.value.len();
        field.editor.update(|editor| {
            editor.anchor = 0;
            editor.cursor = end;
            editor.preferred_x = None;
        });
        self.invalidate_paint_cache();
        true
    }

    /// Finalizes the selection machine on pointer release (REQ-384 ph2d).
    /// The rendered block selection ranges stay intact — only the discrete
    /// drag timeline is reset to Idle. Returns whether it was active.
    pub(crate) fn end_block_selection(&mut self, x: f64, y: f64) -> bool {
        let was_active = self.selection_machine.is_active();
        let summary = self.selection_machine.release([x, y]);
        was_active && summary.is_some()
    }

    pub fn select_word_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Word)
    }

    pub fn select_line_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Line)
    }

    fn select_text_unit_at(&mut self, x: f64, y: f64, unit: TextSelectionUnit) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if !field.editable {
            return false;
        }
        let cursor = self.cursor_index_at(&field, x, y);
        let range = match unit {
            TextSelectionUnit::Word => word_selection_range(&field.value, cursor),
            TextSelectionUnit::Line => line_selection_range(&field.value, cursor),
        };
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.anchor = range.start;
            editor.cursor = range.end;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.invalidate_paint_cache();
        true
    }

    pub(super) fn cursor_index_at(&mut self, field: &TextFieldBounds, x: f64, y: f64) -> usize {
        if field.multiline {
            return self.text_area_cursor_index_at(field, x, y);
        }
        let editor = field.editor.get();
        let text_x = (x as f32 - field.x - 12.0 + editor.horizontal_scroll).max(0.0);
        let content_width = (field.width - 24.0).max(1.0);
        // BiDi/RTL-aware click mapping shares the same layout as paint and
        // selection spans; the old prefix-measure path mapped pure-RTL
        // fields onto visual-left-to-right coordinates.
        if let Some((index, affinity)) =
            self.single_line_hit_test(&field.value, field.font_size, content_width, text_x)
        {
            field.editor.update(|editor| {
                editor.cursor_affinity = affinity;
                editor.anchor_affinity = affinity;
            });
            return index;
        }
        // Fall back to the prefix-measure path for pathological shapes the
        // buffer cannot hit-test (e.g. zero-width fields or empty strings).
        let line_start = 0;
        let Some(content) = field.value.get(line_start..) else {
            return field.value.len();
        };
        let font_size = field.font_size;
        let content = content.split('\n').next().unwrap_or_default();
        let mut nearest = line_start;
        for (byte_index, _) in content
            .grapheme_indices(true)
            .chain(std::iter::once((content.len(), "")))
        {
            if self.measure_text(&content[..byte_index], font_size).0 <= text_x {
                nearest = line_start + byte_index;
            } else {
                break;
            }
        }
        nearest
    }

    pub(super) fn text_area_cursor_index_at(
        &mut self,
        field: &TextFieldBounds,
        x: f64,
        y: f64,
    ) -> usize {
        let font_size = (field.font_size * self.scale_factor).round().max(1.0);
        let key = (field.value.clone(), font_size as u32);
        self.touch_text_buffer(&key);
        let width = ((field.width - 24.0) * self.scale_factor).max(1.0);
        let height = ((field.height - 24.0) * self.scale_factor).max(font_size);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(font_system, Metrics::new(font_size, font_size * 1.35));
            buffer.set_text(
                &field.value,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(Some(width), Some(height));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_scroll(Scroll::new(
            0,
            field.editor.get().vertical_scroll * self.scale_factor,
            0.0,
        ));
        buffer.shape_until_scroll(font_system, false);
        let point_x = ((x as f32 - field.x - 12.0) * self.scale_factor).max(0.0);
        let point_y = ((y as f32 - field.y - 12.0) * self.scale_factor).max(0.0);
        let Some(cursor) = buffer.hit(point_x, point_y) else {
            return field.value.len();
        };
        let line_start = buffer
            .lines
            .iter()
            .take(cursor.line)
            .map(|line| line.text().len() + 1)
            .sum::<usize>();
        clamp_boundary(&field.value, line_start.saturating_add(cursor.index))
    }

    pub(super) fn text_area_content_height(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
    ) -> f32 {
        let scale = self.scale_factor;
        let scaled_font_size = (font_size * scale).round().max(1.0);
        // Content height is needed for scrolling, not painting. Keep it in the
        // bounded text-measurement cache instead of retaining a second Buffer
        // with a million-pixel viewport and walking every run on every frame.
        self.measure_text_wrapped(text, scaled_font_size, (width * scale).max(1.0))
            .1
            / scale
    }

    pub(super) fn text_area_cursor_position(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        font_size: f32,
        affinity: Affinity,
    ) -> Option<(f32, f32, f32)> {
        let scale = self.scale_factor;
        let scaled_font_size = (font_size * scale).round().max(1.0);
        let key = (text.to_owned(), scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            buffer.set_text(
                text,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(Some((width * scale).max(1.0)), Some(1_000_000.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);
        let cursor = text_cursor_with_affinity(text, index, affinity);
        let (x, y) = buffer.cursor_position(&cursor)?;
        let height = buffer
            .layout_runs()
            .find(|run| run.line_i == cursor.line && run.cursor_position(&cursor).is_some())
            .map(|run| run.line_height)
            .unwrap_or(scaled_font_size * 1.35);
        Some((x / scale, y / scale, height / scale))
    }

    pub(super) fn text_area_vertical_target(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        preferred_x: Option<f32>,
        up: bool,
    ) -> Option<(usize, f32)> {
        let scale = self.scale_factor;
        let scaled_font_size = (self.theme.body_font_size * scale).round().max(1.0);
        let key = (text.to_owned(), scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            buffer.set_text(
                text,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(Some((width * scale).max(1.0)), Some(1_000_000.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);
        let cursor = text_cursor(text, index);
        let (cursor_x, cursor_y) = buffer.cursor_position(&cursor)?;
        let x = preferred_x.unwrap_or(cursor_x / scale);
        let line_height = buffer
            .layout_runs()
            .find(|run| run.line_i == cursor.line && run.cursor_position(&cursor).is_some())
            .map_or(scaled_font_size * 1.35, |run| run.line_height);
        let target_y = if up {
            cursor_y - line_height * 0.5
        } else {
            cursor_y + line_height * 1.5
        };
        let target = buffer.hit(x * scale, target_y)?;
        let start = buffer
            .lines
            .iter()
            .take(target.line)
            .map(|line| line.text().len() + 1)
            .sum::<usize>();
        Some((clamp_boundary(text, start.saturating_add(target.index)), x))
    }

    pub(super) fn text_area_visual_line_edge(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        end: bool,
    ) -> Option<usize> {
        let scale = self.scale_factor;
        let scaled_font_size = (self.theme.body_font_size * scale).round().max(1.0);
        let key = (text.to_owned(), scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            buffer.set_text(
                text,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(Some((width * scale).max(1.0)), Some(1_000_000.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);

        let cursor = text_cursor(text, index);
        let (_, cursor_y) = buffer.cursor_position(&cursor)?;
        let run = buffer
            .layout_runs()
            .filter(|run| run.line_i == cursor.line)
            .filter(|run| run.cursor_position(&cursor).is_some())
            .min_by(|left, right| {
                (left.line_top - cursor_y)
                    .abs()
                    .total_cmp(&(right.line_top - cursor_y).abs())
            })?;
        let paragraph_start = buffer
            .lines
            .iter()
            .take(cursor.line)
            .map(|line| line.text().len() + 1)
            .sum::<usize>();
        let local_edge = if end {
            run.glyphs.iter().map(|glyph| glyph.end).max()
        } else {
            run.glyphs.iter().map(|glyph| glyph.start).min()
        }
        .unwrap_or(cursor.index);
        Some(clamp_boundary(
            text,
            paragraph_start.saturating_add(local_edge),
        ))
    }

    pub(super) fn text_area_selection_spans(
        &mut self,
        text: &str,
        width: f32,
        start: usize,
        end: usize,
        font_size: f32,
    ) -> Vec<(f32, f32, f32, f32)> {
        let scale = self.scale_factor;
        let scaled_font_size = (font_size * scale).round().max(1.0);
        let key = (text.to_owned(), scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            buffer.set_text(
                text,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(Some((width * scale).max(1.0)), Some(1_000_000.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);
        let start_cursor = text_cursor(text, start);
        let end_cursor = text_cursor(text, end);
        buffer
            .layout_runs()
            .flat_map(|run| {
                run.highlight(start_cursor, end_cursor)
                    .map(move |(x, width)| {
                        (
                            x / scale,
                            run.line_top / scale,
                            width / scale,
                            run.line_height / scale,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Layout-based selection spans for single-line text fields, in logical
    /// pixels. BiDi-safe: spans follow glyph positions from `LayoutRun::highlight`
    /// rather than LTR prefix measurement (RTL selections painted against the
    /// wrong side before this existed).
    pub(super) fn text_field_selection_spans(
        &mut self,
        text: &str,
        start: usize,
        end: usize,
        font_size: f32,
        width: f32,
    ) -> Vec<(f32, f32)> {
        let scale = self.scale_factor;
        self.with_shaped_buffer(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::None,
            |buffer, _| {
                let start_cursor = text_cursor(text, start);
                let end_cursor = text_cursor(text, end);
                buffer
                    .layout_runs()
                    .flat_map(|run| {
                        run.highlight(start_cursor, end_cursor)
                            .map(|(x, width)| (x / scale, width / scale))
                            .collect::<Vec<_>>()
                    })
                    .collect()
            },
        )
    }

    pub fn has_text_focus(&self) -> bool {
        self.focused_text_field.is_some()
    }

    /// Whether the focused text control accepts edits; the first lookup builds
    /// the frame's identity index, so this query takes a mutable renderer.
    pub fn focused_text_editable(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.editable)
    }

    pub fn toggle_password_reveal_at(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.text_field_bounds.iter().find(|field| {
            field.allow_reveal
                && x >= f64::from(field.x + field.width - 38.0)
                && x <= f64::from(field.x + field.width)
                && y >= f64::from(field.y)
                && y <= f64::from(field.y + field.height)
                && field.clips.iter().all(|clip| {
                    x >= f64::from(clip.x)
                        && x <= f64::from(clip.x + clip.width)
                        && y >= f64::from(clip.y)
                        && y <= f64::from(clip.y + clip.height)
                })
        }) else {
            return false;
        };
        let editor = field.editor.clone();
        editor.update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn toggle_password_reveal_for(&mut self, id: ViewId) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|field| field.id == id && field.allow_reveal)
        else {
            return false;
        };
        field
            .editor
            .update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn focused_field_is_password(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.password)
    }

    pub fn toggle_focused_password_reveal(&mut self) -> bool {
        let Some(field) = self
            .focused_field()
            .filter(|field| field.allow_reveal)
            .cloned()
        else {
            return false;
        };
        field
            .editor
            .update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn caret_visible(&self) -> bool {
        self.caret_visible
    }

    pub fn toggle_caret_visibility(&mut self) {
        if self.has_text_focus() {
            self.caret_visible = !self.caret_visible;
            self.invalidate_paint_cache();
        }
    }

    pub fn reset_caret_blink(&mut self) {
        self.caret_visible = true;
        self.invalidate_paint_cache();
    }

    /// Returns the focused field ID through the lazily built identity index.
    /// The focused field's identity path, for focus-change transition checks.
    pub fn focused_text_field_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_text_field.as_ref()
    }

    pub fn focused_text_field_id(&mut self) -> Option<ViewId> {
        self.focused_field().map(|field| field.id)
    }

    /// Resolves a text field's `ViewId` from its identity, for delivering
    /// focus-change callbacks to fields that just lost focus.
    pub fn text_field_id_for_identity(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> Option<ViewId> {
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            identity,
        )?;
        self.text_field_bounds.get(index).map(|field| field.id)
    }

    /// Whether the focused field is multiline, using the same identity lookup.
    pub fn focused_text_area(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.multiline)
    }

    /// Reads the focused value through the per-frame identity index.
    pub fn focused_text_value(&mut self) -> Option<String> {
        self.focused_field().map(|field| field.value.clone())
    }

    pub fn clear_focus(&mut self) {
        self.focused_text_field = None;
        self.focused_button = None;
    }

    /// Returns whether a touch starting here can be claimed by a scroll viewport.
    pub fn touch_scrollable_at(&mut self, x: f64, y: f64) -> bool {
        let scroll_candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            x,
            y,
        );
        if scroll_candidates.into_iter().rev().any(|index| {
            self.scroll_bounds.get(index).is_some_and(|bounds| {
                bounds.max_offset > 0.0
                    && x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
                    && bounds
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
            })
        }) {
            return true;
        }

        // Copy only the topmost matching multiline field so the text measurement
        // can use the mutable cache after the bounds list borrow has ended.
        let field = self
            .text_field_hit_index
            .candidates(
                self.text_field_bounds.len(),
                |index| {
                    let field = &self.text_field_bounds[index];
                    [field.x, field.y, field.width, field.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .find(|field| {
                field.multiline
                    && x >= f64::from(field.x)
                    && y >= f64::from(field.y)
                    && x < f64::from(field.x + field.width)
                    && y < f64::from(field.y + field.height)
                    && field
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
            })
            .cloned();
        field.is_some_and(|field| {
            self.text_area_content_height(
                &field.value,
                (field.width - 24.0).max(1.0),
                field.font_size,
            ) > (field.height - 24.0).max(1.0)
        })
    }

    /// Scrolls the topmost scroll view beneath the pointer by the supplied pixel delta.
    pub fn scroll_at(&mut self, x: f64, y: f64, delta_y: f64) -> bool {
        self.scroll_at_with_precision(x, y, delta_y, false)
    }

    /// Applies a scroll delta and optionally estimates touchpad momentum.
    pub fn scroll_at_with_precision(
        &mut self,
        x: f64,
        y: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        self.scroll_at_with_axes(x, y, 0.0, delta_y, precise)
    }

    pub fn scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, precise, false)
    }

    /// Sets the largest vertical scroll viewport to an absolute logical offset.
    /// Headless tooling uses this to land on determinate offsets; live input
    /// still routes through `scroll_at_with_axes`. Returns the viewport's
    /// height and its maximum offset when a vertical scroll view exists.
    pub(crate) fn request_primary_vertical_scroll(
        &mut self,
        offset: f32,
    ) -> Option<(f32, f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            ..previous
        });
        self.invalidate_paint_cache();
        Some((target, bounds.height, bounds.max_offset))
    }

    /// Sets the largest horizontal scroll viewport to an absolute logical offset.
    pub(crate) fn request_primary_horizontal_scroll(
        &mut self,
        offset: f32,
    ) -> Option<(f32, f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            ..previous
        });
        self.invalidate_paint_cache();
        Some((target, bounds.width, bounds.max_offset))
    }

    pub fn touch_scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    ) -> bool {
        self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, true, true)
    }

    fn scroll_at_with_axes_kind(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
        touch_drag: bool,
    ) -> bool {
        let (delta_x, delta_y) = self.lock_scroll_axis(delta_x, delta_y);
        let delta_y = delta_y * f64::from(self.scroll_physics.delta_scale);
        let delta_x = delta_x * f64::from(self.scroll_physics.delta_scale);
        let text_field_indices: Vec<usize> = if self
            .text_field_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.text_field_bounds.len()).collect()
        } else {
            self.text_field_hit_index
                .candidates(
                    self.text_field_bounds.len(),
                    |index| {
                        let field = &self.text_field_bounds[index];
                        [field.x, field.y, field.width, field.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let text_area = text_field_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .find(|field| {
                if !field.multiline {
                    return false;
                }
                let (local_x, local_y) =
                    super::hit_test::paint_local_point(field.paint_transform, x, y);
                local_x >= f64::from(field.x)
                    && local_y >= f64::from(field.y)
                    && local_x < f64::from(field.x + field.width)
                    && local_y < f64::from(field.y + field.height)
            })
            .cloned();
        if let Some(field) = text_area {
            let content_height =
                self.text_area_content_height(&field.value, field.width - 24.0, field.font_size);
            let max_offset = (content_height - (field.height - 24.0).max(1.0)).max(0.0);
            let previous = field.editor.get().vertical_scroll;
            let next = finite_scroll_offset(previous - delta_y as f32, max_offset);
            if next != previous {
                field.editor.update(|editor| editor.vertical_scroll = next);
                self.invalidate_paint_cache();
                return true;
            }
        }
        let now = Instant::now();
        let mut remaining_x = delta_x;
        let mut remaining_y = delta_y;
        let mut consumed = false;
        // Try nested scroll regions from the inside out. When an inner region
        // reaches an edge, pass only the unconsumed delta to its parent.
        let scroll_candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            x,
            y,
        );
        for bounds in scroll_candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
            .filter(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
            })
        {
            let scroll_delta = if bounds.horizontal {
                &mut remaining_x
            } else {
                &mut remaining_y
            };
            if *scroll_delta == 0.0 {
                continue;
            }
            let previous = bounds.motion.get();
            let requested = previous.offset + previous.overscroll - *scroll_delta as f32;
            let next_offset = finite_scroll_offset(requested, bounds.max_offset);
            let raw_overscroll = requested - next_offset;
            let extent = if bounds.horizontal {
                bounds.width
            } else {
                bounds.height
            };
            let next_overscroll = elastic_overscroll(raw_overscroll, extent);
            let actual_delta =
                next_offset + next_overscroll - previous.offset - previous.overscroll;
            if actual_delta == 0.0 {
                continue;
            }
            *scroll_delta += f64::from(actual_delta);
            consumed = true;
            let velocity = if precise {
                let elapsed = self
                    .last_scroll_event
                    .map(|last| now.duration_since(last).as_secs_f32())
                    .filter(|seconds| *seconds > 0.0 && *seconds < 0.15)
                    .unwrap_or(1.0 / 60.0);
                let blend = self.scroll_physics.velocity_blend;
                let retained = 1.0 - blend;
                ((if previous.velocity.is_finite() {
                    previous.velocity
                } else {
                    0.0
                }) * retained
                    + actual_delta / elapsed * blend)
                    .clamp(
                        -self.scroll_physics.max_velocity,
                        self.scroll_physics.max_velocity,
                    )
            } else {
                0.0
            };
            bounds.motion.set(ScrollMotion {
                offset: next_offset,
                velocity,
                overscroll: next_overscroll,
                spring_velocity: 0.0,
                overscroll_held: touch_drag && next_overscroll != 0.0,
                ..previous
            });
        }
        if !consumed {
            return false;
        }
        self.last_scroll_event = Some(now);
        self.last_animation_tick = Some(now);
        true
    }

    fn lock_scroll_axis(&mut self, delta_x: f64, delta_y: f64) -> (f64, f64) {
        if delta_x == 0.0 && delta_y == 0.0 {
            return (delta_x, delta_y);
        }
        let now = Instant::now();
        let prior_lock = self.scroll_axis_lock.filter(|lock| {
            now.saturating_duration_since(lock.last_event) <= std::time::Duration::from_millis(160)
        });
        let horizontal = if let Some(lock) = prior_lock {
            let current = if lock.horizontal {
                delta_x.abs()
            } else {
                delta_y.abs()
            };
            let other = if lock.horizontal {
                delta_y.abs()
            } else {
                delta_x.abs()
            };
            if other > current * 1.6 && other >= 4.0 {
                !lock.horizontal
            } else {
                lock.horizontal
            }
        } else {
            delta_x.abs() > delta_y.abs()
        };
        self.scroll_axis_lock = Some(ScrollAxisLock {
            horizontal,
            last_event: now,
        });
        if horizontal {
            (delta_x, 0.0)
        } else {
            (0.0, delta_y)
        }
    }

    /// Reports whether a held pointer drag is close enough to a scroll edge to
    /// keep the native event loop ticking while the pointer stays still.
    pub fn has_drag_autoscroll_candidate(&mut self) -> bool {
        let Some(drag) = self.drag_machine.active_ref() else {
            return false;
        };
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            drag.current_x(),
            drag.current_y(),
        );
        candidates.into_iter().rev().any(|index| {
            self.scroll_bounds.get(index).is_some_and(|bounds| {
                scroll_edge_speed(bounds, drag.current_x(), drag.current_y()).is_some()
            })
        })
    }

    /// Advances edge scrolling for an active pointer drag. The rate scales
    /// with proximity to the edge and is independent of display refresh rate.
    pub fn advance_drag_autoscroll(&mut self, now: Instant) -> bool {
        let Some(drag) = self.drag_machine.active_ref() else {
            self.last_drag_autoscroll_tick = None;
            return false;
        };
        let (x, y) = (drag.current_x(), drag.current_y());
        let elapsed = self
            .last_drag_autoscroll_tick
            .replace(now)
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.05))
            .unwrap_or(0.0);
        if elapsed <= 0.0 {
            return false;
        }
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            x,
            y,
        );
        for bounds in candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
        {
            let Some(speed) = scroll_edge_speed(bounds, x, y) else {
                continue;
            };
            let motion = bounds.motion.get();
            let next = finite_scroll_offset(motion.offset + speed * elapsed, bounds.max_offset);
            if next == motion.offset {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                offset: next,
                velocity: 0.0,
                ..motion
            });
            self.last_animation_tick = Some(now);
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Releases rubber-band displacement after the active finger lifts.
    pub fn end_touch_scroll(&mut self) -> bool {
        let mut released = false;
        for bounds in &self.scroll_bounds {
            let motion = bounds.motion.get();
            if motion.overscroll_held {
                bounds.motion.set(ScrollMotion {
                    overscroll_held: false,
                    ..motion
                });
                released = true;
            }
        }
        if released {
            self.last_animation_tick = Some(Instant::now());
            self.invalidate_paint_cache();
        }
        released
    }

    /// Advances touchpad glides and rubber-band springs with frame-rate
    /// independent motion.
    pub fn advance_scroll_animations(&mut self, now: Instant) -> bool {
        let Some(last) = self.last_animation_tick.replace(now) else {
            return false;
        };
        let elapsed = now.duration_since(last).as_secs_f32().clamp(0.0, 0.05);
        if elapsed == 0.0 {
            return false;
        }
        let decay = (-elapsed / self.scroll_physics.decay_seconds).exp();
        let mut changed = false;
        for bounds in &self.scroll_bounds {
            let mut motion = bounds.motion.get();
            let velocity = if motion.velocity.is_finite() {
                motion.velocity
            } else {
                0.0
            };
            let mut motion_changed = false;
            if !motion.overscroll_held && velocity.abs() >= self.scroll_physics.stop_velocity {
                let proposed = motion.offset + velocity * elapsed;
                let clamped = finite_scroll_offset(proposed, bounds.max_offset);
                motion.offset = clamped;
                if clamped != proposed {
                    let extent = if bounds.horizontal {
                        bounds.width
                    } else {
                        bounds.height
                    };
                    motion.overscroll = elastic_overscroll(proposed - clamped, extent);
                    motion.spring_velocity = velocity;
                    motion.velocity = 0.0;
                } else {
                    motion.velocity = velocity * decay;
                }
                motion_changed = true;
            } else if !motion.overscroll_held && motion.velocity != 0.0 {
                motion.velocity = 0.0;
                motion_changed = true;
            }

            if !motion.overscroll_held && motion.overscroll != 0.0 {
                // Critically damped spring returns to rest without oscillation.
                const SPRING_OMEGA: f32 = 14.0;
                const SPRING_DAMPING: f32 = 28.0;
                let acceleration = -SPRING_OMEGA * SPRING_OMEGA * motion.overscroll
                    - SPRING_DAMPING * motion.spring_velocity;
                motion.spring_velocity += acceleration * elapsed;
                motion.overscroll += motion.spring_velocity * elapsed;
                if motion.overscroll.abs() < 0.15 && motion.spring_velocity.abs() < 3.0 {
                    motion.overscroll = 0.0;
                    motion.spring_velocity = 0.0;
                }
                motion_changed = true;
            }
            if motion_changed {
                bounds.motion.set(motion);
                changed = true;
            }
        }
        changed
    }

    pub fn has_active_scroll_animation(&self) -> bool {
        self.scroll_bounds.iter().any(|bounds| {
            let motion = bounds.motion.get();
            (!motion.overscroll_held
                && motion.velocity.is_finite()
                && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || (!motion.overscroll_held && motion.overscroll.abs() >= 0.15)
        })
    }

    /// Stops an in-flight scroll glide when the user presses inside that
    /// scroll region. Returns true when the press should only stop motion and
    /// must not activate the content underneath it.
    pub fn stop_scroll_animation_at(&mut self, x: f64, y: f64) -> bool {
        let mut stopped = false;
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            x,
            y,
        );
        for bounds in candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
            .filter(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
            })
        {
            let motion = bounds.motion.get();
            let moving = (motion.velocity.is_finite()
                && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || motion.overscroll.abs() >= 0.15;
            if !moving {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                ..motion
            });
            stopped = true;
        }
        if stopped {
            self.last_animation_tick = None;
            self.invalidate_paint_cache();
        }
        stopped
    }

    pub fn ime_cursor_location(&mut self) -> Option<(f64, f64)> {
        let field = self.focused_field()?.clone();
        let (display, caret) = compose_preedit(&field.value, &field.editor.get());
        let caret = clamp_boundary(&display, caret);
        let (line, line_start) = if field.multiline {
            line_at_byte(&display, caret)
        } else {
            (0, 0)
        };
        let multiline_position = field
            .multiline
            .then(|| {
                self.text_area_cursor_position(
                    &display,
                    field.width - 24.0,
                    caret,
                    field.font_size,
                    field.editor.get().cursor_affinity,
                )
            })
            .flatten();
        let x = field.x
            + 12.0
            + multiline_position.map_or_else(
                || {
                    self.single_line_caret_x(
                        &display,
                        field.font_size,
                        (field.width - 24.0).max(1.0),
                        caret,
                        field.editor.get().cursor_affinity,
                    )
                    .unwrap_or_else(|| {
                        self.measure_text(&display[line_start..caret], field.font_size)
                            .0
                    })
                },
                |position| position.0,
            )
            - if field.multiline {
                0.0
            } else {
                field.editor.get().horizontal_scroll
            };
        let y = field.y
            + 12.0
            + if field.multiline {
                multiline_position
                    .map_or(line as f32 * field.font_size * 1.35, |position| position.1)
                    - field.editor.get().vertical_scroll
            } else {
                0.0
            };
        Some((f64::from(x), f64::from(y)))
    }

    pub fn insert_text(&mut self, text: &str) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable {
            return None;
        }
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        if let Some(ranges) = field.editor.get().block_selection {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let ranges = ranges
                .into_iter()
                .filter(|range| range.start <= range.end && range.end <= next_value.len())
                .collect::<Vec<_>>();
            if !ranges.is_empty() {
                let cursor = ranges[0].start + text.len();
                field.editor.update(|editor| {
                    push_text_history(
                        &mut editor.undo,
                        TextEditSnapshot {
                            value: next_value.clone(),
                            cursor: editor.cursor,
                            anchor: editor.anchor,
                            cursor_affinity: editor.cursor_affinity,
                            anchor_affinity: editor.anchor_affinity,
                        },
                    );
                    for range in ranges.iter().rev() {
                        next_value.replace_range(range.clone(), &text);
                    }
                    editor.cursor = cursor.min(next_value.len());
                    editor.anchor = editor.cursor;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.preferred_x = None;
                    editor.redo.clear();
                    editor.last_insert = None;
                    editor.last_insert_cursor = None;
                });
                self.update_cached_value(&path, &next_value);
                return Some((field.id, next_value));
            }
        }
        let normalized = if field.multiline {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text.to_owned()
        };
        let text: String = normalized
            .chars()
            .filter(|character| {
                if field.multiline {
                    !character.is_control() || matches!(character, '\n' | '\t')
                } else {
                    !character.is_control()
                }
            })
            .collect();
        if text.is_empty() {
            return None;
        }
        field.editor.update(|editor| {
            let previous = TextEditSnapshot {
                value: next_value.clone(),
                cursor: editor.cursor,
                anchor: editor.anchor,
                cursor_affinity: editor.cursor_affinity,
                anchor_affinity: editor.anchor_affinity,
            };
            let (start, end) = selection_range(editor, &next_value);
            let grouped = start == end
                && start == previous.cursor
                && editor.last_insert_cursor == Some(start)
                && editor
                    .last_insert
                    .is_some_and(|last| last.elapsed() <= TEXT_EDIT_GROUP_INTERVAL);
            next_value.replace_range(start..end, &text);
            if next_value != previous.value {
                if !grouped {
                    push_text_history(&mut editor.undo, previous);
                }
                editor.redo.clear();
            }
            editor.cursor = start + text.len();
            editor.anchor = editor.cursor;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.preferred_x = None;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.last_insert = Some(Instant::now());
            editor.last_insert_cursor = Some(editor.cursor);
        });
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
    }

    /// Reads selected text from the focused editor without rescanning fields.
    pub fn selected_text(&mut self) -> Option<String> {
        let field = self.focused_field()?;
        if let Some(ranges) = field.editor.get().block_selection {
            let rows = ranges
                .iter()
                .filter(|range| range.start < range.end)
                .map(|range| field.value[range.clone()].to_owned())
                .collect::<Vec<_>>();
            return (!rows.is_empty()).then(|| rows.join("\n"));
        }
        let (start, end) = selection_range(&field.editor.get(), &field.value);
        (start != end).then(|| field.value[start..end].to_owned())
    }

    pub fn delete_selection(&mut self) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable {
            return None;
        }
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let mut deleted = false;
        field.editor.update(|editor| {
            if let Some(ranges) = editor.block_selection.take() {
                editor.block_selection_anchor = None;
                let ranges = ranges
                    .into_iter()
                    .filter(|range| range.start < range.end)
                    .collect::<Vec<_>>();
                if ranges.is_empty() {
                    return;
                }
                push_text_history(
                    &mut editor.undo,
                    TextEditSnapshot {
                        value: next_value.clone(),
                        cursor: editor.cursor,
                        anchor: editor.anchor,
                        cursor_affinity: editor.cursor_affinity,
                        anchor_affinity: editor.anchor_affinity,
                    },
                );
                for range in ranges.iter().rev() {
                    next_value.replace_range(range.clone(), "");
                }
                let cursor = ranges[0].start;
                editor.cursor = cursor;
                editor.anchor = cursor;
                editor.block_selection_anchor = None;
                editor.redo.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
                deleted = true;
                return;
            }
            let (start, end) = selection_range(editor, &next_value);
            if start == end {
                return;
            }
            push_text_history(
                &mut editor.undo,
                TextEditSnapshot {
                    value: next_value.clone(),
                    cursor: editor.cursor,
                    anchor: editor.anchor,
                    cursor_affinity: editor.cursor_affinity,
                    anchor_affinity: editor.anchor_affinity,
                },
            );
            next_value.replace_range(start..end, "");
            editor.cursor = start;
            editor.anchor = start;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            editor.redo.clear();
            deleted = true;
        });
        if !deleted {
            return None;
        }
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
    }

    pub fn update_preedit(&mut self, text: String, cursor_range: Option<(usize, usize)>) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if !field.editable {
            return false;
        }
        field.editor.update(|editor| {
            editor.preedit = text;
            editor.preedit_cursor = cursor_range;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        true
    }

    /// Cancels transient IME composition without changing committed text or selection.
    pub fn cancel_preedit(&mut self) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let mut changed = false;
        field.editor.update(|editor| {
            changed = !editor.preedit.is_empty() || editor.preedit_cursor.is_some();
            editor.preedit.clear();
            editor.preedit_cursor = None;
        });
        changed
    }

    pub fn edit_key(&mut self, key: &str, modifiers: KeyModifiers) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable
            && !matches!(
                key,
                "Named(ArrowLeft)"
                    | "Named(ArrowRight)"
                    | "Named(ArrowUp)"
                    | "Named(ArrowDown)"
                    | "Named(Home)"
                    | "Named(End)"
            )
            && !(crate::platform::DesktopPlatform::current().is_primary_modifier(modifiers)
                && key.eq_ignore_ascii_case("a"))
        {
            return None;
        }
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let mut changed = false;
        let vertical_target =
            if field.multiline && matches!(key, "Named(ArrowUp)" | "Named(ArrowDown)") {
                let editor = field.editor.get();
                self.text_area_vertical_target(
                    &next_value,
                    field.width - 24.0,
                    editor.cursor,
                    editor.preferred_x,
                    key == "Named(ArrowUp)",
                )
            } else {
                None
            };
        let visual_line_edge = if field.multiline
            && matches!(key, "Named(Home)" | "Named(End)")
            && !modifiers.control
            && !modifiers.super_key
        {
            let cursor = field.editor.get().cursor;
            self.text_area_visual_line_edge(
                &next_value,
                field.width - 24.0,
                cursor,
                key == "Named(End)",
            )
        } else {
            None
        };
        field.editor.update(|editor| {
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            let previous = TextEditSnapshot {
                value: next_value.clone(),
                cursor: editor.cursor,
                anchor: editor.anchor,
                cursor_affinity: editor.cursor_affinity,
                anchor_affinity: editor.anchor_affinity,
            };
            if (key == "z" || key == "Z") && (modifiers.control || modifiers.super_key) {
                let snapshot = if modifiers.shift {
                    editor.redo.pop().inspect(|_| {
                        push_text_history(&mut editor.undo, previous);
                    })
                } else {
                    editor.undo.pop().inspect(|_| {
                        push_text_history(&mut editor.redo, previous);
                    })
                };
                if let Some(snapshot) = snapshot {
                    next_value = snapshot.value;
                    editor.cursor = clamp_boundary(&next_value, snapshot.cursor);
                    editor.anchor = clamp_boundary(&next_value, snapshot.anchor);
                    editor.cursor_affinity = snapshot.cursor_affinity;
                    editor.anchor_affinity = snapshot.anchor_affinity;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    changed = next_value != field.value;
                }
                return;
            }
            if (key == "y" || key == "Y") && (modifiers.control || modifiers.super_key) {
                if let Some(snapshot) = editor.redo.pop() {
                    push_text_history(&mut editor.undo, previous);
                    next_value = snapshot.value;
                    editor.cursor = clamp_boundary(&next_value, snapshot.cursor);
                    editor.anchor = clamp_boundary(&next_value, snapshot.anchor);
                    editor.cursor_affinity = snapshot.cursor_affinity;
                    editor.anchor_affinity = snapshot.anchor_affinity;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    changed = next_value != field.value;
                }
                return;
            }
            if !matches!(key, "Named(ArrowUp)" | "Named(ArrowDown)") {
                editor.preferred_x = None;
            }
            let (start, end) = selection_range(editor, &next_value);
            let word_modifier =
                crate::platform::DesktopPlatform::current().is_word_modifier(modifiers);
            match key {
                "a" | "A" if modifiers.control || modifiers.super_key => {
                    editor.anchor = 0;
                    editor.cursor = next_value.len();
                }
                "Named(Backspace)" | "Named(Delete)" if start != end => {
                    next_value.replace_range(start..end, "");
                    editor.cursor = start;
                    editor.anchor = start;
                    changed = true;
                }
                "Named(Backspace)" if start > 0 => {
                    let previous = if word_modifier {
                        previous_word_boundary(&next_value, start)
                    } else {
                        previous_boundary(&next_value, start)
                    };
                    next_value.replace_range(previous..start, "");
                    editor.cursor = previous;
                    editor.anchor = previous;
                    changed = true;
                }
                "Named(Delete)" if end < next_value.len() => {
                    let next = if word_modifier {
                        next_word_boundary(&next_value, end)
                    } else {
                        next_boundary(&next_value, end)
                    };
                    next_value.replace_range(end..next, "");
                    editor.cursor = end;
                    editor.anchor = end;
                    changed = true;
                }
                "Named(ArrowLeft)" => {
                    let cursor = if !modifiers.shift && start != end {
                        start
                    } else if modifiers.super_key {
                        if field.multiline {
                            line_at_byte(&next_value, editor.cursor).1
                        } else {
                            0
                        }
                    } else if word_modifier && !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_word_move(
                            &next_value,
                            field.font_size,
                            if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            editor.cursor,
                            editor.cursor_affinity,
                            true,
                            field.multiline,
                        )
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| previous_word_boundary(&next_value, editor.cursor))
                    } else if word_modifier {
                        previous_word_boundary(&next_value, editor.cursor)
                    } else if !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_caret_move(
                            &next_value,
                            field.font_size,
                            if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            editor.cursor,
                            editor.cursor_affinity,
                            true,
                            field.multiline,
                        )
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| previous_boundary(&next_value, editor.cursor))
                    } else {
                        previous_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowRight)" => {
                    let cursor = if !modifiers.shift && start != end {
                        end
                    } else if modifiers.super_key {
                        if field.multiline {
                            line_end_boundary(&next_value, editor.cursor)
                        } else {
                            next_value.len()
                        }
                    } else if word_modifier && !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_word_move(
                            &next_value,
                            field.font_size,
                            if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            editor.cursor,
                            editor.cursor_affinity,
                            false,
                            field.multiline,
                        )
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| next_word_boundary(&next_value, editor.cursor))
                    } else if word_modifier {
                        next_word_boundary(&next_value, editor.cursor)
                    } else if !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_caret_move(
                            &next_value,
                            field.font_size,
                            if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            editor.cursor,
                            editor.cursor_affinity,
                            false,
                            field.multiline,
                        )
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| next_boundary(&next_value, editor.cursor))
                    } else {
                        next_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowUp)" if field.multiline => {
                    let (cursor, preferred_x) = vertical_target.unwrap_or_else(|| {
                        (
                            vertical_line_target(&next_value, editor.cursor, false),
                            editor.preferred_x.unwrap_or_default(),
                        )
                    });
                    editor.cursor = cursor;
                    editor.preferred_x = Some(preferred_x);
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowDown)" if field.multiline => {
                    let (cursor, preferred_x) = vertical_target.unwrap_or_else(|| {
                        (
                            vertical_line_target(&next_value, editor.cursor, true),
                            editor.preferred_x.unwrap_or_default(),
                        )
                    });
                    editor.cursor = cursor;
                    editor.preferred_x = Some(preferred_x);
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(Home)" => {
                    editor.cursor = if modifiers.control || modifiers.super_key || !field.multiline
                    {
                        0
                    } else {
                        visual_line_edge
                            .unwrap_or_else(|| line_at_byte(&next_value, editor.cursor).1)
                    };
                    if !modifiers.shift {
                        editor.anchor = editor.cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(End)" => {
                    editor.cursor = if modifiers.control || modifiers.super_key || !field.multiline
                    {
                        next_value.len()
                    } else {
                        visual_line_edge.unwrap_or_else(|| {
                            let start = line_at_byte(&next_value, editor.cursor).1;
                            start
                                + next_value[start..]
                                    .find('\n')
                                    .unwrap_or(next_value.len() - start)
                        })
                    };
                    if !modifiers.shift {
                        editor.anchor = editor.cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                _ => {}
            }
            if changed && next_value != previous.value {
                push_text_history(&mut editor.undo, previous);
                editor.redo.clear();
            }
        });
        if changed {
            self.update_cached_value(&path, &next_value);
            Some((field.id, next_value))
        } else {
            None
        }
    }

    pub(super) fn update_cached_value(&mut self, path: &crate::view::NodePath, value: &str) {
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            path,
        );
        if let Some(field) = index.and_then(|index| self.text_field_bounds.get_mut(index)) {
            field.value = value.to_owned();
            field
                .editor
                .update(|editor| editor.observed_value = value.to_owned());
        }
    }

    pub(super) fn focused_field(&mut self) -> Option<&TextFieldBounds> {
        // This lookup is used for each key/text/IME event; build the map once
        // per bounds frame instead of scanning all text fields per event.
        let path = self.focused_text_field.as_ref()?.clone();
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            &path,
        )?;
        self.text_field_bounds.get(index)
    }
}

fn scroll_edge_speed(bounds: &ScrollBounds, x: f64, y: f64) -> Option<f32> {
    if bounds.max_offset <= 0.0
        || x < f64::from(bounds.x)
        || y < f64::from(bounds.y)
        || x >= f64::from(bounds.x + bounds.width)
        || y >= f64::from(bounds.y + bounds.height)
        || !bounds
            .clips
            .iter()
            .all(|clip| super::contains_clip(clip, x, y))
    {
        return None;
    }
    let (start, span, coordinate) = if bounds.horizontal {
        (bounds.x, bounds.width, x as f32)
    } else {
        (bounds.y, bounds.height, y as f32)
    };
    let band = (span * 0.12).clamp(18.0, 56.0).min(span * 0.5);
    if band <= 0.0 {
        return None;
    }
    let leading_distance = coordinate - start;
    let trailing_distance = start + span - coordinate;
    let (direction, distance) = if leading_distance < band {
        (-1.0, leading_distance)
    } else if trailing_distance < band {
        (1.0, trailing_distance)
    } else {
        return None;
    };
    let proximity = (1.0 - (distance / band).clamp(0.0, 1.0)).powi(2);
    let signed_speed = direction * 900.0 * proximity;
    let offset = bounds.motion.get().offset;
    if (signed_speed < 0.0 && offset <= 0.0) || (signed_speed > 0.0 && offset >= bounds.max_offset)
    {
        None
    } else {
        Some(signed_speed)
    }
}

fn word_selection_range(value: &str, cursor: usize) -> std::ops::Range<usize> {
    if value.is_empty() {
        return 0..0;
    }
    let cursor = clamp_boundary(value, cursor);
    let probe = if cursor == value.len() {
        value
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(start, _)| start)
    } else {
        cursor
    };
    let mut fallback = None;
    for (start, segment) in value.split_word_bound_indices() {
        let end = start + segment.len();
        if probe < start || probe >= end {
            continue;
        }
        if segment.chars().any(char::is_alphanumeric) {
            return start..end;
        }
        fallback = Some(start..end);
        break;
    }
    fallback.unwrap_or_else(|| {
        value
            .grapheme_indices(true)
            .find(|(start, grapheme)| probe >= *start && probe < *start + grapheme.len())
            .map_or(probe..probe, |(start, grapheme)| {
                start..start + grapheme.len()
            })
    })
}

fn line_selection_range(value: &str, cursor: usize) -> std::ops::Range<usize> {
    let cursor = clamp_boundary(value, cursor);
    let start = value[..cursor].rfind('\n').map_or(0, |index| index + 1);
    let end = value[cursor..]
        .find('\n')
        .map_or(value.len(), |index| cursor + index + 1);
    start..end
}
