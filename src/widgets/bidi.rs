//! Visual-order caret movement for mixed-direction text (REQ-055 slice).
//!
//! TextField carets are stored as a logical UTF-8 byte index plus a cosmic-text
//! `Affinity`. Painting and editing both need the *visual* position on screen.
//! This module builds the boundary sequence from the same shaping the paint
//! path uses and steps through it for ArrowLeft/ArrowRight.
//!
//! Scope of this slice (honest):
//! - single-line text fields only for movement; multiline fields keep logical
//!   Arrow keys until cross-visual-line movement lands;
//! - word-wise movement (Alt/Ctrl+Arrow) stays logical;
//! - text areas still paint the caret with the old path.
//!
//! The boundary model follows cosmic-text's caret convention: a boundary is a
//! (x position, logical index, affinity) triple; RTL glyphs place the logical
//! end before the start in visual space.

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

    fn with_shaped_single_line_buffer<R>(
        &mut self,
        text: &str,
        font_size: f32,
        width_px: Option<f32>,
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
        buffer.set_size(width_px, Some(scaled_line_height));
        buffer.set_wrap(Wrap::None);
        buffer.set_scroll(Scroll::default());
        buffer.shape_until_scroll(font_system, false);
        f(buffer, font_system)
    }

    /// Visual order boundaries of `text`: x-ascending list of
    /// (pixel_x, logical_index, affinity). Duplicates (same triple) are
    /// collapsed in stable order.
    fn single_line_boundaries(
        &mut self,
        text: &str,
        font_size: f32,
    ) -> Option<Vec<(f32, usize, Affinity)>> {
        self.with_shaped_single_line_buffer(
            text,
            font_size,
            Some(1_000_000.0),
            |buffer, font_system| {
                let layout = buffer.line_layout(font_system, 0)?;
                let mut boundaries: Vec<(f32, usize, Affinity)> = Vec::new();
                for line in layout {
                    for glyph in &line.glyphs {
                        if glyph.level.is_rtl() {
                            boundaries.push((glyph.x + glyph.w, glyph.start, Affinity::After));
                            boundaries.push((glyph.x, glyph.end, Affinity::Before));
                        } else {
                            boundaries.push((glyph.x, glyph.start, Affinity::After));
                            boundaries.push((glyph.x + glyph.w, glyph.end, Affinity::Before));
                        }
                    }
                }
                boundaries.sort_by(|left, right| {
                    left.0
                        .partial_cmp(&right.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| left.1.cmp(&right.1))
                        .then_with(|| (left.2 as u8).cmp(&(right.2 as u8)))
                });
                boundaries.dedup_by(|left, right| {
                    (left.0 - right.0).abs() < f32::EPSILON
                        && left.1 == right.1
                        && left.2 == right.2
                });
                Some(boundaries)
            },
        )
    }

    /// Move the caret one visual glyph edge. `left = true` is ArrowLeft.
    /// Returns the new (index, affinity) or `None` at the visual ends of the
    /// line (callers keep the logical boundary then).
    pub(super) fn visual_caret_move(
        &mut self,
        text: &str,
        font_size: f32,
        index: usize,
        affinity: Affinity,
        left: bool,
    ) -> Option<(usize, Affinity)> {
        let boundaries = self.single_line_boundaries(text, font_size)?;
        if boundaries.is_empty() {
            return None;
        }
        // Exact (index, affinity) match is the expected case for carets we
        // placed ourselves.
        let mut current = boundaries
            .iter()
            .position(|boundary| boundary.1 == index && boundary.2 == affinity);
        if current.is_none() {
            // Fall back to the nearest boundary with the same logical index;
            // prefer the glyph edge on the side the caret was moving from so
            // unknown host states still don't teleport the caret.
            let candidates: Vec<(f32, usize)> = boundaries
                .iter()
                .enumerate()
                .filter(|(_, boundary)| boundary.1 == index)
                .map(|(position, boundary)| (boundary.0, position))
                .collect();
            if candidates.is_empty() {
                return None;
            }
            let reference = boundaries[candidates[0].1].0;
            // Nearest x edge to the reference side.
            current = candidates.into_iter().map(|(_, i)| i).min_by(|a, b| {
                let da = (boundaries[*a].0 - reference).abs();
                let db = (boundaries[*b].0 - reference).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let current = current?;
        if left {
            if current == 0 {
                return None;
            }
            Some((boundaries[current - 1].1, boundaries[current - 1].2))
        } else {
            boundaries
                .get(current + 1)
                .map(|boundary| (boundary.1, boundary.2))
        }
    }

    /// Visual x (logical pixels) of a single-line caret, honouring BiDi.
    /// Falls back to `None` on shaping failure.
    pub(super) fn single_line_caret_x(
        &mut self,
        text: &str,
        font_size: f32,
        index: usize,
        affinity: Affinity,
    ) -> Option<f32> {
        let scale = self.scale_factor;
        self.with_shaped_single_line_buffer(text, font_size, Some(1_000_000.0), |buffer, _| {
            buffer
                .cursor_position(&Cursor::new_with_affinity(0, index, affinity))
                .map(|(x, _)| x / scale)
        })
    }

    /// Visual y offset for single-line caret painting; always 0 with the
    /// current single-line field layout but kept for the paint site to use
    /// uniformly.
    #[allow(dead_code)]
    pub(super) fn single_line_caret_y(&self) -> f32 {
        0.0
    }
}
