use super::assertions::{target_state_assertions, visible_text_assertions};
use super::measure_helpers::{
    TargetStateKind, TargetStateRequest, TextMatchMode, TextRequest, parse_key_press,
};
use super::parse_click_point;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn resolve_target(
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    raw: &str,
) -> Result<ame_ui::view::ViewId, String> {
    if let Some(selector) = crate::target_selector::parse_selector(raw)? {
        let targets = crate::agent_cli::collect_targets_with_view_ids(
            harness.tree(),
            harness.scale_factor(),
            source,
            true,
            |id| harness.layout_bounds(id),
            |id| Some(harness.is_focusable(id)),
        );
        return crate::target_selector::resolve_selector(raw, &selector, &targets);
    }
    harness
        .find_interactive(raw)
        .ok_or_else(|| format!("could not find an interactive target `{raw}`"))
}

fn step_target_str(step: &Value) -> Option<&str> {
    step.get("target")
        .or_else(|| step.get("selector"))
        .or_else(|| step.get("label"))
        .or_else(|| step.get("field"))
        .and_then(Value::as_str)
}

fn save_step_png(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    path: &Path,
) -> Result<String, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let image = harness.capture_snapshot().map_err(|e| e.to_string())?;
    image
        .save(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.display().to_string())
}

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

fn run_wait_for(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    spec: &Value,
) -> Result<(), String> {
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

fn run_inline_assertion(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    spec: &Value,
) -> Result<(), String> {
    let kind = spec
        .get("op")
        .or_else(|| spec.get("kind"))
        .and_then(Value::as_str);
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

fn execute_step(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    viewport: ame_ui::app::Viewport,
    drag_steps: usize,
    gpu_probe: bool,
    step: &Value,
) -> Result<Option<String>, String> {
    let op = step
        .get("op")
        .or_else(|| step.get("type"))
        .or_else(|| step.get("kind"))
        .and_then(Value::as_str)
        .ok_or("scenario step is missing `op`")?;
    let mut explicit_snapshot: Option<String> = None;

    match op {
        "click" => {
            if let (Some(x), Some(y)) = (
                step.get("x").and_then(Value::as_f64),
                step.get("y").and_then(Value::as_f64),
            ) {
                harness.click(x, y).map_err(|e| e.to_string())?;
            } else if let Some(target_raw) = step_target_str(step) {
                if let Some(point) = target_raw.strip_prefix("at:")
                    && let Some((x, y)) = parse_click_point(point)
                {
                    harness.click(x, y).map_err(|e| e.to_string())?;
                } else {
                    let id = resolve_target(harness, source, target_raw)?;
                    if !harness.click_interactive(id).map_err(|e| e.to_string())? {
                        return Err(format!("target `{target_raw}` could not be activated"));
                    }
                }
            } else {
                return Err("click step requires `target`/`label` or `x`/`y`".into());
            }
        }
        "type" => {
            let target_raw =
                step_target_str(step).ok_or("type step requires `target`, `field`, or `label`")?;
            let text = step
                .get("text")
                .or_else(|| step.get("value"))
                .and_then(Value::as_str)
                .ok_or("type step requires `text`")?;
            let changed = if crate::target_selector::parse_selector(target_raw)?.is_some() {
                let id = resolve_target(harness, source, target_raw)?;
                harness
                    .type_text_in_target(id, text)
                    .map_err(|e| e.to_string())?
            } else {
                harness
                    .type_text_in_field(target_raw, text)
                    .map_err(|e| e.to_string())?
            };
            if !changed {
                return Err(format!("text input `{target_raw}` did not accept text"));
            }
        }
        "key" | "key_press" => {
            let target_raw = step_target_str(step).unwrap_or("*");
            let key_spec = step
                .get("key")
                .and_then(Value::as_str)
                .ok_or("key step requires `key`")?;
            let (key, modifiers) = parse_key_press(key_spec)?;
            let handled = if target_raw == "*" || target_raw == "focused" {
                harness
                    .press_text_key_in_field(target_raw, &key, modifiers)
                    .map_err(|e| e.to_string())?
            } else if crate::target_selector::parse_selector(target_raw)?.is_some() {
                let id = resolve_target(harness, source, target_raw)?;
                harness
                    .press_text_key_in_target(id, &key, modifiers)
                    .map_err(|e| e.to_string())?
            } else {
                harness
                    .press_text_key_in_field(target_raw, &key, modifiers)
                    .map_err(|e| e.to_string())?
            };
            if !handled {
                return Err(format!("target `{target_raw}` did not handle key `{key}`"));
            }
        }
        "scroll" => {
            if let Some(offset) = step.get("scroll_y").and_then(Value::as_f64) {
                if harness
                    .set_primary_scroll_y(offset as f32)
                    .map_err(|e| e.to_string())?
                    .is_none()
                {
                    return Err("scroll_y requires a vertical ScrollView".into());
                }
            } else if let Some(offset) = step.get("scroll_x").and_then(Value::as_f64) {
                if harness
                    .set_primary_scroll_x(offset as f32)
                    .map_err(|e| e.to_string())?
                    .is_none()
                {
                    return Err("scroll_x requires a horizontal ScrollView".into());
                }
            } else {
                let x = step
                    .get("x")
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::from(viewport.width) * 0.5);
                let y = step
                    .get("y")
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::from(viewport.height) * 0.5);
                let delta_x = step.get("delta_x").and_then(Value::as_f64).unwrap_or(0.0);
                let delta_y = step.get("delta_y").and_then(Value::as_f64).unwrap_or(0.0);
                harness
                    .scroll_at(x, y, delta_x, delta_y, true)
                    .map_err(|e| e.to_string())?;
            }
        }
        "drag" => {
            let (sx, sy) = if let Some(from) = step.get("from").and_then(Value::as_array)
                && from.len() == 2
            {
                (
                    from[0].as_f64().ok_or("invalid drag.from[0]")?,
                    from[1].as_f64().ok_or("invalid drag.from[1]")?,
                )
            } else {
                (
                    step.get("start_x")
                        .and_then(Value::as_f64)
                        .ok_or("drag requires `from` or `start_x`/`start_y`")?,
                    step.get("start_y")
                        .and_then(Value::as_f64)
                        .ok_or("drag requires `from` or `start_x`/`start_y`")?,
                )
            };
            let (ex, ey) = if let Some(to) = step.get("to").and_then(Value::as_array)
                && to.len() == 2
            {
                (
                    to[0].as_f64().ok_or("invalid drag.to[0]")?,
                    to[1].as_f64().ok_or("invalid drag.to[1]")?,
                )
            } else {
                (
                    step.get("end_x")
                        .and_then(Value::as_f64)
                        .ok_or("drag requires `to` or `end_x`/`end_y`")?,
                    step.get("end_y")
                        .and_then(Value::as_f64)
                        .ok_or("drag requires `to` or `end_x`/`end_y`")?,
                )
            };
            let steps = step
                .get("steps")
                .and_then(Value::as_u64)
                .map_or(drag_steps, |s| s as usize)
                .clamp(1, 500);
            harness
                .drag_pointer_timed(sx, sy, ex, ey, steps, gpu_probe)
                .map_err(|e| e.to_string())?;
        }
        "action" => {
            let name = step
                .get("name")
                .or_else(|| step.get("action"))
                .and_then(Value::as_str)
                .ok_or("action step requires `name`")?;
            harness
                .app_mut()
                .invoke_action(name)
                .map_err(|e| e.to_string())?;
            harness.refresh().map_err(|e| e.to_string())?;
        }
        "tab" => {
            let reverse = step
                .get("reverse")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            harness
                .tab_and_rebuild(reverse)
                .map_err(|e| e.to_string())?;
        }
        "pointer" => {
            let x = step
                .get("x")
                .and_then(Value::as_f64)
                .ok_or("pointer step requires `x`")?;
            let y = step
                .get("y")
                .and_then(Value::as_f64)
                .ok_or("pointer step requires `y`")?;
            harness.move_pointer(x, y).map_err(|e| e.to_string())?;
        }
        "wait" | "wait_for" => run_wait_for(harness, source, step)?,
        "assert_text" | "assert_state" | "assert_target" | "assert_enabled" | "assert_visible"
        | "assert_focusable" => run_inline_assertion(harness, source, step)?,
        "assert_focused" => {
            let label = step_target_str(step)
                .or_else(|| step.get("label").and_then(Value::as_str))
                .ok_or("assert_focused requires `target` or `label`")?;
            let report = harness.measurement_report().map_err(|e| e.to_string())?;
            let focused = harness.focused_node_identity();
            let (_, passed) = super::assertions::focus_assertions(
                &report,
                focused.as_ref(),
                &[crate::measure::FocusRequest {
                    label: label.to_owned(),
                }],
            );
            if !passed {
                return Err(format!(
                    "assert_focused failed: expected `{label}`, got `{focused:?}`"
                ));
            }
        }
        "probe_focus_order" => {
            let mut expectations = Vec::new();
            if let Some(expect_arr) = step.get("expect").and_then(Value::as_array) {
                let forward = expect_arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect::<Vec<_>>();
                let reverse = step
                    .get("expect_reverse")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect::<Vec<_>>()
                    });
                expectations.push(super::focus_order::FocusOrderExpectation { forward, reverse });
            } else if let Some(expect_str) = step.get("expect").and_then(Value::as_str) {
                let forward = super::focus_order::parse_focus_order_list(expect_str);
                let reverse = step
                    .get("expect_reverse")
                    .and_then(Value::as_str)
                    .map(super::focus_order::parse_focus_order_list);
                expectations.push(super::focus_order::FocusOrderExpectation { forward, reverse });
            }
            let expect_trap = step.get("expect_trap").and_then(Value::as_bool);
            let (probe, passed) = super::focus_order::probe_focus_order(harness, &expectations)?;
            if let Some(trap_expected) = expect_trap {
                let actual_trap = probe["focus_trap_active"].as_bool() == Some(true);
                if actual_trap != trap_expected {
                    return Err(format!(
                        "probe_focus_order focus_trap_active expected {trap_expected}, got {actual_trap}"
                    ));
                }
            }
            if !passed {
                return Err(format!(
                    "probe_focus_order failed: expectations={} forward={}",
                    probe["expectations"], probe["forward_labels"]
                ));
            }
        }
        "screenshot" | "snapshot" => {
            if let Some(path_str) = step
                .get("path")
                .or_else(|| step.get("snapshot"))
                .or_else(|| step.get("screenshot"))
                .and_then(Value::as_str)
            {
                explicit_snapshot = Some(save_step_png(harness, Path::new(path_str))?);
            } else {
                // Handled by caller if scenario_dir is set, or captures in-memory to verify render.
                harness.capture_snapshot().map_err(|e| e.to_string())?;
            }
        }
        other => return Err(format!("unknown scenario op `{other}`")),
    }

    if let Some(wait_spec) = step.get("wait_for") {
        run_wait_for(harness, source, wait_spec)?;
    }
    if let Some(assert_spec) = step.get("assert") {
        if let Some(list) = assert_spec.as_array() {
            for item in list {
                run_inline_assertion(harness, source, item)?;
            }
        } else {
            run_inline_assertion(harness, source, assert_spec)?;
        }
    }
    if explicit_snapshot.is_none()
        && let Some(path_str) = step
            .get("screenshot")
            .or_else(|| step.get("snapshot"))
            .and_then(Value::as_str)
    {
        explicit_snapshot = Some(save_step_png(harness, Path::new(path_str))?);
    }

    Ok(explicit_snapshot)
}

pub(super) fn run_scenario(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    viewport: ame_ui::app::Viewport,
    drag_steps: usize,
    gpu_probe: bool,
    scenario_path: &Path,
    scenario_dir: Option<&Path>,
) -> Result<Value, String> {
    let raw = std::fs::read_to_string(scenario_path)
        .map_err(|e| format!("{}: {e}", scenario_path.display()))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("{}: invalid scenario JSON: {e}", scenario_path.display()))?;
    let steps: Vec<Value> = match &parsed {
        Value::Array(items) => items.clone(),
        Value::Object(obj) => obj
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "{}: scenario object must contain a `steps` array",
                    scenario_path.display()
                )
            })?,
        other => {
            return Err(format!(
                "{}: scenario must be a JSON array or object, got {other}",
                scenario_path.display()
            ));
        }
    };

    let mut step_results = Vec::with_capacity(steps.len());
    let mut failed_step: Option<(usize, String, String)> = None;

    for (idx, step) in steps.iter().enumerate() {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let started = Instant::now();
        match execute_step(harness, source, viewport, drag_steps, gpu_probe, step) {
            Ok(mut snapshot_out) => {
                if snapshot_out.is_none()
                    && let Some(dir) = scenario_dir
                {
                    let file = dir.join(format!("step_{idx:04}.png"));
                    snapshot_out = Some(save_step_png(harness, &file)?);
                }
                step_results.push(json!({
                    "step": idx,
                    "op": op,
                    "passed": true,
                    "duration_ms": started.elapsed().as_secs_f64() * 1000.0,
                    "snapshot": snapshot_out,
                    "error": Value::Null,
                }));
            }
            Err(err) => {
                let mut snapshot_out = None;
                if let Some(dir) = scenario_dir {
                    let file = dir.join(format!("step_{idx:04}_failed.png"));
                    snapshot_out = save_step_png(harness, &file).ok();
                }
                step_results.push(json!({
                    "step": idx,
                    "op": op,
                    "passed": false,
                    "duration_ms": started.elapsed().as_secs_f64() * 1000.0,
                    "snapshot": snapshot_out,
                    "error": err,
                }));
                failed_step = Some((idx, op, err));
                break;
            }
        }
    }

    let report = json!({
        "scenario": scenario_path.display().to_string(),
        "dir": scenario_dir.map(|d| d.display().to_string()),
        "passed": failed_step.is_none(),
        "total_steps": steps.len(),
        "executed_steps": step_results.len(),
        "failed_step": failed_step.as_ref().map(|(idx, _, _)| *idx),
        "error": failed_step.as_ref().map(|(_, _, err)| err.clone()),
        "steps": step_results,
    });

    if let Some(dir) = scenario_dir {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let report_path: PathBuf = dir.join("scenario_report.json");
        let pretty = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        std::fs::write(&report_path, pretty)
            .map_err(|e| format!("{}: {e}", report_path.display()))?;
    }

    Ok(report)
}
