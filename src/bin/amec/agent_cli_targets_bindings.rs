use super::{BOUND_WIDGETS, action_id};
use ame_ui::view::{ViewKind, ViewNode};

#[derive(Debug, Clone)]
pub(super) struct SourceBindingCall {
    widget: &'static str,
    binding: Option<String>,
    label: Option<String>,
    action: Option<String>,
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_binding_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn unquote_string_literal(arg: &str) -> Option<String> {
    let trimmed = arg.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        Some(trimmed[1..trimmed.len() - 1].to_owned())
    } else {
        None
    }
}

fn split_top_level_args(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = args.as_bytes();
    let mut i = 0usize;
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b',' if paren == 0 && bracket == 0 && brace == 0 => {
                out.push(args[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = args[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn find_matching_paren(source: &str, open_idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = open_idx + 1;
    let mut depth = 1usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) fn parse_source_binding_calls(source: &str) -> Vec<SourceBindingCall> {
    let mut calls = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        let prev_is_ident = i > 0 && is_ident_char(bytes[i - 1]);
        if !prev_is_ident
            && let Some(&widget) = BOUND_WIDGETS.iter().find(|w| source[i..].starts_with(**w))
        {
            let after_name = i + widget.len();
            let mut j = after_name;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes.get(j) == Some(&b'(')
                && let Some(close_idx) = find_matching_paren(source, j)
            {
                let args_str = &source[j + 1..close_idx];
                let args = split_top_level_args(args_str);
                let mut binding = None;
                let mut label = None;
                let mut action = None;
                let first = args.first().copied().unwrap_or("");
                if is_binding_ident(first) {
                    binding = Some(first.to_owned());
                } else {
                    if let Some(s) = unquote_string_literal(first) {
                        label = Some(s);
                    }
                    if let Some(second) = args.get(1).copied()
                        && is_binding_ident(second)
                    {
                        binding = Some(second.to_owned());
                    }
                }
                for arg in &args {
                    if let Some((k, v)) = arg.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        if matches!(key, "action" | "change" | "submit") && is_binding_ident(val) {
                            action.get_or_insert_with(|| val.to_owned());
                        } else if matches!(key, "label" | "placeholder")
                            && label.is_none()
                            && let Some(s) = unquote_string_literal(val)
                        {
                            label = Some(s);
                        }
                    } else if label.is_none()
                        && let Some(s) = unquote_string_literal(arg)
                    {
                        label = Some(s);
                    }
                }
                calls.push(SourceBindingCall {
                    widget,
                    binding,
                    label,
                    action,
                });
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    calls
}

fn widget_family_for_kind(kind: &ViewKind) -> &'static [&'static str] {
    match kind {
        ViewKind::TextField { .. } => &["TextField", "DragValue", "UnitPicker"],
        ViewKind::TextArea { .. } => &["TextArea"],
        ViewKind::Slider { .. } => &["Slider", "ValueSlider"],
        ViewKind::Stepper { .. } => &["Stepper"],
        ViewKind::Select { .. } => &["Select"],
        ViewKind::ColorPicker { .. } => &["ColorPicker"],
        ViewKind::DatePicker { .. } => &["DatePicker"],
        ViewKind::Checkbox { .. } => &["Checkbox"],
        ViewKind::Switch { .. } => &["Switch"],
        _ => &[],
    }
}

pub(super) fn resolve_node_binding(
    node: &ViewNode,
    label: &str,
    calls: &[SourceBindingCall],
    used: &mut [bool],
) -> Option<String> {
    let family = widget_family_for_kind(&node.kind);
    if family.is_empty() {
        return None;
    }
    let node_action = action_id(&node.kind);
    let candidate_idx = if let Some(aid) = node_action.as_deref() {
        calls
            .iter()
            .enumerate()
            .find(|(idx, call)| {
                !used[*idx]
                    && family.contains(&call.widget)
                    && call.action.as_deref() == Some(aid)
                    && (label.is_empty() || call.label.as_deref() == Some(label))
            })
            .or_else(|| {
                calls.iter().enumerate().find(|(idx, call)| {
                    !used[*idx]
                        && family.contains(&call.widget)
                        && call.action.as_deref() == Some(aid)
                })
            })
            .map(|(idx, _)| idx)
    } else {
        None
    }
    .or_else(|| {
        if !label.is_empty() {
            calls
                .iter()
                .enumerate()
                .find(|(idx, call)| {
                    !used[*idx]
                        && family.contains(&call.widget)
                        && call.label.as_deref() == Some(label)
                })
                .map(|(idx, _)| idx)
        } else {
            None
        }
    })
    .or_else(|| {
        if label.is_empty() && node_action.is_none() {
            calls
                .iter()
                .enumerate()
                .find(|(idx, call)| !used[*idx] && family.contains(&call.widget))
                .map(|(idx, _)| idx)
        } else {
            None
        }
    });

    if let Some(idx) = candidate_idx {
        used[idx] = true;
        calls[idx].binding.clone()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_ident_and_unquote_helpers() {
        assert!(is_ident_char(b'a'));
        assert!(is_ident_char(b'_'));
        assert!(is_ident_char(b'9'));
        assert!(!is_ident_char(b'.'));

        assert!(is_binding_ident("state.name"));
        assert!(is_binding_ident("_value_2"));
        assert!(!is_binding_ident(""));
        assert!(!is_binding_ident("1abc"));
        assert!(!is_binding_ident("a-b"));

        assert_eq!(
            unquote_string_literal(" \"hello\" "),
            Some("hello".to_owned())
        );
        assert_eq!(unquote_string_literal("\"\""), Some(String::new()));
        assert_eq!(unquote_string_literal("plain"), None);
    }

    #[test]
    fn split_top_level_args_respects_nesting_and_quotes() {
        let args = split_top_level_args(
            r#"state.query, placeholder: "a, \"b\"", fn(1, 2), [3, 4], { x: 5, y: 6 }"#,
        );
        assert_eq!(
            args,
            vec![
                "state.query",
                r#"placeholder: "a, \"b\"""#,
                "fn(1, 2)",
                "[3, 4]",
                "{ x: 5, y: 6 }",
            ]
        );
        assert!(split_top_level_args("   ").is_empty());
    }

    #[test]
    fn find_matching_paren_skips_strings_and_comments() {
        let src = r#"TextField(a, ")" /* ) */, // )
b)"#;
        let open = src.find('(').unwrap();
        let close = find_matching_paren(src, open).unwrap();
        assert_eq!(close, src.len() - 1);
        assert_eq!(find_matching_paren("(unclosed", 0), None);
    }

    #[test]
    fn parse_source_binding_calls_extracts_bindings_labels_and_actions() {
        let src = r#"
            // TextField(ignored_comment)
            /* Slider(ignored_block) */
            let s = "TextField(ignored_string)";
            MyTextField(ignored_prefix)
            TextField(search_query, placeholder: "Search...", action: on_search)
            Checkbox("Enabled", is_enabled, action: toggle_enabled)
        "#;
        let calls = parse_source_binding_calls(src);
        assert_eq!(calls.len(), 2);

        assert_eq!(calls[0].widget, "TextField");
        assert_eq!(calls[0].binding.as_deref(), Some("search_query"));
        assert_eq!(calls[0].label.as_deref(), Some("Search..."));
        assert_eq!(calls[0].action.as_deref(), Some("on_search"));

        assert_eq!(calls[1].widget, "Checkbox");
        assert_eq!(calls[1].binding.as_deref(), Some("is_enabled"));
        assert_eq!(calls[1].label.as_deref(), Some("Enabled"));
        assert_eq!(calls[1].action.as_deref(), Some("toggle_enabled"));
    }
}
