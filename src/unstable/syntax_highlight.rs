//! Lightweight multi-language syntax tokenizer for code views & inspectors (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    String,
    Comment,
    Number,
    Identifier,
    Punctuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxLanguage {
    Ame,
    Rust,
    Json,
    Wgsl,
}

fn is_keyword(lang: SyntaxLanguage, word: &str) -> bool {
    match lang {
        SyntaxLanguage::Ame => matches!(
            word,
            "app"
                | "view"
                | "state"
                | "action"
                | "fn"
                | "if"
                | "else"
                | "for"
                | "in"
                | "let"
                | "true"
                | "false"
                | "component"
                | "style"
                | "import"
                | "export"
        ),
        SyntaxLanguage::Rust => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "for"
                | "in"
                | "if"
                | "else"
                | "match"
                | "return"
                | "use"
                | "mod"
                | "self"
                | "Self"
                | "true"
                | "false"
                | "const"
                | "static"
                | "where"
                | "async"
                | "await"
        ),
        SyntaxLanguage::Json => matches!(word, "true" | "false" | "null"),
        SyntaxLanguage::Wgsl => matches!(
            word,
            "fn" | "let"
                | "var"
                | "struct"
                | "if"
                | "else"
                | "for"
                | "return"
                | "true"
                | "false"
                | "uniform"
                | "storage"
                | "workgroup"
                | "override"
        ),
    }
}

/// Tokenizes `source` into non-overlapping UTF-8 byte spans.
pub fn tokenize(source: &str, lang: SyntaxLanguage) -> Vec<HighlightSpan> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0_usize;
    let mut spans = Vec::new();

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment //
        if lang != SyntaxLanguage::Json && b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            spans.push(HighlightSpan {
                start,
                end: i,
                kind: TokenKind::Comment,
            });
            continue;
        }
        // Block comment /* ... */ (supports nesting for Rust and WGSL)
        if lang != SyntaxLanguage::Json && b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth = 1_usize;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            spans.push(HighlightSpan {
                start,
                end: i,
                kind: TokenKind::Comment,
            });
            continue;
        }
        // String literal "..."
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            spans.push(HighlightSpan {
                start,
                end: i,
                kind: TokenKind::String,
            });
            continue;
        }
        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            let mut seen_dot = false;
            let mut seen_exp = false;
            while i < len {
                let c = bytes[i];
                if c.is_ascii_digit() || c == b'_' {
                    i += 1;
                } else if c == b'.'
                    && !seen_dot
                    && !seen_exp
                    && i + 1 < len
                    && bytes[i + 1].is_ascii_digit()
                {
                    seen_dot = true;
                    i += 1;
                } else if (c == b'e' || c == b'E') && !seen_exp {
                    let mut j = i + 1;
                    if j < len && (bytes[j] == b'+' || bytes[j] == b'-') {
                        j += 1;
                    }
                    if j < len && bytes[j].is_ascii_digit() {
                        seen_exp = true;
                        i = j + 1;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            spans.push(HighlightSpan {
                start,
                end: i,
                kind: TokenKind::Number,
            });
            continue;
        }
        // Identifier / Keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &source[start..i];
            let kind = if is_keyword(lang, word) {
                TokenKind::Keyword
            } else {
                TokenKind::Identifier
            };
            spans.push(HighlightSpan {
                start,
                end: i,
                kind,
            });
            continue;
        }
        // UTF-8 safe punctuation step
        let ch_len = source[i..].chars().next().map_or(1, char::len_utf8);
        spans.push(HighlightSpan {
            start: i,
            end: i + ch_len,
            kind: TokenKind::Punctuation,
        });
        i += ch_len;
    }

    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_classifies_keywords_strings_numbers_and_comments() {
        let code = "let count = 42; // items\nlet msg = \"hi\";";
        let spans = tokenize(code, SyntaxLanguage::Ame);
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Keyword && &code[s.start..s.end] == "let")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Number && &code[s.start..s.end] == "42")
        );
        assert!(spans.iter().any(|s| s.kind == TokenKind::Comment));
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::String && &code[s.start..s.end] == "\"hi\"")
        );
    }
}

#[cfg(test)]
mod numeric_token_tests {
    use super::*;

    #[test]
    fn stops_before_range_or_member_and_keeps_exponents() {
        let r1 = tokenize("1..3", SyntaxLanguage::Rust);
        assert_eq!(&"1..3"[r1[0].start..r1[0].end], "1");
        assert_eq!(r1[0].kind, TokenKind::Number);

        let r2 = tokenize("1.to_string()", SyntaxLanguage::Rust);
        assert_eq!(&"1.to_string()"[r2[0].start..r2[0].end], "1");
        assert_eq!(r2[0].kind, TokenKind::Number);

        let j = tokenize("1e-3", SyntaxLanguage::Json);
        assert_eq!(&"1e-3"[j[0].start..j[0].end], "1e-3");
        assert_eq!(j[0].kind, TokenKind::Number);
    }
}
