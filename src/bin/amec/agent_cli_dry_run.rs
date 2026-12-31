//! REQ-494: `amec check --dry-run --scenario` implementation.

use super::agent_cli_targets::collect_targets;
use super::*;

fn is_at_target(raw: &str) -> bool {
    raw.strip_prefix("at:").is_some_and(|point| {
        point.split_once(',').is_some_and(|(x, y)| {
            x.trim().parse::<f64>().is_ok() && y.trim().parse::<f64>().is_ok()
        })
    })
}

fn evaluate_dry_run_steps(
    steps: &[Value],
    targets: &[Value],
    actions: &[String],
) -> Result<(bool, Vec<Value>), String> {
    let mut results = Vec::new();
    let mut ok = true;
    for step in steps {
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
                let has_coordinates = step.get("x").and_then(Value::as_f64).is_some()
                    && step.get("y").and_then(Value::as_f64).is_some();
                if op == "click" && has_coordinates {
                    (true, "coordinate click".to_owned())
                } else if target.is_empty() {
                    (false, format!("{op} requires target/label or x/y"))
                } else if op == "click" && is_at_target(target) {
                    (true, "coordinate target resolved".to_owned())
                } else if let Some(selector) = crate::target_selector::parse_selector(target)
                    .map_err(|error| format!("{error}"))?
                {
                    let matched = targets
                        .iter()
                        .filter(|candidate| {
                            selector.matches_target(candidate)
                                && (op != "type"
                                    || candidate["typable"].as_bool() == Some(true))
                                && (op != "click"
                                    || candidate["clickable"].as_bool() == Some(true))
                        })
                        .count();
                    match matched {
                        0 => (false, format!("no {op} target matched selector `{target}`")),
                        1 => (true, "target selector resolved".to_owned()),
                        count => (
                            false,
                            format!(
                                "selector `{target}` is ambiguous: matched {count} {op} targets"
                            ),
                        ),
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
                let name = step
                    .get("name")
                    .or_else(|| step.get("action"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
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
            | "assert_focusable"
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
    Ok((ok, results))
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
    let (ok, results) = evaluate_dry_run_steps(&steps, &targets, &actions)?;
    print_json(&json!({
        "status": if ok { "ok" } else { "error" },
        "dry_run": true,
        "scenario": scenario,
        "steps": results,
        "target_count": targets.len(),
    }));
    if ok { Ok(()) } else { Err(String::new()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> Vec<Value> {
        vec![
            json!({"id": "0/0", "role": "Button", "label": "Save", "clickable": true, "typable": false}),
            json!({"id": "0/1", "role": "Button", "label": "Cancel", "clickable": true, "typable": false}),
            json!({"id": "0/2", "role": "TextField", "label": "Email", "clickable": true, "typable": true}),
        ]
    }

    #[test]
    fn role_selector_match_is_case_insensitive() {
        let (ok, results) = evaluate_dry_run_steps(
            &[json!({"op": "click", "target": "role=button name=Save"})],
            &targets(),
            &[],
        )
        .unwrap();
        assert!(ok, "{results:?}");
    }

    #[test]
    fn ambiguous_selector_fails_dry_run() {
        let (ok, results) = evaluate_dry_run_steps(
            &[json!({"op": "click", "target": "role=button"})],
            &targets(),
            &[],
        )
        .unwrap();
        assert!(!ok);
        assert_eq!(results[0]["resolved"], false);
        assert!(
            results[0]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("ambiguous"),
            "{results:?}"
        );
    }

    #[test]
    fn coordinate_click_and_at_target_and_action_alias_and_assert_focusable() {
        let (ok, results) = evaluate_dry_run_steps(
            &[
                json!({"op": "click", "x": 10.0, "y": 20.0}),
                json!({"op": "click", "target": "at:10,20"}),
                json!({"op": "action", "action": "save"}),
                json!({"op": "assert_focusable", "target": "Save"}),
            ],
            &targets(),
            &["save".to_owned()],
        )
        .unwrap();
        assert!(ok, "{results:?}");
    }
}
