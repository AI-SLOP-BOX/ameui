use ame_ui::lang::Diagnostic;
use serde_json::{Value, json};

use super::agent_cli_catalog::{ACCESSIBILITY_KEYS, MODIFIERS, THEME_KEYS, WIDGET_NAMES};

/// Turn a compiler diagnostic into a stable machine code + hint + candidates.
/// The candidate lists double as `valid_options` for an agent that needs to
/// repair the source in one shot.
fn classify(message: &str, source: &str) -> (&'static str, String, Vec<String>) {
    let lower = |s: &[&str]| s.iter().map(|item| (*item).to_owned()).collect::<Vec<_>>();
    let suggested = |candidates: &[&str], prefix: &str| -> String {
        match closest(message, candidates) {
            Some(name) => format!("hint: {prefix} `did you mean {name}?`"),
            None => format!(
                "hint: check the spelling and declared names; valid options: {}",
                candidates.join(", ")
            ),
        }
    };
    if message.starts_with("unknown widget") {
        return (
            "unknown_widget",
            suggested(WIDGET_NAMES, "did you mean"),
            lower(WIDGET_NAMES),
        );
    }
    if message.contains("unknown modifier") {
        return (
            "unknown_modifier",
            suggested(MODIFIERS, "did you mean `.X(...)`; "),
            lower(MODIFIERS),
        );
    }
    if message.starts_with("unknown theme token") {
        return (
            "unknown_theme_token",
            suggested(THEME_KEYS, "did you mean"),
            lower(THEME_KEYS),
        );
    }
    if message.starts_with("unknown accessibility option") {
        return (
            "unknown_accessibility_option",
            suggested(ACCESSIBILITY_KEYS, "did you mean"),
            lower(ACCESSIBILITY_KEYS),
        );
    }
    if message.starts_with("unknown theme mode") {
        return (
            "unknown_theme_mode",
            "hint: mode must be `light` or `dark`".to_owned(),
            lower(&["light", "dark"]),
        );
    }
    if message.starts_with("unknown theme density") {
        return (
            "unknown_theme_density",
            "hint: density must be compact, standard, or comfortable".to_owned(),
            lower(&["compact", "standard", "comfortable"]),
        );
    }
    let declared = declarations_in_source(source);
    let declared_refs = declared.iter().map(String::as_str).collect::<Vec<_>>();
    if message.starts_with("unknown state") || message.starts_with("unknown binding") {
        return (
            "unknown_binding",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown action") {
        return (
            "unknown_action",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown component") {
        return (
            "unknown_component",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown record type") || message.starts_with("unknown type") {
        return (
            "unknown_type",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    (
        "compile_error",
        "hint: the location points to the token where parsing or type checking stopped".to_owned(),
        Vec::new(),
    )
}

fn closest(message: &str, candidates: &[&str]) -> Option<String> {
    let unknown = message.split('`').nth(1)?.trim_start_matches('.');
    candidates
        .iter()
        .map(|candidate| (edit_distance(unknown, candidate), *candidate))
        .filter(|(distance, _)| *distance >= 1 && *distance <= 3)
        .min_by_key(|entry| entry.0)
        .map(|entry| entry.1.to_owned())
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut next = vec![i + 1; right.len() + 1];
        for (j, b) in right.iter().enumerate() {
            next[j + 1] = (row[j + 1] + 1)
                .min(next[j] + 1)
                .min(row[j] + usize::from(a != *b));
        }
        row = next;
    }
    row[right.len()]
}

fn declarations_in_source(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.is_empty() || found.iter().any(|item| item == word) {
            continue;
        }
        found.push((*word).to_owned());
    }
    found
}

pub(super) fn diagnostic_json(diagnostic: &Diagnostic, source: &str) -> Value {
    let (code, hint, valid_options) = classify(&diagnostic.message, source);
    let mut entry = json!({
        "source": diagnostic.source,
        "line": diagnostic.line,
        "column": diagnostic.column,
        "code": code,
        "message": diagnostic.message,
        "hint": hint,
        "valid_options": valid_options,
    });
    if !diagnostic.related.is_empty() {
        entry["related"] = Value::Array(
            diagnostic
                .related
                .iter()
                .map(|item| diagnostic_json(item, source))
                .collect(),
        );
    }
    entry
}
