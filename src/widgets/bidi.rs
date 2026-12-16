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

#[derive(Clone, Copy)]
pub(super) struct VisualMoveSpec<'a> {
    pub(super) text: &'a str,
    pub(super) font_size: f32,
    pub(super) width: f32,
    pub(super) index: usize,
    pub(super) affinity: Affinity,
    pub(super) left: bool,
    pub(super) multiline: bool,
}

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

    pub(super) fn with_shaped_layout<R>(
        &mut self,
        text: &str,
        font_size: f32,
        width_px: Option<f32>,
        wrap: Wrap,
        f: impl FnOnce(&parley::Layout<[u8; 4]>) -> R,
    ) -> R {
        let scale = self.scale_factor;
        let scaled_size = (font_size * scale).round().max(1.0);
        let scaled_line_height = scaled_size * 1.35;
        let wrap_tag: u32 = match wrap {
            Wrap::None => 1,
            Wrap::Word => 2,
            Wrap::Glyph => 3,
            Wrap::WordOrGlyph => 4,
        };
        let width_tag = width_px.map_or(0u32, |w| w.round().max(1.0) as u32);
        let key = (
            format!("{text}|bidi:{width_tag}"),
            ((scaled_size as u32) << 4) | wrap_tag,
        );
        let font_family = self.font_family.clone();
        self.touch_text_buffer(&key);
        let Self {
            parley_font_cx,
            parley_layout_cx,
            text_buffers,
            ..
        } = self;
        let entry = text_buffers.entry(key).or_insert_with(|| {
            let builder = layout_cx_ranged(
                parley_font_cx,
                parley_layout_cx,
                text,
                font_family.as_deref(),
                scaled_size,
                scaled_line_height,
                wrap,
            );
            let mut layout = builder.build(text);
            let max_advance = match wrap {
                Wrap::None => None,
                _ => width_px.map(|w| w.max(1.0)),
            };
            layout.break_all_lines(max_advance);
            if width_px.is_some() {
                layout.set_alignment(
                    parley::Alignment::Start,
                    parley::AlignmentOptions::default(),
                );
            }
            ParleyTextCacheEntry {
                layout,
                max_lines: None,
            }
        });
        f(&entry.layout)
    }

    /// Visual-order caret edges of `text`: one edge per cluster in the order
    /// the glyphs are painted, plus a final edge at the end of the content.
    fn visual_boundaries(
        &mut self,
        text: &str,
        font_size: f32,
        width_px: Option<f32>,
        wrap: Wrap,
    ) -> Option<Vec<(usize, Affinity)>> {
        self.with_shaped_layout(text, font_size, width_px, wrap, |layout| {
            let mut placed: Vec<(f32, f32, usize)> = Vec::new();
            for line in layout.lines() {
                let line_top = line.metrics().block_min_coord;
                for run in line.runs() {
                    for cluster in run.visual_clusters() {
                        let x = cluster.visual_offset().unwrap_or(0.0);
                        placed.push((line_top, x, cluster.text_range().start));
                    }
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
    pub(super) fn visual_caret_move(
        &mut self,
        spec: VisualMoveSpec<'_>,
    ) -> Option<(usize, Affinity)> {
        let VisualMoveSpec {
            text,
            font_size,
            width,
            index,
            affinity,
            left,
            multiline,
        } = spec;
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
    pub(super) fn visual_word_move(
        &mut self,
        spec: VisualMoveSpec<'_>,
    ) -> Option<(usize, Affinity)> {
        let VisualMoveSpec {
            text,
            font_size,
            width,
            index,
            affinity,
            left,
            multiline,
        } = spec;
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
    /// paragraph direction. Uses Parley's `Cursor::from_point` so the mapping
    /// shares the exact same visual layout as paint and selection spans.
    /// Returns the byte index and affinity, or `None` on empty/unshaped input.
    pub(super) fn single_line_hit_test(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        x: f32,
    ) -> Option<(usize, Affinity)> {
        if text.is_empty() {
            return None;
        }
        let scale = self.scale_factor;
        let box_w = (width * scale).max(1.0);
        self.with_shaped_layout(
            text,
            font_size,
            Some(box_w),
            Wrap::None,
            |layout| {
                let offset_x = if layout.is_rtl() {
                    box_w - layout.width()
                } else {
                    0.0
                };
                let cursor = parley::Cursor::from_point(layout, x * scale - offset_x, 0.0);
                Some((cursor.index(), Affinity::from_parley(cursor.affinity())))
            },
        )
    }

    /// Visual `(x, y0, line_height)` (logical pixels) of a single-line caret via
    /// Parley `Cursor::geometry` + line metrics, honouring BiDi.
    pub(super) fn single_line_caret_geometry(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        index: usize,
        affinity: Affinity,
    ) -> Option<(f32, f32, f32)> {
        let scale = self.scale_factor;
        let clamped = clamp_boundary(text, index);
        let box_w = (width * scale).max(1.0);
        self.with_shaped_layout(
            text,
            font_size,
            Some(box_w),
            Wrap::None,
            |layout| {
                let offset_x = if layout.is_rtl() {
                    box_w - layout.width()
                } else {
                    0.0
                };
                let cursor =
                    parley::Cursor::from_byte_index(layout, clamped, affinity.to_parley());
                let geom = cursor.geometry(layout, 1.0);
                let cluster = match affinity {
                    Affinity::After => cursor
                        .upstream_cluster(layout)
                        .filter(|c| !c.is_hard_line_break())
                        .or_else(|| cursor.downstream_cluster(layout)),
                    Affinity::Before => cursor
                        .downstream_cluster(layout)
                        .or_else(|| cursor.upstream_cluster(layout)),
                };
                let line_metrics = cluster
                    .map(|c| *c.line().metrics())
                    .or_else(|| layout.get(0).map(|l| *l.metrics()));
                let (y0, height) = line_metrics.map_or(
                    (geom.y0 as f32, (geom.y1 - geom.y0) as f32),
                    |m| (m.block_min_coord, m.line_height),
                );
                Some((
                    (geom.x0 as f32 + offset_x) / scale,
                    y0 / scale,
                    height / scale,
                ))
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
        self.single_line_caret_geometry(text, font_size, width, index, affinity)
            .map(|(x, _, _)| x)
    }
}

fn layout_cx_ranged<'a>(
    font_cx: &'a mut parley::FontContext,
    layout_cx: &'a mut parley::LayoutContext<[u8; 4]>,
    text: &'a str,
    font_family: Option<&'a str>,
    scaled_size: f32,
    scaled_line_height: f32,
    wrap: Wrap,
) -> parley::RangedBuilder<'a, [u8; 4]> {
    let mut builder = layout_cx.ranged_builder(font_cx, text, 1.0, false);
    builder.push_default(parley::style::FontFamily::named(
        font_family.unwrap_or(DEFAULT_UI_FONT_FAMILY),
    ));
    builder.push_default(parley::style::StyleProperty::FontSize(scaled_size));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(scaled_line_height),
    ));
    match wrap {
        Wrap::None => {}
        Wrap::Word => {
            builder.push_default(parley::style::StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::Normal,
            ));
        }
        Wrap::Glyph => {
            builder.push_default(parley::style::StyleProperty::WordBreak(
                parley::style::WordBreak::BreakAll,
            ));
        }
        Wrap::WordOrGlyph => {
            builder.push_default(parley::style::StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::BreakWord,
            ));
        }
    }
    builder
}
