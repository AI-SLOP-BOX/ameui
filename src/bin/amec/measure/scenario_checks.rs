use super::*;

fn check_state_condition(
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    name: &str,
    expected: &Value,
) -> Result<(), String> {
    let actual = harness
        .state_json(name)
        .ok_or_else(|| format!("state `{name}` not found"))?;
    if &actual == expected {
        Ok(())
    } else {
        Err(format!("state `{name}` expected {expected}, got {actual}"))
    }
}

fn check_text_condition(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    target: Option<&str>,
    expected: &str,
    match_mode: TextMatchMode,
) -> Result<(), String> {
    if let Some(target_raw) = target {
        if let Some(selector) = crate::target_selector::parse_selector(target_raw)? {
            let targets = crate::agent_cli::collect_targets_with_view_ids(
                harness.tree(),
                harness.scale_factor(),
                source,
                true,
                |id| harness.layout_bounds(id),
                |id| Some(harness.is_focusable(id)),
            );
            let id = crate::target_selector::resolve_selector(target_raw, &selector, &targets)?;
            let matched = targets
                .into_iter()
                .find(|(vid, _)| *vid == id)
                .map(|(_, v)| v)
                .unwrap_or(Value::Null);
            let label = matched["label"].as_str().unwrap_or("");
            let value_str = matched["current_value"].as_str().unwrap_or("");
            let ok = match match_mode {
                TextMatchMode::Exact => label == expected || value_str == expected,
                TextMatchMode::Contains => label.contains(expected) || value_str.contains(expected),
            };
            if ok {
                return Ok(());
            }
            return Err(format!(
                "target `{target_raw}` text did not match `{expected}` (label={label:?})"
            ));
        }
        let report = harness.measurement_report().map_err(|e| e.to_string())?;
        let found = report.nodes.iter().any(|node| {
            let is_target = node.label.as_deref() == Some(target_raw)
                || node.accessibility_name.as_deref() == Some(target_raw);
            if !is_target {
                return false;
            }
            let check = |s: &str| match match_mode {
                TextMatchMode::Exact => s == expected,
                TextMatchMode::Contains => s.contains(expected),
            };
            node.label.as_deref().is_some_and(check)
                || node.accessibility_name.as_deref().is_some_and(check)
        });
        if found {
            return Ok(());
        }
        return Err(format!(
            "target `{target_raw}` did not match text `{expected}`"
        ));
    }
    let report = harness.measurement_report().map_err(|e| e.to_string())?;
    let (_, ok) = visible_text_assertions(
        &report,
        &[TextRequest {
            expected: expected.to_owned(),
            match_mode,
        }],
    );
    if ok {
        Ok(())
    } else {
        Err(format!("no visible node matched text `{expected}`"))
    }
}

fn check_target_condition(
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    target_raw: &str,
    enabled: Option<bool>,
    visible: Option<bool>,
    focusable: Option<bool>,
) -> Result<(), String> {
    let targets = crate::agent_cli::collect_targets_with_state(
        harness.tree(),
        harness.scale_factor(),
        source,
        true,
        |id| harness.layout_bounds(id),
        |id| Some(harness.is_focusable(id)),
    );
    let mut requests = Vec::new();
    let label = if let Some(selector) = crate::target_selector::parse_selector(target_raw)? {
        let matched: Vec<Value> = targets
            .into_iter()
            .filter(|t| selector.matches_target(t))
            .collect();
        if matched.is_empty() {
            if visible == Some(false) && enabled.is_none() && focusable.is_none() {
                return Ok(());
            }
            return Err(format!("no target matched selector `{target_raw}`"));
        }
        if matched.len() > 1 {
            return Err(format!(
                "selector `{target_raw}` is ambiguous: matched {} targets",
                matched.len()
            ));
        }
        let target = &matched[0];
        if let Some(expected) = enabled
            && target["enabled"].as_bool() != Some(expected)
        {
            return Err(format!(
                "target `{target_raw}` enabled expected {expected}, got {}",
                target["enabled"]
            ));
        }
        if let Some(expected) = visible
            && target["visible"].as_bool() != Some(expected)
        {
            return Err(format!(
                "target `{target_raw}` visible expected {expected}, got {}",
                target["visible"]
            ));
        }
        if let Some(expected) = focusable
            && target["focusable"].as_bool() != Some(expected)
        {
            return Err(format!(
                "target `{target_raw}` focusable expected {expected}, got {}",
                target["focusable"]
            ));
        }
        return Ok(());
    } else {
        target_raw.to_owned()
    };
    if let Some(expected) = enabled {
        requests.push(TargetStateRequest {
            label: label.clone(),
            kind: TargetStateKind::Enabled,
            expected,
        });
    }
    if let Some(expected) = visible {
        requests.push(TargetStateRequest {
            label: label.clone(),
            kind: TargetStateKind::Visible,
            expected,
        });
    }
    if let Some(expected) = focusable {
        requests.push(TargetStateRequest {
            label,
            kind: TargetStateKind::Focusable,
            expected,
        });
    }
    if requests.is_empty() {
        requests.push(TargetStateRequest {
            label: target_raw.to_owned(),
            kind: TargetStateKind::Visible,
            expected: true,
        });
    }
    let (_, ok) = target_state_assertions(&targets, &requests);
    if ok {
        Ok(())
    } else {
        Err(format!("target assertion failed for `{target_raw}`"))
    }
}

fn check_wait_condition(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    spec: &Value,
) -> Result<(), String> {
    if let Some(text) = spec.get("text").and_then(Value::as_str) {
        check_text_condition(
            harness,
            source,
            step_target_str(spec),
            text,
            TextMatchMode::Exact,
        )?;
    }
    if let Some(text) = spec.get("text_contains").and_then(Value::as_str) {
        check_text_condition(
            harness,
            source,
            step_target_str(spec),
            text,
            TextMatchMode::Contains,
        )?;
    }
    if let Some(state_val) = spec.get("state") {
        if let Some(obj) = state_val.as_object() {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .ok_or("wait_for.state requires `name`")?;
            let expected = obj
                .get("equals")
                .or_else(|| obj.get("value"))
                .ok_or("wait_for.state requires `equals` or `value`")?;
            check_state_condition(harness, name, expected)?;
        } else if let Some(raw) = state_val.as_str() {
            let (name, raw_val) = raw
                .split_once('=')
                .ok_or("wait_for.state string must be `NAME=JSON_VALUE`")?;
            let expected: Value =
                serde_json::from_str(raw_val).unwrap_or_else(|_| Value::String(raw_val.to_owned()));
            check_state_condition(harness, name.trim(), &expected)?;
        }
    }
    let enabled = spec.get("enabled").and_then(Value::as_bool);
    let visible = spec.get("visible").and_then(Value::as_bool);
    let focusable = spec.get("focusable").and_then(Value::as_bool);
    if (enabled.is_some() || visible.is_some() || focusable.is_some())
        && let Some(target) = step_target_str(spec)
    {
        check_target_condition(harness, source, target, enabled, visible, focusable)?;
    } else if spec.get("text").is_none()
        && spec.get("text_contains").is_none()
        && spec.get("state").is_none()
        && let Some(target) = step_target_str(spec)
    {
        check_target_condition(harness, source, target, None, Some(true), None)?;
    }
    Ok(())
}

pub(super) fn run_wait_for(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    spec: &Value,
) -> Result<(), String> {
    if (spec.get("enabled").is_some()
        || spec.get("visible").is_some()
        || spec.get("focusable").is_some())
        && step_target_str(spec).is_none()
    {
        return Err(
            "wait_for enabled/visible/focusable requires a `target`, `label`, or `selector`".into(),
        );
    }
    let has_condition = spec.get("text").is_some()
        || spec.get("text_contains").is_some()
        || spec.get("state").is_some()
        || step_target_str(spec).is_some()
        || spec.get("enabled").is_some()
        || spec.get("visible").is_some()
        || spec.get("focusable").is_some();

    if !has_condition {
        let ms = spec.get("ms").and_then(Value::as_u64).unwrap_or(16);
        let mut remaining = ms;
        while remaining > 0 {
            let step = remaining.min(16);
            remaining -= step;
            harness
                .advance_animation_time(Duration::from_millis(step))
                .map_err(|e| e.to_string())?;
        }
        return Ok(());
    }

    let timeout_ms = spec
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(1000);
    let poll_ms = spec
        .get("poll_ms")
        .and_then(Value::as_u64)
        .unwrap_or(16)
        .max(1);
    let mut elapsed = 0u64;
    loop {
        match check_wait_condition(harness, source, spec) {
            Ok(()) => return Ok(()),
            Err(err) if elapsed >= timeout_ms => {
                return Err(format!("wait_for timed out after {timeout_ms}ms: {err}"));
            }
            Err(_) => {
                let step = (timeout_ms - elapsed).min(poll_ms);
                elapsed += step;
                harness
                    .advance_animation_time(Duration::from_millis(step))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
}

pub(super) fn run_inline_assertion(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    spec: &Value,
) -> Result<(), String> {
    let kind = spec
        .get("op")
        .or_else(|| spec.get("kind"))
        .and_then(Value::as_str);
    validate_inline_assertion_kind(kind)?;
    match kind {
        Some("assert_state") => {
            let name = spec
                .get("name")
                .and_then(Value::as_str)
                .ok_or("assert_state requires `name`")?;
            let expected = spec
                .get("equals")
                .or_else(|| spec.get("value"))
                .or_else(|| spec.get("expected"))
                .ok_or("assert_state requires `equals`, `value`, or `expected`")?;
            check_state_condition(harness, name, expected)
        }
        Some("assert_text") => {
            let target = step_target_str(spec);
            if let Some(expected) = spec
                .get("equals")
                .or_else(|| spec.get("text"))
                .and_then(Value::as_str)
            {
                check_text_condition(harness, source, target, expected, TextMatchMode::Exact)
            } else if let Some(sub) = spec
                .get("contains")
                .or_else(|| spec.get("text_contains"))
                .and_then(Value::as_str)
            {
                check_text_condition(harness, source, target, sub, TextMatchMode::Contains)
            } else {
                Err("assert_text requires `equals`/`text` or `contains`".into())
            }
        }
        Some("assert_target" | "assert_enabled" | "assert_visible" | "assert_focusable") => {
            let target = step_target_str(spec).ok_or("target assertion requires `target`")?;
            let mut enabled = spec.get("enabled").and_then(Value::as_bool);
            let mut visible = spec.get("visible").and_then(Value::as_bool);
            let mut focusable = spec.get("focusable").and_then(Value::as_bool);
            if kind == Some("assert_enabled") && enabled.is_none() {
                enabled = Some(true);
            }
            if kind == Some("assert_visible") && visible.is_none() {
                visible = Some(true);
            }
            if kind == Some("assert_focusable") && focusable.is_none() {
                focusable = Some(true);
            }
            check_target_condition(harness, source, target, enabled, visible, focusable)
        }
        _ => check_wait_condition(harness, source, spec),
    }
}

const KNOWN_INLINE_ASSERTION_OPS: &[&str] = &[
    "assert_state",
    "assert_text",
    "assert_target",
    "assert_enabled",
    "assert_visible",
    "assert_focusable",
];

fn validate_inline_assertion_kind(kind: Option<&str>) -> Result<(), String> {
    match kind {
        Some(op) if !KNOWN_INLINE_ASSERTION_OPS.contains(&op) => {
            Err(format!("unknown inline assertion op `{op}`"))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_inline_assertion_op_is_rejected() {
        let typo = json!({ "op": "assert_typo", "equals": "x" });
        let kind = typo
            .get("op")
            .or_else(|| typo.get("kind"))
            .and_then(Value::as_str);
        assert_eq!(
            validate_inline_assertion_kind(kind).unwrap_err(),
            "unknown inline assertion op `assert_typo`"
        );
        let kind_typo = json!({ "kind": "assert_bogus" });
        let kind = kind_typo
            .get("op")
            .or_else(|| kind_typo.get("kind"))
            .and_then(Value::as_str);
        assert!(validate_inline_assertion_kind(kind).is_err());
        assert!(validate_inline_assertion_kind(None).is_ok());
        assert!(validate_inline_assertion_kind(Some("assert_text")).is_ok());
        assert!(validate_inline_assertion_kind(Some("wait_for")).is_err());
    }
}
