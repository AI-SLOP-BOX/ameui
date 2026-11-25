use super::*;
use std::path::PathBuf;
#[allow(dead_code)]
pub(super) struct ParsedArgs {
    pub(super) scales: Vec<f32>,
    pub(super) viewports: Vec<ame_ui::app::Viewport>,
    pub(super) snapshot_path: Option<PathBuf>,
    pub(super) assets_dir: Option<PathBuf>,
    pub(super) full_page: bool,
    pub(super) full_bleed: bool,
    pub(super) scroll_x: Option<f32>,
    pub(super) scroll_y: Option<f32>,
    pub(super) frames_dir: Option<PathBuf>,
    pub(super) frame_count: usize,
    pub(super) frame_fps: u32,
    pub(super) baseline_path: Option<PathBuf>,
    pub(super) approve_baseline_path: Option<PathBuf>,
    pub(super) diff_path: Option<PathBuf>,
    pub(super) pixel_threshold: u8,
    pub(super) max_changed_ratio: f64,
    pub(super) max_click_dispatch_ms: Option<f64>,
    pub(super) max_headless_frame_ms: Option<f64>,
    pub(super) max_overflows: Option<usize>,
    pub(super) max_clipped_text_pixels: Option<u64>,
    pub(super) no_overflow_labels: Vec<String>,
    pub(super) no_clip_labels: Vec<String>,
    pub(super) output_format: &'static str,
    pub(super) inspect_hud: bool,
    pub(super) injection_bindings: Vec<(String, String)>,
    pub(super) expected_window_title: Option<String>,
    pub(super) centering_requests: Vec<CenteringRequest>,
    pub(super) bounds_requests: Vec<BoundsRequest>,
    pub(super) text_requests: Vec<TextRequest>,
    pub(super) text_assertion_failed: bool,
    pub(super) focus_requests: Vec<FocusRequest>,
    pub(super) focus_assertion_failed: bool,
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
    pub(super) gesture_timings: Vec<serde_json::Value>,
    pub(super) focus_timings: Vec<serde_json::Value>,
    pub(super) sample_times_ms: Vec<u64>,
    pub(super) scrolls: Vec<[f64; 4]>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) width_sweep: Option<Vec<u32>>,
    pub(super) explicit_width: bool,
    pub(super) explicit_width_or_height: bool,
}

#[allow(clippy::too_many_lines)]
pub(super) fn parse_arguments(arguments: Vec<String>) -> Result<ParsedArgs, String> {
    let args = arguments.into_iter();

    let mut width = 1280u32;
    let mut height = 800u32;
    let mut scales: Vec<f32> = Vec::new();
    let mut viewports = Vec::new();
    let mut width_sweep: Option<Vec<u32>> = None;
    let mut explicit_width = false;
    let mut explicit_width_or_height = false;
    let mut snapshot_path: Option<PathBuf> = None;
    let mut assets_dir: Option<PathBuf> = None;
    let mut full_page = false;
    let mut full_bleed = false;
    let mut scroll_x: Option<f32> = None;
    let mut scroll_y: Option<f32> = None;
    let mut frames_dir: Option<PathBuf> = None;
    let mut frame_count = DEFAULT_FRAME_COUNT;
    let mut frame_fps = DEFAULT_FRAME_FPS;
    let mut baseline_path: Option<PathBuf> = None;
    let mut approve_baseline_path: Option<PathBuf> = None;
    let mut diff_path: Option<PathBuf> = None;
    let mut pixel_threshold = 2u8;
    let mut max_changed_ratio = 0.0f64;
    let mut max_click_dispatch_ms: Option<f64> = None;
    let mut max_headless_frame_ms: Option<f64> = None;
    let mut max_overflows: Option<usize> = None;
    let mut max_clipped_text_pixels: Option<u64> = None;
    let mut no_overflow_labels = Vec::new();
    let mut no_clip_labels = Vec::new();
    let mut output_format = "json";
    let mut inspect_hud = false;
    let mut injection_bindings: Vec<(String, String)> = Vec::new();
    let mut expected_window_title: Option<String> = None;
    let mut centering_requests = Vec::new();
    let mut bounds_requests = Vec::new();
    let mut text_requests = Vec::new();
    let text_assertion_failed = false;
    let mut focus_requests = Vec::new();
    let focus_assertion_failed = false;
    let mut state_requests = Vec::new();
    let state_assertion_failed = false;
    let mut size_range_requests = Vec::new();
    let size_range_failed = false;
    let mut alignment_requests = Vec::new();
    let mut overlap_requests = Vec::new();
    let mut gap_requests = Vec::new();
    let mut visual_alignment_requests = Vec::new();
    let mut ink_centered_labels = Vec::new();
    let mut ink_layout_centered_labels = Vec::new();
    let mut visual_center_labels = Vec::new();
    let mut visual_center_layout_labels = Vec::new();
    let mut tracked_labels = Vec::new();
    let mut stationary_labels = Vec::new();
    let mut motion_labels = Vec::new();
    let mut settled_labels = Vec::new();
    let mut center_tolerance = 2.0f32;
    let mut bounds_tolerance = 2.0f32;
    let mut alignment_tolerance = 2.0f32;
    let mut overlap_tolerance = 0.0f32;
    let mut gap_tolerance = 2.0f32;
    let mut ink_center_tolerance = 3.0f32;
    let mut visual_center_tolerance = 3.0f32;
    let mut stationary_tolerance = 1.0f32;
    let mut motion_tolerance = 1.0f32;
    let mut settled_tolerance = 1.0f32;
    let mut interactions = Vec::new();
    let pointer_timings = Vec::new();
    let gesture_timings = Vec::new();
    let focus_timings = Vec::new();
    let mut sample_times_ms = Vec::new();
    let mut scrolls = Vec::new();
    let remaining: Vec<_> = args.collect();
    let mut normalized = Vec::with_capacity(remaining.len() + 1);
    let mut index = 0;
    while index < remaining.len() {
        if matches!(
            remaining[index].as_str(),
            "--full-page" | "--full-bleed" | "--inspect" | "--inspect-hud"
        ) {
            normalized.push(remaining[index].clone());
            normalized.push("true".to_owned());
            index += 1;
        } else {
            normalized.push(remaining[index].clone());
            if let Some(value) = remaining.get(index + 1) {
                normalized.push(value.clone());
            }
            index += 2;
        }
    }
    let (pairs, remainder) = normalized.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(usage());
    }
    for [flag, value] in pairs {
        match flag.as_str() {
            "--assert-window-title" => expected_window_title = Some(value.clone()),
            "--pinch-zoom" => {
                let scale = value
                    .parse::<f64>()
                    .map_err(|_| "pinch scale must be a finite positive number")?;
                if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() <= f64::EPSILON {
                    return Err("pinch scale must be finite, positive, and different from 1".into());
                }
                interactions.push(MeasureInteraction::PinchZoom { scale });
            }
            "--width" => {
                width = value.parse().map_err(|_| "invalid width")?;
                explicit_width = true;
                explicit_width_or_height = true;
            }
            "--height" => {
                height = value.parse().map_err(|_| "invalid height")?;
                explicit_width_or_height = true;
            }
            "--viewport" => {
                let (width, height) = value
                    .split_once('x')
                    .ok_or("viewport must be WIDTHxHEIGHT")?;
                viewports.push(ame_ui::app::Viewport {
                    width: width.parse().map_err(|_| "invalid viewport width")?,
                    height: height.parse().map_err(|_| "invalid viewport height")?,
                });
            }
            "--sweep-width" => {
                if width_sweep.is_some() {
                    return Err("--sweep-width may only be specified once".into());
                }
                width_sweep = Some(expand_width_sweep(value)?);
            }
            "--scale" => scales.push(value.parse().map_err(|_| "invalid scale")?),
            "--change-scale" => {
                let scale_factor = value
                    .parse::<f32>()
                    .map_err(|_| "invalid scale change factor")?;
                interactions.push(MeasureInteraction::ScaleChange { scale_factor });
            }
            "--system-theme" => {
                let dark = match value.as_str() {
                    "dark" => true,
                    "light" => false,
                    _ => return Err("--system-theme must be `light` or `dark`".into()),
                };
                interactions.push(MeasureInteraction::SystemThemeChange { dark });
            }
            "--window-focused" => {
                let focused = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("--window-focused must be `true` or `false`".into()),
                };
                interactions.push(MeasureInteraction::WindowFocusChange { focused });
            }
            "--assert-cursor" => {
                let expected = match value.as_str() {
                    "default" | "pointer" | "text" | "grabbing" | "ew-resize" | "col-resize" => {
                        value.clone()
                    }
                    "ns-resize" | "row-resize" => value.clone(),
                    _ => {
                        return Err("--assert-cursor must be default, pointer, text, grabbing, ew-resize, ns-resize, col-resize, or row-resize".into());
                    }
                };
                interactions.push(MeasureInteraction::AssertCursor(expected));
            }
            "--assert-ime-cursor-area" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "IME cursor area must be X,Y,WIDTH,HEIGHT")?;
                let expected: [f64; 4] = values
                    .try_into()
                    .map_err(|_| "IME cursor area must be X,Y,WIDTH,HEIGHT")?;
                if !expected.iter().all(|value| value.is_finite())
                    || expected[2] <= 0.0
                    || expected[3] <= 0.0
                {
                    return Err(
                        "IME cursor area must have finite coordinates and positive size".into(),
                    );
                }
                interactions.push(MeasureInteraction::AssertImeCursorArea(expected));
            }
            "--assert-ime-in-canvas" => {
                if value.is_empty() {
                    return Err("--assert-ime-in-canvas requires a canvas id or `*`".into());
                }
                interactions.push(MeasureInteraction::AssertImeWithinCanvas(value.clone()));
            }
            "--assert-escape-delivery" => {
                if value != "true" && value != "false" {
                    return Err("--assert-escape-delivery must be `true` or `false`".into());
                }
                if value == "true" {
                    interactions.push(MeasureInteraction::AssertEscapeDelivery);
                }
            }
            "--drop-file" => {
                if value.is_empty() {
                    return Err("--drop-file path cannot be empty".into());
                }
                interactions.push(MeasureInteraction::DropFile(value.clone()));
            }
            "--assert-ime-allowed" => {
                let allowed = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("--assert-ime-allowed must be `true` or `false`".into()),
                };
                interactions.push(MeasureInteraction::AssertImeAllowed(allowed));
            }
            "--assert-ime-purpose" => {
                if !matches!(value.as_str(), "normal" | "password") {
                    return Err("--assert-ime-purpose must be `normal` or `password`".into());
                }
                interactions.push(MeasureInteraction::AssertImePurpose(value.clone()));
            }
            "--snapshot" => snapshot_path = Some(PathBuf::from(value)),
            "--frames-dir" => {
                if value.is_empty() {
                    return Err("--frames-dir path cannot be empty".into());
                }
                frames_dir = Some(PathBuf::from(value));
            }
            "--frame-count" => {
                frame_count = value
                    .parse()
                    .map_err(|_| "--frame-count must be an integer from 1 to 3600")?;
                if !(1..=3600).contains(&frame_count) {
                    return Err("--frame-count must be an integer from 1 to 3600".into());
                }
            }
            "--frame-fps" => {
                frame_fps = value
                    .parse()
                    .map_err(|_| "--frame-fps must be an integer from 1 to 240")?;
                if !(1..=240).contains(&frame_fps) {
                    return Err("--frame-fps must be an integer from 1 to 240".into());
                }
            }
            "--assets" => assets_dir = Some(PathBuf::from(value)),
            "--full-page" => {
                if value != "true" {
                    return Err("--full-page expects `true`".into());
                }
                full_page = true;
            }
            "--full-bleed" => {
                if value != "true" {
                    return Err("--full-bleed expects `true`".into());
                }
                full_bleed = true;
            }
            "--inspect" | "--inspect-hud" => {
                if value != "true" {
                    return Err("--inspect expects `true`".into());
                }
                inspect_hud = true;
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
                injection_bindings.push((name.to_owned(), raw.to_owned()));
            }
            "--scroll-y" => {
                let offset = value
                    .parse::<f32>()
                    .map_err(|_| "invalid --scroll-y offset")?;
                if !offset.is_finite() || offset < 0.0 {
                    return Err("--scroll-y must be finite and non-negative".into());
                }
                scroll_y = Some(offset);
            }
            "--scroll-x" => {
                let offset = value
                    .parse::<f32>()
                    .map_err(|_| "invalid --scroll-x offset")?;
                if !offset.is_finite() || offset < 0.0 {
                    return Err("--scroll-x must be finite and non-negative".into());
                }
                scroll_x = Some(offset);
            }
            "--baseline" => baseline_path = Some(PathBuf::from(value)),
            "--approve-baseline" => approve_baseline_path = Some(PathBuf::from(value)),
            "--diff" => diff_path = Some(PathBuf::from(value)),
            "--threshold" => {
                pixel_threshold = value
                    .parse()
                    .map_err(|_| "pixel threshold must be an integer from 0 to 255")?
            }
            "--max-changed-ratio" => {
                max_changed_ratio = value
                    .parse()
                    .map_err(|_| "maximum changed ratio must be between 0 and 1")?
            }
            "--max-click-dispatch-ms" => {
                max_click_dispatch_ms = Some(value.parse().map_err(
                    |_| "maximum click dispatch time must be a finite non-negative number",
                )?)
            }
            "--max-headless-frame-ms" => {
                max_headless_frame_ms = Some(value.parse().map_err(
                    |_| "maximum headless frame time must be a finite non-negative number",
                )?)
            }
            "--max-overflows" => {
                max_overflows = Some(
                    value
                        .parse()
                        .map_err(|_| "maximum overflow count must be a non-negative integer")?,
                )
            }
            "--max-clipped-text-pixels" => {
                max_clipped_text_pixels =
                    Some(value.parse().map_err(
                        |_| "maximum clipped text pixels must be a non-negative integer",
                    )?)
            }
            "--assert-no-overflow" => no_overflow_labels.push(value.clone()),
            "--assert-no-clip" => no_clip_labels.push(value.clone()),
            "--assert-text" => {
                if value.is_empty() {
                    return Err("text assertion value cannot be empty".into());
                }
                text_requests.push(TextRequest {
                    expected: value.clone(),
                    match_mode: TextMatchMode::Exact,
                });
            }
            "--assert-text-contains" => {
                if value.is_empty() {
                    return Err("text substring assertion cannot be empty".into());
                }
                text_requests.push(TextRequest {
                    expected: value.clone(),
                    match_mode: TextMatchMode::Contains,
                });
            }
            "--assert-focused" => {
                if value.is_empty() {
                    return Err("focus assertion label cannot be empty".into());
                }
                focus_requests.push(FocusRequest {
                    label: value.clone(),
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
                state_requests.push(StateRequest {
                    name: name.to_owned(),
                    expected,
                });
            }
            "--output" => {
                output_format = match value.as_str() {
                    "json" => "json",
                    "summary" => "summary",
                    _ => return Err("--output must be `json` or `summary`".into()),
                }
            }
            "--assert-centered" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Both,
            }),
            "--assert-centered-x" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Horizontal,
            }),
            "--assert-centered-y" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Vertical,
            }),
            "--assert-bounds" => {
                let (label, bounds) = value
                    .split_once('=')
                    .ok_or("bounds assertion must be written `LABEL=X,Y,WIDTH,HEIGHT`")?;
                if label.is_empty() {
                    return Err("bounds assertion label cannot be empty".into());
                }
                let parsed = bounds
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "bounds must contain four finite logical-pixel numbers")?;
                let [x, y, width, height] = parsed.as_slice() else {
                    return Err("bounds must be written `LABEL=X,Y,WIDTH,HEIGHT`".into());
                };
                if [*x, *y, *width, *height]
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > 32768.0)
                    || *width < 0.0
                    || *height < 0.0
                {
                    return Err(
                        "bounds must be finite, within +/-32768, with non-negative size".into(),
                    );
                }
                bounds_requests.push(BoundsRequest {
                    label: label.to_owned(),
                    expected: [*x, *y, *width, *height],
                });
            }
            "--assert-width-range" | "--assert-height-range" => {
                let (label, range) = value
                    .split_once('=')
                    .ok_or("size range must be written `LABEL=MIN,MAX`")?;
                if label.is_empty() {
                    return Err("size range label cannot be empty".into());
                }
                let parsed_range = range
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "size range must contain two finite numbers")?;
                let [minimum, maximum] = parsed_range.as_slice() else {
                    return Err("size range must be written `LABEL=MIN,MAX`".into());
                };
                if !minimum.is_finite()
                    || !maximum.is_finite()
                    || *minimum < 0.0
                    || minimum > maximum
                    || *maximum > 32768.0
                {
                    return Err("size range must satisfy 0 <= MIN <= MAX <= 32768".into());
                }
                size_range_requests.push(SizeRangeRequest {
                    label: label.to_owned(),
                    axis: if flag == "--assert-width-range" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                    minimum: *minimum,
                    maximum: *maximum,
                });
            }
            "--assert-aligned-x" | "--assert-aligned-y" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("alignment labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("alignment labels cannot be empty".into());
                }
                alignment_requests.push(AlignmentRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-aligned-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                });
            }
            "--assert-no-overlap" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("overlap labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("overlap labels cannot be empty".into());
                }
                overlap_requests.push(OverlapRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                });
            }
            "--assert-gap-x" | "--assert-gap-y" => {
                let (labels, expected) = value
                    .split_once('=')
                    .ok_or("gap assertion must be written `FIRST::SECOND=PIXELS`")?;
                let (first_label, second_label) = labels
                    .split_once("::")
                    .ok_or("gap labels must be written `FIRST::SECOND=PIXELS`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("gap labels cannot be empty".into());
                }
                let expected: f32 = expected
                    .parse()
                    .map_err(|_| "expected gap must be a finite number of logical pixels")?;
                if !expected.is_finite() || expected.abs() > 16_384.0 {
                    return Err(
                        "expected gap must be finite and within +/-16384 logical pixels".into(),
                    );
                }
                gap_requests.push(GapRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-gap-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                    expected,
                });
            }
            "--assert-visual-aligned-x" | "--assert-visual-aligned-y" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("visual alignment labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("visual alignment labels cannot be empty".into());
                }
                visual_alignment_requests.push(AlignmentRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-visual-aligned-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                });
            }
            "--assert-ink-centered" => ink_centered_labels.push(value.clone()),
            "--assert-visual-center" => visual_center_labels.push(value.clone()),
            "--assert-visual-center-in-layout" => visual_center_layout_labels.push(value.clone()),
            "--assert-ink-centered-in-layout" => ink_layout_centered_labels.push(value.clone()),
            "--track" => tracked_labels.push(value.clone()),
            "--assert-stationary" => stationary_labels.push(value.clone()),
            "--assert-motion" => motion_labels.push(value.clone()),
            "--assert-settled" => settled_labels.push(value.clone()),
            "--center-tolerance" => {
                center_tolerance = value
                    .parse()
                    .map_err(|_| "center tolerance must be a finite non-negative number")?
            }
            "--bounds-tolerance" => {
                bounds_tolerance = value
                    .parse()
                    .map_err(|_| "bounds tolerance must be a finite non-negative number")?;
                if !bounds_tolerance.is_finite() || bounds_tolerance < 0.0 {
                    return Err("bounds tolerance must be a finite non-negative number".into());
                }
            }
            "--alignment-tolerance" => {
                alignment_tolerance = value
                    .parse()
                    .map_err(|_| "alignment tolerance must be a finite non-negative number")?
            }
            "--overlap-tolerance" => {
                overlap_tolerance = value
                    .parse()
                    .map_err(|_| "overlap tolerance must be a finite non-negative number")?
            }
            "--gap-tolerance" => {
                gap_tolerance = value
                    .parse()
                    .map_err(|_| "gap tolerance must be a finite non-negative number")?
            }
            "--ink-center-tolerance" => {
                ink_center_tolerance = value
                    .parse()
                    .map_err(|_| "ink center tolerance must be a finite non-negative number")?
            }
            "--visual-center-tolerance" => {
                visual_center_tolerance = value
                    .parse()
                    .map_err(|_| "visual center tolerance must be a finite non-negative number")?
            }
            "--stationary-tolerance" => {
                stationary_tolerance = value
                    .parse()
                    .map_err(|_| "stationary tolerance must be a finite non-negative number")?
            }
            "--motion-tolerance" => {
                motion_tolerance = value
                    .parse()
                    .map_err(|_| "motion tolerance must be a finite non-negative number")?
            }
            "--settled-tolerance" => {
                settled_tolerance = value
                    .parse()
                    .map_err(|_| "settled tolerance must be a finite non-negative number")?
            }
            "--action" => {
                interactions.push(MeasureInteraction::Action(value.clone()));
            }
            "--click" => {
                interactions.push(MeasureInteraction::Click(value.clone()));
            }
            "--type" => {
                let (field, text) = value
                    .split_once('=')
                    .ok_or("typing must be written `FIELD_PLACEHOLDER=TEXT`")?;
                if field.is_empty() {
                    return Err("typing field placeholder cannot be empty".into());
                }
                interactions.push(MeasureInteraction::Type {
                    field: field.to_owned(),
                    text: text.to_owned(),
                });
            }
            "--key-press" => {
                let (field, key_spec) = value
                    .split_once('=')
                    .ok_or("key press must be written `FIELD_PLACEHOLDER=KEY` (for example `Notes=Primary+A`)")?;
                if field.is_empty() {
                    return Err("key press field placeholder cannot be empty".into());
                }
                let (key, modifiers) = parse_key_press(key_spec)?;
                interactions.push(MeasureInteraction::KeyPress {
                    field: field.to_owned(),
                    key,
                    modifiers,
                });
            }
            "--tab" => {
                let reverse = match value.as_str() {
                    "next" => false,
                    "previous" => true,
                    _ => return Err("--tab must be `next` or `previous`".into()),
                };
                interactions.push(MeasureInteraction::Tab { reverse });
            }
            "--pointer" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "pointer must be X,Y")?;
                let [x, y]: [f64; 2] = values.try_into().map_err(|_| "pointer must be X,Y")?;
                if !x.is_finite() || !y.is_finite() {
                    return Err("pointer coordinates must be finite".into());
                }
                interactions.push(MeasureInteraction::PointerMove { x, y });
            }
            "--sample-ms" => {
                sample_times_ms.push(value.parse::<u64>().map_err(
                    |_| "animation sample time must be a non-negative integer in milliseconds",
                )?);
            }
            "--scroll" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "scroll must be X,Y,DELTA_X,DELTA_Y")?;
                let values: [f64; 4] = values
                    .try_into()
                    .map_err(|_| "scroll must be X,Y,DELTA_X,DELTA_Y")?;
                if !values.iter().all(|value| value.is_finite()) {
                    return Err("scroll values must be finite".into());
                }
                scrolls.push(values);
            }
            _ => return Err(usage()),
        }
    }
    Ok(ParsedArgs {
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
        text_assertion_failed,
        focus_requests,
        focus_assertion_failed,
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
        gesture_timings,
        focus_timings,
        sample_times_ms,
        scrolls,
        width,
        height,
        width_sweep,
        explicit_width,
        explicit_width_or_height,
    })
}
