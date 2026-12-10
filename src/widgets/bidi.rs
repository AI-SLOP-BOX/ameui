//! Visual-order caret movement for mixed-direction text (REQ-055).
//!
//! TextField carets are stored as a logical UTF-8 byte index plus a cosmic-text
//! `Affinity`. Painting and editing both need the *visual* position on screen.
//! This module enumerates the caret's edges in visual order from the same
//! shaping the paint path uses and steps through them for ArrowLeft/ArrowRight.
//!
//! Scope of this slice (honest):
//! - single-line TextField and multiline TextArea both move visually when the
//!   text contains BiDi (RTL) characters; pure LTR keeps the logical boundary
//!   fast path;
//! - word-wise movement (Ctrl/Alt+Arrow) stays logical;
//! - password fields keep logical movement (caret is on the masked string);
//! - edit positions do not scroll to keep the RTL boundary's glyph visible —
//!   horizontal/vertical scroll bookkeeping is unchanged (see `advance_x`/
//!   `visible_text_scroll` in the paint path);
//! - migration to a full RTL layout direction for the whole window remains an
//!   open roadmap item.
//!
//! The boundary model follows cosmic-text's caret convention: a boundary is an
//! (index, affinity) pair; RTL glyphs place the logical end before the start in
//! visual space.

use super::*;

impl WidgetRenderer {
    /// Returns whether `text` contains any character whose Unicode BiDi level
    /// is odd (RTL embedding). Mixed-direction carets only need the visual
    /// path then; pure LTR text keeps the cheap logical boundaries.
    pub(super) fn has_rtl_text(text: &str) -> bool {
        unicode_bidi::BidiInfo::new(text, None)
            .levels
            .iter()
            .any(unicode_bidi::Level::is_rtl)
    }

    pub(super) fn with_shaped_buffer<R>(
        &mut self,
        text: &str,
        font_size: f32,
        width_px: Option<f32>,
        wrap: Wrap,
        f: impl FnOnce(&mut Buffer, &mut FontSystem) -> R,
    ) -> R {
        let scale = self.scale_factor;
        let scaled_size = (font_size * scale).round().max(1.0) as u32;
        let scaled_line_height = scaled_size as f32 * 1.35;
        let key = (text.to_owned(), scaled_size);
        let font_family = self.font_family.clone();
        self.touch_text_buffer(&key);
        let Self {
            font_system,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_size as f32, scaled_line_height),
            );
            buffer.set_text(
                text,
                &ui_font_attrs_with(font_family.as_deref()),
                Shaping::Advanced,
                None,
            );
            buffer
        });
        buffer.set_size(width_px, Some(1_000_000.0));
        buffer.set_wrap(wrap);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);
        f(buffer, font_system)
    }

    /// Visual-order caret edges of `text`: one edge per glyph in the order the
    /// glyphs are painted, plus a final edge at the end of the content. The
    /// edge position is the glyph's visual start (left for LTR glyphs, right
    /// for RTL glyphs); the final edge closes the buffer's logical end.
    fn visual_boundaries(
        &mut self,
        text: &str,
        font_size: f32,
        width_px: Option<f32>,
        wrap: Wrap,
    ) -> Option<Vec<(usize, Affinity)>> {
        self.with_shaped_buffer(text, font_size, width_px, wrap, |buffer, _| {
            let mut line_starts = Vec::with_capacity(buffer.lines.len());
            let mut cursor = 0usize;
            for line in buffer.lines.iter() {
                line_starts.push(cursor);
                cursor += line.text().len() + 1;
            }
            // Layout runs are *direction spans*, not guaranteed to be emitted
            // in visual row order for mixed paragraphs. Gather positions with
            // their row's y and sort globally: row-top first, x within the row.
            let mut placed: Vec<(f32, f32, usize)> = Vec::new();
            for run in buffer.layout_runs() {
                let base = line_starts[run.line_i];
                for glyph in run.glyphs.iter() {
                    let x = if glyph.level.is_rtl() {
                        glyph.x + glyph.w
                    } else {
                        glyph.x
                    };
                    placed.push((run.line_top, x, base + glyph.start));
                }
            }
            placed.sort_by(|left, right| {
                left.0
                    .partial_cmp(&right.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        left.1
                            .partial_cmp(&right.1)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .then_with(|| left.2.cmp(&right.2))
            });
            let mut boundaries: Vec<(usize, Affinity)> = placed
                .into_iter()
                .map(|(_, _, index)| (index, Affinity::After))
                .collect();
            boundaries.push((text.len(), Affinity::Before));
            let mut deduped: Vec<(usize, Affinity)> = Vec::with_capacity(boundaries.len());
            for boundary in boundaries {
                if deduped.last() != Some(&boundary) {
                    deduped.push(boundary);
                }
            }
            Some(deduped)
        })
    }

    /// Move the caret one visual glyph edge. `left = true` is ArrowLeft.
    /// Returns the new (index, affinity) or `None` when the boundary step
    /// lands outside the shaped content (callers fall back to logical).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn visual_caret_move(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        index: usize,
        affinity: Affinity,
        left: bool,
        multiline: bool,
    ) -> Option<(usize, Affinity)> {
        let scale = self.scale_factor;
        // Use the real content width from the caller for both paths. For
        // RTL paragraphs the layout right-aligns inside the buffer; a
        // synthetic 1_000_000px buffer pushed every glyph to astronomically
        // large x positions that paint nothing.
        let width_px = Some((width * scale).max(1.0));
        let wrap = if multiline {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        let boundaries = self.visual_boundaries(text, font_size, width_px, wrap)?;
        let exact = boundaries
            .iter()
            .position(|&edge| edge.0 == index && edge.1 == affinity);
        let current = exact.or_else(|| {
            boundaries
                .iter()
                .enumerate()
                .find(|(_, edge)| edge.0 == index)
                .map(|(position, _)| position)
        })?;
        if left {
            if current == 0 {
                return None;
            }
            Some(boundaries[current - 1])
        } else {
            boundaries.get(current + 1).copied()
        }
    }

    /// Visual-order word-wise caret movement for mixed-direction text.
    /// Mirrors `next_word_boundary`/`previous_word_boundary` but walks the
    /// shaped glyph boundary list instead of logical byte indices, so Ctrl+Arrow
    /// stays consistent with what the user sees.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn visual_word_move(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        index: usize,
        affinity: Affinity,
        left: bool,
        multiline: bool,
    ) -> Option<(usize, Affinity)> {
        let wrap = if multiline {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        let boundaries = self.visual_boundaries(
            text,
            font_size,
            Some((width * self.scale_factor).max(1.0)),
            wrap,
        )?;
        if boundaries.is_empty() {
            return None;
        }
        // Map (index, affinity) to a position in visual order.
        let current = boundaries
            .iter()
            .position(|&edge| edge.0 == index && edge.1 == affinity)
            .or_else(|| {
                boundaries
                    .iter()
                    .enumerate()
                    .find(|(_, edge)| edge.0 == index)
                    .map(|(p, _)| p)
            })?;

        let is_word_at = |byte_idx: usize| -> bool {
            if byte_idx >= text.len() {
                return false;
            }
            match text[byte_idx..].graphemes(true).next() {
                Some(grapheme) => is_word_grapheme(grapheme),
                None => false,
            }
        };

        // Walk toward `left`/`right` in the visual boundary sequence,
        // mirroring the two-phase traversal used by the logical word helpers:
        // phase 1 skips non-word boundaries to reach the nearest word-side
        // edge; phase 2 skips word boundaries until the unit ends. The end of
        // the boundary list in either direction terminates the walk silently.
        let in_bounds = |pos: usize| -> bool {
            if left {
                pos > 0
            } else {
                pos + 1 < boundaries.len()
            }
        };
        let next = |pos: usize| -> usize { if left { pos - 1 } else { pos + 1 } };

        let mut pos = current;
        loop {
            if !in_bounds(pos) {
                return None;
            }
            let probe = next(pos);
            if is_word_at(boundaries[probe].0) {
                break;
            }
            pos = probe;
        }
        loop {
            if !in_bounds(pos) {
                return Some(boundaries[pos]);
            }
            let probe = next(pos);
            if !is_word_at(boundaries[probe].0) {
                break;
            }
            pos = probe;
        }
        Some(boundaries[pos])
    }

    /// Layout-based hit test for single-line fields, honouring BiDi and RTL
    /// paragraph direction. Uses cosmic-text's `Buffer::hit` so the mapping
    /// shares the exact same visual layout as paint and selection spans.
    /// Returns the byte index and affinity, or `None` on empty/unshaped input.
    pub(super) fn single_line_hit_test(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        x: f32,
    ) -> Option<(usize, Affinity)> {
        let scale = self.scale_factor;
        self.with_shaped_buffer(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::None,
            |buffer, _| {
                buffer
                    .hit(x * scale, 0.0)
                    .map(|cursor| (cursor.index, cursor.affinity))
            },
        )
    }

    /// Visual x (logical pixels) of a single-line caret, honouring BiDi.
    /// Falls back to `None` on shaping failure.
    pub(super) fn single_line_caret_x(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        index: usize,
        affinity: Affinity,
    ) -> Option<f32> {
        let scale = self.scale_factor;
        self.with_shaped_buffer(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::None,
            |buffer, _| {
                buffer
                    .cursor_position(&Cursor::new_with_affinity(0, index, affinity))
                    .map(|(x, _)| x / scale)
            },
        )
    }
}
