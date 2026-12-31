use super::*;

impl WidgetRenderer {
    pub(crate) fn ensure_focus_visible(&mut self, identity: &crate::view::NodePath) -> bool {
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
                .candidates_transformed(
                    self.scroll_bounds.len(),
                    |index| {
                        let bounds = &self.scroll_bounds[index];
                        (
                            [bounds.x, bounds.y, bounds.width, bounds.height],
                            bounds.paint_transform,
                        )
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
        let (local_x, _) =
            crate::widgets::hit_test::paint_local_point(field.paint_transform, x, 0.0);
        let world_point = field.paint_transform
            * vello::kurbo::Point::new(local_x, f64::from(field.y + field.height / 2.0));
        self.select_to_point(x, world_point.y)
    }

    pub fn select_to_point(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let before = field.editor.get();
        let cursor = self.cursor_index_at(&field, x, y);
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.cursor = cursor;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.machines.selection.abort();
        let after = field.editor.get();
        let changed = before.cursor != after.cursor
            || before.cursor_affinity != after.cursor_affinity
            || before.block_selection != after.block_selection
            || before.block_selection_anchor != after.block_selection_anchor;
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
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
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
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            editor.block_selection_anchor = Some((x, y));
            editor.block_selection = Some(std::iter::once(cursor..cursor).collect());
        });
        self.machines.selection.begin_at([x, y]);
        self.invalidate_paint_cache();
        true
    }

    pub fn update_block_selection(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let editor = field.editor.get();
        let Some((anchor_x, anchor_y)) = editor.block_selection_anchor else {
            // The editor dropped the selection elsewhere: keep the machine's
            // state timeline in sync (REQ-384 ph2d).
            self.machines.selection.abort();
            return false;
        };
        // Drive the discrete selection timeline; the machine's origin is the
        // anchor pointer (parity with block_selection_anchor).
        if self.machines.selection.is_active() {
            self.machines.selection.extend([x, y]);
        } else {
            self.machines.selection.move_to([x, y]);
        }
        let [anchor_x, anchor_y] = self
            .machines
            .selection
            .origin()
            .unwrap_or([anchor_x, anchor_y]);
        let (local_anchor_x, local_anchor_y) =
            crate::widgets::hit_test::paint_local_point(field.paint_transform, anchor_x, anchor_y);
        let (local_x, local_y) =
            crate::widgets::hit_test::paint_local_point(field.paint_transform, x, y);
        let cursor = self.cursor_index_at_local(&field, local_x, local_y);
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
        let first_row = row_for(local_anchor_y).min(row_for(local_y));
        let last_row = row_for(local_anchor_y).max(row_for(local_y));
        let left_x = local_anchor_x.min(local_x);
        let right_x = local_anchor_x.max(local_x);
        let mut ranges = Vec::with_capacity((last_row - first_row + 1) as usize);
        for row in first_row..=last_row {
            let row_y = content_top + (f64::from(row) + 0.5) * row_height;
            let start = self.cursor_index_at_local(&field, left_x, row_y);
            let end = self.cursor_index_at_local(&field, right_x, row_y);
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
        // REQ-542: a compact DragValue is its own TextField; there is no
        // adjacent input to hunt for, so focus the hit scrub target directly.
        let compact = self
            .slider_bounds
            .iter()
            .find(|bounds| bounds.scrub.is_some() && contains_slider(bounds, x, y))
            .map(|bounds| bounds.identity.clone());
        if let Some(identity) = compact {
            return self.focus_compact_drag_value(&identity);
        }
        let slider = self
            .slider_bounds
            .iter()
            .find(|bounds| contains_slider(bounds, x, y));
        let Some(slider) = slider else {
            return false;
        };
        // The DragValue composite is an HStack(TextField, Slider): the input
        // sits immediately to the left of the slider on the same row.
        let field = self
            .text_field_bounds
            .iter()
            .filter(|field| {
                let (_, ly) =
                    crate::widgets::hit_test::paint_local_point(field.paint_transform, x, y);
                let top = f64::from(field.y);
                let bottom = f64::from(field.y + field.height);
                ly >= top && ly <= bottom
            })
            .filter(|field| f64::from(field.x + field.width) <= f64::from(slider.x) + 4.0)
            .max_by(|a, b| f64::from(a.x + a.width).total_cmp(&f64::from(b.x + b.width)));
        let Some(field) = field.cloned() else {
            return false;
        };
        let center = field.paint_transform
            * vello::kurbo::Point::new(
                f64::from(field.x) + f64::from(field.width) / 2.0,
                f64::from(field.y) + f64::from(field.height) / 2.0,
            );
        if !self.set_focus_at(center.x, center.y) {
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

    /// REQ-542: focus a compact scrub box's own text editor and select all,
    /// so the next keystroke replaces the displayed numeric value.
    pub(crate) fn focus_compact_drag_value(&mut self, identity: &crate::view::NodePath) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|field| &field.identity == identity)
            .cloned()
        else {
            return false;
        };
        let center = field.paint_transform
            * vello::kurbo::Point::new(
                f64::from(field.x) + f64::from(field.width) / 2.0,
                f64::from(field.y) + f64::from(field.height) / 2.0,
            );
        if !self.set_focus_at(center.x, center.y) {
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
        let was_active = self.machines.selection.is_active();
        let summary = self.machines.selection.release([x, y]);
        was_active && summary.is_some()
    }

    pub fn select_word_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Word)
    }

    pub fn select_line_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Line)
    }

    pub fn select_to_point_with_granularity(
        &mut self,
        x: f64,
        y: f64,
        origin: (f64, f64),
        granularity: u8,
    ) -> bool {
        if granularity <= 1 {
            return self.select_to_point(x, y);
        }
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if field.password {
            return false;
        }
        let origin_cursor = self.cursor_index_at(&field, origin.0, origin.1);
        let target_cursor = self.cursor_index_at(&field, x, y);
        let (origin_range, target_range) = if granularity == 2 {
            (
                word_selection_range(&field.value, origin_cursor),
                word_selection_range(&field.value, target_cursor),
            )
        } else {
            (
                line_selection_range(&field.value, origin_cursor),
                line_selection_range(&field.value, target_cursor),
            )
        };
        let (next_anchor, next_cursor) = if target_range.start < origin_range.start {
            (origin_range.end, target_range.start)
        } else if target_range.end > origin_range.end {
            (origin_range.start, target_range.end)
        } else {
            (origin_range.start, origin_range.end)
        };
        let before = field.editor.get();
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.anchor = next_anchor;
            editor.cursor = next_cursor;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        let after = field.editor.get();
        let changed = before.anchor != after.anchor || before.cursor != after.cursor;
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    pub(crate) fn select_text_unit_at(&mut self, x: f64, y: f64, unit: TextSelectionUnit) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if field.password {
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

    pub(crate) fn cursor_index_at(&mut self, field: &TextFieldBounds, x: f64, y: f64) -> usize {
        let (local_x, local_y) =
            crate::widgets::hit_test::paint_local_point(field.paint_transform, x, y);
        self.cursor_index_at_local(field, local_x, local_y)
    }

    pub(crate) fn cursor_index_at_local(
        &mut self,
        field: &TextFieldBounds,
        x: f64,
        y: f64,
    ) -> usize {
        if field.multiline {
            let (index, affinity) = self.text_area_cursor_hit_at_local(field, x, y);
            field.editor.update(|editor| {
                editor.cursor_affinity = affinity;
                editor.anchor_affinity = affinity;
            });
            return index;
        }
        let editor = field.editor.get();
        let masked = field.password && !editor.password_revealed;
        let display_value = if masked {
            crate::widgets::mask_password_value(&field.value)
        } else {
            field.value.clone()
        };
        let map_to_value = |display_index: usize| -> usize {
            if !masked {
                return clamp_boundary(&field.value, display_index);
            }
            let clamped = clamp_boundary(&display_value, display_index);
            let graphemes = display_value[..clamped].graphemes(true).count();
            field
                .value
                .grapheme_indices(true)
                .nth(graphemes)
                .map_or(field.value.len(), |(index, _)| index)
        };
        let icon = self
            .leading_icon_by_identity
            .get(&field.identity)
            .map(String::as_str);
        let text_x = (x as f32
            - crate::view::text_field_text_x(field.x, editor.horizontal_scroll, icon))
        .max(0.0);
        let content_width = crate::view::text_field_content_width(field.width, icon);
        // BiDi/RTL-aware click mapping shares the same layout as paint and
        // selection spans; the old prefix-measure path mapped pure-RTL
        // fields onto visual-left-to-right coordinates.
        if let Some((index, affinity)) =
            self.single_line_hit_test(&display_value, field.font_size, content_width, text_x)
        {
            field.editor.update(|editor| {
                editor.cursor_affinity = affinity;
                editor.anchor_affinity = affinity;
            });
            return map_to_value(index);
        }
        // Fall back to the prefix-measure path for pathological shapes the
        // buffer cannot hit-test (e.g. zero-width fields or empty strings).
        let font_size = field.font_size;
        let content = display_value.split('\n').next().unwrap_or_default();
        let mut nearest = 0;
        for (byte_index, _) in content
            .grapheme_indices(true)
            .chain(std::iter::once((content.len(), "")))
        {
            if self.measure_text(&content[..byte_index], font_size).0 <= text_x {
                nearest = byte_index;
            } else {
                break;
            }
        }
        map_to_value(nearest)
    }

    pub(crate) fn text_area_cursor_hit_at_local(
        &mut self,
        field: &TextFieldBounds,
        x: f64,
        y: f64,
    ) -> (usize, Affinity) {
        let scale = self.scale_factor;
        let width_logical = (field.width - 24.0).max(1.0);
        let point_x = ((x as f32 - field.x - 12.0) * scale).max(0.0);
        let point_y =
            ((y as f32 - field.y - 12.0 + field.editor.get().vertical_scroll) * scale).max(0.0);
        self.with_shaped_layout(
            &field.value,
            field.font_size,
            Some((width_logical * scale).max(1.0)),
            Wrap::WordOrGlyph,
            |layout| {
                let cursor = parley::Cursor::from_point(layout, point_x, point_y);
                (
                    clamp_boundary(&field.value, cursor.index()),
                    Affinity::from_parley(cursor.affinity()),
                )
            },
        )
    }

    pub(crate) fn text_area_content_height(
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
}
