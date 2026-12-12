use super::*;

impl WidgetRenderer {
    pub(crate) fn text_area_cursor_position(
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
        let font_profile = self.font_profile.clone();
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
            let default_attrs = ui_font_attrs_with(font_family.as_deref());
            if let Some(profile) = font_profile.as_ref() {
                let source = [crate::view::TextSpan {
                    text: text.to_owned(),
                    style: crate::view::TextSpanStyle::Plain,
                    role: None,
                    target: None,
                    letter_spacing: None,
                    letter_spacing_milli: None,
                    font_family: None,
                    font_scale_per_mille: None,
                    font_feature: None,
                    color: None,
                }];
                let spans = crate::widgets::font_profile_spans(&source, profile);
                let runs: Vec<(&str, cosmic_text::Attrs<'_>)> = spans
                    .iter()
                    .map(|span| {
                        let mut attrs = ui_font_attrs_with(
                            span.font_family.as_deref().or(font_family.as_deref()),
                        );
                        if let Some(height) = span.font_scale_per_mille {
                            attrs = attrs.metrics(Metrics::new(
                                scaled_font_size * f32::from(height) / 1000.0,
                                scaled_font_size * 1.35,
                            ));
                        }
                        (span.text.as_str(), attrs)
                    })
                    .collect();
                buffer.set_rich_text(runs, &default_attrs, Shaping::Advanced, None);
            } else {
                buffer.set_text(text, &default_attrs, Shaping::Advanced, None);
            }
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

    pub(crate) fn text_area_vertical_target(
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

    pub(crate) fn text_area_visual_line_edge(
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

    pub(crate) fn text_area_selection_spans(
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
        let (start, end) = (start.min(end), start.max(end));
        let start_cursor = text_cursor(text, start);
        let end_cursor = text_cursor(text, end);
        buffer
            .layout_runs()
            .filter(|run| run.line_i >= start_cursor.line && run.line_i <= end_cursor.line)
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
    pub(crate) fn text_field_selection_spans(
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
                let (start, end) = (start.min(end), start.max(end));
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

    /// Whether a focused text control, command palette search box, or
    /// searchable select filter currently accepts typed text input (#186).
    pub fn accepts_text_input(&mut self) -> bool {
        self.focused_text_editable() || self.palette_focused() || self.searchable_select_open()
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

    /// Synchronizes caret visibility deterministically against [`crate::caret_scroll::CaretBlink::DEFAULT`].
    pub fn sync_caret_blink_at(&mut self, now_ms: u64) {
        let visible = crate::caret_scroll::CaretBlink::DEFAULT.visible_at(now_ms);
        if self.caret_visible != visible {
            self.caret_visible = visible;
            self.invalidate_paint_cache();
        }
    }

    pub fn is_caret_visible(&self) -> bool {
        self.caret_visible
    }

    /// Returns the focused field ID through the lazily built identity index.
    /// The focused field's identity path, for focus-change transition checks.
    /// Focus a text field by structural identity (used by hosts and tests).
    pub fn set_focused_text_field(&mut self, identity: Option<crate::view::NodePath>) {
        self.focused_text_field = identity;
    }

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
}

#[cfg(test)]
mod caret_blink_wiring_tests {
    use super::*;

    #[test]
    fn sync_caret_blink_at_follows_stateless_profile() {
        let mut renderer = WidgetRenderer::new();
        renderer.sync_caret_blink_at(0);
        assert!(renderer.is_caret_visible());
        renderer.sync_caret_blink_at(600);
        assert!(!renderer.is_caret_visible());
        renderer.sync_caret_blink_at(1060);
        assert!(renderer.is_caret_visible());
    }
}
