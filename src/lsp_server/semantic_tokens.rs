//! LSP semantic token encoder for `.ame` source files.

use std::collections::HashMap;

use crate::lang::{SymbolKind, SymbolOccurrence};
use crate::lsp_features::{KEYWORDS, MODIFIERS, TYPES, WIDGETS};

pub(crate) const TOKEN_TYPES: &[&str] = &[
    "keyword",  // 0
    "type",     // 1
    "class",    // 2 (widgets & components)
    "function", // 3 (actions & functions)
    "variable", // 4 (state & bindings)
    "property", // 5 (named args / modifiers)
    "string",   // 6
    "number",   // 7 (numbers, px, hex colors)
    "comment",  // 8
    "operator", // 9
];

pub(crate) const TOKEN_MODIFIERS: &[&str] = &[];

const TOK_KEYWORD: u32 = 0;
const TOK_TYPE: u32 = 1;
const TOK_CLASS: u32 = 2;
const TOK_FUNCTION: u32 = 3;
const TOK_VARIABLE: u32 = 4;
const TOK_PROPERTY: u32 = 5;
const TOK_STRING: u32 = 6;
const TOK_NUMBER: u32 = 7;
const TOK_COMMENT: u32 = 8;

/// Encodes `.ame` tokens into LSP delta-encoded 5-integer tuples.
pub(crate) fn encode_semantic_tokens(source: &str, symbols: &[SymbolOccurrence]) -> Vec<u32> {
    let mut symbol_kinds: HashMap<&str, SymbolKind> = HashMap::new();
    for sym in symbols {
        if sym.declaration {
            symbol_kinds.insert(sym.name.as_str(), sym.kind);
        }
    }

    let mut raw_tokens: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut in_block_comment = false;

    for (line_idx, line) in source.lines().enumerate() {
        let line_u32 = line_idx as u32;
        let bytes = line.as_bytes();
        let len = bytes.len();
        let mut i = 0usize;

        while i < len {
            if in_block_comment {
                let start = i;
                if let Some(end_rel) = line[i..].find("*/") {
                    i += end_rel + 2;
                    in_block_comment = false;
                } else {
                    i = len;
                }
                push_token(&mut raw_tokens, line_u32, line, start, i, TOK_COMMENT);
                continue;
            }

            // Line comment
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                push_token(&mut raw_tokens, line_u32, line, i, len, TOK_COMMENT);
                break;
            }

            // Block comment start
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                let start = i;
                i += 2;
                if let Some(end_rel) = line[i..].find("*/") {
                    i += end_rel + 2;
                } else {
                    in_block_comment = true;
                    i = len;
                }
                push_token(&mut raw_tokens, line_u32, line, start, i, TOK_COMMENT);
                continue;
            }

            // String literal
            if bytes[i] == b'"' {
                let start = i;
                i += 1;
                let mut escaped = false;
                while i < len {
                    if escaped {
                        escaped = false;
                    } else if bytes[i] == b'\\' {
                        escaped = true;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                push_token(&mut raw_tokens, line_u32, line, start, i, TOK_STRING);
                continue;
            }

            // Hex color literal (#rgb / #rrggbb / #rrggbbaa)
            if bytes[i] == b'#' && i + 1 < len && bytes[i + 1].is_ascii_hexdigit() {
                let start = i;
                i += 1;
                while i < len && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
                push_token(&mut raw_tokens, line_u32, line, start, i, TOK_NUMBER);
                continue;
            }

            // Number (with optional decimal & unit suffix like px/dp/em/%)
            if bytes[i].is_ascii_digit() {
                let start = i;
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                while i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'%') {
                    i += 1;
                }
                push_token(&mut raw_tokens, line_u32, line, start, i, TOK_NUMBER);
                continue;
            }

            // Identifier / keyword / widget / property
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let start = i;
                while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &line[start..i];
                let after = line[i..].trim_start();
                let tok_type = if is_keyword(word) {
                    Some(TOK_KEYWORD)
                } else if TYPES.contains(&word) {
                    Some(TOK_TYPE)
                } else if WIDGETS.contains(&word) {
                    Some(TOK_CLASS)
                } else if let Some(kind) = symbol_kinds.get(word) {
                    Some(match kind {
                        SymbolKind::App | SymbolKind::Component => TOK_CLASS,
                        SymbolKind::Record | SymbolKind::Enum => TOK_TYPE,
                        SymbolKind::Action | SymbolKind::Function => TOK_FUNCTION,
                        SymbolKind::State | SymbolKind::Binding | SymbolKind::Constant => {
                            TOK_VARIABLE
                        }
                    })
                } else if after.starts_with(':') || MODIFIERS.contains(&word) {
                    Some(TOK_PROPERTY)
                } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    Some(TOK_CLASS)
                } else {
                    None
                };
                if let Some(ty) = tok_type {
                    push_token(&mut raw_tokens, line_u32, line, start, i, ty);
                }
                continue;
            }

            // Advance by one UTF-8 char
            let ch_len = line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            i += ch_len;
        }
    }

    let mut data = Vec::with_capacity(raw_tokens.len() * 5);
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    for (line, start, length, tok_type) in raw_tokens {
        let delta_line = line - prev_line;
        let delta_start = if delta_line == 0 {
            start - prev_start
        } else {
            start
        };
        data.push(delta_line);
        data.push(delta_start);
        data.push(length);
        data.push(tok_type);
        data.push(0); // tokenModifiers
        prev_line = line;
        prev_start = start;
    }
    data
}

fn push_token(
    out: &mut Vec<(u32, u32, u32, u32)>,
    line_num: u32,
    line: &str,
    byte_start: usize,
    byte_end: usize,
    tok_type: u32,
) {
    if byte_end <= byte_start {
        return;
    }
    let start_utf16 = line[..byte_start].encode_utf16().count() as u32;
    let len_utf16 = line[byte_start..byte_end].encode_utf16().count() as u32;
    if len_utf16 > 0 {
        out.push((line_num, start_utf16, len_utf16, tok_type));
    }
}

fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
        || matches!(
            word,
            "const" | "fn" | "enum" | "import" | "else" | "true" | "false" | "return"
        )
}
