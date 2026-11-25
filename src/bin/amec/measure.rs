#[path = "measure_helpers.rs"]
mod measure_helpers;
use super::usage;
#[allow(unused_imports)]
use ame_ui::app::App;
#[allow(unused_imports)]
use ame_ui::lang::{AmeRuntime, compile_file};
use frame::measure_frame;
use measure_helpers::*;
#[allow(unused_imports)]
use std::path::PathBuf;

#[path = "measure_args.rs"]
mod measure_args;
use measure_args::{MeasureArgs, parse_measure_args};

pub(super) fn run(
    path: String,
    _source: String,
    runtime: AmeRuntime,
    compile_ms: f64,
    arguments: Vec<String>,
) -> Result<(), String> {
    let MeasureArgs {
        scales,
        viewports,
        snapshot_path,
        assets_dir,
        full_page,
        full_bleed,
        scroll_x,
        scroll_y,
        frames_dir,
        frame_count,
        frame_fps,
        baseline_path,
        approve_baseline_path,
        diff_path,
        pixel_threshold,
        max_changed_ratio,
        max_click_dispatch_ms,
        max_headless_frame_ms,
        max_overflows,
        max_clipped_text_pixels,
        no_overflow_labels,
        no_clip_labels,
        output_format,
        inspect_hud,
        injection_bindings,
        expected_window_title,
        centering_requests,
        bounds_requests,
        text_requests,
        mut text_assertion_failed,
        focus_requests,
        mut focus_assertion_failed,
        state_requests,
        mut state_assertion_failed,
        size_range_requests,
        mut size_range_failed,
        alignment_requests,
        overlap_requests,
        gap_requests,
        visual_alignment_requests,
        ink_centered_labels,
        ink_layout_centered_labels,
        visual_center_labels,
        visual_center_layout_labels,
        tracked_labels,
        stationary_labels,
        motion_labels,
        settled_labels,
        center_tolerance,
        bounds_tolerance,
        alignment_tolerance,
        overlap_tolerance,
        gap_tolerance,
        ink_center_tolerance,
        visual_center_tolerance,
        stationary_tolerance,
        motion_tolerance,
        settled_tolerance,
        interactions,
        mut pointer_timings,
        mut gesture_timings,
        mut focus_timings,
        sample_times_ms,
        scrolls,
        minimum_window_size,
        mut first_runtime,
        mut compile_ms_total,
        mut build_layout_ms,
        mut initial_build_max_ms,
        mut headless_frame_max_ms,
        mut action_timings,
        mut click_timings,
        mut type_timings,
        mut key_press_timings,
        mut scale_change_timings,
        mut system_theme_timings,
        mut window_focus_timings,
        mut cursor_assertions,
        mut ime_cursor_area_assertions,
        mut file_drop_timings,
        mut ime_input_assertions,
        mut window_title_assertions,
        mut scroll_timings,
    } = parse_measure_args(arguments, runtime, compile_ms)?;

    let mut reports = Vec::with_capacity(viewports.len() * scales.len());
    // REQ-425: frames are captured once from the first (primary) viewport/scale
    // harness so the requested `frame_0000.png ...` names stay unambiguous.
    let mut frames_summary: Option<serde_json::Value> = None;
    let mut regression_failed = false;
    let mut centering_failed = false;
    let mut bounds_failed = false;
    let mut alignment_failed = false;
    let mut overlap_failed = false;
    let mut gap_failed = false;
    let mut stationary_failed = false;
    let mut motion_failed = false;
    let mut settled_failed = false;
    let mut click_budget_failed = false;
    let mut cursor_assertion_failed = false;
    let mut ime_cursor_area_failed = false;
    let mut ime_input_assertion_failed = false;
    let mut window_title_assertion_failed = false;
    let mut overflow_budget_failed = false;
    let mut overflow_assertion_failed = false;
    let mut paint_clip_assertion_failed = false;
    let mut text_clip_budget_failed = false;
    let mut visual_center_failed = false;
    for viewport in viewports.iter().copied() {
        let within_minimum_window_size =
            viewport_within_minimum_size(viewport, minimum_window_size);
        for scale in scales.iter().copied() {
            let mut runtime = if let Some(runtime) = first_runtime.take() {
                runtime
            } else {
                let started = std::time::Instant::now();
                // REQ-410: re-compiling for each additional viewport/sweep
                // must expand `import` declarations just like the initial
                // `amec measure` compile does; `compile(&path, &source)` sees
                // only the root file and fails on `import "..."`.
                let runtime = crate::compile_headless(&path)?;
                compile_ms_total += started.elapsed().as_secs_f64() * 1000.0;
                runtime
            };
            if let Some(dir) = assets_dir.as_ref() {
                register_assets_dir(&mut runtime, dir)?;
            }
            let started = std::time::Instant::now();
            for (name, raw) in &injection_bindings {
                let value = parse_binding_value(raw);
                runtime
                    .set_binding(name, value)
                    .map_err(|diagnostic| format!("--bindings `{name}`: {diagnostic}"))?;
            }
            let mut harness =
                ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, scale)
                    .map_err(|error| error.to_string())?;
            if full_bleed {
                harness
                    .set_full_bleed(true)
                    .map_err(|error| error.to_string())?;
            }
            let mut run_scale_changes = Vec::new();
            let mut pointer_position = None;
            let initial_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
            build_layout_ms += initial_frame_ms;
            initial_build_max_ms = initial_build_max_ms.max(initial_frame_ms);
            if !sample_times_ms.is_empty() {
                harness.reset_animation_clock();
            }
            for interaction in &interactions {
                match interaction {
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_ms + rebuild_ms);
                        action_timings.push(serde_json::json!({
                            "action": action,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_ms": dispatch_ms,
                            "rebuild_ms": rebuild_ms,
                        }));
                    }
                    MeasureInteraction::Click(label) => {
                        let target = harness.find_interactive(label).ok_or_else(|| {
                            format!("could not find an interactive target labeled `{label}`")
                        })?;
                        let started = std::time::Instant::now();
                        let activated = harness
                            .click_interactive(target)
                            .map_err(|error| error.to_string())?;
                        if !activated {
                            return Err(format!(
                                "interactive target `{label}` could not be activated"
                            ));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        if max_click_dispatch_ms
                            .is_some_and(|budget| dispatch_and_rebuild_ms > budget)
                        {
                            click_budget_failed = true;
                        }
                        click_timings.push(serde_json::json!({
                            "label": label,
                            "target": target,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::Type { field, text } => {
                        let started = std::time::Instant::now();
                        let changed = harness
                            .type_text_in_field(field, text)
                            .map_err(|error| error.to_string())?;
                        if !changed {
                            return Err(format!(
                                "text input `{field}` did not accept the supplied text"
                            ));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        type_timings.push(serde_json::json!({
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
                        let started = std::time::Instant::now();
                        let handled = harness
                            .press_text_key_in_field(field, key, *modifiers)
                            .map_err(|error| error.to_string())?;
                        if !handled {
                            return Err(format!("text input `{field}` did not handle key `{key}`"));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        key_press_timings.push(serde_json::json!({
                            "field": field,
                            "key": key,
                            "modifiers": modifiers,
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        focus_timings.push(serde_json::json!({
                            "direction": if *reverse { "previous" } else { "next" },
                            "focus_changed": changed,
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        pointer_timings.push(serde_json::json!({
                            "position": [x, y],
                            "hover_changed": hover_changed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::ScaleChange { scale_factor } => {
                        if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor) {
                            return Err("scale change factors must be between 0.25 and 8".into());
                        }
                        let previous_scale = harness.scale_factor();
                        let started = std::time::Instant::now();
                        // Re-run layout at the new logical-to-physical scale, just as a DPI change requires.
                        harness
                            .set_scale_factor(*scale_factor)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        let timing = serde_json::json!({
                            "from": previous_scale,
                            "to": scale_factor,
                            "viewport": [viewport.width, viewport.height],
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        });
                        scale_change_timings.push(timing.clone());
                        run_scale_changes.push(timing);
                    }
                    MeasureInteraction::SystemThemeChange { dark } => {
                        let started = std::time::Instant::now();
                        harness
                            .app_mut()
                            .on_event(&ame_ui::event::AmeEvent::SystemThemeChanged { dark: *dark });
                        harness.refresh().map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        system_theme_timings.push(serde_json::json!({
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        window_focus_timings.push(serde_json::json!({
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
                        cursor_assertion_failed |= !passed;
                        cursor_assertions.push(serde_json::json!({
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
                            "--assert-ime-cursor-area requires a focused editable text field"
                                .to_owned()
                        })?;
                        let passed = actual
                            .iter()
                            .zip(expected)
                            .all(|(actual, expected)| (actual - expected).abs() <= 0.01);
                        ime_cursor_area_failed |= !passed;
                        ime_cursor_area_assertions.push(serde_json::json!({
                            "expected": expected,
                            "actual": actual,
                            "tolerance_physical_pixels": 0.01,
                            "passed": passed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                        }));
                    }
                    MeasureInteraction::AssertImeWithinCanvas(canvas_id) => {
                        let area = harness.ime_cursor_area().ok_or_else(|| {
                            "--assert-ime-in-canvas requires a focused editable text field"
                                .to_owned()
                        })?;
                        fn find_canvas(
                            node: &ame_ui::view::ViewNode,
                            wanted: &str,
                        ) -> Option<ame_ui::view::ViewId> {
                            if let ame_ui::view::ViewKind::Canvas { canvas_id } = &node.kind
                                && (wanted == "*" || canvas_id == wanted)
                            {
                                return Some(node.id);
                            }
                            node.children.iter().find_map(|child| find_canvas(child, wanted))
                        }
                        let canvas = find_canvas(&harness.tree().root, &canvas_id).ok_or_else(|| {
                            format!("no canvas `{canvas_id}` found for IME boundary assertion")
                        })?;
                        let [cx, cy, cw, ch] = harness
                            .layout_bounds(canvas)
                            .ok_or_else(|| "canvas has no measured bounds".to_owned())?;
                        let canvas_rect = [
                            f64::from(cx),
                            f64::from(cy),
                            f64::from(cw),
                            f64::from(ch),
                        ];
                        let within = harness.ime_cursor_area_within(canvas_rect);
                        ime_cursor_area_failed |= !within;
                        ime_cursor_area_assertions.push(serde_json::json!({
                            "kind": "ime_within_canvas",
                            "canvas": canvas_id,
                            "area": area,
                            "canvas_rect": canvas_rect,
                            "viewport": [viewport.width, viewport.height],
                            "passed": within,
                        }));
                    }
                    MeasureInteraction::AssertEscapeDelivery => {
                        let before = harness.app_key_event_count();
                        harness
                            .press_key(
                                "Named(Escape)",
                                ame_ui::event::KeyModifiers::default(),
                            )
                            .map_err(|error| error.to_string())?;
                        let after = harness.app_key_event_count();
                        let delivered = after > before;
                        ime_cursor_area_failed |= !delivered;
                        ime_cursor_area_assertions.push(serde_json::json!({
                            "kind": "escape_delivery",
                            "app_key_events_before": before,
                            "app_key_events_after": after,
                            "passed": delivered,
                        }));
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        file_drop_timings.push(serde_json::json!({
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
                        ime_input_assertion_failed |= !passed;
                        ime_input_assertions.push(serde_json::json!({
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
                        ime_input_assertion_failed |= !passed;
                        ime_input_assertions.push(serde_json::json!({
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
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        gesture_timings.push(serde_json::json!({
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
            // Read after interactions because the app may derive its title from state.
            // This mirrors the native runtime's base title plus unsaved marker policy.
            let actual_window_title = harness.window_title();
            if let Some(expected) = &expected_window_title {
                let passed = actual_window_title.as_deref() == Some(expected.as_str());
                window_title_assertion_failed |= !passed;
                window_title_assertions.push(serde_json::json!({
                    "expected": expected,
                    "actual": actual_window_title,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            let final_scale = harness.scale_factor();
            for [x, y, delta_x, delta_y] in scrolls.iter().copied() {
                let started = std::time::Instant::now();
                let consumed = harness
                    .scroll_at(x, y, delta_x, delta_y, true)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                scroll_timings.push(serde_json::json!({
                    "position": [x, y], "delta": [delta_x, delta_y], "consumed": consumed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            if let Some(offset) = scroll_y {
                if let Some((actual, viewport_height, max_offset)) = harness
                    .set_primary_scroll_y(offset)
                    .map_err(|error| error.to_string())?
                {
                    scroll_timings.push(serde_json::json!({
                        "kind": "absolute_y",
                        "requested": offset,
                        "actual": actual,
                        "viewport_height": viewport_height,
                        "max_offset": max_offset,
                        "viewport": [viewport.width, viewport.height],
                        "scale_factor": harness.scale_factor(),
                    }));
                } else {
                    return Err("--scroll-y requires a vertical ScrollView".into());
                }
            }
            if let Some(offset) = scroll_x {
                if let Some((actual, viewport_width, max_offset)) = harness
                    .set_primary_scroll_x(offset)
                    .map_err(|error| error.to_string())?
                {
                    scroll_timings.push(serde_json::json!({
                        "kind": "absolute_x",
                        "requested": offset,
                        "actual": actual,
                        "viewport_width": viewport_width,
                        "max_offset": max_offset,
                        "viewport": [viewport.width, viewport.height],
                        "scale_factor": harness.scale_factor(),
                    }));
                } else {
                    return Err("--scroll-x requires a horizontal scroll view".into());
                }
            }
            if sample_times_ms.is_empty() {
                let frame = measure_frame(
                    &mut harness,
                    viewport,
                    final_scale,
                    None,
                    &snapshot_path,
                    full_page,
                    &baseline_path,
                    &approve_baseline_path,
                    &diff_path,
                    pixel_threshold,
                    max_changed_ratio,
                    &centering_requests,
                    center_tolerance,
                    &bounds_requests,
                    bounds_tolerance,
                    &text_requests,
                    &mut text_assertion_failed,
                    &focus_requests,
                    &mut focus_assertion_failed,
                    &state_requests,
                    &mut state_assertion_failed,
                    &size_range_requests,
                    &mut size_range_failed,
                    &alignment_requests,
                    &overlap_requests,
                    &gap_requests,
                    &visual_alignment_requests,
                    alignment_tolerance,
                    overlap_tolerance,
                    gap_tolerance,
                    &mut alignment_failed,
                    &mut overlap_failed,
                    &mut gap_failed,
                    &ink_centered_labels,
                    &ink_layout_centered_labels,
                    ink_center_tolerance,
                    &visual_center_labels,
                    &visual_center_layout_labels,
                    visual_center_tolerance,
                    &mut visual_center_failed,
                    &mut regression_failed,
                    &mut centering_failed,
                    &mut bounds_failed,
                    max_overflows,
                    max_clipped_text_pixels,
                    &no_overflow_labels,
                    &no_clip_labels,
                    &mut overflow_budget_failed,
                    &mut overflow_assertion_failed,
                    &mut paint_clip_assertion_failed,
                    &mut text_clip_budget_failed,
                )?;
                reports.push(serde_json::json!({
                    "viewport": [viewport.width, viewport.height],
                    "window_title": actual_window_title,
                    "within_minimum_window_size": within_minimum_window_size,
                    "initial_scale_factor": scale,
                    "scale_factor": final_scale,
                    "scale_changes": run_scale_changes,
                    "initial_build_layout_record_ms": initial_frame_ms,
                    "report": frame["report"],
                    "diagnostics_ms": frame["diagnostics_ms"],
                    "visual_regression": frame["visual_regression"],
                    "center_assertions": frame["center_assertions"],
                    "bounds_assertions": frame["bounds_assertions"],
                    "text_assertions": frame["text_assertions"],
                    "focus_assertions": frame["focus_assertions"],
                    "state_assertions": frame["state_assertions"],
                    "size_range_assertions": frame["size_range_assertions"],
                    "alignment_assertions": frame["alignment_assertions"],
                    "overlap_assertions": frame["overlap_assertions"],
                    "gap_assertions": frame["gap_assertions"],
                    "visual_alignment_assertions": frame["visual_alignment_assertions"],
                    "ink_center_assertions": frame["ink_center_assertions"],
                    "ink_layout_center_assertions": frame["ink_layout_center_assertions"],
                    "visual_center_assertions": frame["visual_center_assertions"],
                    "layout_assertions": frame["layout_assertions"],
                    "overflow_assertions": frame["overflow_assertions"],
                    "paint_clip_assertions": frame["paint_clip_assertions"],
                    "text_clip_assertions": frame["text_clip_assertions"],
                }));
            } else {
                let mut previous_ms = 0;
                let mut samples = Vec::with_capacity(sample_times_ms.len());
                for sample_ms in &sample_times_ms {
                    let sample_started = std::time::Instant::now();
                    harness
                        .advance_animation_time(std::time::Duration::from_millis(
                            sample_ms - previous_ms,
                        ))
                        .map_err(|error| error.to_string())?;
                    let sample_frame_ms = sample_started.elapsed().as_secs_f64() * 1000.0;
                    headless_frame_max_ms = headless_frame_max_ms.max(sample_frame_ms);
                    previous_ms = *sample_ms;
                    let frame = measure_frame(
                        &mut harness,
                        viewport,
                        final_scale,
                        Some(*sample_ms),
                        &snapshot_path,
                        full_page,
                        &baseline_path,
                        &approve_baseline_path,
                        &diff_path,
                        pixel_threshold,
                        max_changed_ratio,
                        &centering_requests,
                        center_tolerance,
                        &bounds_requests,
                        bounds_tolerance,
                        &text_requests,
                        &mut text_assertion_failed,
                        &focus_requests,
                        &mut focus_assertion_failed,
                        &state_requests,
                        &mut state_assertion_failed,
                        &size_range_requests,
                        &mut size_range_failed,
                        &alignment_requests,
                        &overlap_requests,
                        &gap_requests,
                        &visual_alignment_requests,
                        alignment_tolerance,
                        overlap_tolerance,
                        gap_tolerance,
                        &mut alignment_failed,
                        &mut overlap_failed,
                        &mut gap_failed,
                        &ink_centered_labels,
                        &ink_layout_centered_labels,
                        ink_center_tolerance,
                        &visual_center_labels,
                        &visual_center_layout_labels,
                        visual_center_tolerance,
                        &mut visual_center_failed,
                        &mut regression_failed,
                        &mut centering_failed,
                        &mut bounds_failed,
                        max_overflows,
                        max_clipped_text_pixels,
                        &no_overflow_labels,
                        &no_clip_labels,
                        &mut overflow_budget_failed,
                        &mut overflow_assertion_failed,
                        &mut paint_clip_assertion_failed,
                        &mut text_clip_budget_failed,
                    )?;
                    samples.push(serde_json::json!({"time_ms": sample_ms, "frame_ms": sample_frame_ms, "frame": frame}));
                }
                let (stationary_results, stationary_match) =
                    stationary_assertions(&samples, &stationary_labels, stationary_tolerance);
                stationary_failed |= !stationary_match;
                let (motion_results, motion_match) =
                    motion_assertions(&samples, &motion_labels, motion_tolerance);
                motion_failed |= !motion_match;
                let (settled_results, settled_match) =
                    settled_assertions(&samples, &settled_labels, settled_tolerance);
                settled_failed |= !settled_match;
                reports.push(serde_json::json!({"viewport": [viewport.width, viewport.height], "window_title": actual_window_title, "within_minimum_window_size": within_minimum_window_size, "initial_scale_factor": scale, "scale_factor": final_scale, "scale_changes": run_scale_changes, "initial_build_layout_record_ms": initial_frame_ms, "animation_samples": samples, "stationary_assertions": stationary_results, "motion_assertions": motion_results, "settled_assertions": settled_results}));
            }
            if frames_summary.is_none() {
                if let Some(dir) = frames_dir.as_ref() {
                    frames_summary = Some(write_frame_sequence(
                        &mut harness,
                        dir,
                        frame_count,
                        frame_fps,
                    )?);
                }
            }
        }
    }
    let headless_frame_budget_passed =
        max_headless_frame_ms.is_none_or(|budget| headless_frame_max_ms <= budget);
    build_measurement_output(
        &viewports,
        max_click_dispatch_ms,
        max_headless_frame_ms,
        output_format,
        inspect_hud,
        text_assertion_failed,
        focus_assertion_failed,
        state_assertion_failed,
        size_range_failed,
        &tracked_labels,
        &pointer_timings,
        &gesture_timings,
        &focus_timings,
        &sample_times_ms,
        &frames_summary,
        &scrolls,
        &minimum_window_size,
        compile_ms_total,
        build_layout_ms,
        headless_frame_max_ms,
        &action_timings,
        &click_timings,
        &type_timings,
        &key_press_timings,
        &scale_change_timings,
        &system_theme_timings,
        &window_focus_timings,
        &cursor_assertions,
        &ime_cursor_area_assertions,
        &file_drop_timings,
        &ime_input_assertions,
        &window_title_assertions,
        &scroll_timings,
        &mut reports,
        regression_failed,
        centering_failed,
        bounds_failed,
        alignment_failed,
        overlap_failed,
        gap_failed,
        stationary_failed,
        motion_failed,
        settled_failed,
        click_budget_failed,
        cursor_assertion_failed,
        ime_cursor_area_failed,
        ime_input_assertion_failed,
        window_title_assertion_failed,
        overflow_budget_failed,
        overflow_assertion_failed,
        paint_clip_assertion_failed,
        text_clip_budget_failed,
        visual_center_failed,
        headless_frame_budget_passed,
    )?;
    Ok(())
}

#[path = "measure_tail.rs"]
mod measure_tail;
pub(crate) use measure_tail::*;
#[path = "measure/assertions.rs"]
mod assertions;
#[path = "measure/frame.rs"]
mod frame;
#[path = "measure/summary.rs"]
mod summary;
