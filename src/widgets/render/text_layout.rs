use super::*;
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn snap_to_physical_pixel(logical: f32, scale_factor: f32) -> f32 {
    if logical.is_finite() && scale_factor.is_finite() && scale_factor > 0.0 {
        (logical * scale_factor).round() / scale_factor
    } else {
        logical
    }
}

pub(super) struct ParleyLayoutSpec<'a> {
    pub(super) font_family: Option<&'a str>,
    pub(super) theme: Option<&'a Theme>,
    pub(super) default_rgba: [u8; 4],
    pub(super) scale_factor: f32,
    pub(super) scaled_font_size: f32,
    pub(super) physical_line_height: f32,
    pub(super) max_width: f32,
    pub(super) wrap: Wrap,
}

fn build_parley_layout_from_spans(
    font_cx: &mut parley::FontContext,
    layout_cx: &mut parley::LayoutContext<[u8; 4]>,
    spans: &[TextSpan],
    bound: &[Cow<'_, str>],
    spec: &ParleyLayoutSpec<'_>,
    suffix: Option<&str>,
) -> parley::Layout<[u8; 4]> {
    let ParleyLayoutSpec {
        font_family,
        theme,
        default_rgba,
        scale_factor,
        scaled_font_size,
        physical_line_height,
        max_width,
        wrap,
    } = *spec;
    let mut full_text = String::new();
    for text in bound {
        full_text.push_str(text);
    }
    if let Some(suf) = suffix {
        full_text.push_str(suf);
    }
    let mut builder = layout_cx.ranged_builder(font_cx, &full_text, 1.0, true);
    builder.push_default(parley::style::FontFamily::named(
        font_family.unwrap_or(DEFAULT_UI_FONT_FAMILY),
    ));
    builder.push_default(parley::style::StyleProperty::FontSize(scaled_font_size));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(physical_line_height),
    ));
    builder.push_default(parley::style::StyleProperty::Brush(default_rgba));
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
    let mut cursor = 0usize;
    for (idx, (span, text)) in spans.iter().zip(bound.iter()).enumerate() {
        let mut len = text.len();
        if idx + 1 == spans.len()
            && let Some(suf) = suffix
        {
            len += suf.len();
        }
        if len > 0 {
            text_spans::push_span_styles(
                &mut builder,
                cursor..cursor + len,
                span,
                &text_spans::SpanStyleContext {
                    fallback_family: font_family,
                    theme,
                    default_rgba,
                    scale_factor,
                    font_size: scaled_font_size,
                    line_height: physical_line_height,
                },
            );
            cursor += len;
        }
    }
    let mut layout = builder.build(&full_text);
    let max_advance = match wrap {
        Wrap::None => None,
        _ => Some(max_width.max(1.0)),
    };
    layout.break_all_lines(max_advance);
    layout
}

/// Byte offsets inside `text[..limit]` where ellipsis truncation may cut.
///
/// Truncation must never split a grapheme cluster (combining marks, emoji
/// ZWJ sequences, regional-indicator pairs), so candidates are grapheme
/// boundaries rather than scalar-value boundaries.
fn ellipsize_candidate_boundaries(text: &str, limit: usize) -> Vec<usize> {
    let limit = limit.min(text.len());
    let snapped = text
        .grapheme_indices(true)
        .map(|(start, grapheme)| start + grapheme.len())
        .take_while(|&end| end <= limit)
        .last()
        .unwrap_or(0);
    let mut boundaries: Vec<usize> = text[..snapped]
        .grapheme_indices(true)
        .map(|(start, _)| start)
        .collect();
    boundaries.push(snapped);
    boundaries
}

pub(super) fn build_parley_entry(
    font_cx: &mut parley::FontContext,
    layout_cx: &mut parley::LayoutContext<[u8; 4]>,
    spans: &[TextSpan],
    spec: &ParleyLayoutSpec<'_>,
    ellipsize: Option<Ellipsize>,
) -> ParleyTextCacheEntry {
    let max_width = spec.max_width;
    let apply_kinsoku = !matches!(spec.wrap, Wrap::None);
    let bound: Vec<Cow<'_, str>> = spans
        .iter()
        .map(|span| {
            if apply_kinsoku {
                kinsoku_bind(&span.text)
            } else {
                Cow::Borrowed(span.text.as_str())
            }
        })
        .collect();
    let full_text_len: usize = bound.iter().map(|s| s.len()).sum();
    let layout = build_parley_layout_from_spans(font_cx, layout_cx, spans, &bound, spec, None);
    let Some(Ellipsize::End(limit)) = ellipsize else {
        return ParleyTextCacheEntry {
            layout,
            max_lines: None,
        };
    };
    let visible_lines = match limit {
        EllipsizeHeightLimit::Lines(n) => n.max(1),
        EllipsizeHeightLimit::Height(max_h) => {
            let count = layout
                .lines()
                .take_while(|line| line.metrics().block_max_coord <= max_h + 0.5)
                .count();
            count.max(1)
        }
    };
    let overflows = layout.len() > visible_lines
        || layout
            .get(visible_lines - 1)
            .is_some_and(|line| line.metrics().advance > max_width + 0.5);
    if !overflows || full_text_len == 0 {
        return ParleyTextCacheEntry {
            layout,
            max_lines: Some(visible_lines),
        };
    }

    let limit_end = layout
        .get(visible_lines - 1)
        .map_or(full_text_len, |line| line.text_range().end)
        .min(full_text_len);
    let mut full_text = String::with_capacity(full_text_len);
    for b in &bound {
        full_text.push_str(b);
    }
    let boundaries = ellipsize_candidate_boundaries(&full_text, limit_end);
    let slice_spans = |byte_end: usize| -> (Vec<TextSpan>, Vec<Cow<'_, str>>) {
        let mut out_spans = Vec::new();
        let mut out_bound = Vec::new();
        let mut rem = byte_end;
        for (span, text) in spans.iter().zip(bound.iter()) {
            if rem == 0 {
                break;
            }
            if text.len() <= rem {
                out_spans.push(span.clone());
                out_bound.push(Cow::Borrowed(text.as_ref()));
                rem -= text.len();
            } else {
                let mut cut = rem;
                while cut > 0 && !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                out_spans.push(span.clone());
                out_bound.push(Cow::Borrowed(&text.as_ref()[..cut]));
                rem = 0;
            }
        }
        if out_spans.is_empty()
            && let Some(first) = spans.first()
        {
            out_spans.push(first.clone());
            out_bound.push(Cow::Borrowed(""));
        }
        (out_spans, out_bound)
    };
    let mut fits = |byte_end: usize| -> bool {
        let (sub_spans, sub_bound) = slice_spans(byte_end);
        let candidate_layout = build_parley_layout_from_spans(
            font_cx,
            layout_cx,
            &sub_spans,
            &sub_bound,
            spec,
            Some("…"),
        );
        candidate_layout.len() <= visible_lines
            && candidate_layout
                .lines()
                .all(|line| line.metrics().advance <= max_width + 0.5)
    };
    let mut lo = 0usize;
    let mut hi = boundaries.len().saturating_sub(1);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(boundaries[mid]) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let (sub_spans, sub_bound) = slice_spans(boundaries[lo]);
    let final_layout =
        build_parley_layout_from_spans(font_cx, layout_cx, &sub_spans, &sub_bound, spec, Some("…"));
    ParleyTextCacheEntry {
        layout: final_layout,
        max_lines: Some(visible_lines),
    }
}

#[cfg(test)]
mod tests {
    use super::ellipsize_candidate_boundaries;

    #[test]
    fn ellipsize_boundaries_never_split_grapheme_clusters() {
        let decomposed = "e\u{301}abcd";
        let boundaries = ellipsize_candidate_boundaries(decomposed, decomposed.len());
        assert!(!boundaries.contains(&1), "split a combining sequence: {boundaries:?}");
        assert!(boundaries.contains(&3));
        assert_eq!(boundaries.last().copied(), Some(decomposed.len()));

        let cluster = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
        let family = format!("{cluster}abcd");
        let boundaries = ellipsize_candidate_boundaries(&family, family.len());
        assert!(boundaries.contains(&cluster.len()));
        for split in [4, 7, 11, 14, 18, 21] {
            assert!(
                !boundaries.contains(&split),
                "split a ZWJ grapheme cluster at {split}: {boundaries:?}"
            );
        }

        let snapped = ellipsize_candidate_boundaries(&family, 10);
        assert_eq!(snapped, vec![0]);
    }
}
