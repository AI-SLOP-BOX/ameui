//! LSP request handlers: diagnostics, completion, hover, definition, symbols, rename.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::icons;
use crate::lang::{Diagnostic, SymbolKind, SymbolOccurrence, SymbolRange};
use crate::lsp_features::RenamePlan;
use crate::lsp_features::{CompletionCandidate, CompletionEngine, CompletionKind, Position, Range};

use super::DocumentState;

const EXTRA_WIDGETS: &[&str] = &[
    "Select",
    "Switch",
    "RadioGroup",
    "Toast",
    "Modal",
    "Menu",
    "Popover",
    "Tooltip",
    "Badge",
    "Tag",
    "Divider",
    "Spinner",
    "Avatar",
    "Knob",
    "ZoomLod",
    "DatePicker",
    "ColorPicker",
    "SearchBar",
    "Breadcrumb",
    "Pagination",
    "Accordion",
];

pub(crate) fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path_part = if rest.starts_with('/') {
        rest.to_owned()
    } else {
        let (host, path) = rest.split_once('/')?;
        if !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        format!("/{path}")
    };
    let decoded = percent_decode(&path_part)?;
    #[cfg(windows)]
    let decoded = {
        let bytes = decoded.as_bytes();
        if bytes.len() >= 3 && bytes[0] == b'/' && bytes[2] == b':' {
            decoded[1..].to_owned()
        } else {
            decoded
        }
    };
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let byte = if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied().and_then(hex_val);
            let lo = bytes.get(i + 2).copied().and_then(hex_val);
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return None;
            };
            i += 3;
            (hi << 4) | lo
        } else {
            let byte = bytes[i];
            i += 1;
            byte
        };
        if byte == 0 || byte.is_ascii_control() {
            return None;
        }
        out.push(byte);
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn diagnostic_to_lsp(diag: &Diagnostic, source_text: &str, uri: &str) -> Value {
    let range = diag_range(diag, source_text);
    let mut obj = json!({
        "range": range_to_json(range),
        "severity": 1,
        "source": "amec",
        "message": diag.message,
    });
    if !diag.related.is_empty() {
        let related: Vec<Value> = diag
            .related
            .iter()
            .map(|rel| {
                json!({
                    "location": {
                        "uri": uri,
                        "range": range_to_json(diag_range(rel, source_text)),
                    },
                    "message": rel.message,
                })
            })
            .collect();
        obj["relatedInformation"] = json!(related);
    }
    obj
}

fn diag_range(diag: &Diagnostic, source_text: &str) -> Range {
    let line_idx = diag.line.saturating_sub(1);
    let col_chars = diag.column.saturating_sub(1);
    let Some(line_str) = source_text.lines().nth(line_idx) else {
        let pos = Position::new(line_idx, col_chars);
        return Range::new(pos, Position::new(line_idx, col_chars + 1));
    };

    let mut byte_start = line_str.len();
    let mut utf16_start = 0usize;
    for (idx, (b_idx, ch)) in line_str.char_indices().enumerate() {
        if idx == col_chars {
            byte_start = b_idx;
            break;
        }
        utf16_start += ch.len_utf16();
    }
    if col_chars >= line_str.chars().count() {
        utf16_start = line_str.encode_utf16().count();
        return Range::new(
            Position::new(line_idx, utf16_start),
            Position::new(line_idx, utf16_start),
        );
    }

    let rest = &line_str[byte_start..];
    let token_len_utf16 = if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        rest.chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .map(char::len_utf16)
            .sum::<usize>()
    } else {
        rest.chars().next().map(char::len_utf16).unwrap_or(1)
    };
    Range::new(
        Position::new(line_idx, utf16_start),
        Position::new(line_idx, utf16_start + token_len_utf16.max(1)),
    )
}

pub(crate) fn completion(state: &DocumentState, pos: Position) -> Value {
    let text = state.text();
    if let Some(icon_prefix) = icon_string_prefix_at(text, pos) {
        let lower = icon_prefix.to_ascii_lowercase();
        let items: Vec<Value> = icons::names()
            .filter(|name| name.to_ascii_lowercase().starts_with(&lower))
            .take(64)
            .map(|name| {
                json!({
                    "label": name,
                    "kind": 20, // EnumMember
                    "detail": "built-in icon",
                })
            })
            .collect();
        return json!(items);
    }

    let extra_symbols = state
        .last_symbols
        .iter()
        .filter(|sym| sym.declaration)
        .map(|sym| CompletionCandidate::new(sym.name.clone(), symbol_to_completion_kind(sym.kind)));
    let extra_widgets = EXTRA_WIDGETS
        .iter()
        .map(|name| CompletionCandidate::new(*name, CompletionKind::Widget));

    let engine = CompletionEngine::for_source(text)
        .with_symbols(extra_symbols)
        .with_symbols(extra_widgets);
    let candidates = engine.complete(text, pos);
    let items: Vec<Value> = candidates
        .into_iter()
        .map(|cand| {
            json!({
                "label": cand.label,
                "kind": lsp_completion_kind(cand.kind),
                "detail": completion_detail(cand.kind),
            })
        })
        .collect();
    json!(items)
}

/// Detects `Icon("...` or `icon: "...` string literal context and returns the typed prefix.
fn icon_string_prefix_at(source: &str, pos: Position) -> Option<String> {
    let line = source.lines().nth(pos.line)?;
    let byte = utf16_col_to_byte(line, pos.character);
    let before = &line[..byte];
    let quote_idx = before.rfind('"')?;
    // Ensure quotes before `quote_idx` are balanced (i.e. we are inside this string).
    let prefix_before_quote = &before[..quote_idx];
    let mut in_str = false;
    let mut escaped = false;
    for ch in prefix_before_quote.chars() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            in_str = !in_str;
        }
    }
    if in_str {
        return None;
    }
    let head = prefix_before_quote.trim_end();
    if head.ends_with("Icon(") || head.ends_with("icon:") || head.ends_with("icon =") {
        Some(before[quote_idx + 1..].to_owned())
    } else {
        None
    }
}

pub(crate) fn hover(state: &DocumentState, pos: Position) -> Value {
    if let Some(occ) = symbol_at(&state.last_symbols, pos) {
        let decl = state
            .last_symbols
            .iter()
            .find(|s| s.declaration && s.name == occ.name && s.kind == occ.kind)
            .unwrap_or(occ);
        let snippet = state
            .text()
            .lines()
            .nth(decl.range.start_line as usize)
            .map(str::trim)
            .unwrap_or(&occ.name);
        let kind_label = symbol_kind_label(occ.kind);
        let markdown = format!("```ame\n{snippet}\n```\n*{kind_label}* `{}`", occ.name);
        return json!({
            "contents": {
                "kind": "markdown",
                "value": markdown,
            },
            "range": symbol_range_to_json(occ.range),
        });
    }

    if let Some((word, range)) = word_and_range_at(state.text(), pos) {
        if let Some(decl) = state
            .last_symbols
            .iter()
            .find(|s| s.declaration && s.name == word)
        {
            let snippet = state
                .text()
                .lines()
                .nth(decl.range.start_line as usize)
                .map(str::trim)
                .unwrap_or(&decl.name);
            let kind_label = symbol_kind_label(decl.kind);
            let markdown = format!("```ame\n{snippet}\n```\n*{kind_label}* `{}`", decl.name);
            return json!({
                "contents": {
                    "kind": "markdown",
                    "value": markdown,
                },
                "range": range_to_json(range),
            });
        }
        if let Some(doc) = builtin_hover_doc(&word) {
            return json!({
                "contents": {
                    "kind": "markdown",
                    "value": doc,
                },
                "range": range_to_json(range),
            });
        }
    }

    Value::Null
}

pub(crate) fn definition(state: &DocumentState, uri: &str, pos: Position) -> Value {
    let decl = if let Some(occ) = symbol_at(&state.last_symbols, pos) {
        state
            .last_symbols
            .iter()
            .find(|s| s.declaration && s.name == occ.name && s.kind == occ.kind)
            .or_else(|| {
                state
                    .last_symbols
                    .iter()
                    .find(|s| s.declaration && s.name == occ.name)
            })
    } else if let Some((word, _)) = word_and_range_at(state.text(), pos) {
        state
            .last_symbols
            .iter()
            .find(|s| s.declaration && s.name == word)
    } else {
        None
    };
    let Some(decl) = decl else {
        return Value::Null;
    };
    json!({
        "uri": uri,
        "range": symbol_range_to_json(decl.range),
    })
}

pub(crate) fn document_symbols(state: &DocumentState) -> Value {
    let symbols: Vec<Value> = state
        .last_symbols
        .iter()
        .filter(|sym| sym.declaration)
        .map(|sym| {
            let range = symbol_range_to_json(sym.range);
            json!({
                "name": sym.name,
                "detail": symbol_kind_label(sym.kind),
                "kind": lsp_symbol_kind(sym.kind),
                "range": range,
                "selectionRange": range,
            })
        })
        .collect();
    json!(symbols)
}

pub(crate) fn prepare_rename(state: &DocumentState, pos: Position) -> Value {
    let Some((word, range)) = word_and_range_at(state.text(), pos) else {
        return Value::Null;
    };
    if RenamePlan::build(state.text(), pos, "_valid_check").is_none() {
        return Value::Null;
    }
    json!({
        "range": range_to_json(range),
        "placeholder": word,
    })
}

pub(crate) fn rename(
    state: &DocumentState,
    uri: &str,
    pos: Position,
    new_name: &str,
) -> Result<Value, (i64, String)> {
    let Some(plan) = RenamePlan::build(state.text(), pos, new_name) else {
        return Err((
            -32602,
            format!("cannot rename symbol at cursor to `{new_name}`"),
        ));
    };
    let edits: Vec<Value> = plan
        .edits_for("")
        .into_iter()
        .map(|edit| {
            json!({
                "range": range_to_json(edit.range),
                "newText": edit.new_text,
            })
        })
        .collect();
    Ok(json!({
        "changes": {
            uri: edits,
        }
    }))
}

pub(crate) fn references(
    state: &DocumentState,
    uri: &str,
    pos: Position,
    include_declaration: bool,
) -> Value {
    let Some(target) = symbol_at(&state.last_symbols, pos) else {
        return json!([]);
    };
    let items: Vec<Value> = state
        .last_symbols
        .iter()
        .filter(|occ| {
            occ.name == target.name
                && occ.kind == target.kind
                && (include_declaration || !occ.declaration)
        })
        .map(|occ| {
            json!({
                "uri": uri,
                "range": symbol_range_to_json(occ.range),
            })
        })
        .collect();
    json!(items)
}

pub(crate) fn formatting(state: &DocumentState) -> Value {
    let text = state.text();
    let formatted = crate::lang::format_source(text);
    if formatted == text {
        return json!([]);
    }
    let (end_line, end_char) = document_end_position(text);
    json!([{
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": end_line, "character": end_char },
        },
        "newText": formatted,
    }])
}

fn document_end_position(text: &str) -> (usize, usize) {
    let mut line = 0usize;
    let mut last_line_start = 0usize;
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            line += 1;
            last_line_start = idx + 1;
        }
    }
    let last_line_utf16 = text[last_line_start..].encode_utf16().count();
    (line, last_line_utf16)
}

fn symbol_at(symbols: &[SymbolOccurrence], pos: Position) -> Option<&SymbolOccurrence> {
    let line = pos.line as u32;
    let ch = pos.character as u32;
    symbols.iter().find(|occ| {
        let r = occ.range;
        (line > r.start_line || (line == r.start_line && ch >= r.start_character))
            && (line < r.end_line || (line == r.end_line && ch <= r.end_character))
    })
}

fn word_and_range_at(source: &str, pos: Position) -> Option<(String, Range)> {
    let line = source.lines().nth(pos.line)?;
    let byte = utf16_col_to_byte(line, pos.character);
    let bytes = line.as_bytes();
    let mut start = byte;
    while start > 0 && is_ident_byte(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = byte;
    while end < bytes.len() && is_ident_byte(bytes[end]) {
        end += 1;
    }
    if start == end {
        return None;
    }
    let word = line[start..end].to_owned();
    let start_col = line[..start].encode_utf16().count();
    let end_col = line[..end].encode_utf16().count();
    Some((
        word,
        Range::new(
            Position::new(pos.line, start_col),
            Position::new(pos.line, end_col),
        ),
    ))
}

fn utf16_col_to_byte(line: &str, column: usize) -> usize {
    let mut units = 0usize;
    let mut byte = 0usize;
    for ch in line.chars() {
        if units + ch.len_utf16() > column {
            break;
        }
        units += ch.len_utf16();
        byte += ch.len_utf8();
    }
    byte
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn range_to_json(r: Range) -> Value {
    json!({
        "start": { "line": r.start.line, "character": r.start.character },
        "end": { "line": r.end.line, "character": r.end.character },
    })
}

fn symbol_range_to_json(r: SymbolRange) -> Value {
    json!({
        "start": { "line": r.start_line, "character": r.start_character },
        "end": { "line": r.end_line, "character": r.end_character },
    })
}

fn symbol_to_completion_kind(kind: SymbolKind) -> CompletionKind {
    match kind {
        SymbolKind::App | SymbolKind::Component => CompletionKind::Component,
        SymbolKind::State | SymbolKind::Binding => CompletionKind::Variable,
        SymbolKind::Constant => CompletionKind::Constant,
        SymbolKind::Action | SymbolKind::Function => CompletionKind::Function,
        SymbolKind::Record | SymbolKind::Enum => CompletionKind::Type,
    }
}

fn lsp_completion_kind(kind: CompletionKind) -> u32 {
    match kind {
        CompletionKind::Keyword => 14,  // Keyword
        CompletionKind::Type => 7,      // Class
        CompletionKind::Widget => 22,   // Struct
        CompletionKind::Modifier => 10, // Property
        CompletionKind::Field => 5,     // Field
        CompletionKind::Variable => 6,  // Variable
        CompletionKind::Constant => 21, // Constant
        CompletionKind::Function => 3,  // Function
        CompletionKind::Component => 9, // Module
    }
}

fn completion_detail(kind: CompletionKind) -> &'static str {
    match kind {
        CompletionKind::Keyword => "keyword",
        CompletionKind::Type => "type",
        CompletionKind::Widget => "widget",
        CompletionKind::Modifier => "modifier",
        CompletionKind::Field => "field",
        CompletionKind::Variable => "state / binding",
        CompletionKind::Constant => "constant",
        CompletionKind::Function => "action / function",
        CompletionKind::Component => "component",
    }
}

fn lsp_symbol_kind(kind: SymbolKind) -> u32 {
    match kind {
        SymbolKind::App => 2,                            // Module
        SymbolKind::Component => 5,                      // Class
        SymbolKind::State | SymbolKind::Binding => 13,   // Variable
        SymbolKind::Constant => 14,                      // Constant
        SymbolKind::Action | SymbolKind::Function => 12, // Function
        SymbolKind::Record => 23,                        // Struct
        SymbolKind::Enum => 10,                          // Enum
    }
}

fn symbol_kind_label(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::App => "app",
        SymbolKind::Component => "component",
        SymbolKind::State => "state",
        SymbolKind::Binding => "bind",
        SymbolKind::Constant => "const",
        SymbolKind::Action => "action",
        SymbolKind::Function => "fn",
        SymbolKind::Record => "record",
        SymbolKind::Enum => "enum",
    }
}

fn builtin_hover_doc(word: &str) -> Option<&'static str> {
    match word {
        "VStack" => Some("**VStack** — Vertical flex container (`spacing`, `padding`, `align`)"),
        "HStack" => Some("**HStack** — Horizontal flex container (`spacing`, `padding`, `align`)"),
        "Button" => Some("**Button** — Interactive button (`label`, `action`, `variant`, `icon`)"),
        "Select" => Some("**Select** — Dropdown selector bound to state (`binding`, `options`)"),
        "Checkbox" => Some("**Checkbox** — Boolean toggle control (`label`, `binding`)"),
        "ProgressBar" => Some("**ProgressBar** — Determinate progress indicator (`value`, `max`)"),
        "TextField" => Some("**TextField** — Single-line text input (`binding`, `placeholder`)"),
        "TextArea" => Some("**TextArea** — Multi-line text editor (`binding`, `placeholder`)"),
        "Icon" => Some("**Icon** — Built-in vector icon (`name`, `size`, `color`)"),
        "Text" => Some("**Text** — Styled text leaf (`content`, `size`, `color`, `weight`)"),
        "Title" => Some("**Title** — Heading text leaf"),
        "Caption" => Some("**Caption** — Secondary small text leaf"),
        "Card" => Some("**Card** — Elevated surface container"),
        "ScrollView" => Some("**ScrollView** — Vertical scrollable container"),
        "ForEach" => Some("**ForEach** — Declarative list iteration (`items`, `key`)"),
        "If" => Some("**If** — Conditional UI branch"),
        "state" => {
            Some("**state** — Reactive local state declaration (`state name: Type = value;`)")
        }
        "action" => Some("**action** — Host or local event handler (`action name(...) { ... }`)"),
        "component" => Some("**component** — Reusable declarative UI component"),
        "theme" => Some("**theme** — Theme token override block (`light` / `dark` / `system`)"),
        _ => None,
    }
}
