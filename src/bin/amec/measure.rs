#[path = "measure_helpers.rs"]
pub(super) mod measure_helpers;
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

fn parse_click_point(point: &str) -> Option<(f64, f64)> {
    let (x, y) = point.split_once(',')?;
    let (x, y) = (x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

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
        find_min_width,
        snapshot_path,
        report_html_path,
        assets_dir,
        full_page,
        full_bleed,
        scroll_x,
        scroll_y,
        frames_dir,
        scenario_path,
        scenario_dir,
        sweep_scroll_dir,
        frame_count,
        frame_fps,
        baseline_path,
        baseline_masks,
        approve_baseline_path,
        diff_path,
        pixel_threshold,
        max_changed_ratio,
        max_click_dispatch_ms,
        max_headless_frame_ms,
        max_overflows,
        max_clipped_text_pixels,
        quality_options,
        no_overflow_labels,
        no_clip_labels,
        output_format,
        inspect_hud,
        list_targets,
        injection_bindings,
        expected_window_title,
        centering_requests,
        bounds_requests,
        region_color_requests,
        text_requests,
        mut text_assertion_failed,
        focus_requests,
        mut focus_assertion_failed,
        probe_focus_order,
        focus_order_expectations,
        mut focus_order_failed,
        target_state_requests,
        mut target_state_assertion_failed,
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
        mut drag_timings,
        drag_steps,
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
        translation_sources,
    } = parse_measure_args(arguments, runtime, compile_ms)?;

    if let Some(search_spec) = find_min_width {
        let base_height = viewports.first().map_or(800, |v| v.height);
        let scale = scales.first().copied().unwrap_or(1.0);
        let mut first_rt = first_runtime;
        let (result, found) = min_width::search_min_width(&search_spec, |candidate_width| {
            let vp = ame_ui::app::Viewport {
                width: candidate_width,
                height: base_height,
            };
            let mut runtime = if let Some(rt) = first_rt.take() {
                rt
            } else {
                ame_ui::lang::compile(&path, &_source).map_err(|e| e.to_string())?
            };
            if let Some(dir) = assets_dir.as_deref() {
                register_assets_dir(&mut runtime, dir)?;
            }
            for (name, raw) in &injection_bindings {
                let value = if matches!(runtime.state(name), Some(ame_ui::lang::Value::String(_))) {
                    ame_ui::lang::Value::String(raw.clone())
                } else {
                    parse_binding_value(raw)
                };
                runtime
                    .set_binding(name, value)
                    .map_err(|diagnostic| format!("--bindings `{name}`: {diagnostic}"))?;
            }
            let mut harness =
                ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, vp, scale)
                    .map_err(|e| e.to_string())?;
            let mut local_text_failed = false;
            let mut local_focus_failed = false;
            let mut local_focus_order_failed = false;
            let mut local_target_state_failed = false;
            let mut local_state_failed = false;
            let mut local_size_range_failed = false;
            let mut local_alignment_failed = false;
            let mut local_overlap_failed = false;
            let mut local_gap_failed = false;
            let mut local_visual_center_failed = false;
            let mut local_regression_failed = false;
            let mut local_centering_failed = false;
            let mut local_bounds_failed = false;
            let mut local_region_color_failed = false;
            let mut local_overflow_budget_failed = false;
            let mut local_overflow_assertion_failed = false;
            let mut local_paint_clip_failed = false;
            let mut local_text_clip_budget_failed = false;
            let frame = measure_frame(
                &mut harness,
                vp,
                scale,
                None,
                &None,
                None,
                false,
                &None,
                &[],
                &None,
                &None,
                pixel_threshold,
                max_changed_ratio,
                &centering_requests,
                center_tolerance,
                &bounds_requests,
                bounds_tolerance,
                &region_color_requests,
                &text_requests,
                &mut local_text_failed,
                &focus_requests,
                &mut local_focus_failed,
                false,
                &[],
                &mut local_focus_order_failed,
                &target_state_requests,
                &mut local_target_state_failed,
                &state_requests,
                &mut local_state_failed,
                &size_range_requests,
                &mut local_size_range_failed,
                &alignment_requests,
                &overlap_requests,
                &gap_requests,
                &visual_alignment_requests,
                alignment_tolerance,
                overlap_tolerance,
                gap_tolerance,
                &mut local_alignment_failed,
                &mut local_overlap_failed,
                &mut local_gap_failed,
                &ink_centered_labels,
                &ink_layout_centered_labels,
                ink_center_tolerance,
                &visual_center_labels,
                &visual_center_layout_labels,
                visual_center_tolerance,
                &mut local_visual_center_failed,
                &mut local_regression_failed,
                &mut local_centering_failed,
                &mut local_bounds_failed,
                &mut local_region_color_failed,
                max_overflows,
                max_clipped_text_pixels,
                &quality_options,
                &no_overflow_labels,
                &no_clip_labels,
                &mut local_overflow_budget_failed,
                &mut local_overflow_assertion_failed,
                &mut local_paint_clip_failed,
                &mut local_text_clip_budget_failed,
            )?;
            let mut failures = Vec::new();
            for (flag, name) in [
                (local_overflow_budget_failed, "max_overflows"),
                (local_text_clip_budget_failed, "max_clipped_text_pixels"),
                (local_overflow_assertion_failed, "assert_no_overflow"),
                (local_paint_clip_failed, "assert_no_clip"),
                (local_text_failed, "assert_text"),
                (local_focus_failed, "assert_focused"),
                (local_focus_order_failed, "focus_order"),
                (local_target_state_failed, "assert_target_state"),
                (local_state_failed, "assert_state"),
                (local_size_range_failed, "assert_size_range"),
                (local_alignment_failed, "assert_aligned"),
                (local_overlap_failed, "assert_no_overlap"),
                (local_gap_failed, "assert_gap"),
                (local_centering_failed, "assert_centered"),
                (local_bounds_failed, "assert_bounds"),
                (local_visual_center_failed, "assert_visual_center"),
                (local_regression_failed, "quality_audits"),
            ] {
                if flag {
                    failures.push(name.to_owned());
                }
            }
            let overflows = frame["layout_assertions"]["observed"].as_u64().unwrap_or(0) as usize;
            let clipped_text_pixels = frame["text_clip_assertions"]["observed"]
                .as_u64()
                .unwrap_or(0);
            Ok(min_width::WidthSample {
                width: candidate_width,
                height: base_height,
                scale,
                passed: failures.is_empty(),
                overflows,
                clipped_text_pixels,
                failures,
            })
        })?;
        if output_format != "quiet" {
            println!(
                "{}",
                serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
            );
        }
        if !found {
            return Err(format!(
                "no viewport width in {}..={} satisfied all requested assertions",
                search_spec.min, search_spec.max
            ));
        }
        return Ok(());
    }
    let mut reports = Vec::with_capacity(viewports.len() * scales.len());
    // REQ-425: frames are captured once from the first (primary) viewport/scale
    // harness so the requested `frame_0000.png ...` names stay unambiguous.
    let mut frames_summary: Option<serde_json::Value> = None;
    let mut scenario_report: Option<serde_json::Value> = None;
    let mut regression_failed = false;
    let mut centering_failed = false;
    let mut bounds_failed = false;
    let mut region_color_failed = false;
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
                let runtime =
                    crate::compile_headless_with_translations(&path, &translation_sources)?;
                compile_ms_total += started.elapsed().as_secs_f64() * 1000.0;
                runtime
            };
            if let Some(dir) = assets_dir.as_ref() {
                register_assets_dir(&mut runtime, dir)?;
            }
            let started = std::time::Instant::now();
            for (name, raw) in &injection_bindings {
                let value = if matches!(runtime.state(name), Some(ame_ui::lang::Value::String(_))) {
                    ame_ui::lang::Value::String(raw.clone())
                } else {
                    parse_binding_value(raw)
                };
                let list_len = match &value {
                    ame_ui::lang::Value::List(items) => Some(items.len()),
                    _ => None,
                };
                runtime
                    .set_binding(name, value)
                    .map_err(|diagnostic| format!("--bindings `{name}`: {diagnostic}"))?;
                if let Some(len) = list_len
                    && runtime.virtual_list_size(name).is_some()
                {
                    runtime.set_virtual_list_size(name, len);
                }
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
            let initial_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
            build_layout_ms += initial_frame_ms;
            initial_build_max_ms = initial_build_max_ms.max(initial_frame_ms);
            if !sample_times_ms.is_empty() {
                harness.reset_animation_clock();
            }
            interactions::run_measure_interactions(
                &mut harness,
                &interactions,
                &mut interactions::MeasureInteractionRun {
                    source: &_source,
                    viewport,
                    max_click_dispatch_ms,
                    headless_frame_max_ms: &mut headless_frame_max_ms,
                    click_budget_failed: &mut click_budget_failed,
                    cursor_assertion_failed: &mut cursor_assertion_failed,
                    ime_cursor_area_failed: &mut ime_cursor_area_failed,
                    ime_input_assertion_failed: &mut ime_input_assertion_failed,
                    pointer_timings: &mut pointer_timings,
                    drag_timings: &mut drag_timings,
                    drag_steps,
                    gpu_probe: quality_options.gpu_probe,
                    gesture_timings: &mut gesture_timings,
                    focus_timings: &mut focus_timings,
                    action_timings: &mut action_timings,
                    click_timings: &mut click_timings,
                    type_timings: &mut type_timings,
                    key_press_timings: &mut key_press_timings,
                    scale_change_timings: &mut scale_change_timings,
                    run_scale_changes: &mut run_scale_changes,
                    system_theme_timings: &mut system_theme_timings,
                    window_focus_timings: &mut window_focus_timings,
                    cursor_assertions: &mut cursor_assertions,
                    ime_cursor_area_assertions: &mut ime_cursor_area_assertions,
                    file_drop_timings: &mut file_drop_timings,
                    ime_input_assertions: &mut ime_input_assertions,
                },
            )?;
            if scenario_report.is_none()
                && let Some(path) = scenario_path.as_deref()
            {
                scenario_report = Some(scenario::run_scenario(
                    &mut harness,
                    &_source,
                    viewport,
                    drag_steps,
                    quality_options.gpu_probe,
                    path,
                    scenario_dir.as_deref(),
                )?);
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
            if list_targets {
                let payload =
                    super::agent_cli::build_list_targets_payload(&path, &_source, &harness);
                super::agent_cli::print_json(&payload);
                if !target_state_requests.is_empty() {
                    let targets = payload["targets"].as_array().map_or(&[][..], Vec::as_slice);
                    let (_, passed) = target_state_assertions(targets, &target_state_requests);
                    if !passed {
                        return Err("one or more requested target-state assertions failed".into());
                    }
                }
                return Ok(());
            }
            if sample_times_ms.is_empty() {
                let frame = measure_frame(
                    &mut harness,
                    viewport,
                    final_scale,
                    None,
                    &snapshot_path,
                    sweep_scroll_dir.as_deref(),
                    full_page,
                    &baseline_path,
                    &baseline_masks,
                    &approve_baseline_path,
                    &diff_path,
                    pixel_threshold,
                    max_changed_ratio,
                    &centering_requests,
                    center_tolerance,
                    &bounds_requests,
                    bounds_tolerance,
                    &region_color_requests,
                    &text_requests,
                    &mut text_assertion_failed,
                    &focus_requests,
                    &mut focus_assertion_failed,
                    probe_focus_order,
                    &focus_order_expectations,
                    &mut focus_order_failed,
                    &target_state_requests,
                    &mut target_state_assertion_failed,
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
                    &mut region_color_failed,
                    max_overflows,
                    max_clipped_text_pixels,
                    &quality_options,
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
                    "region_color_assertions": frame["region_color_assertions"],
                    "text_assertions": frame["text_assertions"],
                    "focus_assertions": frame["focus_assertions"],
                    "focus_order_probe": frame["focus_order_probe"],
                    "target_state_assertions": frame["target_state_assertions"],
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
                    "quality_assertions": frame["quality_assertions"],
                    "contrast_audit": frame["contrast_audit"],
                    "a11y_audit": frame["a11y_audit"],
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
                        sweep_scroll_dir.as_deref(),
                        full_page,
                        &baseline_path,
                        &baseline_masks,
                        &approve_baseline_path,
                        &diff_path,
                        pixel_threshold,
                        max_changed_ratio,
                        &centering_requests,
                        center_tolerance,
                        &bounds_requests,
                        bounds_tolerance,
                        &region_color_requests,
                        &text_requests,
                        &mut text_assertion_failed,
                        &focus_requests,
                        &mut focus_assertion_failed,
                        probe_focus_order,
                        &focus_order_expectations,
                        &mut focus_order_failed,
                        &target_state_requests,
                        &mut target_state_assertion_failed,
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
                        &mut region_color_failed,
                        max_overflows,
                        max_clipped_text_pixels,
                        &quality_options,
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
            if frames_summary.is_none()
                && let Some(dir) = frames_dir.as_ref()
            {
                frames_summary = Some(write_frame_sequence(
                    &mut harness,
                    dir,
                    frame_count,
                    frame_fps,
                )?);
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
        report_html_path.as_deref(),
        &path,
        inspect_hud,
        text_assertion_failed,
        focus_assertion_failed,
        focus_order_failed,
        target_state_assertion_failed,
        state_assertion_failed,
        size_range_failed,
        &tracked_labels,
        &pointer_timings,
        &drag_timings,
        &gesture_timings,
        &focus_timings,
        &sample_times_ms,
        &frames_summary,
        &scenario_report,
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
        region_color_failed,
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
#[path = "measure/focus_order.rs"]
mod focus_order;
#[path = "measure/frame.rs"]
mod frame;
#[path = "measure/interactions.rs"]
mod interactions;
#[path = "measure/min_width.rs"]
pub(crate) mod min_width;
#[path = "measure/quality_audits.rs"]
pub(crate) mod quality_audits;
#[path = "measure/scenario.rs"]
mod scenario;
#[path = "measure/summary.rs"]
mod summary;
pub(crate) use quality_audits::QualityAuditOptions;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_targets_reflects_state_after_action() {
        let source = r#"
app TargetsAfterAction {
  window { title: "Targets after action" size: 480, 240 min_size: 320, 180 }
  bind page: String = "home";
  action open_settings { page = "settings"; }
  action noop;
  view {
    If(page == "home") {
      Button("Open settings", action: open_settings)
    } else {
      VStack(spacing: 8) {
        Text("Settings page")
        Button("Save settings", action: noop)
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("targets_after_action.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 480,
            height: 240,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let mut headless_frame_max_ms = 0.0;
        let mut click_budget_failed = false;
        let mut cursor_assertion_failed = false;
        let mut ime_cursor_area_failed = false;
        let mut ime_input_assertion_failed = false;
        let mut pointer_timings = Vec::new();
        let mut drag_timings = Vec::new();
        let mut gesture_timings = Vec::new();
        let mut focus_timings = Vec::new();
        let mut action_timings = Vec::new();
        let mut click_timings = Vec::new();
        let mut type_timings = Vec::new();
        let mut key_press_timings = Vec::new();
        let mut scale_change_timings = Vec::new();
        let mut run_scale_changes = Vec::new();
        let mut system_theme_timings = Vec::new();
        let mut window_focus_timings = Vec::new();
        let mut cursor_assertions = Vec::new();
        let mut ime_cursor_area_assertions = Vec::new();
        let mut file_drop_timings = Vec::new();
        let mut ime_input_assertions = Vec::new();
        interactions::run_measure_interactions(
            &mut harness,
            &[MeasureInteraction::Action("open_settings".to_owned())],
            &mut interactions::MeasureInteractionRun {
                source,
                viewport,
                max_click_dispatch_ms: None,
                headless_frame_max_ms: &mut headless_frame_max_ms,
                click_budget_failed: &mut click_budget_failed,
                cursor_assertion_failed: &mut cursor_assertion_failed,
                ime_cursor_area_failed: &mut ime_cursor_area_failed,
                ime_input_assertion_failed: &mut ime_input_assertion_failed,
                pointer_timings: &mut pointer_timings,
                drag_timings: &mut drag_timings,
                drag_steps: 1,
                gpu_probe: false,
                gesture_timings: &mut gesture_timings,
                focus_timings: &mut focus_timings,
                action_timings: &mut action_timings,
                click_timings: &mut click_timings,
                type_timings: &mut type_timings,
                key_press_timings: &mut key_press_timings,
                scale_change_timings: &mut scale_change_timings,
                run_scale_changes: &mut run_scale_changes,
                system_theme_timings: &mut system_theme_timings,
                window_focus_timings: &mut window_focus_timings,
                cursor_assertions: &mut cursor_assertions,
                ime_cursor_area_assertions: &mut ime_cursor_area_assertions,
                file_drop_timings: &mut file_drop_timings,
                ime_input_assertions: &mut ime_input_assertions,
            },
        )
        .unwrap();
        let payload = crate::agent_cli::build_list_targets_payload(
            "targets_after_action.ame",
            source,
            &harness,
        );
        assert_eq!(payload["bindings"]["page"], "settings");
        let targets = payload["targets"].as_array().unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0]["label"], "Save settings");
        assert_eq!(targets[0]["action"], "noop");
        assert!(targets[0]["bounds"].as_array().unwrap().len() == 4);
    }

    #[test]
    fn list_targets_includes_virtual_list_rows_from_injected_bindings() {
        let source = r#"
app VirtualListVariableProbe {
  window { title: "Virtual list repro" size: 640, 480 min_size: 320, 240 }
  record Row { id: String; name: String; kind: String; }
  bind rows: List<Row> = [];
  action open_row;
  view {
    Padding(16) {
      VStack(spacing: 8) {
        Text("Virtual List Probe")
        VirtualList(rows, row, key: id, height: 240, row_height: 64, overscan: 4, variable_height: true) {
          HStack(spacing: 8, align_items: center) {
            IconButton("chevron_right", action: open_row)
            VStack(spacing: 4) {
              Button("{row.name}", action: open_row)
              Caption("{row.kind}")
            }
          }
        }
      }
    }
  }
}
"#;
        let mut runtime = ame_ui::lang::compile("vlist_measure_repro.ame", source).unwrap();
        runtime.initialize_lazy_windows_for_headless();
        let value = parse_binding_value(r#"[{"id":"folder-1","name":"Footage","kind":"Folder"}]"#);
        let list_len = match &value {
            ame_ui::lang::Value::List(items) => Some(items.len()),
            _ => None,
        };
        runtime.set_binding("rows", value).unwrap();
        if let Some(len) = list_len
            && runtime.virtual_list_size("rows").is_some()
        {
            runtime.set_virtual_list_size("rows", len);
        }
        let harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload = crate::agent_cli::build_list_targets_payload(
            "vlist_measure_repro.ame",
            source,
            &harness,
        );
        let targets = payload["targets"].as_array().unwrap();
        let labels: Vec<&str> = targets
            .iter()
            .filter_map(|target| target["label"].as_str())
            .collect();
        assert!(
            labels.contains(&"chevron_right") && labels.contains(&"Footage"),
            "expected VirtualList row targets, got {labels:?}"
        );
    }

    #[test]
    fn list_targets_reports_enabled_visible_focusable_and_hides_if_branch() {
        let source = r#"
app TargetStateProbe {
  window { title: "Target state probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind ready: Bool = false;
  action save;
  action toggle { ready = !ready; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, disabled: !ready)
      Checkbox("Ready", ready, action: toggle)
      If(ready) {
        Button("Hidden", action: save)
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("target_state.ame", source).unwrap();
        let mut harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload =
            crate::agent_cli::build_list_targets_payload("target_state.ame", source, &harness);
        let targets = payload["targets"].as_array().unwrap();
        let save = targets
            .iter()
            .find(|t| t["label"] == "Save")
            .expect("Save target");
        assert_eq!(save["clickable"], serde_json::json!(true));
        assert_eq!(save["enabled"], serde_json::json!(false));
        assert_eq!(save["visible"], serde_json::json!(true));
        assert_eq!(save["focusable"], serde_json::json!(false));

        let ready = targets
            .iter()
            .find(|t| t["label"] == "Ready")
            .expect("Ready target");
        assert_eq!(ready["enabled"], serde_json::json!(true));
        assert_eq!(ready["visible"], serde_json::json!(true));
        assert_eq!(ready["focusable"], serde_json::json!(true));

        assert!(
            !targets.iter().any(|t| t["label"] == "Hidden"),
            "If(false) branch should not be reported as a target"
        );

        let ready_target = harness
            .find_interactive("Ready")
            .expect("Ready interactive");
        assert!(harness.click_interactive(ready_target).unwrap());
        let payload_after =
            crate::agent_cli::build_list_targets_payload("target_state.ame", source, &harness);
        let targets_after = payload_after["targets"].as_array().unwrap();
        let save_after = targets_after
            .iter()
            .find(|t| t["label"] == "Save")
            .expect("Save target after toggle");
        assert_eq!(save_after["enabled"], serde_json::json!(true));
        assert_eq!(save_after["focusable"], serde_json::json!(true));
        let hidden_after = targets_after
            .iter()
            .find(|t| t["label"] == "Hidden")
            .expect("Hidden target after toggle");
        assert_eq!(hidden_after["visible"], serde_json::json!(true));
    }

    #[test]
    fn target_state_assertions_enforces_enabled_visible_focusable() {
        let source = r#"
app TargetStateProbe {
  window { title: "Target state probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind ready: Bool = false;
  action save;
  action toggle { ready = !ready; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, disabled: !ready)
      Checkbox("Ready", ready, action: toggle)
      If(ready) {
        Button("Hidden", action: save)
      }
    }
  }
}
"#;
        let compile = || ame_ui::lang::compile("target_state.ame", source).unwrap();
        run(
            "target_state.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--assert-enabled".into(),
                "Save=false".into(),
                "--assert-visible".into(),
                "Save".into(),
                "--assert-focusable".into(),
                "Save=false".into(),
                "--assert-visible".into(),
                "Hidden=false".into(),
                "--assert-enabled".into(),
                "Ready".into(),
                "--assert-focusable".into(),
                "Ready".into(),
            ],
        )
        .expect("matching target-state assertions should succeed");

        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-enabled".into(),
                    "Save".into(),
                ],
            )
            .is_err()
        );
        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-focusable".into(),
                    "Save".into(),
                ],
            )
            .is_err()
        );
        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-visible".into(),
                    "Hidden".into(),
                ],
            )
            .is_err()
        );
    }

    #[test]
    fn target_selectors_support_action_role_name_binding_id_and_reject_ambiguity() {
        let source = r#"
app TargetSelectorProbe {
  window { title: "Selector probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind picked: String = "none";
  bind email: String = "";
  bind backup_email: String = "";
  action save_left { picked = "left"; }
  action save_right { picked = "right"; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save_left).a11y_label("Save left")
      Button("Save", action: save_right).a11y_label("Save right")
      TextField(email, "Email")
      TextField(backup_email, "Email")
    }
  }
}
"#;
        let compile = || ame_ui::lang::compile("selector_probe.ame", source).unwrap();

        // 1. Click by action=save_right
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "action=save_right".into(),
                "--assert-state".into(),
                "picked=\"right\"".into(),
            ],
        )
        .expect("action=save_right should click right button");

        // 2. Click by role=button name=Save left
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "role=button name=Save left".into(),
                "--assert-state".into(),
                "picked=\"left\"".into(),
            ],
        )
        .expect("role=button name=Save left should click left button");

        // 3. Type by binding=email=hello@example.com even with duplicate placeholders
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--type".into(),
                "binding=email=hello@example.com".into(),
                "--assert-state".into(),
                "email=\"hello@example.com\"".into(),
                "--assert-state".into(),
                "backup_email=\"\"".into(),
            ],
        )
        .expect("binding=email should type into the primary email field only");

        // 4. Click by stable id from --list-targets
        let harness = ame_ui::testing::UiTestHarness::new(
            compile(),
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload =
            crate::agent_cli::build_list_targets_payload("selector_probe.ame", source, &harness);
        let right_id = payload["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["action"] == "save_right")
            .and_then(|t| t["id"].as_str())
            .expect("save_right id")
            .to_owned();
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                format!("id={right_id}"),
                "--assert-state".into(),
                "picked=\"right\"".into(),
            ],
        )
        .expect("id= selector from --list-targets should click right button");

        // 5. Ambiguous selector (matches 2 buttons) must fail, not pick first
        let err = run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "role=button".into(),
            ],
        )
        .unwrap_err();
        assert!(
            err.contains("ambiguous"),
            "expected ambiguity error, got: {err}"
        );

        // 6. Zero-match selector must fail with distinct no-match error
        let err = run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "action=does_not_exist".into(),
            ],
        )
        .unwrap_err();
        assert!(
            err.contains("no target matched"),
            "expected no-match error, got: {err}"
        );
    }

    #[test]
    fn scenario_executes_steps_saves_pngs_and_reports_failures() {
        let source = r#"
app ScenarioProbe {
  window { title: "Scenario Probe" size: 640, 480 min_size: 320, 240 }
  bind step_count: Int = 0;
  bind note: String = "";
  bind unlocked: Bool = false;
  action bump { step_count = step_count + 1; }
  action unlock { unlocked = true; }
  action noop;
  view {
    VStack(spacing: 8) {
      Button("Unlock", action: unlock)
      Button("Bump", action: bump)
      TextField(note, "Note")
      If(unlocked) {
        Text("Unlocked!")
        Button("Unlocked action", action: noop)
      }
    }
  }
}
"#;
        let compile = || ame_ui::lang::compile("scenario_probe.ame", source).unwrap();
        let temp_dir = std::env::temp_dir().join(format!(
            "amec_scenario_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let ok_scenario_path = temp_dir.join("ok_scenario.json");
        let ok_dir = temp_dir.join("ok_out");
        let explicit_png = temp_dir.join("explicit_step.png");
        let ok_scenario = serde_json::json!({
            "steps": [
                { "op": "click", "target": "action=unlock" },
                { "op": "wait_for", "text": "Unlocked!", "timeout_ms": 500 },
                { "op": "assert_text", "text": "Unlocked!" },
                { "op": "assert_visible", "target": "Unlocked action" },
                { "op": "type", "target": "Note", "text": "hello" },
                { "op": "action", "name": "bump" },
                { "op": "screenshot", "path": explicit_png.display().to_string() },
                { "op": "assert_state", "name": "step_count", "expected": 1 },
                { "op": "assert_state", "name": "note", "expected": "hello" }
            ]
        });
        std::fs::write(
            &ok_scenario_path,
            serde_json::to_string_pretty(&ok_scenario).unwrap(),
        )
        .unwrap();

        run(
            "scenario_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--scenario".into(),
                ok_scenario_path.display().to_string(),
                "--scenario-dir".into(),
                ok_dir.display().to_string(),
            ],
        )
        .expect("passing scenario should succeed");

        assert!(
            explicit_png.exists(),
            "explicit screenshot step should save PNG"
        );
        assert!(
            ok_dir.join("step_0000.png").exists(),
            "step_0000.png should be created in scenario_dir"
        );
        let report_raw = std::fs::read_to_string(ok_dir.join("scenario_report.json")).unwrap();
        let report: serde_json::Value = serde_json::from_str(&report_raw).unwrap();
        assert_eq!(report["passed"], true);
        assert_eq!(report["total_steps"], 9);
        assert_eq!(report["executed_steps"], 9);
        assert!(report["failed_step"].is_null());

        // Failing step stops execution and records failed_step + cause + failure PNG
        let fail_scenario_path = temp_dir.join("fail_scenario.json");
        let fail_dir = temp_dir.join("fail_out");
        let fail_scenario = serde_json::json!([
            { "op": "action", "name": "bump" },
            { "op": "assert_state", "name": "step_count", "expected": 99 },
            { "op": "action", "name": "bump" }
        ]);
        std::fs::write(
            &fail_scenario_path,
            serde_json::to_string_pretty(&fail_scenario).unwrap(),
        )
        .unwrap();

        let err = run(
            "scenario_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--scenario".into(),
                fail_scenario_path.display().to_string(),
                "--scenario-dir".into(),
                fail_dir.display().to_string(),
            ],
        )
        .unwrap_err();
        assert!(
            err.contains("step 1"),
            "expected failed step index 1 in error, got: {err}"
        );
        assert!(
            fail_dir.join("step_0001_failed.png").exists(),
            "failed step PNG should be written"
        );
        let fail_report: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(fail_dir.join("scenario_report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(fail_report["passed"], false);
        assert_eq!(fail_report["failed_step"], 1);
        assert_eq!(fail_report["executed_steps"], 2);
        assert_eq!(fail_report["total_steps"], 3);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
