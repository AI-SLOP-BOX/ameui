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
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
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
