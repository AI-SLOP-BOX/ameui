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
