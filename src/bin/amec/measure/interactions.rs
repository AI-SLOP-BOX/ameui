use super::measure_helpers::MeasureInteraction;
use super::parse_click_point;
use ame_ui::app::App;

pub(super) struct MeasureInteractionRun<'a> {
    pub(super) source: &'a str,
    pub(super) viewport: ame_ui::app::Viewport,
    pub(super) max_click_dispatch_ms: Option<f64>,
    pub(super) headless_frame_max_ms: &'a mut f64,
    pub(super) click_budget_failed: &'a mut bool,
    pub(super) cursor_assertion_failed: &'a mut bool,
    pub(super) ime_cursor_area_failed: &'a mut bool,
    pub(super) ime_input_assertion_failed: &'a mut bool,
    pub(super) pointer_timings: &'a mut Vec<serde_json::Value>,
    pub(super) drag_timings: &'a mut Vec<serde_json::Value>,
    pub(super) drag_steps: usize,
    pub(super) gpu_probe: bool,
    pub(super) gesture_timings: &'a mut Vec<serde_json::Value>,
    pub(super) focus_timings: &'a mut Vec<serde_json::Value>,
    pub(super) action_timings: &'a mut Vec<serde_json::Value>,
    pub(super) click_timings: &'a mut Vec<serde_json::Value>,
    pub(super) type_timings: &'a mut Vec<serde_json::Value>,
    pub(super) key_press_timings: &'a mut Vec<serde_json::Value>,
    pub(super) scale_change_timings: &'a mut Vec<serde_json::Value>,
    pub(super) run_scale_changes: &'a mut Vec<serde_json::Value>,
    pub(super) system_theme_timings: &'a mut Vec<serde_json::Value>,
    pub(super) window_focus_timings: &'a mut Vec<serde_json::Value>,
    pub(super) cursor_assertions: &'a mut Vec<serde_json::Value>,
    pub(super) ime_cursor_area_assertions: &'a mut Vec<serde_json::Value>,
    pub(super) file_drop_timings: &'a mut Vec<serde_json::Value>,
    pub(super) ime_input_assertions: &'a mut Vec<serde_json::Value>,
}

fn find_scrub_target_id(
    node: &ame_ui::view::ViewNode,
    target: &str,
) -> Option<ame_ui::view::ViewId> {
    let a11y_match = node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some(target);
    match &node.kind {
        ame_ui::view::ViewKind::TextField {
            scrub: Some(_),
            placeholder,
            change_action_id,
            submit_action_id,
            ..
        } => {
            if a11y_match
                || change_action_id.as_deref() == Some(target)
                || submit_action_id.as_deref() == Some(target)
                || placeholder == target
            {
                return Some(node.id);
            }
        }
        ame_ui::view::ViewKind::Slider { action_id, .. }
            if a11y_match || action_id.as_deref() == Some(target) =>
        {
            return Some(node.id);
        }
        _ => {}
    }
    node.children
        .iter()
        .find_map(|child| find_scrub_target_id(child, target))
}

fn resolve_target_selector(
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    source: &str,
    raw: &str,
) -> Result<Option<ame_ui::view::ViewId>, String> {
    let Some(selector) = crate::target_selector::parse_selector(raw)? else {
        return Ok(None);
    };
    let targets = crate::agent_cli::collect_targets_with_view_ids(
        harness.tree(),
        harness.scale_factor(),
        source,
        true,
        |id| harness.layout_bounds(id),
        |id| Some(harness.is_focusable(id)),
    );
    crate::target_selector::resolve_selector(raw, &selector, &targets).map(Some)
}

pub(super) fn run_measure_interactions(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    interactions: &[MeasureInteraction],
    ctx: &mut MeasureInteractionRun<'_>,
) -> Result<(), String> {
    let viewport = ctx.viewport;
    let mut pointer_position = None;
    for interaction in interactions {
        match interaction {
            MeasureInteraction::AppMessage(message) => {
                harness
                    .send_app_message(message)
                    .map_err(|e| e.to_string())?;
            }
            MeasureInteraction::Action(action) => {
                let started = std::time::Instant::now();
                harness
                    .app_mut()
                    .invoke_action(action)
                    .map_err(|error| error.to_string())?;
                let dispatch_ms = started.elapsed().as_secs_f64() * 1000.0;
                let started = std::time::Instant::now();
                harness.refresh().map_err(|error| error.to_string())?;
                let rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms =
                    ctx.headless_frame_max_ms.max(dispatch_ms + rebuild_ms);
                ctx.action_timings.push(serde_json::json!({
                    "action": action,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_ms": dispatch_ms,
                    "rebuild_ms": rebuild_ms,
                }));
            }
            MeasureInteraction::Click(label) => {
                let started;
                let target = if let Some(point) = label.strip_prefix("at:")
                    && let Some((x, y)) = parse_click_point(point)
                {
                    started = std::time::Instant::now();
                    harness.click(x, y).map_err(|error| error.to_string())?
                } else {
                    let target = match resolve_target_selector(harness, ctx.source, label)? {
                        Some(id) => id,
                        None => harness.find_interactive(label).ok_or_else(|| {
                            format!("could not find an interactive target labeled `{label}`")
                        })?,
                    };
                    started = std::time::Instant::now();
                    if !harness
                        .click_interactive(target)
                        .map_err(|error| error.to_string())?
                    {
                        return Err(format!(
                            "interactive target `{label}` could not be activated"
                        ));
                    }
                    Some(target)
                };
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                if ctx
                    .max_click_dispatch_ms
                    .is_some_and(|budget| dispatch_and_rebuild_ms > budget)
                {
                    *ctx.click_budget_failed = true;
                }
                ctx.click_timings.push(serde_json::json!({
                    "label": label,
                    "target": target,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::Type { field, text } => {
                let target_id = resolve_target_selector(harness, ctx.source, field)?;
                let started = std::time::Instant::now();
                let changed = match target_id {
                    Some(id) => harness
                        .type_text_in_target(id, text)
                        .map_err(|error| error.to_string())?,
                    None => harness
                        .type_text_in_field(field, text)
                        .map_err(|error| error.to_string())?,
                };
                if !changed {
                    return Err(format!(
                        "text input `{field}` did not accept the supplied text"
                    ));
                }
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.type_timings.push(serde_json::json!({
                    "field": field,
                    "inserted_characters": text.chars().count(),
                    "changed": changed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::KeyPress {
                field,
                key,
                modifiers,
            } => {
                let target_id = if field == "*" || field == "focused" {
                    None
                } else {
                    resolve_target_selector(harness, ctx.source, field)?
                };
                let started = std::time::Instant::now();
                let handled = match target_id {
                    Some(id) => harness
                        .press_text_key_in_target(id, key, *modifiers)
                        .map_err(|error| error.to_string())?,
                    None => harness
                        .press_text_key_in_field(field, key, *modifiers)
                        .map_err(|error| error.to_string())?,
                };
                if !handled {
                    return Err(format!("text input `{field}` did not handle key `{key}`"));
                }
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.key_press_timings.push(serde_json::json!({
                    "field": field,
                    "key": key,
                    "modifiers": modifiers,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::Scrub {
                target,
                dx,
                shift,
                alt,
            } => {
                let id = match resolve_target_selector(harness, ctx.source, target)? {
                    Some(id) => id,
                    None => find_scrub_target_id(&harness.tree().root, target)
                        .or_else(|| harness.find_interactive(target))
                        .ok_or_else(|| format!("could not find DragValue target `{target}`"))?,
                };
                let started = std::time::Instant::now();
                let value = harness
                    .scrub_drag_value(id, *dx, *shift, *alt)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.drag_timings.push(serde_json::json!({
                    "kind": "scrub",
                    "target": target,
                    "dx": dx,
                    "shift": shift,
                    "alt": alt,
                    "value": value,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::Tab { reverse } => {
                let started = std::time::Instant::now();
                let changed = harness
                    .tab_and_rebuild(*reverse)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.focus_timings.push(serde_json::json!({
                    "direction": if *reverse { "previous" } else { "next" },
                    "focus_changed": changed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::Hover(target) => {
                let (x, y) = if let Some(point) = target.strip_prefix("at:")
                    && let Some((px, py)) = parse_click_point(point)
                {
                    (px, py)
                } else {
                    let id = match resolve_target_selector(harness, ctx.source, target)? {
                        Some(id) => id,
                        None => harness.find_interactive(target).ok_or_else(|| {
                            format!("could not find an interactive target labeled `{target}`")
                        })?,
                    };
                    let bounds = harness.layout_bounds(id).ok_or_else(|| {
                        format!("hover target `{target}` has no laid-out bounds")
                    })?;
                    (
                        f64::from(bounds[0] + bounds[2] * 0.5),
                        f64::from(bounds[1] + bounds[3] * 0.5),
                    )
                };
                pointer_position = Some((x, y));
                let before_snapshot = harness
                    .capture_snapshot()
                    .map_err(|error| error.to_string())?;
                let before_report = harness
                    .measurement_report()
                    .map_err(|error| error.to_string())?;
                let started = std::time::Instant::now();
                let hover_changed = harness
                    .move_pointer(x, y)
                    .map_err(|error| error.to_string())?;
                if let Some(deadline) = harness.tooltip_deadline() {
                    let now = std::time::Instant::now();
                    if deadline >= now {
                        let wait = deadline.saturating_duration_since(now)
                            + std::time::Duration::from_millis(20);
                        let _ = harness.advance_time_by(wait);
                    }
                }
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                let after_snapshot = harness
                    .capture_snapshot()
                    .map_err(|error| error.to_string())?;
                let after_report = harness
                    .measurement_report()
                    .map_err(|error| error.to_string())?;
                let diff = ame_ui::testing::compare_snapshots(&before_snapshot, &after_snapshot, 4)?;
                let mut layout_jitter_count = 0usize;
                for before_node in &before_report.nodes {
                    if let (Some(b_geo), Some(after_node)) = (
                        before_node.geometry.as_ref(),
                        after_report
                            .nodes
                            .iter()
                            .find(|n| n.identity == before_node.identity),
                    ) && let Some(a_geo) = after_node.geometry.as_ref()
                    {
                        let moved = (0..4).any(|idx| {
                            (b_geo.bounds[idx] - a_geo.bounds[idx]).abs() > 0.5
                        });
                        if moved {
                            layout_jitter_count += 1;
                        }
                    }
                }
                let tooltip_visible = harness.tooltip_shown_target().is_some()
                    || harness.painted_tooltip_rect().is_some();
                let tooltip_rect = harness.painted_tooltip_rect();
                let cursor = harness.cursor_icon_at(x, y);
                ctx.pointer_timings.push(serde_json::json!({
                    "kind": "hover",
                    "target": target,
                    "position": [x, y],
                    "hover_changed": hover_changed,
                    "hover_changed_ratio": diff.changed_ratio,
                    "tooltip_visible": tooltip_visible,
                    "tooltip_rect": tooltip_rect,
                    "cursor": cursor,
                    "layout_jitter_count": layout_jitter_count,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::PointerMove { x, y } => {
                pointer_position = Some((*x, *y));
                let started = std::time::Instant::now();
                let hover_changed = harness
                    .move_pointer(*x, *y)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.pointer_timings.push(serde_json::json!({
                    "position": [x, y],
                    "hover_changed": hover_changed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::Drag {
                start_x,
                start_y,
                end_x,
                end_y,
                steps,
            } => {
                pointer_position = Some((*end_x, *end_y));
                let trace = harness
                    .drag_pointer_timed(
                        *start_x,
                        *start_y,
                        *end_x,
                        *end_y,
                        steps.unwrap_or(ctx.drag_steps),
                        ctx.gpu_probe,
                    )
                    .map_err(|error| error.to_string())?;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(trace.max_ms);
                ctx.drag_timings.push(serde_json::json!({
                    "from": [start_x, start_y],
                    "to": [end_x, end_y],
                    "steps": trace.steps,
                    "p50_ms": trace.p50_ms,
                    "p95_ms": trace.p95_ms,
                    "max_ms": trace.max_ms,
                    "mean_ms": trace.mean_ms,
                    "layout_jitter_count": trace.layout_jitter_count,
                    "layout_overflow_steps": trace.layout_overflow_steps,
                    "gpu_p50_ms": trace.gpu_p50_ms,
                    "gpu_p95_ms": trace.gpu_p95_ms,
                    "timing_scope": trace.timing_scope,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            MeasureInteraction::DragCanvas {
                canvas_id,
                dx,
                dy,
                steps,
            } => {
                let bounds = ame_ui::testing::resolve_canvas_bounds_any(harness, canvas_id)?;
                let start_x = f64::from(bounds[0] + bounds[2] * 0.5);
                let start_y = f64::from(bounds[1] + bounds[3] * 0.5);
                let end_x = start_x + *dx;
                let end_y = start_y + *dy;
                pointer_position = Some((end_x, end_y));
                let trace = harness
                    .drag_pointer_timed(
                        start_x,
                        start_y,
                        end_x,
                        end_y,
                        steps.unwrap_or(ctx.drag_steps),
                        ctx.gpu_probe,
                    )
                    .map_err(|error| error.to_string())?;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(trace.max_ms);
                ctx.drag_timings.push(serde_json::json!({
                    "kind": "canvas",
                    "canvas_id": canvas_id,
                    "from": [start_x, start_y],
                    "to": [end_x, end_y],
                    "steps": trace.steps,
                    "p50_ms": trace.p50_ms,
                    "p95_ms": trace.p95_ms,
                    "max_ms": trace.max_ms,
                    "mean_ms": trace.mean_ms,
                    "layout_jitter_count": trace.layout_jitter_count,
                    "layout_overflow_steps": trace.layout_overflow_steps,
                    "gpu_p50_ms": trace.gpu_p50_ms,
                    "gpu_p95_ms": trace.gpu_p95_ms,
                    "timing_scope": trace.timing_scope,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            MeasureInteraction::DragWidget {
                label,
                dx,
                dy,
                steps,
            } => {
                let bounds = ame_ui::testing::resolve_widget_bounds_any(harness, label)?;
                let start_x = f64::from(bounds[0] + bounds[2] * 0.5);
                let start_y = f64::from(bounds[1] + bounds[3] * 0.5);
                let end_x = start_x + *dx;
                let end_y = start_y + *dy;
                pointer_position = Some((end_x, end_y));
                let trace = harness
                    .drag_pointer_timed(
                        start_x,
                        start_y,
                        end_x,
                        end_y,
                        steps.unwrap_or(ctx.drag_steps),
                        ctx.gpu_probe,
                    )
                    .map_err(|error| error.to_string())?;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(trace.max_ms);
                ctx.drag_timings.push(serde_json::json!({
                    "kind": "widget",
                    "label": label,
                    "from": [start_x, start_y],
                    "to": [end_x, end_y],
                    "steps": trace.steps,
                    "p50_ms": trace.p50_ms,
                    "p95_ms": trace.p95_ms,
                    "max_ms": trace.max_ms,
                    "mean_ms": trace.mean_ms,
                    "layout_jitter_count": trace.layout_jitter_count,
                    "layout_overflow_steps": trace.layout_overflow_steps,
                    "gpu_p50_ms": trace.gpu_p50_ms,
                    "gpu_p95_ms": trace.gpu_p95_ms,
                    "timing_scope": trace.timing_scope,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            MeasureInteraction::ScaleChange { scale_factor } => {
                if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor) {
                    return Err("scale change factors must be between 0.25 and 8".into());
                }
                let previous_scale = harness.scale_factor();
                let started = std::time::Instant::now();
                harness
                    .set_scale_factor(*scale_factor)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                let timing = serde_json::json!({
                    "from": previous_scale,
                    "to": scale_factor,
                    "viewport": [viewport.width, viewport.height],
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                });
                ctx.scale_change_timings.push(timing.clone());
                ctx.run_scale_changes.push(timing);
            }
            MeasureInteraction::SystemThemeChange { dark } => {
                let started = std::time::Instant::now();
                harness
                    .app_mut()
                    .on_event(&ame_ui::event::AmeEvent::SystemThemeChanged { dark: *dark });
                harness.refresh().map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.system_theme_timings.push(serde_json::json!({
                    "theme": if *dark { "dark" } else { "light" },
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::WindowFocusChange { focused } => {
                let started = std::time::Instant::now();
                let changed = harness
                    .set_window_focused(*focused)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.window_focus_timings.push(serde_json::json!({
                    "focused": focused,
                    "changed": changed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::AssertCursor(expected) => {
                let Some((x, y)) = pointer_position else {
                    return Err("--assert-cursor requires a preceding --pointer X,Y".into());
                };
                let actual = harness.cursor_icon_at(x, y);
                let expected = match expected.as_str() {
                    "col-resize" => "ew-resize",
                    "row-resize" => "ns-resize",
                    other => other,
                };
                let passed = actual == expected;
                *ctx.cursor_assertion_failed |= !passed;
                ctx.cursor_assertions.push(serde_json::json!({
                    "position": [x, y],
                    "expected": expected,
                    "actual": actual,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            MeasureInteraction::AssertImeCursorArea(expected) => {
                let actual = harness.ime_cursor_area_physical().ok_or_else(|| {
                    "--assert-ime-cursor-area requires a focused editable text field".to_owned()
                })?;
                let passed = actual
                    .iter()
                    .zip(expected)
                    .all(|(actual, expected)| (actual - expected).abs() <= 0.01);
                *ctx.ime_cursor_area_failed |= !passed;
                ctx.ime_cursor_area_assertions.push(serde_json::json!({
                    "expected": expected,
                    "actual": actual,
                    "tolerance_physical_pixels": 0.01,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            MeasureInteraction::AssertImeWithinCanvas(canvas_id) => {
                let assertion = super::super::measure_ime_assertions::ime_within_canvas(
                    harness, canvas_id, viewport,
                )?;
                *ctx.ime_cursor_area_failed |= assertion["passed"] != true;
                ctx.ime_cursor_area_assertions.push(assertion);
            }
            MeasureInteraction::AssertEscapeDelivery => {
                let assertion = super::super::measure_ime_assertions::escape_delivery(harness)?;
                *ctx.ime_cursor_area_failed |= assertion["passed"] != true;
                ctx.ime_cursor_area_assertions.push(assertion);
            }
            MeasureInteraction::DropFile(path) => {
                let Some((x, y)) = pointer_position else {
                    return Err("--drop-file requires a preceding --pointer X,Y".into());
                };
                let started = std::time::Instant::now();
                let accepted = harness
                    .drop_file(path, x, y)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.file_drop_timings.push(serde_json::json!({
                    "path": path,
                    "position": [x, y],
                    "accepted": accepted,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            MeasureInteraction::AssertImeAllowed(expected) => {
                let actual = harness.ime_allowed();
                let passed = actual == *expected;
                *ctx.ime_input_assertion_failed |= !passed;
                ctx.ime_input_assertions.push(serde_json::json!({
                    "kind": "allowed",
                    "expected": expected,
                    "actual": actual,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                }));
            }
            MeasureInteraction::AssertImePurpose(expected) => {
                let actual = harness.ime_purpose().ok_or_else(|| {
                    "--assert-ime-purpose requires a focused editable text field".to_owned()
                })?;
                let passed = actual == expected.as_str();
                *ctx.ime_input_assertion_failed |= !passed;
                ctx.ime_input_assertions.push(serde_json::json!({
                    "kind": "purpose",
                    "expected": expected,
                    "actual": actual,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                }));
            }
            MeasureInteraction::PinchZoom { scale } => {
                let Some((x, y)) = pointer_position else {
                    return Err("--pinch-zoom requires a preceding --pointer X,Y".into());
                };
                // Ame's gesture uses relative magnification: 1.25x becomes +0.25.
                let delta = scale - 1.0;
                let started = std::time::Instant::now();
                let consumed_phases = harness
                    .pinch_gesture_at(x, y, delta)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                *ctx.headless_frame_max_ms = ctx.headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                ctx.gesture_timings.push(serde_json::json!({
                    "kind": "pinch",
                    "scale": scale,
                    "delta": delta,
                    "position": [x, y],
                    "consumed_phases": consumed_phases,
                    "viewport": [viewport.width, viewport.height],
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
        }
    }
    Ok(())
}
