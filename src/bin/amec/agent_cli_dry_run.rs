//! REQ-494: `amec check --dry-run --scenario` implementation.

use super::agent_cli_targets::collect_targets;
use super::*;

fn actions_in_source(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("action ") {
            let name = rest
                .trim_start_matches("undoable ")
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("");
            if !name.is_empty() && !names.iter().any(|item| item == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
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
    let mut actions = runtime.declared_action_names();
    for name in actions_in_source(source) {
        if !actions.iter().any(|item| item == &name) {
            actions.push(name);
        }
    }
    let mut results = Vec::new();
    let mut ok = true;
    for step in &steps {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        let label = step.get("label").and_then(Value::as_str).unwrap_or("");
        let (resolved, reason) = match op {
            "click" | "type" => {
                let need_typable = op == "type";
                match targets.iter().find(|target| {
                    target["label"].as_str() == Some(label)
                        && (if need_typable {
                            target["typable"].as_bool() == Some(true)
                        } else {
                            target["clickable"].as_bool() == Some(true)
                        })
                }) {
                    Some(_) => (true, "target resolved".to_owned()),
                    None => (false, format!("no {op} target labelled `{label}` found")),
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
            other => (false, format!("unknown scenario op `{other}`")),
        };
        if !resolved {
            ok = false;
        }
        results.push(json!({
            "op": op,
            "label": label,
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
