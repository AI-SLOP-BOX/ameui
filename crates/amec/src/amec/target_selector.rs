#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SelectorClause {
    Id(String),
    Role(String),
    Name(String),
    Action(String),
    Binding(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TargetSelector {
    pub(crate) clauses: Vec<SelectorClause>,
}

const SELECTOR_PREFIXES: &[&str] = &["id=", "role=", "name=", "label=", "action=", "binding="];

fn starts_with_selector_key(input: &str) -> Option<&'static str> {
    SELECTOR_PREFIXES
        .iter()
        .copied()
        .find(|prefix| input.starts_with(prefix))
}

fn find_next_clause_start(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b.is_ascii_whitespace() {
            let rest = input[idx..].trim_start();
            if starts_with_selector_key(rest).is_some() {
                return Some(idx);
            }
        }
    }
    None
}

fn parse_quoted_value(input: &str) -> Result<(String, &str), String> {
    let mut chars = input.char_indices();
    let Some((_, quote)) = chars.next() else {
        return Err("expected quoted selector value".into());
    };
    let mut out = String::new();
    let mut escaped = false;
    for (idx, ch) in chars {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == quote {
            return Ok((out, &input[idx + ch.len_utf8()..]));
        } else {
            out.push(ch);
        }
    }
    Err("unterminated quote in target selector".into())
}

pub(crate) fn parse_selector(raw: &str) -> Result<Option<TargetSelector>, String> {
    let mut rest = raw.trim_start();
    if starts_with_selector_key(rest).is_none() {
        return Ok(None);
    }
    let mut clauses = Vec::new();
    while !rest.is_empty() {
        let Some(prefix) = starts_with_selector_key(rest) else {
            return Err(format!("unexpected trailing selector token `{rest}`"));
        };
        let key = &prefix[..prefix.len() - 1];
        rest = &rest[prefix.len()..];
        let (value, next_rest) = if rest.starts_with('"') || rest.starts_with('\'') {
            let (val, after_quote) = parse_quoted_value(rest)?;
            let after_ws = after_quote.trim_start();
            if !after_ws.is_empty() && starts_with_selector_key(after_ws).is_none() {
                return Err(format!(
                    "unexpected token `{after_ws}` after `{key}` selector value"
                ));
            }
            (val, after_ws)
        } else if let Some(boundary) = find_next_clause_start(rest) {
            let val = rest[..boundary].trim_end().to_owned();
            let after_ws = rest[boundary..].trim_start();
            (val, after_ws)
        } else {
            (rest.trim_end().to_owned(), "")
        };
        if value.is_empty() {
            return Err(format!("selector key `{key}` cannot have an empty value"));
        }
        let clause = match key {
            "id" => SelectorClause::Id(value),
            "role" => SelectorClause::Role(value),
            "name" | "label" => SelectorClause::Name(value),
            "action" => SelectorClause::Action(value),
            "binding" => SelectorClause::Binding(value),
            _ => unreachable!(),
        };
        clauses.push(clause);
        rest = next_rest;
    }
    Ok(Some(TargetSelector { clauses }))
}

pub(crate) fn split_target_and_value(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim_start();
    if starts_with_selector_key(trimmed).is_some() {
        let mut cursor = raw.len() - trimmed.len();
        while cursor < raw.len() {
            let slice = &raw[cursor..];
            let Some(prefix) = starts_with_selector_key(slice) else {
                break;
            };
            cursor += prefix.len();
            let after_eq = &raw[cursor..];
            if let Some(quote) = after_eq.chars().next().filter(|&c| c == '"' || c == '\'') {
                let mut escaped = false;
                let mut closed_at = None;
                for (idx, ch) in after_eq[quote.len_utf8()..].char_indices() {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == quote {
                        closed_at = Some(quote.len_utf8() + idx + ch.len_utf8());
                        break;
                    }
                }
                let end = closed_at?;
                cursor += end;
                let after_quote = &raw[cursor..];
                let ws_len = after_quote.len() - after_quote.trim_start().len();
                cursor += ws_len;
                if raw[cursor..].starts_with('=') {
                    return Some((raw[..cursor].trim(), &raw[cursor + 1..]));
                }
                if starts_with_selector_key(&raw[cursor..]).is_some() {
                    continue;
                }
                break;
            } else {
                let bytes = after_eq.as_bytes();
                let mut i = 0;
                let mut advanced_clause = false;
                while i < bytes.len() {
                    if bytes[i].is_ascii_whitespace() {
                        let rest = after_eq[i..].trim_start();
                        if starts_with_selector_key(rest).is_some() {
                            cursor += after_eq.len() - rest.len();
                            advanced_clause = true;
                            break;
                        }
                    } else if bytes[i] == b'=' {
                        let sep = cursor + i;
                        return Some((raw[..sep].trim(), &raw[sep + 1..]));
                    }
                    i += 1;
                }
                if !advanced_clause {
                    break;
                }
            }
        }
    }
    raw.split_once('=')
}

impl TargetSelector {
    pub(crate) fn matches_target(&self, target: &serde_json::Value) -> bool {
        self.clauses.iter().all(|clause| match clause {
            SelectorClause::Id(expected) => target["id"].as_str() == Some(expected.as_str()),
            SelectorClause::Role(expected) => target["role"]
                .as_str()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(expected)),
            SelectorClause::Name(expected) => target["label"].as_str() == Some(expected.as_str()),
            SelectorClause::Action(expected) => {
                target["action"].as_str() == Some(expected.as_str())
            }
            SelectorClause::Binding(expected) => {
                target["binding"].as_str() == Some(expected.as_str())
            }
        })
    }
}

pub(crate) fn resolve_selector(
    raw: &str,
    selector: &TargetSelector,
    targets: &[(ame_ui::view::ViewId, serde_json::Value)],
) -> Result<ame_ui::view::ViewId, String> {
    let matches: Vec<(ame_ui::view::ViewId, &serde_json::Value)> = targets
        .iter()
        .filter(|(_, target)| selector.matches_target(target))
        .map(|(id, target)| (*id, target))
        .collect();
    match matches.len() {
        0 => Err(format!("no target matched selector `{raw}`")),
        1 => Ok(matches[0].0),
        count => {
            let summary = matches
                .iter()
                .take(5)
                .map(|(_, target)| {
                    let id = target["id"].as_str().unwrap_or("");
                    let role = target["role"].as_str().unwrap_or("");
                    let label = target["label"].as_str().unwrap_or("");
                    format!("id={id} role={role} label={label:?}")
                })
                .collect::<Vec<_>>()
                .join("; ");
            Err(format!(
                "selector `{raw}` is ambiguous: matched {count} targets ({summary})"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unquoted_and_quoted_selectors() {
        assert_eq!(parse_selector("Save").unwrap(), None);
        assert_eq!(
            parse_selector("action=save_right").unwrap(),
            Some(TargetSelector {
                clauses: vec![SelectorClause::Action("save_right".into())]
            })
        );
        assert_eq!(
            parse_selector("role=button name=Save right").unwrap(),
            Some(TargetSelector {
                clauses: vec![
                    SelectorClause::Role("button".into()),
                    SelectorClause::Name("Save right".into()),
                ]
            })
        );
        assert_eq!(
            parse_selector(r#"role=button name="Save right" id=0/1/0"#).unwrap(),
            Some(TargetSelector {
                clauses: vec![
                    SelectorClause::Role("button".into()),
                    SelectorClause::Name("Save right".into()),
                    SelectorClause::Id("0/1/0".into()),
                ]
            })
        );
    }

    #[test]
    fn splits_selector_and_text_for_type_and_keypress() {
        assert_eq!(
            split_target_and_value("binding=email=hello@example.com"),
            Some(("binding=email", "hello@example.com"))
        );
        assert_eq!(
            split_target_and_value("role=textfield name=Email address=a=b"),
            Some(("role=textfield name=Email address", "a=b"))
        );
        assert_eq!(
            split_target_and_value(r#"name="Email=1"=hello"#),
            Some((r#"name="Email=1""#, "hello"))
        );
        assert_eq!(
            split_target_and_value("Email=hello@example.com"),
            Some(("Email", "hello@example.com"))
        );
        assert_eq!(
            split_target_and_value("name=hello"),
            Some(("name", "hello"))
        );
    }
}
