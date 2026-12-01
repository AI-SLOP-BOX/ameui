//! REQ-702: styled text spans and line-number gutter metrics for code and rich text editors.

/// Visual attributes applied to a byte range within a line of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSpanStyle {
    pub fg_rgba: Option<[u8; 4]>,
    pub bg_rgba: Option<[u8; 4]>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// Byte-indexed span within a single line of UTF-8 text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyledSpan {
    pub start: usize,
    pub end: usize,
    pub style: TextSpanStyle,
}

/// One line of text together with syntax/rich-text style spans.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StyledLine {
    pub text: String,
    pub spans: Vec<StyledSpan>,
}

fn clamp_to_char_boundary_floor(text: &str, mut byte_idx: usize) -> usize {
    byte_idx = byte_idx.min(text.len());
    while byte_idx > 0 && !text.is_char_boundary(byte_idx) {
        byte_idx -= 1;
    }
    byte_idx
}

impl StyledLine {
    pub fn new(text: impl Into<String>, spans: Vec<StyledSpan>) -> Self {
        Self {
            text: text.into(),
            spans,
        }
    }

    /// Clamps span endpoints to valid UTF-8 char boundaries, discards empty or
    /// inverted spans, and orders the result by `(start, end)`.
    pub fn normalized_spans(&self) -> Vec<StyledSpan> {
        let mut out = self
            .spans
            .iter()
            .filter_map(|span| {
                let start = clamp_to_char_boundary_floor(&self.text, span.start);
                let end = clamp_to_char_boundary_floor(&self.text, span.end);
                (start < end).then_some(StyledSpan {
                    start,
                    end,
                    style: span.style,
                })
            })
            .collect::<Vec<_>>();
        out.sort_by_key(|s| (s.start, s.end));
        out
    }
}

/// Minimum decimal digits needed to display `line_count` line numbers (at least 2).
pub fn gutter_digits(line_count: usize) -> usize {
    let mut digits = 1usize;
    let mut n = line_count.max(1);
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    digits.max(2)
}

/// Logical pixel width for a monospace line-number gutter.
pub fn gutter_width_px(line_count: usize, char_width_px: f32, padding_px: f32) -> f32 {
    let cw = if char_width_px.is_finite() && char_width_px > 0.0 {
        char_width_px
    } else {
        8.0
    };
    let pad = if padding_px.is_finite() && padding_px > 0.0 {
        padding_px
    } else {
        0.0
    };
    gutter_digits(line_count) as f32 * cw + pad * 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styled_line_clamps_spans_to_utf8_boundaries_and_computes_gutter() {
        let line = StyledLine::new(
            "let 変数 = 42;",
            vec![
                StyledSpan {
                    start: 5, // mid-UTF8 byte inside '変'
                    end: 100,
                    style: TextSpanStyle {
                        fg_rgba: Some([120, 200, 255, 255]),
                        bold: true,
                        ..Default::default()
                    },
                },
                StyledSpan {
                    start: 0,
                    end: 3,
                    style: TextSpanStyle {
                        italic: true,
                        ..Default::default()
                    },
                },
            ],
        );
        let norm = line.normalized_spans();
        assert_eq!(norm.len(), 2);
        assert_eq!((norm[0].start, norm[0].end), (0, 3));
        assert_eq!((norm[1].start, norm[1].end), (4, line.text.len()));
        assert!(line.text.is_char_boundary(norm[1].start));

        assert_eq!(gutter_digits(9), 2);
        assert_eq!(gutter_digits(100), 3);
        assert_eq!(gutter_width_px(100, 8.0, 6.0), 36.0);
    }
}
