//! REQ-494: `amec check --dry-run --scenario` implementation.

use super::agent_cli_targets::collect_targets;
use super::*;

fn selector_matches(selector: &crate::target_selector::TargetSelector, target: &Value) -> bool {
    use crate::target_selector::SelectorClause;
    selector.clauses.iter().all(|clause| {
        let (field, expected) = match clause {
            SelectorClause::Id(value) => ("id", value),
            SelectorClause::Role(value) => ("role", value),
            SelectorClause::Name(value) => ("label", value),
            SelectorClause::Action(value) => ("action", value),
            SelectorClause::Binding(value) => ("binding", value),
        };
        target[field].as_str() == Some(expected.as_str())
    })
}

pub(crate) fn dry_run_command(
    source: &str,
    runtime: &ame_ui::lang::AmeRuntime,
    scenario: Option<&str>,
) -> Result<(), String> {
    let Some(scenario) = scenario else {
        return Err("--dry-run requires --scenario SCENARIO.json".to_owned());
    };
    let text = std::fs::read_to_string(scenario).map_err(|error| format!("{scenario}: {error}"))?;
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{scenario}: invalid scenario JSON: {error}"))?;
    let steps: Vec<Value> = match &parsed {
        Value::Array(items) => items.clone(),
        Value::Object(object) => object
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| format!("{scenario}: scenario object must have a `steps` array"))?,
        other => {
            return Err(format!(
                "{scenario}: scenario must be an array or object, got {other}"
            ));
        }
    };
    let tree = runtime.view_tree().map_err(|error| error.to_string())?;
    let targets = collect_targets(&tree, 1.0, source);
    let actions = runtime.declared_action_names();
    let mut results = Vec::new();
    let mut ok = true;
    for step in &steps {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let target = step
            .get("target")
            .or_else(|| step.get("selector"))
            .or_else(|| step.get("label"))
            .or_else(|| step.get("field"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let (resolved, reason) = match op {
            "click" | "type" => {
                if target.is_empty() {
                    (false, format!("{op} requires target/label"))
                } else if let Some(selector) = crate::target_selector::parse_selector(target)
                    .map_err(|error| format!("{error}"))?
                {
                    let matched = targets.iter().any(|candidate| {
                        selector_matches(&selector, candidate)
                            && (op != "type" || candidate["typable"].as_bool() == Some(true))
                            && (op != "click" || candidate["clickable"].as_bool() == Some(true))
                    });
                    if matched {
                        (true, "target selector resolved".to_owned())
                    } else {
                        (false, format!("no {op} target matched selector `{target}`"))
                    }
                } else {
                    let need_typable = op == "type";
                    match targets.iter().find(|candidate| {
                        candidate["label"].as_str() == Some(target)
                            && (if need_typable {
                                candidate["typable"].as_bool() == Some(true)
                            } else {
                                candidate["clickable"].as_bool() == Some(true)
                            })
                    }) {
                        Some(_) => (true, "target resolved".to_owned()),
                        None => (false, format!("no {op} target labelled `{target}` found")),
                    }
                }
            }
            "action" => {
                let name = step.get("name").and_then(Value::as_str).unwrap_or("");
                if actions.iter().any(|item| item == name) {
                    (true, "action declared".to_owned())
                } else {
                    (false, format!("action `{name}` is not declared"))
                }
            }
            "key"
            | "key_press"
            | "scroll"
            | "drag"
            | "tab"
            | "pointer"
            | "wait"
            | "wait_for"
            | "assert_text"
            | "assert_state"
            | "assert_target"
            | "assert_enabled"
            | "assert_visible"
            | "assert_focused"
            | "probe_focus_order"
            | "probe_motion"
            | "probe_microinteractions"
            | "screenshot"
            | "snapshot" => (true, "supported scenario op".to_owned()),
            other => (false, format!("unknown scenario op `{other}`")),
        };
        if !resolved {
            ok = false;
        }
        results.push(json!({
            "op": op,
            "label": target,
            "resolved": resolved,
            "reason": reason,
        }));
    }
    print_json(&json!({
        "status": if ok { "ok" } else { "error" },
        "dry_run": true,
        "scenario": scenario,
        "steps": results,
        "target_count": targets.len(),
    }));
    if ok { Ok(()) } else { Err(String::new()) }
}
