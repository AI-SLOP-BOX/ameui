//! Lightweight block & inline Markdown parser for tooltips, docs & chat UIs (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Code(String),
    Link { label: String, url: String },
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
    let mut spans = Vec::new();
    let mut i = 0_usize;
    let mut buf = String::new();

    let flush = |buf: &mut String, spans: &mut Vec<InlineSpan>| {
        if !buf.is_empty() {
            spans.push(InlineSpan::Text(std::mem::take(buf)));
        }
    };

    while i < text.len() {
        let rest = &text[i..];
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
        {
            flush(&mut buf, &mut spans);
            spans.push(InlineSpan::Bold(after[..end].to_owned()));
            i += 2 + end + 2;
            continue;
        }
        if rest.starts_with('`') {
            let ticks = rest.bytes().take_while(|&b| b == b'`').count();
            let delim = &rest[..ticks];
            let after = &rest[ticks..];
            let mut search = 0_usize;
            let mut found = None;
            while let Some(pos) = after[search..].find(delim) {
                let start = search + pos;
                let run_len = after[start..].bytes().take_while(|&b| b == b'`').count();
                if run_len == ticks {
                    found = Some(start);
                    break;
                }
                search = start + run_len;
            }
            if let Some(end) = found {
                flush(&mut buf, &mut spans);
                spans.push(InlineSpan::Code(after[..end].to_owned()));
                i += ticks + end + ticks;
                continue;
            }
            buf.push_str(delim);
            i += ticks;
            continue;
        }
        if rest.starts_with('[')
            && let Some(mid) = rest.find("](")
        {
            let url_part = &rest[mid + 2..];
            let mut depth = 0_usize;
            let mut end = None;
            for (idx, ch) in url_part.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        end = Some(idx);
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
            if let Some(end) = end {
                flush(&mut buf, &mut spans);
                spans.push(InlineSpan::Link {
                    label: rest[1..mid].to_owned(),
                    url: url_part[..end].to_owned(),
                });
                i += mid + 2 + end + 1;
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
