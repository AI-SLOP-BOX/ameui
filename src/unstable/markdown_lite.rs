//! Lightweight block & inline Markdown parser for tooltips, docs & chat UIs (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Code(String),
    /// Link span. `parse_inline` only emits links whose URL uses an allowed
    /// scheme (`http`, `https`, `mailto`, `tel`) or a relative target; unsafe
    /// URLs are left as literal text.
    Link {
        label: String,
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading { level: u8, spans: Vec<InlineSpan> },
    Paragraph(Vec<InlineSpan>),
    BulletItem(Vec<InlineSpan>),
    CodeBlock { lang: String, code: String },
}

/// Parses a Markdown document into structured blocks and inline spans.
pub fn parse_markdown(input: &str) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut lines = input.lines().peekable();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fence_len = trimmed.bytes().take_while(|&b| b == b'`').count();
        if fence_len >= 3 {
            let lang = trimmed[fence_len..].trim().to_owned();
            let mut code_lines = Vec::new();
            for next in lines.by_ref() {
                let nt = next.trim_start();
                let close_len = nt.bytes().take_while(|&b| b == b'`').count();
                if close_len >= fence_len && nt[close_len..].trim().is_empty() {
                    break;
                }
                code_lines.push(next);
            }
            blocks.push(MarkdownBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let text = trimmed[hashes + 1..].trim();
            blocks.push(MarkdownBlock::Heading {
                level: hashes as u8,
                spans: parse_inline(text),
            });
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(MarkdownBlock::BulletItem(parse_inline(item.trim())));
            continue;
        }
        blocks.push(MarkdownBlock::Paragraph(parse_inline(trimmed)));
    }
    blocks
}

pub fn parse_inline(text: &str) -> Vec<InlineSpan> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut bracket_prefix = Vec::with_capacity(len + 1);
    bracket_prefix.push(0);
    let mut open_brackets = 0usize;
    for &byte in bytes {
        if byte == b'[' {
            open_brackets += 1;
        }
        bracket_prefix.push(open_brackets);
    }
    let mut double_star_positions = Vec::new();
    let mut link_separator_positions = Vec::new();
    for pos in 0..len.saturating_sub(1) {
        match bytes[pos] {
            b'*' if bytes[pos + 1] == b'*' => double_star_positions.push(pos),
            b']' if bytes[pos + 1] == b'(' => link_separator_positions.push(pos),
            _ => {}
        }
    }
    let mut backtick_runs: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut cursor = 0usize;
    while cursor < len {
        if bytes[cursor] == b'`' {
            let start = cursor;
            while cursor < len && bytes[cursor] == b'`' {
                cursor += 1;
            }
            backtick_runs.entry(cursor - start).or_default().push(start);
        } else {
            cursor += 1;
        }
    }
    let mut paren_matches = vec![usize::MAX; len];
    let mut paren_stack = Vec::new();
    for (pos, &byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => paren_stack.push(pos),
            b')' => {
                if let Some(open) = paren_stack.pop() {
                    paren_matches[open] = pos;
                }
            }
            _ => {}
        }
    }
    let mut spans = Vec::new();
    let mut i = 0_usize;
    let mut buf = String::new();

    let flush = |buf: &mut String, spans: &mut Vec<InlineSpan>| {
        if !buf.is_empty() {
            spans.push(InlineSpan::Text(std::mem::take(buf)));
        }
    };

    while i < len {
        let rest = &text[i..];
        if rest.starts_with("**")
            && let Some(end) = next_position(&double_star_positions, i + 2)
        {
            flush(&mut buf, &mut spans);
            spans.push(InlineSpan::Bold(text[i + 2..end].to_owned()));
            i = end + 2;
            continue;
        }
        if bytes[i] == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let found = backtick_runs
                .get(&ticks)
                .and_then(|positions| next_position(positions, i + ticks));
            if let Some(end) = found {
                flush(&mut buf, &mut spans);
                spans.push(InlineSpan::Code(text[i + ticks..end].to_owned()));
                i = end + ticks;
                continue;
            }
            buf.push_str(&text[i..i + ticks]);
            i += ticks;
            continue;
        }
        if bytes[i] == b'['
            && let Some(mid) = next_position(&link_separator_positions, i + 1)
            && bracket_prefix[mid] == bracket_prefix[i + 1]
            && paren_matches[mid + 1] != usize::MAX
        {
            let end = paren_matches[mid + 1];
            let url = &text[mid + 2..end];
            if is_safe_link_url(url) {
                flush(&mut buf, &mut spans);
                spans.push(InlineSpan::Link {
                    label: text[i + 1..mid].to_owned(),
                    url: url.to_owned(),
                });
                i = end + 1;
                continue;
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        buf.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut buf, &mut spans);
    spans
}

fn next_position(positions: &[usize], from: usize) -> Option<usize> {
    let index = positions.partition_point(|&position| position < from);
    positions.get(index).copied()
}

/// Returns `true` when a Markdown link target uses `http`, `https`, `mailto`,
/// `tel`, or a relative path. Protocol-relative and scriptable targets are
/// rejected, including when whitespace or control characters are embedded.
fn is_safe_link_url(url: &str) -> bool {
    let cleaned: String = url
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .collect();
    if cleaned.is_empty() || cleaned.starts_with("//") {
        return false;
    }
    let prefix = cleaned.split(['/', '?', '#']).next().unwrap_or("");
    if let Some(colon) = prefix.find(':') {
        let scheme = &prefix[..colon];
        scheme.eq_ignore_ascii_case("http")
            || scheme.eq_ignore_ascii_case("https")
            || scheme.eq_ignore_ascii_case("mailto")
            || scheme.eq_ignore_ascii_case("tel")
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_parser_extracts_headings_lists_code_and_inline_links() {
        let doc = "# Title\n\n- **Bold** and `code` with [link](https://example.com)\n\n```rust\nfn main() {}\n```";
        let blocks = parse_markdown(doc);
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks[0], MarkdownBlock::Heading { level: 1, .. }));
        assert!(matches!(blocks[1], MarkdownBlock::BulletItem(_)));
        assert!(matches!(blocks[2], MarkdownBlock::CodeBlock { ref lang, .. } if lang == "rust"));
    }
}

#[cfg(test)]
mod nested_fence_tests {
    use super::*;

    #[test]
    fn four_backtick_fence_does_not_close_on_triple_backtick() {
        let input = "````markdown\n```rust\nlet x = 1;\n```\n````";
        let blocks = parse_markdown(input);
        assert_eq!(
            blocks,
            vec![MarkdownBlock::CodeBlock {
                lang: "markdown".into(),
                code: "```rust\nlet x = 1;\n```".into(),
            }]
        );
    }
}

#[cfg(test)]
mod inline_parser_tests {
    use super::*;

    #[test]
    fn nested_open_bracket_does_not_swallow_inner_link() {
        let spans = parse_inline("[a [b](https://example.com)");
        assert_eq!(
            spans,
            vec![
                InlineSpan::Text("[a ".into()),
                InlineSpan::Link {
                    label: "b".into(),
                    url: "https://example.com".into(),
                },
            ]
        );
    }

    #[test]
    fn link_urls_require_safe_schemes() {
        for unsafe_input in [
            "[x](javascript:alert(1))",
            "[x](java script:alert(1))",
            "[x](//evil.example/path)",
            "[x](data:text/html,hi)",
        ] {
            let spans = parse_inline(unsafe_input);
            assert!(
                spans
                    .iter()
                    .all(|span| !matches!(span, InlineSpan::Link { .. })),
                "unsafe link was accepted: {unsafe_input}"
            );
        }
        for safe_input in [
            "[x](https://example.com/a_(b))",
            "[x](/docs/start#top)",
            "[x](mailto:hi@example.com)",
            "[x](tel:+123)",
        ] {
            assert!(
                parse_inline(safe_input)
                    .iter()
                    .any(|span| matches!(span, InlineSpan::Link { .. })),
                "safe link was rejected: {safe_input}"
            );
        }
        assert_eq!(
            parse_inline("[x](https://example.com/a_(b))"),
            vec![InlineSpan::Link {
                label: "x".into(),
                url: "https://example.com/a_(b)".into(),
            }]
        );
    }

    #[test]
    fn unmatched_inline_delimiters_remain_literal_text() {
        let brackets = "[".repeat(2048);
        assert_eq!(
            parse_inline(&brackets),
            vec![InlineSpan::Text(brackets.clone())]
        );
        assert_eq!(
            parse_inline("`unclosed"),
            vec![InlineSpan::Text("`unclosed".into())]
        );
        assert_eq!(
            parse_inline("**unclosed"),
            vec![InlineSpan::Text("**unclosed".into())]
        );
    }
}
