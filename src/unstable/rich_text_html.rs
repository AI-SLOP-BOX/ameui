//! HTML ↔ rich-text wire value round-trip (REQ-389 phase 1).
//!
//! `SpanList` / `Vec<TextSpan>` is Ame's canonical rich-text wire value;
//! AI & editor UIs frequently want the same content in HTML for clipboard
//! paste, review notes, and diff views. This module maps a conservative
//! subset of HTML in both directions:
//!
//!   `<b>` / `<strong>`     → `TextSpanStyle::Strong`
//!   `<em>` / `<i>`         → `TextSpanStyle::Emphasis`
//!   `<u>`                  → `TextSpanStyle::Underline`
//!   `<em><u>` / `<u><em>`  → `TextSpanStyle::EmphasisUnderline`
//!   `<code>` / `<kbd>` / `<samp>` → `TextSpanStyle::Code`
//!   `<a href="...">…</a>`  → `TextSpanStyle::Link` with `target`
//!   entities               → `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` `&#NN;` `&#xNN;` `&nbsp;`
//!   newlines               → `<br>`
//!
//! Semantics:
//! * Style priority when tags nest incompatible sets is: link > code >
//!   emphasis+underline > emphasis > underline > strong > plain (fixed, documented).
//! * On output, `Medium` / `Semibold` both map to `<b>` (no round-trip style
//!   fidelity for weight buckets — HTML has no distinct bytes for them).
//! * Nested tags restore the outer state on close,
//!   so `<strong><em>text</em></strong>` round-trips outer emphasis.
//! * Unknown tags pass through as escaped literal text, so pasting
//!   `<script>` never injects markup.

use crate::view::{TextSpan, TextSpanStyle};

/// Render spans as an HTML fragment.
pub fn spans_to_html(spans: &[TextSpan]) -> String {
    let mut out = String::with_capacity(spans.len() * 48);
    for span in spans {
        let escaped = escape_html(&span.text);
        write_span(&mut out, span.style, span.target.as_deref(), &escaped);
    }
    out
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for character in input.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(character),
        }
    }
    out
}

fn escape_html_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for character in input.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(character),
        }
    }
    out
}

/// Returns `true` when `target` is safe to place in `<a href="...">`:
/// allows `http://`, `https://`, `mailto:`, `tel:`, and relative URLs, while
/// rejecting protocol-relative URLs and executable/scriptable schemes like
/// `javascript:`, `vbscript:`, `data:`, or `file:` (even with embedded
/// whitespace/control characters).
fn is_safe_link_target(target: &str) -> bool {
    let cleaned: String = target
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .collect();
    if cleaned.is_empty() || cleaned.starts_with("//") {
        return false;
    }
    // Find scheme separator before any path/query/fragment delimiter.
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

fn write_span(out: &mut String, style: TextSpanStyle, target: Option<&str>, escaped_text: &str) {
    match style {
        TextSpanStyle::Plain => write_text_lines(out, escaped_text),
        TextSpanStyle::Medium => {
            out.push_str("<b>");
            write_text_lines(out, escaped_text);
            out.push_str("</b>");
        }
        TextSpanStyle::Semibold => {
            out.push_str("<b>");
            write_text_lines(out, escaped_text);
            out.push_str("</b>");
        }
        TextSpanStyle::Strong => {
            out.push_str("<strong>");
            write_text_lines(out, escaped_text);
            out.push_str("</strong>");
        }
        TextSpanStyle::Emphasis => {
            out.push_str("<em>");
            write_text_lines(out, escaped_text);
            out.push_str("</em>");
        }
        TextSpanStyle::Underline => {
            out.push_str("<u>");
            write_text_lines(out, escaped_text);
            out.push_str("</u>");
        }
        TextSpanStyle::EmphasisUnderline => {
            out.push_str("<em><u>");
            write_text_lines(out, escaped_text);
            out.push_str("</u></em>");
        }
        TextSpanStyle::Code => {
            out.push_str("<code>");
            write_text_lines(out, escaped_text);
            out.push_str("</code>");
        }
        TextSpanStyle::Link => {
            let safe_target = target.filter(|url| is_safe_link_target(url)).unwrap_or("#");
            out.push_str("<a href=\"");
            out.push_str(&escape_html_attr(safe_target));
            out.push_str("\">");
            write_text_lines(out, escaped_text);
            out.push_str("</a>");
        }
    }
}

fn write_text_lines(out: &mut String, text: &str) {
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push_str("<br>");
        }
        out.push_str(line);
    }
}

#[derive(Default, Clone)]
struct StyleStack {
    strong: bool,
    emphasis: bool,
    underline: bool,
    code: bool,
    link: Option<String>,
}

impl StyleStack {
    fn style(&self) -> TextSpanStyle {
        if self.link.is_some() {
            TextSpanStyle::Link
        } else if self.code {
            TextSpanStyle::Code
        } else if self.emphasis && self.underline {
            TextSpanStyle::EmphasisUnderline
        } else if self.emphasis {
            TextSpanStyle::Emphasis
        } else if self.underline {
            TextSpanStyle::Underline
        } else if self.strong {
            TextSpanStyle::Strong
        } else {
            TextSpanStyle::Plain
        }
    }

    fn target(&self) -> Option<String> {
        self.link.clone()
    }
}

/// Parse an HTML fragment into spans. Unknown tags pass through verbatim
/// (treated as escaped text); entities decode exactly once.
pub fn spans_from_html(source: &str) -> Result<Vec<TextSpan>, String> {
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut stack: Vec<(String, StyleStack)> = Vec::new();
    let mut state = StyleStack::default();
    let mut cursor = 0usize;
    let len = source.len();
    let bytes = source.as_bytes();

    let mut text_buf = String::new();

    let flush = |spans: &mut Vec<TextSpan>, state: &StyleStack, text: &mut String| {
        if text.is_empty() {
            return;
        }
        spans.push(TextSpan {
            text: std::mem::take(text),
            style: state.style(),
            role: None,
            target: state.target(),
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        });
    };

    while cursor < len {
        match bytes[cursor] {
            b'<' => {
                if cursor + 1 < len && bytes[cursor + 1] == b'/' {
                    // Closing tag.
                    let end = match find_tag_end(source, cursor + 2) {
                        Some(end) => end,
                        None => {
                            // No closing `>` — treat the `<` literally.
                            text_buf.push('<');
                            cursor += 1;
                            continue;
                        }
                    };
                    let raw = &source[cursor + 2..end];
                    let name = tag_name_of(raw);
                    let lowered = name.to_ascii_lowercase();
                    if let Some(index) = stack
                        .iter()
                        .rposition(|(tag, _)| tag.eq_ignore_ascii_case(&lowered))
                    {
                        flush(&mut spans, &state, &mut text_buf);
                        while stack.len() > index {
                            if let Some((_, previous)) = stack.pop() {
                                state = previous;
                            }
                        }
                    } else {
                        // Unmatched closing tag — keep verbatim as literal text.
                        text_buf.push('<');
                        text_buf.push('/');
                        text_buf.push_str(&source[cursor + 2..end]);
                        text_buf.push('>');
                    }
                    cursor = end + 1;
                    continue;
                }
                let end = match find_tag_end(source, cursor + 1) {
                    Some(end) => end,
                    None => {
                        text_buf.push('<');
                        cursor += 1;
                        continue;
                    }
                };
                let raw = &source[cursor + 1..end];
                let trimmed = raw.trim();
                let self_closing = trimmed.ends_with('/');
                let (name, attributes) = split_tag(trimmed);
                let lowered = name.to_ascii_lowercase();
                match lowered.as_str() {
                    "br" => {
                        text_buf.push('\n');
                    }
                    "b" | "strong" | "em" | "i" | "u" | "code" | "kbd" | "samp" | "a"
                        if self_closing => {}
                    "b" | "strong" | "em" | "i" | "u" | "code" | "kbd" | "samp" | "a" => {
                        flush(&mut spans, &state, &mut text_buf);
                        let saved = state.clone();
                        match lowered.as_str() {
                            "b" | "strong" => state.strong = true,
                            "em" | "i" => state.emphasis = true,
                            "u" => state.underline = true,
                            "code" | "kbd" | "samp" => state.code = true,
                            "a" => {
                                let href = attribute(attributes, "href")?;
                                if !is_safe_link_target(&href) {
                                    return Err("unsafe link URL scheme in href".to_owned());
                                }
                                state.link = Some(href);
                            }
                            _ => {}
                        }
                        stack.push((lowered, saved));
                    }
                    _ => {
                        // Unknown / unsupported tag — keep verbatim as literal text.
                        text_buf.push('<');
                        text_buf.push_str(raw);
                        text_buf.push('>');
                    }
                }
                cursor = end + 1;
                continue;
            }
            b'&' => {
                let (decoded, next) = decode_entity(source, cursor).ok_or_else(|| {
                    format!("unterminated or unknown HTML entity near byte {cursor}")
                })?;
                text_buf.push(decoded);
                cursor = next;
            }
            _ => {
                let char_len = utf8_char_len(bytes[cursor]);
                let end = (cursor + char_len).min(len);
                text_buf.push_str(&source[cursor..end]);
                cursor = end;
            }
        }
    }
    flush(&mut spans, &state, &mut text_buf);
    Ok(spans)
}

fn find_tag_end(source: &str, from: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (offset, &byte) in source.as_bytes()[from..].iter().enumerate() {
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(from + offset),
            None => {}
        }
    }
    None
}

fn tag_name_of(raw: &str) -> String {
    raw.split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_owned()
}

fn split_tag(raw: &str) -> (&str, &str) {
    match raw.find(|character: char| character.is_whitespace()) {
        Some(index) => (
            raw[..index].trim().trim_end_matches('/'),
            raw[index..].trim(),
        ),
        None => (raw.trim().trim_end_matches('/'), ""),
    }
}

fn attribute(attributes: &str, name: &str) -> Result<String, String> {
    let needle = name.to_ascii_lowercase();
    let mut rest = attributes;
    while !rest.trim().is_empty() {
        rest = rest.trim();
        let key_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        if !rest.starts_with('=') {
            if key.eq_ignore_ascii_case(&needle) {
                return Err(format!("attribute `{name}` has no value"));
            }
            continue;
        }
        rest = rest[1..].trim_start();
        let (value, remainder) = if let Some(stripped) = rest.strip_prefix('"') {
            match stripped.find('"') {
                Some(end) => (&stripped[..end], &stripped[end + 1..]),
                None => return Err(format!("attribute `{name}` has an unterminated value")),
            }
        } else if let Some(stripped) = rest.strip_prefix('\'') {
            match stripped.find('\'') {
                Some(end) => (&stripped[..end], &stripped[end + 1..]),
                None => return Err(format!("attribute `{name}` has an unterminated value")),
            }
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (&rest[..end], &rest[end..])
        };
        if key.eq_ignore_ascii_case(&needle) {
            return Ok(decode_entities_in(value));
        }
        rest = remainder;
    }
    Err(format!("attribute `{name}` is required"))
}

fn decode_entities_in(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        if let Some((character, next)) = decode_entity(input, cursor) {
            out.push(character);
            cursor = next;
        } else {
            let char_len = utf8_char_len(input.as_bytes()[cursor]);
            out.push_str(&input[cursor..(cursor + char_len).min(input.len())]);
            cursor += char_len;
        }
    }
    out
}

const MAX_ENTITY_BODY_BYTES: usize = 32;

fn decode_entity(source: &str, from: usize) -> Option<(char, usize)> {
    let rest = &source[from..];
    if !rest.starts_with('&') {
        return None;
    }
    let body = &rest[1..];
    let search_len = body.len().min(MAX_ENTITY_BODY_BYTES + 1);
    let end = body.as_bytes()[..search_len]
        .iter()
        .position(|&byte| byte == b';')?;
    let raw = &body[..end];
    let character = match raw {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "#39" => '\'',
        "#x27" => '\'',
        _ if raw.starts_with("#x") || raw.starts_with("#X") => {
            char::from_u32(u32::from_str_radix(&raw[2..], 16).ok()?)?
        }
        _ if raw.starts_with('#') => char::from_u32(raw[1..].parse::<u32>().ok()?)?,
        _ => return None,
    };
    Some((character, from + 1 + end + 1))
}

fn utf8_char_len(first_byte: u8) -> usize {
    if first_byte < 0x80 {
        1
    } else if first_byte >= 0xF0 {
        4
    } else if first_byte >= 0xE0 {
        3
    } else if first_byte >= 0xC0 {
        2
    } else {
        1
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::TextSpanStyle;

    fn span(text: &str, style: TextSpanStyle) -> TextSpan {
        TextSpan {
            text: text.into(),
            style,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }
    }

    #[test]
    fn plain_text_round_trips() {
        let spans = vec![span("hello & <world>", TextSpanStyle::Plain)];
        let html = spans_to_html(&spans);
        assert_eq!(html, "hello &amp; &lt;world&gt;");
        let back = spans_from_html(&html).expect("parses");
        assert_eq!(back, spans);
    }

    #[test]
    fn strong_emphasis_and_underline_styles() {
        let spans = vec![
            span("bold", TextSpanStyle::Strong),
            span(" and ", TextSpanStyle::Plain),
            span("italic", TextSpanStyle::Emphasis),
            span(" and ", TextSpanStyle::Plain),
            span("both", TextSpanStyle::EmphasisUnderline),
        ];
        let html = spans_to_html(&spans);
        assert_eq!(
            html,
            "<strong>bold</strong> and <em>italic</em> and <em><u>both</u></em>"
        );
        let back = spans_from_html(&html).expect("parses");
        assert_eq!(back, spans);
    }

    #[test]
    fn nested_strong_with_emphasis_closes_outer() {
        let back = spans_from_html("<strong><em>xy</em></strong>").expect("parses");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].style, TextSpanStyle::Emphasis);
    }

    #[test]
    fn link_and_code_round_trip() {
        let spans = vec![
            TextSpan {
                text: "docs".into(),
                style: TextSpanStyle::Link,
                role: None,
                target: Some("https://example.com".into()),
                letter_spacing: None,
                letter_spacing_milli: None,
                font_family: None,
                font_scale_per_mille: None,
                font_feature: None,
                color: None,
            },
            span(" & ", TextSpanStyle::Plain),
            span("code()", TextSpanStyle::Code),
        ];
        let html = spans_to_html(&spans);
        assert_eq!(
            html,
            "<a href=\"https://example.com\">docs</a> &amp; <code>code()</code>"
        );
        let back = spans_from_html(&html).expect("parses");
        assert_eq!(back, spans);
    }

    #[test]
    fn entities_decode_once() {
        let back = spans_from_html("a &amp;amp; b").expect("parses");
        // `&amp;` decodes to `&` — the first decode is correct.
        assert_eq!(back[0].text, "a &amp; b");
    }

    #[test]
    fn unknown_tags_become_literal_text() {
        let back = spans_from_html("<script>x</script>").expect("parses");
        assert_eq!(back[0].text, "<script>x</script>");
        assert_eq!(back[0].style, TextSpanStyle::Plain);
    }

    #[test]
    fn attribute_entities_decode() {
        let back = spans_from_html("<a href=\"https://x.com/?a=1&amp;b=2\">L</a>").expect("parses");
        assert_eq!(back[0].target.as_deref(), Some("https://x.com/?a=1&b=2"));
    }

    #[test]
    fn malformed_attribute_is_error() {
        assert!(spans_from_html("<a>L</a>").is_err());
    }

    #[test]
    fn br_inserts_newline() {
        let back = spans_from_html("a<br>b").expect("parses");
        assert_eq!(back[0].text, "a\nb");
    }

    #[test]
    fn self_closing_tags_do_not_leak_formatting_or_show_markup() {
        let br = spans_from_html("a<br/>b").expect("parses");
        assert_eq!(br[0].text, "a\nb");
        assert_eq!(br[0].style, TextSpanStyle::Plain);

        let empty_bold = spans_from_html("x<b/>y").expect("parses");
        assert_eq!(empty_bold[0].text, "xy");
        assert_eq!(empty_bold[0].style, TextSpanStyle::Plain);

        let spaced = spans_from_html("x<strong />y").expect("parses");
        assert_eq!(spaced[0].text, "xy");
        assert_eq!(spaced[0].style, TextSpanStyle::Plain);
    }

    #[test]
    fn unsafe_href_schemes_are_rejected_and_sanitized() {
        assert!(spans_from_html("<a href=\"javascript:alert(1)\">x</a>").is_err());
        assert!(spans_from_html("<a href=\"  JaVaScRiPt:alert(1)\">x</a>").is_err());
        assert!(spans_from_html("<a href=\"java&#x09;script:alert(1)\">x</a>").is_err());
        assert!(
            spans_from_html("<a href=\"data:text/html,<script>alert(1)</script>\">x</a>").is_err()
        );
        assert!(spans_from_html("<a href=\"vbscript:msgbox(1)\">x</a>").is_err());

        // Safe schemes and relative URLs still parse.
        assert!(spans_from_html("<a href=\"mailto:hi@example.com\">m</a>").is_ok());
        assert!(spans_from_html("<a href=\"/docs/start#top\">r</a>").is_ok());

        // spans_to_html never emits an unsafe href even if constructed directly.
        let html = spans_to_html(&[TextSpan {
            text: "click".to_owned(),
            style: TextSpanStyle::Link,
            role: None,
            target: Some("javascript:alert(1)".to_owned()),
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }]);
        assert_eq!(html, "<a href=\"#\">click</a>");
    }
}

#[cfg(test)]
mod parser_bounds_tests {
    use super::*;

    #[test]
    fn protocol_relative_links_are_rejected() {
        assert!(!is_safe_link_target("//evil.example/path"));
        assert!(is_safe_link_target("https://example.com"));
        assert!(is_safe_link_target("/relative/path"));
    }

    #[test]
    fn unicode_whitespace_cannot_hide_unsafe_scheme() {
        assert!(!is_safe_link_target("java\u{00a0}script:alert(1)"));
        assert!(spans_from_html("<a href=\"java&#x09;script:alert(1)\">x</a>").is_err());
    }

    #[test]
    fn long_entity_like_runs_are_not_scanned_to_eof() {
        let input = "&".repeat(4096);
        assert!(spans_from_html(&input).is_err());
        assert_eq!(decode_entity(&input, 0), None);
    }
}
