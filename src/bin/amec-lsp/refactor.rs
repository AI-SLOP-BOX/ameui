use super::Document;
use ame_ui::lang::{SymbolKind, SymbolOccurrence, compile};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(super) type RefactorTarget = (String, SymbolOccurrence, Vec<SymbolOccurrence>);

/// Refactoring is intentionally limited to unambiguous component symbols in
/// the current document. The compiler records component occurrences, while
/// local state/record fields still lack resolved symbol identities; guessing
/// those by spelling could rewrite unrelated scopes.
pub(super) fn refactor_target(
    params: &Value,
    documents: &HashMap<String, Document>,
) -> Option<RefactorTarget> {
    let uri = params.get("textDocument")?.get("uri")?.as_str()?.to_owned();
    let position = params.get("position")?;
    let line = position.get("line")?.as_u64()? as u32;
    let character = position.get("character")?.as_u64()? as u32;
    let source = &documents.get(&uri)?.text;
    let runtime = compile(uri.clone(), source).ok()?;
    let symbol = runtime
        .symbols()
        .iter()
        .find(|symbol| {
            symbol.kind == SymbolKind::Component
                && symbol.range.start_line == line
                && symbol.range.start_character <= character
                && character < symbol.range.end_character
        })?
        .clone();
    let occurrences = runtime
        .symbols()
        .iter()
        .filter(|occurrence| {
            occurrence.kind == SymbolKind::Component && occurrence.name == symbol.name
        })
        .cloned()
        .collect::<Vec<_>>();
    if occurrences
        .iter()
        .filter(|occurrence| occurrence.declaration)
        .count()
        != 1
    {
        return None;
    }
    Some((uri, symbol, occurrences))
}

pub(super) fn lsp_range(range: ame_ui::lang::SymbolRange) -> Value {
    json!({
        "start": { "line": range.start_line, "character": range.start_character },
        "end": { "line": range.end_line, "character": range.end_character },
    })
}

pub(super) fn valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn utf16_position_to_byte(source: &str, line: u32, character: u32) -> Option<usize> {
    let mut line_start = 0usize;
    for (index, line_text) in source.split_inclusive('\n').enumerate() {
        if index == line as usize {
            let content = line_text.strip_suffix('\n').unwrap_or(line_text);
            let mut units = 0u32;
            for (byte, ch) in content.char_indices() {
                if units == character {
                    return Some(line_start + byte);
                }
                units = units.checked_add(ch.len_utf16() as u32)?;
                if units > character {
                    return None;
                }
            }
            return (units == character).then_some(line_start + content.len());
        }
        line_start = line_start.checked_add(line_text.len())?;
    }
    (line as usize == source.split_inclusive('\n').count() && character == 0)
        .then_some(source.len())
}

pub(super) fn replace_occurrences(
    source: &str,
    occurrences: &[SymbolOccurrence],
    new_name: &str,
) -> Option<String> {
    let mut edits = occurrences
        .iter()
        .map(|occurrence| {
            Some((
                utf16_position_to_byte(
                    source,
                    occurrence.range.start_line,
                    occurrence.range.start_character,
                )?,
                utf16_position_to_byte(
                    source,
                    occurrence.range.end_line,
                    occurrence.range.end_character,
                )?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    edits.sort_unstable_by_key(|edit| std::cmp::Reverse(edit.0));
    let mut updated = source.to_owned();
    for (start, end) in edits {
        if start > end
            || end > updated.len()
            || !updated.is_char_boundary(start)
            || !updated.is_char_boundary(end)
        {
            return None;
        }
        updated.replace_range(start..end, new_name);
    }
    Some(updated)
}
