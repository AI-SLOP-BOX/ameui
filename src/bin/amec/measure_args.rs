use super::*;
use ame_ui::lang::AmeRuntime;
use std::path::PathBuf;

#[path = "measure_args_parse.rs"]
mod measure_args_parse;
use measure_args_parse::ParsedArgs;
pub(super) use measure_args_parse::parse_arguments;

#[allow(dead_code)]
pub(super) struct MeasureArgs {
    pub(super) scales: Vec<f32>,
    pub(super) viewports: Vec<ame_ui::app::Viewport>,
    pub(super) find_min_width: Option<crate::measure::min_width::MinWidthSearchSpec>,
    pub(super) snapshot_path: Option<PathBuf>,
    pub(super) report_html_path: Option<PathBuf>,
    pub(super) assets_dir: Option<PathBuf>,
    pub(super) full_page: bool,
    pub(super) full_bleed: bool,
    pub(super) content_max_width: Option<Option<f32>>,
    pub(super) scroll_x: Option<f32>,
    pub(super) scroll_y: Option<f32>,
    pub(super) frames_dir: Option<PathBuf>,
    pub(super) scenario_path: Option<PathBuf>,
    pub(super) scenario_dir: Option<PathBuf>,
    pub(super) sweep_scroll_dir: Option<PathBuf>,
    pub(super) frame_count: usize,
    pub(super) frame_fps: u32,
    pub(super) baseline_path: Option<PathBuf>,
    pub(super) baseline_masks: Vec<String>,
    pub(super) approve_baseline_path: Option<PathBuf>,
    pub(super) diff_path: Option<PathBuf>,
    pub(super) pixel_threshold: u8,
    pub(super) max_changed_ratio: f64,
    pub(super) assert_visual_changed: bool,
    pub(super) min_changed_ratio: Option<f64>,
    pub(super) max_click_dispatch_ms: Option<f64>,
    pub(super) max_headless_frame_ms: Option<f64>,
    pub(super) max_overflows: Option<usize>,
    pub(super) max_clipped_text_pixels: Option<u64>,
    pub(super) quality_options: super::QualityAuditOptions,
    pub(super) no_overflow_labels: Vec<String>,
    pub(super) no_clip_labels: Vec<String>,
    pub(super) output_format: &'static str,
    pub(super) inspect_hud: bool,
    pub(super) list_targets: bool,
    pub(super) injection_bindings: Vec<(String, String)>,
    pub(super) expected_window_title: Option<String>,
    pub(super) translation_sources: ame_ui::lang::ExternalTranslationSources,
    pub(super) centering_requests: Vec<CenteringRequest>,
    pub(super) bounds_requests: Vec<BoundsRequest>,
    pub(super) region_color_requests: Vec<RegionColorRequest>,
    pub(super) text_requests: Vec<TextRequest>,
    pub(super) text_assertion_failed: bool,
    pub(super) focus_requests: Vec<FocusRequest>,
    pub(super) focus_assertion_failed: bool,
    pub(super) probe_focus_order: bool,
    pub(super) focus_order_expectations: Vec<super::focus_order::FocusOrderExpectation>,
    pub(super) focus_order_failed: bool,
    pub(super) target_state_requests: Vec<TargetStateRequest>,
    pub(super) target_state_assertion_failed: bool,
    pub(super) state_requests: Vec<StateRequest>,
    pub(super) state_assertion_failed: bool,
    pub(super) size_range_requests: Vec<SizeRangeRequest>,
    pub(super) size_range_failed: bool,
    pub(super) alignment_requests: Vec<AlignmentRequest>,
    pub(super) overlap_requests: Vec<OverlapRequest>,
    pub(super) gap_requests: Vec<GapRequest>,
    pub(super) visual_alignment_requests: Vec<AlignmentRequest>,
    pub(super) ink_centered_labels: Vec<String>,
    pub(super) ink_layout_centered_labels: Vec<String>,
    pub(super) visual_center_labels: Vec<String>,
    pub(super) visual_center_layout_labels: Vec<String>,
    pub(super) tracked_labels: Vec<String>,
    pub(super) stationary_labels: Vec<String>,
    pub(super) motion_labels: Vec<String>,
    pub(super) settled_labels: Vec<String>,
    pub(super) center_tolerance: f32,
    pub(super) bounds_tolerance: f32,
    pub(super) alignment_tolerance: f32,
    pub(super) overlap_tolerance: f32,
    pub(super) gap_tolerance: f32,
    pub(super) ink_center_tolerance: f32,
    pub(super) visual_center_tolerance: f32,
    pub(super) stationary_tolerance: f32,
    pub(super) motion_tolerance: f32,
    pub(super) settled_tolerance: f32,
    pub(super) interactions: Vec<MeasureInteraction>,
    pub(super) pointer_timings: Vec<serde_json::Value>,
    pub(super) drag_timings: Vec<serde_json::Value>,
    pub(super) drag_steps: usize,
    pub(super) gesture_timings: Vec<serde_json::Value>,
    pub(super) focus_timings: Vec<serde_json::Value>,
    pub(super) sample_times_ms: Vec<u64>,
    pub(super) scrolls: Vec<[f64; 4]>,
    pub(super) minimum_window_size: [f64; 2],
    pub(super) first_runtime: Option<AmeRuntime>,
    pub(super) compile_ms_total: f64,
    pub(super) build_layout_ms: f64,
    pub(super) initial_build_max_ms: f64,
    pub(super) headless_frame_max_ms: f64,
    pub(super) action_timings: Vec<serde_json::Value>,
    pub(super) click_timings: Vec<serde_json::Value>,
    pub(super) type_timings: Vec<serde_json::Value>,
    pub(super) key_press_timings: Vec<serde_json::Value>,
    pub(super) scale_change_timings: Vec<serde_json::Value>,
    pub(super) system_theme_timings: Vec<serde_json::Value>,
    pub(super) window_focus_timings: Vec<serde_json::Value>,
    pub(super) cursor_assertions: Vec<serde_json::Value>,
    pub(super) ime_cursor_area_assertions: Vec<serde_json::Value>,
    pub(super) file_drop_timings: Vec<serde_json::Value>,
    pub(super) ime_input_assertions: Vec<serde_json::Value>,
    pub(super) window_title_assertions: Vec<serde_json::Value>,
    pub(super) scroll_timings: Vec<serde_json::Value>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn parse_measure_args(
    arguments: Vec<String>,
    runtime: AmeRuntime,
    compile_ms: f64,
) -> Result<MeasureArgs, String> {
    let ParsedArgs {
        mut scales,
        mut viewports,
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
        translation_sources,
        centering_requests,
        bounds_requests,
        region_color_requests,
        text_requests,
        text_assertion_failed,
        focus_requests,
        focus_assertion_failed,
        probe_focus_order,
        focus_order_expectations,
        focus_order_failed,
        target_state_requests,
        target_state_assertion_failed,
        state_requests,
        state_assertion_failed,
        size_range_requests,
        size_range_failed,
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
        pointer_timings,
        drag_timings,
        drag_steps,
        gesture_timings,
        focus_timings,
        sample_times_ms,
        scrolls,
        width,
        height,
        width_sweep,
        explicit_width,
        explicit_width_or_height,
        ..
    } = parse_arguments(arguments)?;
    let explicit_viewports = !viewports.is_empty();
    if explicit_width_or_height && explicit_viewports {
        return Err("use either --viewport or --width/--height, not both".into());
    }
    if scenario_dir.is_some() && scenario_path.is_none() {
        return Err("--scenario-dir requires --scenario".into());
    }
    if width_sweep.is_some() && (explicit_width || explicit_viewports) {
        return Err("use --sweep-width with --height, not --width or --viewport".into());
    }
    if let Some(widths) = width_sweep {
        viewports.extend(
            widths
                .into_iter()
                .map(|width| ame_ui::app::Viewport { width, height }),
        );
    }
    if viewports.is_empty() {
        if list_targets && !explicit_width_or_height {
            viewports.push(ame_ui::app::Viewport {
                width: (runtime.window.width as u32).max(1),
                height: (runtime.window.height as u32).max(1),
            });
        } else {
            viewports.push(ame_ui::app::Viewport { width, height });
        }
    }
    if scales.is_empty() {
        scales.push(1.0);
    }
    if scales
        .iter()
        .enumerate()
        .any(|(index, scale)| scales[..index].contains(scale))
    {
        return Err("--scale values must be unique".into());
    }
    if interactions.iter().any(|interaction| {
        matches!(interaction, MeasureInteraction::ScaleChange { scale_factor }
            if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor))
    }) {
        return Err("scale change factors must be between 0.25 and 8".into());
    }
    if viewports.iter().any(|viewport| {
        viewport.width == 0
            || viewport.height == 0
            || viewport.width > 32768
            || viewport.height > 32768
    }) || scales
        .iter()
        .any(|scale| !scale.is_finite() || !(0.25..=8.0).contains(scale))
        || !max_changed_ratio.is_finite()
        || !(0.0..=1.0).contains(&max_changed_ratio)
        || max_click_dispatch_ms.is_some_and(|budget| !budget.is_finite() || budget < 0.0)
        || max_headless_frame_ms.is_some_and(|budget| !budget.is_finite() || budget < 0.0)
        || !center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&center_tolerance)
        || !bounds_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&bounds_tolerance)
        || !alignment_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&alignment_tolerance)
        || !overlap_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&overlap_tolerance)
        || !gap_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&gap_tolerance)
        || !ink_center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&ink_center_tolerance)
        || !visual_center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&visual_center_tolerance)
        || !stationary_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&stationary_tolerance)
        || !motion_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&motion_tolerance)
        || !settled_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&settled_tolerance)
    {
        return Err(
            "viewports must be 1–32768; scales 0.25–8; changed ratio 0–1; layout tolerances 0–2048"
                .into(),
        );
    }
    if diff_path.is_some() && baseline_path.is_none() {
        return Err("--diff requires --baseline".into());
    }
    if approve_baseline_path.is_some() && baseline_path.is_some() {
        return Err("use either --baseline or --approve-baseline, not both".into());
    }
    if approve_baseline_path.is_some() && diff_path.is_some() {
        return Err("--diff cannot be used while approving a baseline".into());
    }
    if full_page
        && snapshot_path.is_none()
        && baseline_path.is_none()
        && approve_baseline_path.is_none()
    {
        return Err("--full-page requires --snapshot, --baseline, or --approve-baseline".into());
    }
    if full_page && (scroll_x.is_some() || scroll_y.is_some()) {
        return Err("--full-page cannot be combined with --scroll-x or --scroll-y".into());
    }
    if !sample_times_ms.is_empty() && interactions.is_empty() {
        return Err(
            "--sample-ms requires at least one --action, --click, --type, --tab, or --pointer interaction"
                .into(),
        );
    }
    if max_headless_frame_ms.is_some() && interactions.is_empty() && scrolls.is_empty() {
        return Err(
                    "--max-headless-frame-ms requires at least one synthetic action, click, type, tab, pointer, scroll, or animation sample".into(),
                );
    }
    if !stationary_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-stationary requires at least two --sample-ms values".into());
    }
    if !motion_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-motion requires at least two --sample-ms values".into());
    }
    if !settled_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-settled requires at least two --sample-ms values".into());
    }
    if max_click_dispatch_ms.is_some()
        && !interactions
            .iter()
            .any(|interaction| matches!(interaction, MeasureInteraction::Click(_)))
    {
        return Err("--max-click-dispatch-ms requires at least one --click".into());
    }
    if quality_options.max_p95_ms.is_some()
        && quality_options.bench_frames.is_none()
        && !quality_options.bench_interaction
        && !quality_options.sweep_scroll
    {
        return Err(
            "--max-p95-ms requires --bench-frames <count>, --bench-interaction, or --sweep-scroll"
                .into(),
        );
    }
    if sample_times_ms.windows(2).any(|times| times[0] >= times[1]) {
        return Err("--sample-ms values must be strictly increasing".into());
    }
    if scales.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !path.to_string_lossy().contains("{scale}") {
                return Err("multiple scale factors require {scale} in image paths".into());
            }
        }
    }
    if viewports.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let path = path.to_string_lossy();
            if !path.contains("{width}") || !path.contains("{height}") {
                return Err("multi-viewport image paths must include {width} and {height}".into());
            }
        }
    }
    if sample_times_ms.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !path.to_string_lossy().contains("{time}") {
                return Err("multiple animation samples require {time} in image paths".into());
            }
        }
    }
    let minimum_window_size = [runtime.window.min_width, runtime.window.min_height];
    let first_runtime = Some(runtime);
    let compile_ms_total = compile_ms;
    let build_layout_ms = 0.0;
    let initial_build_max_ms = 0.0f64;
    let headless_frame_max_ms = 0.0f64;
    let action_timings = Vec::new();
    let click_timings = Vec::new();
    let type_timings = Vec::new();
    let key_press_timings = Vec::new();
    let scale_change_timings = Vec::new();
    let system_theme_timings = Vec::new();
    let window_focus_timings = Vec::new();
    let cursor_assertions = Vec::new();
    let ime_cursor_area_assertions = Vec::new();
    let file_drop_timings = Vec::new();
    let ime_input_assertions = Vec::new();
    let window_title_assertions = Vec::new();
    let scroll_timings = Vec::new();
    Ok(MeasureArgs {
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
        translation_sources,
        centering_requests,
        bounds_requests,
        region_color_requests,
        text_requests,
        text_assertion_failed,
        focus_requests,
        focus_assertion_failed,
        probe_focus_order,
        focus_order_expectations,
        focus_order_failed,
        target_state_requests,
        target_state_assertion_failed,
        state_requests,
        state_assertion_failed,
        size_range_requests,
        size_range_failed,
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
        pointer_timings,
        drag_timings,
        drag_steps,
        gesture_timings,
        focus_timings,
        sample_times_ms,
        scrolls,
        minimum_window_size,
        first_runtime,
        compile_ms_total,
        build_layout_ms,
        initial_build_max_ms,
        headless_frame_max_ms,
        action_timings,
        click_timings,
        type_timings,
        key_press_timings,
        scale_change_timings,
        system_theme_timings,
        window_focus_timings,
        cursor_assertions,
        ime_cursor_area_assertions,
        file_drop_timings,
        ime_input_assertions,
        window_title_assertions,
        scroll_timings,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_measure_args;
    use ame_ui::lang::compile;

    #[test]
    fn max_p95_ms_requires_bench_frames() {
        let runtime = compile("test.ame", "app Test { window { title: \"Test\" size: 640, 480 min_size: 320, 240 } view { Text(\"hi\") } }\n").unwrap();
        let args = vec!["--max-p95-ms".into(), "16.0".into()];
        let err = match parse_measure_args(args, runtime, 1.0) {
            Ok(_) => panic!("expected error when --max-p95-ms is passed without --bench-frames"),
            Err(e) => e,
        };
        assert!(err.contains("--bench-frames"), "unexpected error: {err}");
    }

    #[test]
    fn list_targets_defaults_viewport_to_runtime_window() {
        let runtime = compile("test.ame", "app Test { window { title: \"Test\" size: 960, 640 min_size: 320, 240 } view { Text(\"hi\") } }\n").unwrap();
        let args = vec!["--list-targets".into()];
        let parsed = parse_measure_args(args, runtime, 1.0).unwrap();
        assert!(parsed.list_targets);
        assert_eq!(parsed.viewports.len(), 1);
        assert_eq!(parsed.viewports[0].width, 960);
        assert_eq!(parsed.viewports[0].height, 640);
    }
}
