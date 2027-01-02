use super::assertions::{target_state_assertions, visible_text_assertions};
use super::measure_helpers::{
    TargetStateKind, TargetStateRequest, TextMatchMode, TextRequest, parse_key_press,
};
use super::parse_click_point;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ame_ui::app::App as _;

const MAX_SCENARIO_BYTES: usize = 16 * 1024 * 1024;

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

fn step_string_list(step: &Value, field: &str) -> Result<Option<Vec<String>>, String> {
    match step.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(
                    item.as_str()
                        .ok_or_else(|| format!("`{field}` entries must be strings"))?
                        .to_owned(),
                );
            }
            Ok(Some(out))
        }
        _ => Err(format!("`{field}` must be an array of strings")),
    }
}

fn step_coalesced_samples(step: &Value) -> Result<Vec<ame_ui::app::CanvasPointerSample>, String> {
    let Some(raw) = step.get("coalesced_samples") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let entries = raw
        .as_array()
        .ok_or("`coalesced_samples` must be an array")?;
    let mut samples = Vec::with_capacity(entries.len());
    for entry in entries {
        let values = entry
            .as_array()
            .ok_or("`coalesced_samples` entries must be arrays")?
            .iter()
            .map(|v| {
                v.as_f64()
                    .ok_or("`coalesced_samples` values must be numbers")
            })
            .collect::<Result<Vec<_>, _>>()?;
        samples.push(values);
    }
    ame_ui::testing::parse_coalesced_samples(Some(&samples))
}

fn step_pointer_pressure(step: &Value) -> Result<Option<f32>, String> {
    match step.get("pressure") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let pressure = value
                .as_f64()
                .ok_or("canvas_pointer `pressure` must be a number")?
                as f32;
            if !pressure.is_finite() || !(0.0..=1.0).contains(&pressure) {
                return Err("canvas_pointer `pressure` must be between 0.0 and 1.0".into());
            }
            Ok(Some(pressure))
        }
    }
}

fn step_click_count(step: &Value) -> Result<u32, String> {
    let raw = match step.get("click_count") {
        None | Some(Value::Null) => return Ok(1),
        Some(value) => value
            .as_u64()
            .ok_or("canvas_pointer `click_count` must be a non-negative integer")?,
    };
    let count = u32::try_from(raw).map_err(|_| "canvas_pointer `click_count` is out of range")?;
    Ok(count.max(1))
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
    let image = harness.capture_snapshot().map_err(|e| e.to_string())?;
    ame_ui::testing::save_snapshot_png(&image, path)?;
    Ok(path.display().to_string())
}

#[path = "scenario_checks.rs"]
mod checks;
use checks::{run_inline_assertion, run_wait_for};

fn check_undo_assertion(
    before: Option<&ame_ui::app::UndoHistoryState>,
    after: Option<&ame_ui::app::UndoHistoryState>,
    coalesced: Option<usize>,
    label: Option<&str>,
    unchanged: bool,
) -> Result<(), String> {
    if coalesced.is_none() && label.is_none() && !unchanged {
        return Ok(());
    }
    let Some(after) = after else {
        return Err("unsupported: host does not expose undo history".into());
    };
    if let Some(expected) = coalesced {
        let Some(before) = before else {
            return Err("unsupported: host does not expose undo history".into());
        };
        let delta = after.undo_len as i64 - before.undo_len as i64;
        if delta != expected as i64 {
            return Err(format!(
                "assert_undo_coalesced failed: undo_len delta {delta} != {expected}"
            ));
        }
    }
    if unchanged {
        let Some(before) = before else {
            return Err("unsupported: host does not expose undo history".into());
        };
        if after.undo_len != before.undo_len {
            return Err(format!(
                "assert_undo_unchanged failed: undo_len {} != {}",
                after.undo_len, before.undo_len
            ));
        }
    }
    if let Some(prefix) = label {
        let actual = after.last_undo_label.as_deref().unwrap_or("");
        if !actual.starts_with(prefix) {
            return Err(format!(
                "assert_undo_label failed: `{actual}` does not start with `{prefix}`"
            ));
        }
    }
    Ok(())
}

fn step_undo_fields(step: &Value) -> (Option<usize>, Option<&str>, bool) {
    let coalesced = step
        .get("assert_undo_coalesced")
        .and_then(Value::as_u64)
        .map(|value| value as usize);
    let label = step.get("assert_undo_label").and_then(Value::as_str);
    let unchanged = step
        .get("assert_undo_unchanged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (coalesced, label, unchanged)
}

fn execute_step(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    viewport: ame_ui::app::Viewport,
    drag_steps: usize,
    gpu_probe: bool,
    step: &Value,
    scenario_undo_baseline: Option<&ame_ui::app::UndoHistoryState>,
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
            let modifiers = ame_ui::testing::parse_modifiers_json(
                step_string_list(step, "modifiers")?.as_ref(),
            )?;
            let schedule = ame_ui::testing::parse_modifier_schedule_json(step.get("modifiers_at"))?;
            let undo_before = harness.app().undo_history_state();
            let trace = harness
                .drag_pointer_timed_with_modifier_schedule(
                    sx, sy, ex, ey, steps, gpu_probe, modifiers, &schedule,
                )
                .map_err(|e| e.to_string())?;
            if let Some(max_px) = step.get("assert_no_jump").and_then(Value::as_f64) {
                if !max_px.is_finite() || max_px < 0.0 {
                    return Err("drag `assert_no_jump` must be a finite non-negative number".into());
                }
                let observed = trace
                    .max_target_step_delta_px
                    .unwrap_or(trace.max_step_delta_px);
                if observed > max_px {
                    return Err(format!(
                        "drag assert_no_jump failed: max_step_delta_px={:.3} > {:.3}",
                        observed, max_px
                    ));
                }
            }
            let (coalesced, label, unchanged) = step_undo_fields(step);
            let undo_after = harness.app().undo_history_state();
            check_undo_assertion(
                undo_before.as_ref(),
                undo_after.as_ref(),
                coalesced,
                label,
                unchanged,
            )?;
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
            let modifiers = ame_ui::testing::parse_modifiers_json(
                step_string_list(step, "modifiers")?.as_ref(),
            )?;
            if modifiers.is_empty() {
                harness.move_pointer(x, y).map_err(|e| e.to_string())?;
            } else {
                harness
                    .move_pointer_with_modifiers(x, y, modifiers)
                    .map_err(|e| e.to_string())?;
            }
        }
        "canvas_pointer" => {
            let canvas_id = step
                .get("canvas_id")
                .and_then(Value::as_str)
                .ok_or("canvas_pointer requires `canvas_id`")?;
            let phase_raw = step
                .get("phase")
                .and_then(Value::as_str)
                .ok_or("canvas_pointer requires `phase`")?;
            let phase = ame_ui::testing::parse_pointer_phase_name(phase_raw)?;
            let x = step
                .get("x")
                .and_then(Value::as_f64)
                .ok_or("canvas_pointer requires `x`")?;
            let y = step
                .get("y")
                .and_then(Value::as_f64)
                .ok_or("canvas_pointer requires `y`")?;
            if !x.is_finite() || !y.is_finite() {
                return Err("canvas_pointer coordinates must be finite".into());
            }
            let button = ame_ui::testing::parse_pointer_button_name(
                step.get("button").and_then(Value::as_str),
            )?;
            let click_count = step_click_count(step)?;
            let modifiers = ame_ui::testing::parse_modifiers_json(
                step_string_list(step, "modifiers")?.as_ref(),
            )?;
            let pressure = step_pointer_pressure(step)?;
            let coalesced_samples = step_coalesced_samples(step)?;
            if let Some(pressure) = pressure
                && (!pressure.is_finite() || !(0.0..=1.0).contains(&pressure))
            {
                return Err("canvas_pointer `pressure` must be between 0.0 and 1.0".into());
            }
            let pointer_id = step.get("pointer_id").and_then(Value::as_u64);
            let tilt = match step.get("tilt") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let Some(items) = value.as_array() else {
                        return Err("canvas_pointer `tilt` must be [x, y]".into());
                    };
                    let values = items
                        .iter()
                        .map(|item| {
                            item.as_f64()
                                .ok_or("canvas_pointer `tilt` values must be numbers")
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    ame_ui::testing::parse_pointer_tilt(Some(&values))?
                }
            };
            let kind =
                ame_ui::testing::parse_pointer_kind_name(step.get("kind").and_then(Value::as_str))?;
            let delta_x = step.get("delta_x").and_then(Value::as_f64).unwrap_or(0.0);
            let delta_y = step.get("delta_y").and_then(Value::as_f64).unwrap_or(0.0);
            if !delta_x.is_finite() || !delta_y.is_finite() {
                return Err("canvas_pointer `delta_x`/`delta_y` must be finite".into());
            }
            let mut input = ame_ui::testing::CanvasPointerInput::mouse(phase, x, y, modifiers);
            input.button = button;
            input.click_count = click_count;
            input.pressure = pressure;
            input.coalesced_samples = coalesced_samples;
            input.pointer_id = pointer_id;
            input.tilt = tilt;
            input.kind = kind;
            input.delta_x = delta_x;
            input.delta_y = delta_y;
            input.space_pressed = step
                .get("space_pressed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            input.locked = step.get("locked").and_then(Value::as_bool).unwrap_or(false);
            let undo_before = harness.app().undo_history_state();
            harness
                .canvas_pointer_with(canvas_id, input)
                .map_err(|e| e.to_string())?;
            let (coalesced, label, unchanged) = step_undo_fields(step);
            let undo_after = harness.app().undo_history_state();
            check_undo_assertion(
                undo_before.as_ref(),
                undo_after.as_ref(),
                coalesced,
                label,
                unchanged,
            )?;
        }
        "assert_undo_coalesced" | "assert_undo_label" | "assert_undo_unchanged" => {
            let (coalesced, label, unchanged) = if op == "assert_undo_coalesced" {
                (
                    step.get("count")
                        .or_else(|| step.get("value"))
                        .and_then(Value::as_u64)
                        .map(|value| value as usize)
                        .or(Some(1)),
                    None,
                    false,
                )
            } else if op == "assert_undo_label" {
                (
                    None,
                    step.get("prefix")
                        .or_else(|| step.get("label"))
                        .and_then(Value::as_str),
                    false,
                )
            } else {
                (None, None, true)
            };
            let undo_after = harness.app().undo_history_state();
            check_undo_assertion(
                scenario_undo_baseline,
                undo_after.as_ref(),
                coalesced,
                label,
                unchanged,
            )?;
        }
        "assert_snap_stable" => {
            let frames = step.get("frames").and_then(Value::as_u64).unwrap_or(3) as usize;
            validate_snap_stable_frames(frames)?;
            let interval_ms = step
                .get("interval_ms")
                .and_then(Value::as_u64)
                .unwrap_or(16);
            let threshold = step
                .get("pixel_threshold")
                .and_then(Value::as_u64)
                .unwrap_or(2)
                .min(255) as u8;
            let mut previous = harness.capture_snapshot().map_err(|e| e.to_string())?;
            for frame in 1..frames {
                if interval_ms > 0 {
                    harness
                        .advance_animation_time(Duration::from_millis(interval_ms))
                        .map_err(|e| e.to_string())?;
                }
                let current = harness.capture_snapshot().map_err(|e| e.to_string())?;
                let diff = ame_ui::testing::compare_snapshots(&previous, &current, threshold)?;
                if diff.changed_pixels > 0 {
                    return Err(format!(
                        "assert_snap_stable failed at frame {frame}: {} px changed",
                        diff.changed_pixels
                    ));
                }
                previous = current;
            }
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
        "probe_motion" => {
            let frames = step
                .get("frames")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            let max_step_jump_px = step
                .get("max_step_jump_px")
                .and_then(Value::as_f64)
                .unwrap_or(400.0) as f32;
            let settle_tolerance_px = step
                .get("settle_tolerance_px")
                .and_then(Value::as_f64)
                .unwrap_or(0.5) as f32;
            let out_dir = step.get("out_dir").and_then(Value::as_str).map(Path::new);
            let probe = super::quality_audits::motion_probe::probe_motion(
                harness,
                frames,
                max_step_jump_px,
                settle_tolerance_px,
                out_dir,
            );
            if probe.get("passed").and_then(Value::as_bool) != Some(true) {
                return Err(format!("probe_motion failed: {probe}"));
            }
        }
        "probe_microinteractions" => {
            let report = harness.measurement_report().map_err(|e| e.to_string())?;
            let probe = super::quality_audits::microinteractions_probe::probe_microinteractions(
                harness, &report,
            );
            if probe.get("passed").and_then(Value::as_bool) != Some(true) {
                return Err(format!("probe_microinteractions failed: {probe}"));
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

pub(super) fn validate_snap_stable_frames(frames: usize) -> Result<(), String> {
    if !(2..=600).contains(&frames) {
        return Err("assert_snap_stable `frames` must be between 2 and 600".into());
    }
    Ok(())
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
    let bytes = ame_ui::atomic_file::read_file_bounded(scenario_path, MAX_SCENARIO_BYTES)
        .map_err(|e| format!("{}: {e}", scenario_path.display()))?;
    let raw = String::from_utf8(bytes).map_err(|e| {
        format!(
            "{}: scenario is not valid UTF-8: {e}",
            scenario_path.display()
        )
    })?;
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
    let scenario_undo_baseline = harness.app().undo_history_state();

    for (idx, step) in steps.iter().enumerate() {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let started = Instant::now();
        match execute_step(
            harness,
            source,
            viewport,
            drag_steps,
            gpu_probe,
            step,
            scenario_undo_baseline.as_ref(),
        ) {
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
        ame_ui::atomic_file::atomic_write(&report_path, pretty.as_bytes())
            .map_err(|e| format!("{}: {e}", report_path.display()))?;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_pointer_pressure_rejects_out_of_range_and_overflow() {
        for bad in [json!(-5.0), json!(5.0), json!(1e40), json!(-1e40)] {
            let err = step_pointer_pressure(&json!({ "pressure": bad })).unwrap_err();
            assert_eq!(
                err, "canvas_pointer `pressure` must be between 0.0 and 1.0",
                "pressure {bad}"
            );
        }
        assert_eq!(step_pointer_pressure(&json!({})).unwrap(), None);
        assert_eq!(
            step_pointer_pressure(&json!({ "pressure": 0.0 })).unwrap(),
            Some(0.0)
        );
        assert_eq!(
            step_pointer_pressure(&json!({ "pressure": 0.5 })).unwrap(),
            Some(0.5)
        );
        assert_eq!(
            step_pointer_pressure(&json!({ "pressure": 1.0 })).unwrap(),
            Some(1.0)
        );
        assert!(step_pointer_pressure(&json!({ "pressure": "0.5" })).is_err());
    }

    #[test]
    fn coalesced_samples_pressure_rejects_out_of_range_and_overflow() {
        let step = json!({ "coalesced_samples": [[90, 100, 5.0], [95, 100, -2.0]] });
        let err = step_coalesced_samples(&step).unwrap_err();
        assert_eq!(
            err,
            "coalesced_samples pressure must be between 0.0 and 1.0"
        );
        let overflow = json!({ "coalesced_samples": [[90, 100, 1e40]] });
        assert_eq!(
            step_coalesced_samples(&overflow).unwrap_err(),
            "coalesced_samples pressure must be between 0.0 and 1.0"
        );
        for ok in [0.0, 0.5, 1.0] {
            let step = json!({ "coalesced_samples": [[90, 100, ok]] });
            assert_eq!(step_coalesced_samples(&step).unwrap().len(), 1);
        }
        let no_pressure = json!({ "coalesced_samples": [[90, 100]] });
        assert_eq!(step_coalesced_samples(&no_pressure).unwrap().len(), 1);
    }

    #[test]
    fn click_count_rejects_u32_overflow() {
        assert_eq!(step_click_count(&json!({})).unwrap(), 1);
        assert_eq!(step_click_count(&json!({ "click_count": 0 })).unwrap(), 1);
        assert_eq!(step_click_count(&json!({ "click_count": 2 })).unwrap(), 2);
        assert_eq!(
            step_click_count(&json!({ "click_count": u64::from(u32::MAX) })).unwrap(),
            u32::MAX
        );
        assert!(step_click_count(&json!({ "click_count": 4_294_967_297u64 })).is_err());
        assert!(step_click_count(&json!({ "click_count": -1 })).is_err());
    }
}
