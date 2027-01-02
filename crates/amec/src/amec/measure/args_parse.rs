use super::*;
use std::path::PathBuf;

#[path = "args_parse/interactions.rs"]
mod interactions;
#[path = "args_parse/layout_assertions.rs"]
mod layout_assertions;

pub(crate) struct ParsedArgs {
    pub(crate) scales: Vec<f32>,
    pub(crate) viewports: Vec<ame_ui::app::Viewport>,
    pub(crate) snapshot_path: Option<PathBuf>,
    pub(crate) canvas_images: Vec<(String, PathBuf)>,
    pub(crate) report_html_path: Option<PathBuf>,
    pub(crate) assets_dir: Option<PathBuf>,
    pub(crate) full_page: bool,
    pub(crate) full_bleed: bool,
    pub(crate) content_max_width: Option<Option<f32>>,
    pub(crate) scroll_x: Option<f32>,
    pub(crate) scroll_y: Option<f32>,
    pub(crate) frames_dir: Option<PathBuf>,
    pub(crate) scenario_path: Option<PathBuf>,
    pub(crate) scenario_dir: Option<PathBuf>,
    pub(crate) sweep_scroll_dir: Option<PathBuf>,
    pub(crate) frame_count: usize,
    pub(crate) frame_fps: u32,
    pub(crate) baseline_path: Option<PathBuf>,
    pub(crate) baseline_masks: Vec<String>,
    pub(crate) approve_baseline_path: Option<PathBuf>,
    pub(crate) diff_path: Option<PathBuf>,
    pub(crate) pixel_threshold: u8,
    pub(crate) max_changed_ratio: f64,
    pub(crate) assert_visual_changed: bool,
    pub(crate) min_changed_ratio: Option<f64>,
    pub(crate) max_click_dispatch_ms: Option<f64>,
    pub(crate) max_headless_frame_ms: Option<f64>,
    pub(crate) max_overflows: Option<usize>,
    pub(crate) max_clipped_text_pixels: Option<u64>,
    pub(crate) quality_options: super::super::QualityAuditOptions,
    pub(crate) no_overflow_labels: Vec<String>,
    pub(crate) no_clip_labels: Vec<String>,
    pub(crate) output_format: &'static str,
    pub(crate) inspect_hud: bool,
    pub(crate) list_targets: bool,
    pub(crate) injection_bindings: Vec<(String, String)>,
    pub(crate) expected_window_title: Option<String>,
    pub(crate) translation_sources: ame_ui::lang::ExternalTranslationSources,
    pub(crate) centering_requests: Vec<CenteringRequest>,
    pub(crate) bounds_requests: Vec<BoundsRequest>,
    pub(crate) region_color_requests: Vec<RegionColorRequest>,
    pub(crate) region_diff_requests: Vec<RegionDiffRequest>,
    pub(crate) region_diff_during_requests: Vec<RegionDiffRequest>,
    pub(crate) no_jump_max_px: Option<f64>,
    pub(crate) snap_stable_frames: Option<usize>,
    pub(crate) undo_coalesced_steps: Option<usize>,
    pub(crate) undo_label_prefix: Option<String>,
    pub(crate) undo_unchanged: bool,
    pub(crate) text_requests: Vec<TextRequest>,
    pub(crate) text_assertion_failed: bool,
    pub(crate) focus_requests: Vec<FocusRequest>,
    pub(crate) focus_assertion_failed: bool,
    pub(crate) probe_focus_order: bool,
    pub(crate) focus_order_expectations: Vec<super::super::focus_order::FocusOrderExpectation>,
    pub(crate) focus_order_failed: bool,
    pub(crate) target_state_requests: Vec<TargetStateRequest>,
    pub(crate) target_state_assertion_failed: bool,
    pub(crate) state_requests: Vec<StateRequest>,
    pub(crate) state_assertion_failed: bool,
    pub(crate) size_range_requests: Vec<SizeRangeRequest>,
    pub(crate) size_range_failed: bool,
    pub(crate) alignment_requests: Vec<AlignmentRequest>,
    pub(crate) overlap_requests: Vec<OverlapRequest>,
    pub(crate) gap_requests: Vec<GapRequest>,
    pub(crate) visual_alignment_requests: Vec<AlignmentRequest>,
    pub(crate) ink_centered_labels: Vec<String>,
    pub(crate) ink_layout_centered_labels: Vec<String>,
    pub(crate) visual_center_labels: Vec<String>,
    pub(crate) visual_center_layout_labels: Vec<String>,
    pub(crate) tracked_labels: Vec<String>,
    pub(crate) stationary_labels: Vec<String>,
    pub(crate) motion_labels: Vec<String>,
    pub(crate) settled_labels: Vec<String>,
    pub(crate) center_tolerance: f32,
    pub(crate) bounds_tolerance: f32,
    pub(crate) alignment_tolerance: f32,
    pub(crate) overlap_tolerance: f32,
    pub(crate) gap_tolerance: f32,
    pub(crate) ink_center_tolerance: f32,
    pub(crate) visual_center_tolerance: f32,
    pub(crate) stationary_tolerance: f32,
    pub(crate) motion_tolerance: f32,
    pub(crate) settled_tolerance: f32,
    pub(crate) interactions: Vec<MeasureInteraction>,
    pub(crate) pointer_timings: Vec<serde_json::Value>,
    pub(crate) drag_timings: Vec<serde_json::Value>,
    pub(crate) drag_steps: usize,
    pub(crate) has_explicit_drag_steps: bool,
    pub(crate) has_per_drag_steps: bool,
    pub(crate) gesture_timings: Vec<serde_json::Value>,
    pub(crate) focus_timings: Vec<serde_json::Value>,
    pub(crate) sample_times_ms: Vec<u64>,
    pub(crate) scrolls: Vec<[f64; 4]>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) width_sweep: Option<Vec<u32>>,
    pub(crate) find_min_width: Option<crate::measure::min_width::MinWidthSearchSpec>,
    pub(crate) explicit_width: bool,
    pub(crate) explicit_width_or_height: bool,
}

impl Default for ParsedArgs {
    fn default() -> Self {
        Self {
            scales: Vec::new(),
            viewports: Vec::new(),
            snapshot_path: None,
            canvas_images: Vec::new(),
            report_html_path: None,
            assets_dir: None,
            full_page: false,
            full_bleed: true,
            content_max_width: None,
            scroll_x: None,
            scroll_y: None,
            frames_dir: None,
            scenario_path: None,
            scenario_dir: None,
            sweep_scroll_dir: None,
            frame_count: DEFAULT_FRAME_COUNT,
            frame_fps: DEFAULT_FRAME_FPS,
            baseline_path: None,
            baseline_masks: Vec::new(),
            approve_baseline_path: None,
            diff_path: None,
            pixel_threshold: 2,
            max_changed_ratio: 0.0,
            assert_visual_changed: false,
            min_changed_ratio: None,
            max_click_dispatch_ms: None,
            max_headless_frame_ms: None,
            max_overflows: None,
            max_clipped_text_pixels: None,
            quality_options: super::super::QualityAuditOptions::default(),
            no_overflow_labels: Vec::new(),
            no_clip_labels: Vec::new(),
            output_format: "json",
            inspect_hud: false,
            list_targets: false,
            injection_bindings: Vec::new(),
            expected_window_title: None,
            translation_sources: ame_ui::lang::ExternalTranslationSources::default(),
            centering_requests: Vec::new(),
            bounds_requests: Vec::new(),
            region_color_requests: Vec::new(),
            region_diff_requests: Vec::new(),
            region_diff_during_requests: Vec::new(),
            no_jump_max_px: None,
            snap_stable_frames: None,
            undo_coalesced_steps: None,
            undo_label_prefix: None,
            undo_unchanged: false,
            text_requests: Vec::new(),
            text_assertion_failed: false,
            focus_requests: Vec::new(),
            focus_assertion_failed: false,
            probe_focus_order: false,
            focus_order_expectations: Vec::new(),
            focus_order_failed: false,
            target_state_requests: Vec::new(),
            target_state_assertion_failed: false,
            state_requests: Vec::new(),
            state_assertion_failed: false,
            size_range_requests: Vec::new(),
            size_range_failed: false,
            alignment_requests: Vec::new(),
            overlap_requests: Vec::new(),
            gap_requests: Vec::new(),
            visual_alignment_requests: Vec::new(),
            ink_centered_labels: Vec::new(),
            ink_layout_centered_labels: Vec::new(),
            visual_center_labels: Vec::new(),
            visual_center_layout_labels: Vec::new(),
            tracked_labels: Vec::new(),
            stationary_labels: Vec::new(),
            motion_labels: Vec::new(),
            settled_labels: Vec::new(),
            center_tolerance: 2.0,
            bounds_tolerance: 2.0,
            alignment_tolerance: 2.0,
            overlap_tolerance: 0.0,
            gap_tolerance: 2.0,
            ink_center_tolerance: 3.0,
            visual_center_tolerance: 3.0,
            stationary_tolerance: 1.0,
            motion_tolerance: 1.0,
            settled_tolerance: 1.0,
            interactions: Vec::new(),
            pointer_timings: Vec::new(),
            drag_timings: Vec::new(),
            drag_steps: 30,
            has_explicit_drag_steps: false,
            has_per_drag_steps: false,
            gesture_timings: Vec::new(),
            focus_timings: Vec::new(),
            sample_times_ms: Vec::new(),
            scrolls: Vec::new(),
            width: 1280,
            height: 800,
            width_sweep: None,
            find_min_width: None,
            explicit_width: false,
            explicit_width_or_height: false,
        }
    }
}

fn normalize_arguments(remaining: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::with_capacity(remaining.len() + 1);
    let mut index = 0;
    while index < remaining.len() {
        if remaining[index] == "--sweep-scroll" {
            normalized.push(remaining[index].clone());
            if let Some(next) = remaining.get(index + 1)
                && !next.starts_with('-')
            {
                normalized.push(next.clone());
                index += 2;
            } else {
                normalized.push("all".to_owned());
                index += 1;
            }
        } else if matches!(
            remaining[index].as_str(),
            "--full-page"
                | "--full-bleed"
                | "--inspect"
                | "--inspect-hud"
                | "--list-targets"
                | "--probe-focus-order"
                | "--assert-visual-changed"
                | "--assert-undo-unchanged"
                | "--shift"
                | "--alt"
        ) || super::super::quality_audits::is_boolean_flag(remaining[index].as_str())
        {
            normalized.push(remaining[index].clone());
            normalized.push("true".to_owned());
            index += 1;
        } else {
            normalized.push(remaining[index].clone());
            match remaining.get(index + 1) {
                Some(value) if !value.starts_with("--") => {
                    normalized.push(value.clone());
                    index += 2;
                }
                _ => index += 1,
            }
        }
    }
    normalized
}

fn try_parse_assertion_flag(
    flag: &str,
    value: &str,
    parsed: &mut ParsedArgs,
) -> Result<bool, String> {
    match flag {
        "--assert-window-title" => parsed.expected_window_title = Some(value.to_owned()),
        "--probe-focus-order" => {
            if value != "true" {
                return Err("--probe-focus-order expects `true`".into());
            }
            parsed.probe_focus_order = true;
        }
        "--expect-focus-order" => {
            parsed.probe_focus_order = true;
            parsed.focus_order_expectations.push(
                super::super::focus_order::FocusOrderExpectation {
                    forward: super::super::focus_order::parse_focus_order_list(value),
                    reverse: None,
                },
            );
        }
        "--expect-reverse-focus-order" => {
            parsed.probe_focus_order = true;
            let reverse = super::super::focus_order::parse_focus_order_list(value);
            if let Some(last) = parsed.focus_order_expectations.last_mut()
                && last.reverse.is_none()
            {
                last.reverse = Some(reverse);
            } else {
                parsed.focus_order_expectations.push(
                    super::super::focus_order::FocusOrderExpectation {
                        forward: reverse.iter().rev().cloned().collect(),
                        reverse: Some(reverse),
                    },
                );
            }
        }
        "--assert-no-jump" => {
            let max_px = value
                .parse::<f64>()
                .map_err(|_| "--assert-no-jump requires a finite non-negative pixel distance")?;
            if !max_px.is_finite() || max_px < 0.0 {
                return Err(
                    "--assert-no-jump requires a finite non-negative pixel distance".into(),
                );
            }
            parsed.no_jump_max_px = Some(max_px);
        }
        "--assert-snap-stable" => {
            let frames = value
                .parse::<usize>()
                .map_err(|_| "--assert-snap-stable requires a positive frame count")?;
            if !(2..=600).contains(&frames) {
                return Err("--assert-snap-stable frames must be between 2 and 600".into());
            }
            parsed.snap_stable_frames = Some(frames);
        }
        "--assert-undo-coalesced" => {
            let steps = value
                .parse::<usize>()
                .map_err(|_| "--assert-undo-coalesced requires a non-negative integer")?;
            if steps > 1000 {
                return Err("--assert-undo-coalesced steps must be 1000 or fewer".into());
            }
            parsed.undo_coalesced_steps = Some(steps);
        }
        "--assert-undo-label" => {
            if value.trim().is_empty() {
                return Err("--assert-undo-label prefix cannot be empty".into());
            }
            parsed.undo_label_prefix = Some(value.to_owned());
        }
        "--assert-undo-unchanged" => {
            if value != "true" {
                return Err("--assert-undo-unchanged expects `true`".into());
            }
            parsed.undo_unchanged = true;
        }
        "--assert-visual-changed" => {
            if value != "true" {
                return Err("--assert-visual-changed expects `true`".into());
            }
            parsed.assert_visual_changed = true;
        }
        "--assert-no-overflow" => {
            if value.is_empty() || value.starts_with("--") {
                return Err("--assert-no-overflow requires a LABEL argument".into());
            }
            parsed.no_overflow_labels.push(value.to_owned());
        }
        "--assert-no-clip" => {
            if value.is_empty() || value.starts_with("--") {
                return Err("--assert-no-clip requires a LABEL argument".into());
            }
            parsed.no_clip_labels.push(value.to_owned());
        }
        "--assert-text" => {
            if value.is_empty() {
                return Err("text assertion value cannot be empty".into());
            }
            parsed.text_requests.push(TextRequest {
                expected: value.to_owned(),
                match_mode: TextMatchMode::Exact,
            });
        }
        "--assert-text-contains" => {
            if value.is_empty() {
                return Err("text substring assertion cannot be empty".into());
            }
            parsed.text_requests.push(TextRequest {
                expected: value.to_owned(),
                match_mode: TextMatchMode::Contains,
            });
        }
        "--assert-focused" => {
            if value.is_empty() {
                return Err("focus assertion label cannot be empty".into());
            }
            parsed.focus_requests.push(FocusRequest {
                label: value.to_owned(),
            });
        }
        "--assert-enabled" | "--assert-visible" | "--assert-focusable" => {
            let kind = match flag {
                "--assert-enabled" => TargetStateKind::Enabled,
                "--assert-visible" => TargetStateKind::Visible,
                "--assert-focusable" => TargetStateKind::Focusable,
                _ => unreachable!(),
            };
            let (label, expected) = if let Some((l, r)) = value.rsplit_once('=') {
                let expected = match r {
                    "true" => true,
                    "false" => false,
                    _ => {
                        return Err(format!("{flag} expected `LABEL` or `LABEL=true|false`"));
                    }
                };
                (l.to_owned(), expected)
            } else {
                (value.to_owned(), true)
            };
            if label.is_empty() {
                return Err(format!("{flag} label cannot be empty"));
            }
            parsed.target_state_requests.push(TargetStateRequest {
                label,
                kind,
                expected,
            });
        }
        "--assert-state" => {
            let (name, expected) = value
                .split_once('=')
                .ok_or("state assertion must be written `NAME=JSON_VALUE`")?;
            if name.is_empty() {
                return Err("state assertion name cannot be empty".into());
            }
            let expected = serde_json::from_str(expected)
                .map_err(|_| "state assertion value must be valid JSON")?;
            parsed.state_requests.push(StateRequest {
                name: name.to_owned(),
                expected,
            });
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn try_parse_runtime_flag(
    flag: &str,
    value: &str,
    parsed: &mut ParsedArgs,
) -> Result<bool, String> {
    match flag {
        "--mask" | "--baseline-mask" => {
            if value.trim().is_empty() {
                return Err(format!("{flag} cannot be empty"));
            }
            parsed.baseline_masks.push(value.to_owned());
        }
        "--translations" => parsed
            .translation_sources
            .ame_files
            .push(PathBuf::from(value)),
        "--locales" => parsed
            .translation_sources
            .locales_dirs
            .push(PathBuf::from(value)),
        "--list-targets" => {
            if value != "true" {
                return Err("--list-targets expects `true`".into());
            }
            parsed.list_targets = true;
        }
        "--width" => {
            parsed.width = value.parse().map_err(|_| "invalid width")?;
            parsed.explicit_width = true;
            parsed.explicit_width_or_height = true;
        }
        "--height" => {
            parsed.height = value.parse().map_err(|_| "invalid height")?;
            parsed.explicit_width_or_height = true;
        }
        "--viewport" => {
            let (width, height) = value
                .split_once('x')
                .ok_or("viewport must be WIDTHxHEIGHT")?;
            parsed.viewports.push(ame_ui::app::Viewport {
                width: width.parse().map_err(|_| "invalid viewport width")?,
                height: height.parse().map_err(|_| "invalid viewport height")?,
            });
        }
        "--sweep-width" => {
            if parsed.width_sweep.is_some() {
                return Err("--sweep-width may only be specified once".into());
            }
            if parsed.find_min_width.is_some() {
                return Err("--sweep-width cannot be combined with --find-min-width".into());
            }
            parsed.width_sweep = Some(expand_width_sweep(value)?);
        }
        "--find-min-width" => {
            if parsed.find_min_width.is_some() {
                return Err("--find-min-width may only be specified once".into());
            }
            if parsed.width_sweep.is_some() {
                return Err("--find-min-width cannot be combined with --sweep-width".into());
            }
            parsed.find_min_width = Some(crate::measure::min_width::parse_min_width_spec(value)?);
        }
        "--scale" => parsed
            .scales
            .push(value.parse().map_err(|_| "invalid scale")?),
        "--min-changed-ratio" => {
            let ratio: f64 = value
                .parse()
                .map_err(|_| "min-changed-ratio must be a float in [0.0, 1.0]")?;
            if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
                return Err("min-changed-ratio must be in [0.0, 1.0]".into());
            }
            parsed.min_changed_ratio = Some(ratio);
        }
        "--snapshot" => parsed.snapshot_path = Some(PathBuf::from(value)),
        "--canvas-image" => {
            parsed
                .canvas_images
                .push(crate::measure::canvas_images::parse_canvas_image_spec(
                    value,
                )?)
        }
        "--report-html" => parsed.report_html_path = Some(PathBuf::from(value)),
        "--frames-dir" => {
            if value.is_empty() {
                return Err("--frames-dir path cannot be empty".into());
            }
            parsed.frames_dir = Some(PathBuf::from(value));
        }
        "--scenario" => {
            if value.is_empty() {
                return Err("--scenario path cannot be empty".into());
            }
            parsed.scenario_path = Some(PathBuf::from(value));
        }
        "--scenario-dir" => {
            if value.is_empty() {
                return Err("--scenario-dir path cannot be empty".into());
            }
            parsed.scenario_dir = Some(PathBuf::from(value));
        }
        "--sweep-scroll-dir" => {
            if value.is_empty() {
                return Err("--sweep-scroll-dir path cannot be empty".into());
            }
            parsed.sweep_scroll_dir = Some(PathBuf::from(value));
            parsed.quality_options.sweep_scroll = true;
        }
        "--frame-count" => {
            parsed.frame_count = value
                .parse()
                .map_err(|_| "--frame-count must be an integer from 1 to 3600")?;
            if !(1..=3600).contains(&parsed.frame_count) {
                return Err("--frame-count must be an integer from 1 to 3600".into());
            }
        }
        "--frame-fps" => {
            parsed.frame_fps = value
                .parse()
                .map_err(|_| "--frame-fps must be an integer from 1 to 240")?;
            if !(1..=240).contains(&parsed.frame_fps) {
                return Err("--frame-fps must be an integer from 1 to 240".into());
            }
        }
        "--assets" => parsed.assets_dir = Some(PathBuf::from(value)),
        "--full-page" => {
            if value != "true" {
                return Err("--full-page expects `true`".into());
            }
            parsed.full_page = true;
        }
        "--full-bleed" => {
            if value != "true" {
                return Err("--full-bleed expects `true`".into());
            }
            parsed.full_bleed = true;
        }
        "--content-max-width" => {
            let trimmed = value.trim();
            if trimmed.eq_ignore_ascii_case("none") {
                parsed.content_max_width = Some(None);
            } else {
                let width: f32 = trimmed.parse().map_err(
                    |_| "--content-max-width expects a positive number in logical px or `none`",
                )?;
                if !width.is_finite() || width <= 0.0 || width > 32_768.0 {
                    return Err(
                        "--content-max-width must be finite and within (0, 32768] or `none`".into(),
                    );
                }
                parsed.content_max_width = Some(Some(width));
            }
        }
        "--inspect" | "--inspect-hud" => {
            if value != "true" {
                return Err("--inspect expects `true`".into());
            }
            parsed.inspect_hud = true;
        }
        "--bindings" => {
            // Inject initial binding values before the first frame renders:
            // NAME=VALUE, where VALUE is typed true/false -> Bool, integer
            // -> Int, decimal -> Float, everything else -> String. Repeat
            // the flag for multiple bindings (values may not contain
            // newlines; commas are allowed).
            let value = value.trim();
            let Some((name, raw)) = value.split_once('=') else {
                return Err("--bindings expects NAME=VALUE".into());
            };
            let name = name.trim();
            if name.is_empty() {
                return Err("--bindings expects a non-empty binding name".into());
            }
            parsed
                .injection_bindings
                .push((name.to_owned(), raw.to_owned()));
        }
        "--scroll-y" => {
            let offset = value
                .parse::<f32>()
                .map_err(|_| "invalid --scroll-y offset")?;
            if !offset.is_finite() || offset < 0.0 {
                return Err("--scroll-y must be finite and non-negative".into());
            }
            parsed.scroll_y = Some(offset);
        }
        "--scroll-x" => {
            let offset = value
                .parse::<f32>()
                .map_err(|_| "invalid --scroll-x offset")?;
            if !offset.is_finite() || offset < 0.0 {
                return Err("--scroll-x must be finite and non-negative".into());
            }
            parsed.scroll_x = Some(offset);
        }
        "--baseline" => parsed.baseline_path = Some(PathBuf::from(value)),
        "--approve-baseline" => parsed.approve_baseline_path = Some(PathBuf::from(value)),
        "--diff" => parsed.diff_path = Some(PathBuf::from(value)),
        "--threshold" => {
            parsed.pixel_threshold = value
                .parse()
                .map_err(|_| "pixel threshold must be an integer from 0 to 255")?
        }
        "--max-changed-ratio" => {
            let ratio: f64 = value
                .parse()
                .map_err(|_| "maximum changed ratio must be a finite number between 0 and 1")?;
            if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
                return Err("maximum changed ratio must be a finite number between 0 and 1".into());
            }
            parsed.max_changed_ratio = ratio;
        }
        "--max-click-dispatch-ms" => {
            let budget: f64 = value
                .parse()
                .map_err(|_| "maximum click dispatch time must be a finite non-negative number")?;
            if !budget.is_finite() || budget < 0.0 {
                return Err(
                    "maximum click dispatch time must be a finite non-negative number".into(),
                );
            }
            parsed.max_click_dispatch_ms = Some(budget);
        }
        "--max-headless-frame-ms" => {
            let budget: f64 = value
                .parse()
                .map_err(|_| "maximum headless frame time must be a finite non-negative number")?;
            if !budget.is_finite() || budget < 0.0 {
                return Err(
                    "maximum headless frame time must be a finite non-negative number".into(),
                );
            }
            parsed.max_headless_frame_ms = Some(budget);
        }
        "--max-overflows" => {
            parsed.max_overflows = Some(
                value
                    .parse()
                    .map_err(|_| "maximum overflow count must be a non-negative integer")?,
            )
        }
        "--max-clipped-text-pixels" => {
            parsed.max_clipped_text_pixels = Some(
                value
                    .parse()
                    .map_err(|_| "maximum clipped text pixels must be a non-negative integer")?,
            )
        }
        "--output" => {
            parsed.output_format = match value {
                "json" => "json",
                "summary" => "summary",
                "compact" => "compact",
                "quiet" => "quiet",
                _ => {
                    return Err("--output must be `json`, `summary`, `compact`, or `quiet`".into());
                }
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(crate) fn parse_arguments(arguments: Vec<String>) -> Result<ParsedArgs, String> {
    let mut parsed = ParsedArgs::default();
    let normalized = normalize_arguments(arguments);
    let (pairs, remainder) = normalized.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(usage());
    }
    for [flag, value] in pairs {
        if let Some(i) = crate::measure_ime_flags::parse(flag, value)? {
            parsed.interactions.push(i);
            continue;
        }
        if super::super::quality_audits::parse_flag(flag, value, &mut parsed.quality_options)? {
            continue;
        }
        if interactions::try_parse_interaction(flag, value, &mut parsed)? {
            continue;
        }
        if layout_assertions::try_parse_layout_assertion(flag, value, &mut parsed)? {
            continue;
        }
        if try_parse_assertion_flag(flag, value, &mut parsed)? {
            continue;
        }
        if try_parse_runtime_flag(flag, value, &mut parsed)? {
            continue;
        }
        return Err(usage());
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::super::MeasureInteraction;
    use super::parse_arguments;

    #[test]
    fn per_drag_steps_parsing_and_conflict_diagnostics() {
        let parsed = parse_arguments(vec![
            "--drag".into(),
            "10,20->100,20@12".into(),
            "--drag".into(),
            "30,40->30,200@45".into(),
        ])
        .expect("per-drag steps parse");
        assert_eq!(parsed.interactions.len(), 2);
        match (&parsed.interactions[0], &parsed.interactions[1]) {
            (
                MeasureInteraction::Drag {
                    steps: Some(12), ..
                },
                MeasureInteraction::Drag {
                    steps: Some(45), ..
                },
            ) => {}
            _other => panic!("unexpected drag interactions"),
        }

        let global = parse_arguments(vec![
            "--drag".into(),
            "10,20->100,20".into(),
            "--drag-steps".into(),
            "24".into(),
        ])
        .expect("global drag-steps parses");
        assert_eq!(global.drag_steps, 24);
        assert!(matches!(
            global.interactions[0],
            MeasureInteraction::Drag { steps: None, .. }
        ));

        let conflict = parse_arguments(vec![
            "--drag".into(),
            "10,20->100,20@12".into(),
            "--drag-steps".into(),
            "24".into(),
        ]);
        assert!(conflict.is_err());

        let region = parse_arguments(vec![
            "--assert-region-color".into(),
            "10,10,20,20=#ff0000,4,0.95".into(),
        ])
        .expect("parses --assert-region-color");
        assert_eq!(region.region_color_requests.len(), 1);
    }

    #[test]
    fn parses_relative_drag_flags_and_visual_changed_thresholds() {
        let parsed = parse_arguments(vec![
            "--drag-canvas".into(),
            "probe.timeline:80,0@10".into(),
            "--drag-widget".into(),
            "Scrubber:-20,5".into(),
            "--assert-visual-changed".into(),
            "--min-changed-ratio".into(),
            "0.02".into(),
        ])
        .expect("parses relative drag flags");
        assert!(parsed.assert_visual_changed);
        assert_eq!(parsed.min_changed_ratio, Some(0.02));
        assert!(matches!(
            &parsed.interactions[0],
            MeasureInteraction::DragCanvas {
                canvas_id,
                dx,
                dy,
                steps: Some(10),
                ..
            } if canvas_id == "probe.timeline" && (*dx - 80.0).abs() < 1e-6 && dy.abs() < 1e-6
        ));
        assert!(matches!(
            &parsed.interactions[1],
            MeasureInteraction::DragWidget {
                label,
                dx,
                dy,
                steps: None,
                ..
            } if label == "Scrubber" && (*dx + 20.0).abs() < 1e-6 && (*dy - 5.0).abs() < 1e-6
        ));
    }

    #[test]
    fn parses_drag_modifiers_and_tactile_assertions() {
        let parsed = parse_arguments(vec![
            "--drag".into(),
            "0,0->100,0@10".into(),
            "--drag-modifiers".into(),
            "shift".into(),
            "--drag-modifiers-at".into(),
            "0.5=".into(),
            "--drag-canvas".into(),
            "kagari.viewport:40,0@5".into(),
            "--shift".into(),
            "--assert-region-diff".into(),
            "10,10,20,20=0.05".into(),
            "--assert-no-jump".into(),
            "20".into(),
            "--assert-snap-stable".into(),
            "3".into(),
        ])
        .expect("parses drag modifiers and tactile assertions");
        assert_eq!(parsed.region_diff_requests.len(), 1);
        assert_eq!(parsed.region_diff_requests[0].min_ratio, 0.05);
        assert_eq!(parsed.no_jump_max_px, Some(20.0));
        assert_eq!(parsed.snap_stable_frames, Some(3));
        match &parsed.interactions[0] {
            MeasureInteraction::Drag {
                modifiers,
                modifiers_at,
                ..
            } => {
                assert!(modifiers.shift);
                assert_eq!(modifiers_at.len(), 1);
                assert_eq!(modifiers_at[0].0, 0.5);
                assert!(modifiers_at[0].1.is_empty());
            }
            _ => panic!("expected drag interaction"),
        }
        match &parsed.interactions[1] {
            MeasureInteraction::DragCanvas { modifiers, .. } => assert!(modifiers.shift),
            _ => panic!("expected drag-canvas interaction"),
        }
        assert!(
            parse_arguments(vec!["--drag-modifiers".into(), "shift".into()]).is_err(),
            "--drag-modifiers without a drag must fail"
        );
        assert!(
            parse_arguments(vec![
                "--drag".into(),
                "0,0->10,10".into(),
                "--drag-modifiers-at".into(),
                "1.5=shift".into(),
            ])
            .is_err(),
            "out-of-range modifier switch fraction must fail"
        );
        assert!(
            parse_arguments(vec![
                "--assert-region-diff".into(),
                "10,10,20,20=2.0".into()
            ])
            .is_err(),
            "region diff ratio above 1 must fail"
        );
    }

    #[test]
    fn default_measure_layout_is_full_bleed() {
        let parsed = parse_arguments(vec!["--viewport".into(), "390x844".into()])
            .expect("default measure arguments parse");
        assert!(
            parsed.full_bleed,
            "measure must render the root edge-to-edge without implicit chrome margins"
        );
    }

    #[test]
    fn strict_locales_is_rejected_in_measure() {
        let err = match parse_arguments(vec!["--strict-locales".into()]) {
            Ok(_) => panic!("--strict-locales must be rejected"),
            Err(err) => err,
        };
        assert!(err.contains("usage"), "unexpected error: {err}");
    }

    #[test]
    fn numeric_ranges_report_flag_specific_errors() {
        let cases = [
            ("--max-changed-ratio", "NaN", "maximum changed ratio"),
            ("--max-changed-ratio", "1.5", "maximum changed ratio"),
            (
                "--max-click-dispatch-ms",
                "NaN",
                "maximum click dispatch time",
            ),
            (
                "--max-click-dispatch-ms",
                "-1",
                "maximum click dispatch time",
            ),
            (
                "--max-headless-frame-ms",
                "NaN",
                "maximum headless frame time",
            ),
            ("--center-tolerance", "NaN", "center tolerance"),
            ("--center-tolerance", "-1", "center tolerance"),
        ];
        for (flag, value, expected) in cases {
            let err = match parse_arguments(vec![flag.into(), value.into()]) {
                Ok(_) => panic!("{flag} {value} must be rejected"),
                Err(err) => err,
            };
            assert!(
                err.contains(expected),
                "{flag} {value}: unexpected error: {err}"
            );
        }
    }

    #[test]
    fn snap_stable_requires_at_least_two_frames() {
        let err = match parse_arguments(vec!["--assert-snap-stable".into(), "1".into()]) {
            Ok(_) => panic!("a single frame has nothing to compare"),
            Err(err) => err,
        };
        assert!(err.contains("between 2 and 600"), "unexpected error: {err}");
        let parsed = parse_arguments(vec!["--assert-snap-stable".into(), "2".into()])
            .expect("two frames are valid");
        assert_eq!(parsed.snap_stable_frames, Some(2));
    }
}

#[cfg(test)]
#[path = "args_parse/per_drag_tests.rs"]
mod per_drag_tests;
