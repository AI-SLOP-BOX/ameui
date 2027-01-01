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

/// Color and style mapping for [`crate::syntax_highlight::TokenKind`] spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxPalette {
    pub keyword: TextSpanStyle,
    pub string: TextSpanStyle,
    pub comment: TextSpanStyle,
    pub number: TextSpanStyle,
    pub identifier: TextSpanStyle,
    pub punctuation: TextSpanStyle,
}

impl Default for SyntaxPalette {
    fn default() -> Self {
        Self {
            keyword: TextSpanStyle {
                fg_rgba: Some([198, 120, 221, 255]),
                bold: true,
                ..Default::default()
            },
            string: TextSpanStyle {
                fg_rgba: Some([152, 195, 121, 255]),
                ..Default::default()
            },
            comment: TextSpanStyle {
                fg_rgba: Some([127, 132, 142, 255]),
                italic: true,
                ..Default::default()
            },
            number: TextSpanStyle {
                fg_rgba: Some([209, 154, 102, 255]),
                ..Default::default()
            },
            identifier: TextSpanStyle {
                fg_rgba: Some([224, 228, 236, 255]),
                ..Default::default()
            },
            punctuation: TextSpanStyle {
                fg_rgba: Some([171, 178, 191, 255]),
                ..Default::default()
            },
        }
    }
}

impl SyntaxPalette {
    pub const fn style_for(&self, kind: crate::syntax_highlight::TokenKind) -> TextSpanStyle {
        use crate::syntax_highlight::TokenKind;
        match kind {
            TokenKind::Keyword => self.keyword,
            TokenKind::String => self.string,
            TokenKind::Comment => self.comment,
            TokenKind::Number => self.number,
            TokenKind::Identifier => self.identifier,
            TokenKind::Punctuation => self.punctuation,
        }
    }
}

/// Visual styling used when converting [`crate::markdown_lite`] blocks into [`StyledLine`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownTextStyle {
    pub heading_fg: [u8; 4],
    pub code_fg: [u8; 4],
    pub code_bg: [u8; 4],
    pub link_fg: [u8; 4],
}

impl Default for MarkdownTextStyle {
    fn default() -> Self {
        Self {
            heading_fg: [130, 170, 255, 255],
            code_fg: [230, 192, 123, 255],
            code_bg: [44, 49, 60, 255],
            link_fg: [97, 175, 239, 255],
        }
    }
}

impl StyledLine {
    /// Tokenizes a single line of source code using [`crate::syntax_highlight::tokenize`].
    pub fn from_syntax_line(
        line: &str,
        lang: crate::syntax_highlight::SyntaxLanguage,
        palette: &SyntaxPalette,
    ) -> Self {
        let spans = crate::syntax_highlight::tokenize(line, lang)
            .into_iter()
            .map(|tok| StyledSpan {
                start: tok.start,
                end: tok.end,
                style: palette.style_for(tok.kind),
            })
            .collect();
        Self::new(line, spans)
    }

    /// Converts inline [`crate::markdown_lite::InlineSpan`] items into a [`StyledLine`].
    pub fn from_markdown_spans(
        spans: &[crate::markdown_lite::InlineSpan],
        style: &MarkdownTextStyle,
        base_fg: Option<[u8; 4]>,
        force_bold: bool,
    ) -> Self {
        use crate::markdown_lite::InlineSpan;
        let mut text = String::new();
        let mut out_spans = Vec::new();
        for span in spans {
            let start = text.len();
            match span {
                InlineSpan::Text(s) => {
                    text.push_str(s);
                    if base_fg.is_some() || force_bold {
                        out_spans.push(StyledSpan {
                            start,
                            end: text.len(),
                            style: TextSpanStyle {
                                fg_rgba: base_fg,
                                bold: force_bold,
                                ..Default::default()
                            },
                        });
                    }
                }
                InlineSpan::Bold(s) => {
                    text.push_str(s);
                    out_spans.push(StyledSpan {
                        start,
                        end: text.len(),
                        style: TextSpanStyle {
                            fg_rgba: base_fg,
                            bold: true,
                            ..Default::default()
                        },
                    });
                }
                InlineSpan::Code(s) => {
                    text.push_str(s);
                    out_spans.push(StyledSpan {
                        start,
                        end: text.len(),
                        style: TextSpanStyle {
                            fg_rgba: Some(style.code_fg),
                            bg_rgba: Some(style.code_bg),
                            bold: force_bold,
                            ..Default::default()
                        },
                    });
                }
                InlineSpan::Link { label, .. } => {
                    text.push_str(label);
                    out_spans.push(StyledSpan {
                        start,
                        end: text.len(),
                        style: TextSpanStyle {
                            fg_rgba: Some(style.link_fg),
                            underline: true,
                            bold: force_bold,
                            ..Default::default()
                        },
                    });
                }
            }
        }
        Self::new(text, out_spans)
    }
}

/// Tokenizes multi-line source code into [`StyledLine`] entries.
pub fn styled_lines_from_syntax(
    source: &str,
    lang: crate::syntax_highlight::SyntaxLanguage,
    palette: &SyntaxPalette,
) -> Vec<StyledLine> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .map(|line| StyledLine::from_syntax_line(line, lang, palette))
        .collect()
}

/// Parses a Markdown document via [`crate::markdown_lite::parse_markdown`] into [`StyledLine`]s.
pub fn styled_lines_from_markdown(input: &str, style: &MarkdownTextStyle) -> Vec<StyledLine> {
    use crate::markdown_lite::MarkdownBlock;
    let mut lines = Vec::new();
    for block in crate::markdown_lite::parse_markdown(input) {
        match block {
            MarkdownBlock::Heading { spans, .. } => {
                lines.push(StyledLine::from_markdown_spans(
                    &spans,
                    style,
                    Some(style.heading_fg),
                    true,
                ));
            }
            MarkdownBlock::Paragraph(spans) => {
                lines.push(StyledLine::from_markdown_spans(&spans, style, None, false));
            }
            MarkdownBlock::BulletItem(spans) => {
                let mut prefixed = vec![crate::markdown_lite::InlineSpan::Text("• ".to_owned())];
                prefixed.extend(spans);
                lines.push(StyledLine::from_markdown_spans(
                    &prefixed, style, None, false,
                ));
            }
            MarkdownBlock::CodeBlock { code, .. } => {
                let code_style = TextSpanStyle {
                    fg_rgba: Some(style.code_fg),
                    bg_rgba: Some(style.code_bg),
                    ..Default::default()
                };
                let code_lines: Vec<&str> = if code.is_empty() {
                    Vec::new()
                } else {
                    code.split('\n')
                        .map(|line| line.strip_suffix('\r').unwrap_or(line))
                        .collect()
                };
                for raw in code_lines {
                    let len = raw.len();
                    let spans = if len > 0 {
                        vec![StyledSpan {
                            start: 0,
                            end: len,
                            style: code_style,
                        }]
                    } else {
                        Vec::new()
                    };
                    lines.push(StyledLine::new(raw, spans));
                }
            }
        }
    }
    lines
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

    #[test]
    fn syntax_highlight_and_markdown_produce_styled_lines() {
        let palette = SyntaxPalette::default();
        let code_lines = styled_lines_from_syntax(
            "let x = 42;",
            crate::syntax_highlight::SyntaxLanguage::Rust,
            &palette,
        );
        assert_eq!(code_lines.len(), 1);
        assert_eq!(code_lines[0].spans[0].style, palette.keyword);

        let md_style = MarkdownTextStyle::default();
        let md_lines = styled_lines_from_markdown(
            "# Title\n- **Bold** `code` [link](https://example.com)",
            &md_style,
        );
        assert_eq!(md_lines.len(), 2);
        assert!(md_lines[0].spans[0].style.bold);
        assert_eq!(
            md_lines[0].spans[0].style.fg_rgba,
            Some(md_style.heading_fg)
        );
        assert!(md_lines[1].text.starts_with("• Bold code link"));
        assert!(md_lines[1].spans.iter().any(|s| s.style.underline));
    }
}

#[cfg(test)]
mod trailing_empty_line_tests {
    use super::*;

    #[test]
    fn styled_lines_preserve_empty_and_trailing_lines() {
        let p = SyntaxPalette::default();
        let lang = crate::syntax_highlight::SyntaxLanguage::Rust;
        assert_eq!(styled_lines_from_syntax("", lang, &p).len(), 1);
        assert_eq!(styled_lines_from_syntax("let x = 1;\n", lang, &p).len(), 2);
        assert_eq!(styled_lines_from_syntax("a\r\n\r\n", lang, &p).len(), 3);
    }
}
