#[path = "measure_helpers.rs"]
pub(super) mod measure_helpers;
use super::usage;
#[allow(unused_imports)]
use ame_ui::app::App;
#[allow(unused_imports)]
use ame_ui::lang::{AmeRuntime, compile_file};
use frame::{MeasureFrameRequest, measure_frame};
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
        content_max_width,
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
        assert_visual_changed,
        min_changed_ratio,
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
            let outcome = measure_frame(
                &mut harness,
                &MeasureFrameRequest {
                    viewport: vp,
                    scale,
                    sample_ms: None,
                    snapshot_path: &None,
                    sweep_scroll_dir: None,
                    full_page: false,
                    baseline_path: &None,
                    baseline_masks: &[],
                    approve_baseline_path: &None,
                    diff_path: &None,
                    pixel_threshold,
                    max_changed_ratio,
                    centering_requests: &centering_requests,
                    center_tolerance,
                    bounds_requests: &bounds_requests,
                    bounds_tolerance,
                    region_color_requests: &region_color_requests,
                    text_requests: &text_requests,
                    focus_requests: &focus_requests,
                    probe_focus_order: false,
                    focus_order_expectations: &[],
                    target_state_requests: &target_state_requests,
                    state_requests: &state_requests,
                    size_range_requests: &size_range_requests,
                    alignment_requests: &alignment_requests,
                    overlap_requests: &overlap_requests,
                    gap_requests: &gap_requests,
                    visual_alignment_requests: &visual_alignment_requests,
                    alignment_tolerance,
                    overlap_tolerance,
                    gap_tolerance,
                    ink_centered_labels: &ink_centered_labels,
                    ink_layout_centered_labels: &ink_layout_centered_labels,
                    ink_center_tolerance,
                    visual_center_labels: &visual_center_labels,
                    visual_center_layout_labels: &visual_center_layout_labels,
                    visual_center_tolerance,
                    max_overflows,
                    max_clipped_text_pixels,
                    quality_options: &quality_options,
                    no_overflow_labels: &no_overflow_labels,
                    no_clip_labels: &no_clip_labels,
                },
            )?;
            let frame = outcome.frame;
            let f = outcome.failures;
            let mut failures = Vec::new();
            for (flag, name) in [
                (f.overflow_budget_failed, "max_overflows"),
                (f.text_clip_budget_failed, "max_clipped_text_pixels"),
                (f.overflow_assertion_failed, "assert_no_overflow"),
                (f.paint_clip_assertion_failed, "assert_no_clip"),
                (f.text_assertion_failed, "assert_text"),
                (f.focus_assertion_failed, "assert_focused"),
                (f.focus_order_failed, "focus_order"),
                (f.target_state_assertion_failed, "assert_target_state"),
                (f.state_assertion_failed, "assert_state"),
                (f.size_range_failed, "assert_size_range"),
                (f.alignment_failed, "assert_aligned"),
                (f.overlap_failed, "assert_no_overlap"),
                (f.gap_failed, "assert_gap"),
                (f.centering_failed, "assert_centered"),
                (f.bounds_failed, "assert_bounds"),
                (f.visual_center_failed, "assert_visual_center"),
                (f.regression_failed, "quality_audits"),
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
    let mut visual_changed_failed = false;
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
                harness.set_full_bleed(true).map_err(|e| e.to_string())?;
            }
            if let Some(max_width) = content_max_width {
                harness
                    .set_content_max_width(max_width)
                    .map_err(|e| e.to_string())?;
            }
            let active_content_max_width = harness.content_max_width();
            let mut run_scale_changes = Vec::new();
            let initial_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
            build_layout_ms += initial_frame_ms;
            initial_build_max_ms = initial_build_max_ms.max(initial_frame_ms);
            if !sample_times_ms.is_empty() {
                harness.reset_animation_clock();
            }
            let initial_visual_snapshot = if assert_visual_changed || min_changed_ratio.is_some() {
                Some(
                    harness
                        .capture_snapshot()
                        .map_err(|error| error.to_string())?,
                )
            } else {
                None
            };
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
                    "content_max_width": active_content_max_width,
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
            if let Some(before_img) = initial_visual_snapshot.as_ref() {
                let after_img = harness
                    .capture_snapshot()
                    .map_err(|error| error.to_string())?;
                let diff =
                    ame_ui::testing::compare_snapshots(before_img, &after_img, pixel_threshold)?;
                if assert_visual_changed && diff.changed_ratio <= 0.0 {
                    visual_changed_failed = true;
                }
                if let Some(min_ratio) = min_changed_ratio
                    && diff.changed_ratio < min_ratio
                {
                    visual_changed_failed = true;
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
                let outcome = measure_frame(
                    &mut harness,
                    &MeasureFrameRequest {
                        viewport,
                        scale: final_scale,
                        sample_ms: None,
                        snapshot_path: &snapshot_path,
                        sweep_scroll_dir: sweep_scroll_dir.as_deref(),
                        full_page,
                        baseline_path: &baseline_path,
                        baseline_masks: &baseline_masks,
                        approve_baseline_path: &approve_baseline_path,
                        diff_path: &diff_path,
                        pixel_threshold,
                        max_changed_ratio,
                        centering_requests: &centering_requests,
                        center_tolerance,
                        bounds_requests: &bounds_requests,
                        bounds_tolerance,
                        region_color_requests: &region_color_requests,
                        text_requests: &text_requests,
                        focus_requests: &focus_requests,
                        probe_focus_order,
                        focus_order_expectations: &focus_order_expectations,
                        target_state_requests: &target_state_requests,
                        state_requests: &state_requests,
                        size_range_requests: &size_range_requests,
                        alignment_requests: &alignment_requests,
                        overlap_requests: &overlap_requests,
                        gap_requests: &gap_requests,
                        visual_alignment_requests: &visual_alignment_requests,
                        alignment_tolerance,
                        overlap_tolerance,
                        gap_tolerance,
                        ink_centered_labels: &ink_centered_labels,
                        ink_layout_centered_labels: &ink_layout_centered_labels,
                        ink_center_tolerance,
                        visual_center_labels: &visual_center_labels,
                        visual_center_layout_labels: &visual_center_layout_labels,
                        visual_center_tolerance,
                        max_overflows,
                        max_clipped_text_pixels,
                        quality_options: &quality_options,
                        no_overflow_labels: &no_overflow_labels,
                        no_clip_labels: &no_clip_labels,
                    },
                )?;
                text_assertion_failed |= outcome.failures.text_assertion_failed;
                focus_assertion_failed |= outcome.failures.focus_assertion_failed;
                focus_order_failed |= outcome.failures.focus_order_failed;
                target_state_assertion_failed |= outcome.failures.target_state_assertion_failed;
                state_assertion_failed |= outcome.failures.state_assertion_failed;
                size_range_failed |= outcome.failures.size_range_failed;
                alignment_failed |= outcome.failures.alignment_failed;
                overlap_failed |= outcome.failures.overlap_failed;
                gap_failed |= outcome.failures.gap_failed;
                visual_center_failed |= outcome.failures.visual_center_failed;
                regression_failed |= outcome.failures.regression_failed;
                centering_failed |= outcome.failures.centering_failed;
                bounds_failed |= outcome.failures.bounds_failed;
                region_color_failed |= outcome.failures.region_color_failed;
                overflow_budget_failed |= outcome.failures.overflow_budget_failed;
                overflow_assertion_failed |= outcome.failures.overflow_assertion_failed;
                paint_clip_assertion_failed |= outcome.failures.paint_clip_assertion_failed;
                text_clip_budget_failed |= outcome.failures.text_clip_budget_failed;
                let mut frame = outcome.frame;
                if quality_options.bench_interaction
                    || (quality_options.bench_frames.is_some() && !interactions.is_empty())
                {
                    let mut steps = Vec::new();
                    let mut total_samples = Vec::new();
                    for item in &action_timings {
                        let dispatch_ms = item["dispatch_ms"].as_f64().unwrap_or(0.0);
                        let record_ms = item["rebuild_ms"].as_f64().unwrap_or(0.0);
                        let total_ms = dispatch_ms + record_ms;
                        total_samples.push(total_ms);
                        steps.push(serde_json::json!({
                            "kind": "action",
                            "action": item["action"],
                            "record_ms": record_ms,
                            "gpu_ms": 0.0,
                            "total_ms": total_ms,
                        }));
                    }
                    for item in &drag_timings {
                        let total_ms = item["max_ms"]
                            .as_f64()
                            .or_else(|| item["dispatch_and_rebuild_ms"].as_f64())
                            .unwrap_or(0.0);
                        let gpu_ms = item["gpu_p95_ms"].as_f64().unwrap_or(0.0);
                        let record_ms = (total_ms - gpu_ms).max(0.0);
                        total_samples.push(total_ms);
                        steps.push(serde_json::json!({
                            "kind": "drag",
                            "record_ms": record_ms,
                            "gpu_ms": gpu_ms,
                            "total_ms": total_ms,
                        }));
                    }
                    for item in &click_timings {
                        let total_ms = item["dispatch_and_rebuild_ms"].as_f64().unwrap_or(0.0);
                        total_samples.push(total_ms);
                        steps.push(serde_json::json!({
                            "kind": "click",
                            "record_ms": total_ms,
                            "gpu_ms": 0.0,
                            "total_ms": total_ms,
                        }));
                    }
                    for item in &pointer_timings {
                        let total_ms = item["dispatch_and_rebuild_ms"].as_f64().unwrap_or(0.0);
                        total_samples.push(total_ms);
                        steps.push(serde_json::json!({
                            "kind": item["kind"].as_str().unwrap_or("pointer"),
                            "record_ms": total_ms,
                            "gpu_ms": 0.0,
                            "total_ms": total_ms,
                        }));
                    }
                    if let Some(arr) = frame["quality_assertions"].as_array() {
                        for qa in arr {
                            if qa["kind"] == "scroll_sweep"
                                && let Some(containers) = qa["containers"].as_array()
                            {
                                for c in containers {
                                    if let Some(c_steps) = c["steps"].as_array() {
                                        for s in c_steps {
                                            let total_ms = s["frame_ms"].as_f64().unwrap_or(0.0);
                                            total_samples.push(total_ms);
                                            steps.push(serde_json::json!({
                                                "kind": "scroll",
                                                "step": s["step"],
                                                "record_ms": total_ms,
                                                "gpu_ms": 0.0,
                                                "total_ms": total_ms,
                                            }));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let (p50_ms, p95_ms, max_ms) = if total_samples.is_empty() {
                        (0.0, 0.0, 0.0)
                    } else {
                        let mut sorted = total_samples.clone();
                        sorted.sort_by(f64::total_cmp);
                        let p50 = sorted[((sorted.len() - 1) * 50) / 100];
                        let p95 = sorted[((sorted.len() - 1) * 95) / 100];
                        let max_v = sorted[sorted.len() - 1];
                        (p50, p95, max_v)
                    };
                    let passed = !total_samples.is_empty()
                        && quality_options.max_p95_ms.is_none_or(|budget| p95_ms <= budget);
                    if !passed
                        && let Some(failed) = frame["failed_quality_assertions"].as_array_mut()
                    {
                        failed.push(serde_json::json!("interaction_bench"));
                    }
                    if let Some(arr) = frame["quality_assertions"].as_array_mut() {
                        arr.push(serde_json::json!({
                            "kind": "interaction_bench",
                            "steps": steps,
                            "sample_count": total_samples.len(),
                            "p50_ms": p50_ms,
                            "p95_ms": p95_ms,
                            "max_ms": max_ms,
                            "max_p95_ms": quality_options.max_p95_ms,
                            "passed": passed,
                        }));
                    }
                }
                reports.push(serde_json::json!({
                    "viewport": [viewport.width, viewport.height],
                    "content_max_width": active_content_max_width,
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
                    let outcome = measure_frame(
                        &mut harness,
                        &MeasureFrameRequest {
                            viewport,
                            scale: final_scale,
                            sample_ms: Some(*sample_ms),
                            snapshot_path: &snapshot_path,
                            sweep_scroll_dir: sweep_scroll_dir.as_deref(),
                            full_page,
                            baseline_path: &baseline_path,
                            baseline_masks: &baseline_masks,
                            approve_baseline_path: &approve_baseline_path,
                            diff_path: &diff_path,
                            pixel_threshold,
                            max_changed_ratio,
                            centering_requests: &centering_requests,
                            center_tolerance,
                            bounds_requests: &bounds_requests,
                            bounds_tolerance,
                            region_color_requests: &region_color_requests,
                            text_requests: &text_requests,
                            focus_requests: &focus_requests,
                            probe_focus_order,
                            focus_order_expectations: &focus_order_expectations,
                            target_state_requests: &target_state_requests,
                            state_requests: &state_requests,
                            size_range_requests: &size_range_requests,
                            alignment_requests: &alignment_requests,
                            overlap_requests: &overlap_requests,
                            gap_requests: &gap_requests,
                            visual_alignment_requests: &visual_alignment_requests,
                            alignment_tolerance,
                            overlap_tolerance,
                            gap_tolerance,
                            ink_centered_labels: &ink_centered_labels,
                            ink_layout_centered_labels: &ink_layout_centered_labels,
                            ink_center_tolerance,
                            visual_center_labels: &visual_center_labels,
                            visual_center_layout_labels: &visual_center_layout_labels,
                            visual_center_tolerance,
                            max_overflows,
                            max_clipped_text_pixels,
                            quality_options: &quality_options,
                            no_overflow_labels: &no_overflow_labels,
                            no_clip_labels: &no_clip_labels,
                        },
                    )?;
                    text_assertion_failed |= outcome.failures.text_assertion_failed;
                    focus_assertion_failed |= outcome.failures.focus_assertion_failed;
                    focus_order_failed |= outcome.failures.focus_order_failed;
                    target_state_assertion_failed |= outcome.failures.target_state_assertion_failed;
                    state_assertion_failed |= outcome.failures.state_assertion_failed;
                    size_range_failed |= outcome.failures.size_range_failed;
                    alignment_failed |= outcome.failures.alignment_failed;
                    overlap_failed |= outcome.failures.overlap_failed;
                    gap_failed |= outcome.failures.gap_failed;
                    visual_center_failed |= outcome.failures.visual_center_failed;
                    regression_failed |= outcome.failures.regression_failed;
                    centering_failed |= outcome.failures.centering_failed;
                    bounds_failed |= outcome.failures.bounds_failed;
                    region_color_failed |= outcome.failures.region_color_failed;
                    overflow_budget_failed |= outcome.failures.overflow_budget_failed;
                    overflow_assertion_failed |= outcome.failures.overflow_assertion_failed;
                    paint_clip_assertion_failed |= outcome.failures.paint_clip_assertion_failed;
                    text_clip_budget_failed |= outcome.failures.text_clip_budget_failed;
                    let frame = outcome.frame;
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
                reports.push(serde_json::json!({"viewport": [viewport.width, viewport.height], "content_max_width": active_content_max_width, "window_title": actual_window_title, "within_minimum_window_size": within_minimum_window_size, "initial_scale_factor": scale, "scale_factor": final_scale, "scale_changes": run_scale_changes, "initial_build_layout_record_ms": initial_frame_ms, "animation_samples": samples, "stationary_assertions": stationary_results, "motion_assertions": motion_results, "settled_assertions": settled_results}));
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
    build_measurement_output(MeasurementOutputRequest {
        max_click_dispatch_ms,
        max_headless_frame_ms,
        output_format,
        report_html_path: report_html_path.as_deref(),
        source_path: &path,
        inspect_hud,
        text_assertion_failed,
        focus_assertion_failed,
        focus_order_failed,
        target_state_assertion_failed,
        state_assertion_failed,
        size_range_failed,
        tracked_labels: &tracked_labels,
        pointer_timings: &pointer_timings,
        drag_timings: &drag_timings,
        gesture_timings: &gesture_timings,
        focus_timings: &focus_timings,
        sample_times_ms: &sample_times_ms,
        frames_summary: &frames_summary,
        scenario_report: &scenario_report,
        minimum_window_size: &minimum_window_size,
        compile_ms_total,
        build_layout_ms,
        headless_frame_max_ms,
        action_timings: &action_timings,
        click_timings: &click_timings,
        type_timings: &type_timings,
        key_press_timings: &key_press_timings,
        scale_change_timings: &scale_change_timings,
        system_theme_timings: &system_theme_timings,
        window_focus_timings: &window_focus_timings,
        cursor_assertions: &cursor_assertions,
        ime_cursor_area_assertions: &ime_cursor_area_assertions,
        file_drop_timings: &file_drop_timings,
        ime_input_assertions: &ime_input_assertions,
        window_title_assertions: &window_title_assertions,
        scroll_timings: &scroll_timings,
        reports: &mut reports,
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
    })?;
    if visual_changed_failed {
        return Err("visual-changed assertion failed".to_owned());
    }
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
#[path = "measure/host_app_probe.rs"]
mod host_app_probe;
pub(crate) use host_app_probe::run_host_app_probe;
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
#[path = "measure/tests.rs"]
mod tests;
