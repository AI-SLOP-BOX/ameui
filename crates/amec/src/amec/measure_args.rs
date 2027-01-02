use super::*;
use ame_ui::lang::AmeRuntime;
use std::path::PathBuf;

#[path = "measure_args_parse.rs"]
mod measure_args_parse;
pub(super) use measure_args_parse::ParsedArgs;
pub(super) use measure_args_parse::parse_arguments;

pub(super) struct MeasureArgs {
    pub(super) scales: Vec<f32>,
    pub(super) viewports: Vec<ame_ui::app::Viewport>,
    pub(super) find_min_width: Option<crate::measure::min_width::MinWidthSearchSpec>,
    pub(super) snapshot_path: Option<PathBuf>,
    pub(super) canvas_images: Vec<(String, PathBuf)>,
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

fn require_path_placeholders(
    paths: [Option<&PathBuf>; 4],
    tokens: &[&str],
    err: &str,
) -> Result<(), String> {
    for path in paths.into_iter().flatten() {
        let path = path.to_string_lossy();
        if tokens.iter().any(|token| !path.contains(token)) {
            return Err(err.into());
        }
    }
    Ok(())
}

fn validate_ranges(parsed: &ParsedArgs) -> Result<(), String> {
    let tolerances = [
        parsed.center_tolerance,
        parsed.bounds_tolerance,
        parsed.alignment_tolerance,
        parsed.overlap_tolerance,
        parsed.gap_tolerance,
        parsed.ink_center_tolerance,
        parsed.visual_center_tolerance,
        parsed.stationary_tolerance,
        parsed.motion_tolerance,
        parsed.settled_tolerance,
    ];
    let bad_viewport = parsed.viewports.iter().any(|viewport| {
        viewport.width == 0
            || viewport.height == 0
            || viewport.width > 32768
            || viewport.height > 32768
    });
    let bad_scale = parsed
        .scales
        .iter()
        .any(|scale| !scale.is_finite() || !(0.25..=8.0).contains(scale));
    let bad_ratio =
        !parsed.max_changed_ratio.is_finite() || !(0.0..=1.0).contains(&parsed.max_changed_ratio);
    let bad_budget = parsed
        .max_click_dispatch_ms
        .is_some_and(|budget| !budget.is_finite() || budget < 0.0)
        || parsed
            .max_headless_frame_ms
            .is_some_and(|budget| !budget.is_finite() || budget < 0.0);
    let bad_tolerance = tolerances
        .iter()
        .any(|tol| !tol.is_finite() || !(0.0..=2048.0).contains(tol));

    if bad_viewport || bad_scale || bad_ratio || bad_budget || bad_tolerance {
        return Err(
            "viewports must be 1–32768; scales 0.25–8; changed ratio 0–1; layout tolerances 0–2048"
                .into(),
        );
    }
    Ok(())
}

fn validate_flag_combinations(parsed: &ParsedArgs) -> Result<(), String> {
    if !parsed.region_diff_requests.is_empty() {
        return Err(
            "--assert-region-diff is only supported by the host app probe (`measure --app-bin`)"
                .into(),
        );
    }
    if !parsed.region_diff_during_requests.is_empty() {
        return Err(
            "--assert-region-diff-during is only supported by the host app probe (`measure --app-bin`)"
                .into(),
        );
    }
    if parsed.no_jump_max_px.is_some() {
        return Err(
            "--assert-no-jump is only supported by the host app probe (`measure --app-bin`)".into(),
        );
    }
    if parsed.snap_stable_frames.is_some() {
        return Err(
            "--assert-snap-stable is only supported by the host app probe (`measure --app-bin`)"
                .into(),
        );
    }
    if parsed.undo_coalesced_steps.is_some()
        || parsed.undo_label_prefix.is_some()
        || parsed.undo_unchanged
    {
        return Err(
            "--assert-undo-* flags are only supported by the host app probe (`measure --app-bin`)"
                .into(),
        );
    }
    if parsed.diff_path.is_some() && parsed.baseline_path.is_none() {
        return Err("--diff requires --baseline".into());
    }
    if parsed.approve_baseline_path.is_some() && parsed.baseline_path.is_some() {
        return Err("use either --baseline or --approve-baseline, not both".into());
    }
    if parsed.approve_baseline_path.is_some() && parsed.diff_path.is_some() {
        return Err("--diff cannot be used while approving a baseline".into());
    }
    if parsed.full_page
        && parsed.snapshot_path.is_none()
        && parsed.baseline_path.is_none()
        && parsed.approve_baseline_path.is_none()
    {
        return Err("--full-page requires --snapshot, --baseline, or --approve-baseline".into());
    }
    if parsed.full_page && (parsed.scroll_x.is_some() || parsed.scroll_y.is_some()) {
        return Err("--full-page cannot be combined with --scroll-x or --scroll-y".into());
    }
    if !parsed.sample_times_ms.is_empty() && parsed.interactions.is_empty() {
        return Err(
            "--sample-ms requires at least one --action, --click, --type, --tab, or --pointer interaction"
                .into(),
        );
    }
    if parsed.max_headless_frame_ms.is_some()
        && parsed.interactions.is_empty()
        && parsed.scrolls.is_empty()
    {
        return Err(
            "--max-headless-frame-ms requires at least one synthetic action, click, type, tab, pointer, scroll, or animation sample".into(),
        );
    }
    if !parsed.stationary_labels.is_empty() && parsed.sample_times_ms.len() < 2 {
        return Err("--assert-stationary requires at least two --sample-ms values".into());
    }
    if !parsed.motion_labels.is_empty() && parsed.sample_times_ms.len() < 2 {
        return Err("--assert-motion requires at least two --sample-ms values".into());
    }
    if !parsed.settled_labels.is_empty() && parsed.sample_times_ms.len() < 2 {
        return Err("--assert-settled requires at least two --sample-ms values".into());
    }
    if parsed.max_click_dispatch_ms.is_some()
        && !parsed
            .interactions
            .iter()
            .any(|interaction| matches!(interaction, MeasureInteraction::Click(_)))
    {
        return Err("--max-click-dispatch-ms requires at least one --click".into());
    }
    if parsed.quality_options.max_p95_ms.is_some()
        && parsed.quality_options.bench_frames.is_none()
        && !parsed.quality_options.bench_interaction
        && !parsed.quality_options.sweep_scroll
    {
        return Err(
            "--max-p95-ms requires --bench-frames, --bench-interaction, or --sweep-scroll".into(),
        );
    }
    if parsed.quality_options.bench_interaction
        && parsed.interactions.is_empty()
        && !parsed.quality_options.sweep_scroll
    {
        return Err("--bench-interaction requires at least one --action/--drag interaction or --sweep-scroll".into());
    }
    if parsed
        .sample_times_ms
        .windows(2)
        .any(|times| times[0] >= times[1])
    {
        return Err("--sample-ms values must be strictly increasing".into());
    }
    Ok(())
}

fn validate_image_paths(parsed: &ParsedArgs) -> Result<(), String> {
    let paths = [
        parsed.snapshot_path.as_ref(),
        parsed.baseline_path.as_ref(),
        parsed.approve_baseline_path.as_ref(),
        parsed.diff_path.as_ref(),
    ];
    if parsed.scales.len() > 1 {
        require_path_placeholders(
            paths,
            &["{scale}"],
            "multiple scale factors require {scale} in image paths",
        )?;
    }
    if parsed.viewports.len() > 1 {
        require_path_placeholders(
            paths,
            &["{width}", "{height}"],
            "multi-viewport image paths must include {width} and {height}",
        )?;
    }
    if parsed.sample_times_ms.len() > 1 {
        require_path_placeholders(
            paths,
            &["{time}"],
            "multiple animation samples require {time} in image paths",
        )?;
    }
    Ok(())
}

fn resolve_viewports_and_scales(
    parsed: &mut ParsedArgs,
    runtime: &AmeRuntime,
) -> Result<(), String> {
    let explicit_viewports = !parsed.viewports.is_empty();
    if parsed.explicit_width_or_height && explicit_viewports {
        return Err("use either --viewport or --width/--height, not both".into());
    }
    if parsed.scenario_dir.is_some() && parsed.scenario_path.is_none() {
        return Err("--scenario-dir requires --scenario".into());
    }
    if parsed.width_sweep.is_some() && (parsed.explicit_width || explicit_viewports) {
        return Err("use --sweep-width with --height, not --width or --viewport".into());
    }
    if let Some(widths) = parsed.width_sweep.take() {
        parsed
            .viewports
            .extend(widths.into_iter().map(|width| ame_ui::app::Viewport {
                width,
                height: parsed.height,
            }));
    }
    if parsed.viewports.is_empty() {
        if parsed.list_targets && !parsed.explicit_width_or_height {
            parsed.viewports.push(ame_ui::app::Viewport {
                width: (runtime.window.width as u32).max(1),
                height: (runtime.window.height as u32).max(1),
            });
        } else {
            parsed.viewports.push(ame_ui::app::Viewport {
                width: parsed.width,
                height: parsed.height,
            });
        }
    }
    if parsed.scales.is_empty() {
        parsed.scales.push(1.0);
    }
    if parsed
        .scales
        .iter()
        .enumerate()
        .any(|(index, scale)| parsed.scales[..index].contains(scale))
    {
        return Err("--scale values must be unique".into());
    }
    if parsed.interactions.iter().any(|interaction| {
        matches!(interaction, MeasureInteraction::ScaleChange { scale_factor }
            if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor))
    }) {
        return Err("scale change factors must be between 0.25 and 8".into());
    }
    Ok(())
}

fn into_measure_args(parsed: ParsedArgs, runtime: AmeRuntime, compile_ms: f64) -> MeasureArgs {
    let minimum_window_size = [runtime.window.min_width, runtime.window.min_height];
    MeasureArgs {
        scales: parsed.scales,
        viewports: parsed.viewports,
        find_min_width: parsed.find_min_width,
        snapshot_path: parsed.snapshot_path,
        canvas_images: parsed.canvas_images,
        report_html_path: parsed.report_html_path,
        assets_dir: parsed.assets_dir,
        full_page: parsed.full_page,
        full_bleed: parsed.full_bleed,
        content_max_width: parsed.content_max_width,
        scroll_x: parsed.scroll_x,
        scroll_y: parsed.scroll_y,
        frames_dir: parsed.frames_dir,
        scenario_path: parsed.scenario_path,
        scenario_dir: parsed.scenario_dir,
        sweep_scroll_dir: parsed.sweep_scroll_dir,
        frame_count: parsed.frame_count,
        frame_fps: parsed.frame_fps,
        baseline_path: parsed.baseline_path,
        baseline_masks: parsed.baseline_masks,
        approve_baseline_path: parsed.approve_baseline_path,
        diff_path: parsed.diff_path,
        pixel_threshold: parsed.pixel_threshold,
        max_changed_ratio: parsed.max_changed_ratio,
        assert_visual_changed: parsed.assert_visual_changed,
        min_changed_ratio: parsed.min_changed_ratio,
        max_click_dispatch_ms: parsed.max_click_dispatch_ms,
        max_headless_frame_ms: parsed.max_headless_frame_ms,
        max_overflows: parsed.max_overflows,
        max_clipped_text_pixels: parsed.max_clipped_text_pixels,
        quality_options: parsed.quality_options,
        no_overflow_labels: parsed.no_overflow_labels,
        no_clip_labels: parsed.no_clip_labels,
        output_format: parsed.output_format,
        inspect_hud: parsed.inspect_hud,
        list_targets: parsed.list_targets,
        injection_bindings: parsed.injection_bindings,
        expected_window_title: parsed.expected_window_title,
        translation_sources: parsed.translation_sources,
        centering_requests: parsed.centering_requests,
        bounds_requests: parsed.bounds_requests,
        region_color_requests: parsed.region_color_requests,
        text_requests: parsed.text_requests,
        text_assertion_failed: parsed.text_assertion_failed,
        focus_requests: parsed.focus_requests,
        focus_assertion_failed: parsed.focus_assertion_failed,
        probe_focus_order: parsed.probe_focus_order,
        focus_order_expectations: parsed.focus_order_expectations,
        focus_order_failed: parsed.focus_order_failed,
        target_state_requests: parsed.target_state_requests,
        target_state_assertion_failed: parsed.target_state_assertion_failed,
        state_requests: parsed.state_requests,
        state_assertion_failed: parsed.state_assertion_failed,
        size_range_requests: parsed.size_range_requests,
        size_range_failed: parsed.size_range_failed,
        alignment_requests: parsed.alignment_requests,
        overlap_requests: parsed.overlap_requests,
        gap_requests: parsed.gap_requests,
        visual_alignment_requests: parsed.visual_alignment_requests,
        ink_centered_labels: parsed.ink_centered_labels,
        ink_layout_centered_labels: parsed.ink_layout_centered_labels,
        visual_center_labels: parsed.visual_center_labels,
        visual_center_layout_labels: parsed.visual_center_layout_labels,
        tracked_labels: parsed.tracked_labels,
        stationary_labels: parsed.stationary_labels,
        motion_labels: parsed.motion_labels,
        settled_labels: parsed.settled_labels,
        center_tolerance: parsed.center_tolerance,
        bounds_tolerance: parsed.bounds_tolerance,
        alignment_tolerance: parsed.alignment_tolerance,
        overlap_tolerance: parsed.overlap_tolerance,
        gap_tolerance: parsed.gap_tolerance,
        ink_center_tolerance: parsed.ink_center_tolerance,
        visual_center_tolerance: parsed.visual_center_tolerance,
        stationary_tolerance: parsed.stationary_tolerance,
        motion_tolerance: parsed.motion_tolerance,
        settled_tolerance: parsed.settled_tolerance,
        interactions: parsed.interactions,
        pointer_timings: parsed.pointer_timings,
        drag_timings: parsed.drag_timings,
        drag_steps: parsed.drag_steps,
        gesture_timings: parsed.gesture_timings,
        focus_timings: parsed.focus_timings,
        sample_times_ms: parsed.sample_times_ms,
        scrolls: parsed.scrolls,
        minimum_window_size,
        first_runtime: Some(runtime),
        compile_ms_total: compile_ms,
        build_layout_ms: 0.0,
        initial_build_max_ms: 0.0,
        headless_frame_max_ms: 0.0,
        action_timings: Vec::new(),
        click_timings: Vec::new(),
        type_timings: Vec::new(),
        key_press_timings: Vec::new(),
        scale_change_timings: Vec::new(),
        system_theme_timings: Vec::new(),
        window_focus_timings: Vec::new(),
        cursor_assertions: Vec::new(),
        ime_cursor_area_assertions: Vec::new(),
        file_drop_timings: Vec::new(),
        ime_input_assertions: Vec::new(),
        window_title_assertions: Vec::new(),
        scroll_timings: Vec::new(),
    }
}

pub(super) fn parse_measure_args(
    arguments: Vec<String>,
    runtime: AmeRuntime,
    compile_ms: f64,
) -> Result<MeasureArgs, String> {
    let mut parsed = parse_arguments(arguments)?;
    resolve_viewports_and_scales(&mut parsed, &runtime)?;
    validate_ranges(&parsed)?;
    validate_flag_combinations(&parsed)?;
    validate_image_paths(&parsed)?;
    Ok(into_measure_args(parsed, runtime, compile_ms))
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
    fn bench_interaction_requires_a_measured_interaction() {
        let runtime = compile("test.ame", "app Test { window { title: \"Test\" size: 640, 480 min_size: 320, 240 } view { Text(\"hi\") } }\n").unwrap();
        let args = vec!["--bench-interaction".into()];
        let err = match parse_measure_args(args, runtime, 1.0) {
            Ok(_) => panic!("expected --bench-interaction without interactions to fail"),
            Err(e) => e,
        };
        assert!(err.contains("--action/--drag"), "unexpected error: {err}");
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
