use super::summary::{compact_measurement_output, summarize_measurement_output};
use ame_ui::lang::Value;
use serde::Serialize;

/// REQ-425 defaults for `amec measure --frames-dir`: eight frames played back
/// at 30 fps. Both are overridable with `--frame-count` / `--frame-fps`.
pub(super) const DEFAULT_FRAME_COUNT: usize = 8;
pub(super) const DEFAULT_FRAME_FPS: u32 = 30;

pub enum MeasureInteraction {
    AppMessage(String),
    Action(String),
    Click(String),
    Type {
        field: String,
        text: String,
    },
    KeyPress {
        field: String,
        key: String,
        modifiers: ame_ui::event::KeyModifiers,
    },
    Tab {
        reverse: bool,
    },
    PointerMove {
        x: f64,
        y: f64,
    },
    Hover(String),
    Scrub {
        target: String,
        dx: f64,
        shift: bool,
        alt: bool,
    },
    Drag {
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: Option<usize>,
        modifiers: ame_ui::event::KeyModifiers,
        modifiers_at: Vec<(f64, ame_ui::event::KeyModifiers)>,
    },
    DragCanvas {
        canvas_id: String,
        dx: f64,
        dy: f64,
        steps: Option<usize>,
        modifiers: ame_ui::event::KeyModifiers,
        modifiers_at: Vec<(f64, ame_ui::event::KeyModifiers)>,
    },
    DragWidget {
        label: String,
        dx: f64,
        dy: f64,
        steps: Option<usize>,
        modifiers: ame_ui::event::KeyModifiers,
        modifiers_at: Vec<(f64, ame_ui::event::KeyModifiers)>,
    },
    ScaleChange {
        scale_factor: f32,
    },
    SystemThemeChange {
        dark: bool,
    },
    WindowFocusChange {
        focused: bool,
    },
    AssertCursor(String),
    AssertImeCursorArea([f64; 4]),
    /// REQ-547: the focused caret must stay inside the viewport and a canvas.
    AssertImeWithinCanvas(String),
    /// REQ-547: Escape must reach `App::on_event` while editing.
    AssertEscapeDelivery,
    /// Hold an active IME preedit composition open for visual snapshot inspection.
    ImePreedit {
        field: String,
        text: String,
    },
    DropFile(String),
    AssertImeAllowed(bool),
    AssertImePurpose(String),
    PinchZoom {
        scale: f64,
    },
}

#[path = "measure/key_parse.rs"]
pub(crate) mod key_parse;
pub(super) use key_parse::parse_key_press;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CenteringAxis {
    Both,
    Horizontal,
    Vertical,
}

impl CenteringAxis {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Horizontal => "x",
            Self::Vertical => "y",
        }
    }
}

pub(crate) struct CenteringRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
}

pub(crate) struct BoundsRequest {
    pub(super) label: String,
    pub(super) expected: [f32; 4],
}

pub(crate) struct RegionDiffRequest {
    pub(super) rect: [f32; 4],
    pub(super) min_ratio: f64,
}

pub(crate) struct RegionColorRequest {
    pub(super) rect: [f32; 4],
    pub(super) expected_rgba: [u8; 4],
    pub(super) expected_hex: String,
    pub(super) tolerance: u8,
    pub(super) min_ratio: f64,
}

fn parse_modifier_name(raw: &str) -> Result<ame_ui::event::KeyModifiers, String> {
    let mut modifiers = ame_ui::event::KeyModifiers::default();
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => {}
        "shift" => modifiers.shift = true,
        "alt" | "option" => modifiers.alt = true,
        "ctrl" | "control" => modifiers.control = true,
        "meta" | "super" | "cmd" | "command" => modifiers.super_key = true,
        other => return Err(format!("unknown modifier `{other}`")),
    }
    Ok(modifiers)
}

/// Parse a comma-separated modifier list such as `shift,alt`.
pub(crate) fn parse_modifier_list(spec: &str) -> Result<ame_ui::event::KeyModifiers, String> {
    let mut combined = ame_ui::event::KeyModifiers::default();
    for raw in spec.split(',') {
        let modifiers = parse_modifier_name(raw)?;
        combined.shift |= modifiers.shift;
        combined.control |= modifiers.control;
        combined.alt |= modifiers.alt;
        combined.super_key |= modifiers.super_key;
    }
    Ok(combined)
}

/// Names used in the headless probe protocol for held modifier keys.
pub(crate) fn modifier_names(modifiers: ame_ui::event::KeyModifiers) -> Vec<&'static str> {
    let mut names = Vec::new();
    if modifiers.shift {
        names.push("shift");
    }
    if modifiers.alt {
        names.push("alt");
    }
    if modifiers.control {
        names.push("ctrl");
    }
    if modifiers.super_key {
        names.push("meta");
    }
    names
}

/// Require a visible or accessible node label to match the expected text.
pub(crate) struct TextRequest {
    pub(super) expected: String,
    pub(super) match_mode: TextMatchMode,
}

#[derive(Clone, Copy)]
pub(super) enum TextMatchMode {
    Exact,
    Contains,
}

pub(crate) struct FocusRequest {
    pub(super) label: String,
}

#[derive(Clone, Copy)]
pub(crate) enum TargetStateKind {
    Enabled,
    Visible,
    Focusable,
}

impl TargetStateKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Visible => "visible",
            Self::Focusable => "focusable",
        }
    }
}

pub(crate) struct TargetStateRequest {
    pub(super) label: String,
    pub(super) kind: TargetStateKind,
    pub(super) expected: bool,
}

pub(crate) struct StateRequest {
    pub(super) name: String,
    pub(super) expected: serde_json::Value,
}

pub(crate) struct SizeRangeRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
    pub(super) minimum: f32,
    pub(super) maximum: f32,
}

pub(crate) struct AlignmentRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
}

pub(crate) struct OverlapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
}

pub(crate) struct GapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
    pub(super) expected: f32,
}

pub(super) fn parse_binding_value(raw: &str) -> Value {
    let trimmed = raw.trim();
    if (trimmed.starts_with('[') || trimmed.starts_with('{'))
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed)
    {
        return json_to_value(&json);
    }
    match raw {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => {
            if let Ok(value) = raw.parse::<i64>() {
                Value::Int(value)
            } else if let Ok(value) = raw.parse::<f64>() {
                Value::Float(value)
            } else {
                Value::String(raw.to_owned())
            }
        }
    }
}

/// Convert a JSON literal into the Ame value model so `--bindings` can mock
/// List/Record binding values, e.g. `--bindings rows=[{id: 1, title: "Draft"}]`.
pub(super) fn json_to_value(json: &serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::Optional(None),
        serde_json::Value::Bool(value) => Value::Bool(*value),
        serde_json::Value::Number(number) => number
            .as_i64()
            .map(Value::Int)
            .or_else(|| {
                number
                    .as_u64()
                    .and_then(|value| i64::try_from(value).ok())
                    .map(Value::Int)
            })
            .or_else(|| number.as_f64().map(Value::Float))
            .unwrap_or(Value::Int(0)),
        serde_json::Value::String(value) => Value::String(value.clone()),
        serde_json::Value::Array(items) => Value::List(items.iter().map(json_to_value).collect()),
        serde_json::Value::Object(fields) => {
            let mut map = std::collections::BTreeMap::new();
            for (key, value) in fields {
                map.insert(key.clone(), json_to_value(value));
            }
            Value::Record(map)
        }
    }
}

/// REQ-425: write a deterministic sequence of PNG frames from the current
/// harness state. The first frame is the state left by the normal measurement
/// loop; each subsequent frame advances the harness animation clock by exactly
/// one frame interval before capturing. `refresh()` is called before every
/// capture because `UiTestHarness::capture_snapshot` caches its image and
/// `advance_animation_time` only records a new scene — rebuilding is what
/// clears that cache, so without it every frame would be byte-identical.
pub(crate) fn write_frame_sequence(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    dir: &std::path::Path,
    count: usize,
    fps: u32,
) -> Result<serde_json::Value, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    // An integer microsecond step keeps playback identical across runs/platforms.
    let step = std::time::Duration::from_micros(1_000_000 / u64::from(fps.max(1)));
    let mut files = Vec::with_capacity(count);
    for index in 0..count {
        if index > 0 {
            harness
                .advance_animation_time(step)
                .map_err(|error| error.to_string())?;
        }
        harness.refresh().map_err(|error| error.to_string())?;
        let image = harness
            .capture_snapshot()
            .map_err(|error| error.to_string())?;
        let path = dir.join(format!("frame_{index:04}.png"));
        ame_ui::testing::save_snapshot_png(&image, &path)?;
        files.push(path.display().to_string());
    }
    Ok(serde_json::json!({
        "count": count,
        "dir": dir.display().to_string(),
        "fps": fps,
        "format": "png",
        "pattern": "frame_%04d.png",
        "advanced_us_per_frame": step.as_micros(),
        "files": files,
    }))
}

#[path = "measure_helpers/hud.rs"]
mod hud;
pub(crate) use hud::{build_aggregate_inspect_hud, build_inspect_hud};
use hud::{hud_frame_timing, hud_or_null};

pub(crate) struct MeasurementOutputRequest<'a> {
    pub(crate) max_click_dispatch_ms: Option<f64>,
    pub(crate) max_headless_frame_ms: Option<f64>,
    pub(crate) output_format: &'a str,
    pub(crate) report_html_path: Option<&'a std::path::Path>,
    pub(crate) source_path: &'a str,
    pub(crate) inspect_hud: bool,
    pub(crate) text_assertion_failed: bool,
    pub(crate) focus_assertion_failed: bool,
    pub(crate) focus_order_failed: bool,
    pub(crate) target_state_assertion_failed: bool,
    pub(crate) state_assertion_failed: bool,
    pub(crate) size_range_failed: bool,
    pub(crate) tracked_labels: &'a [String],
    pub(crate) pointer_timings: &'a [serde_json::Value],
    pub(crate) drag_timings: &'a [serde_json::Value],
    pub(crate) gesture_timings: &'a [serde_json::Value],
    pub(crate) focus_timings: &'a [serde_json::Value],
    pub(crate) sample_times_ms: &'a [u64],
    pub(crate) frames_summary: &'a Option<serde_json::Value>,
    pub(crate) scenario_report: &'a Option<serde_json::Value>,
    pub(crate) minimum_window_size: &'a [f64; 2],
    pub(crate) compile_ms_total: f64,
    pub(crate) build_layout_ms: f64,
    pub(crate) headless_frame_max_ms: f64,
    pub(crate) action_timings: &'a [serde_json::Value],
    pub(crate) click_timings: &'a [serde_json::Value],
    pub(crate) type_timings: &'a [serde_json::Value],
    pub(crate) key_press_timings: &'a [serde_json::Value],
    pub(crate) scale_change_timings: &'a [serde_json::Value],
    pub(crate) system_theme_timings: &'a [serde_json::Value],
    pub(crate) window_focus_timings: &'a [serde_json::Value],
    pub(crate) cursor_assertions: &'a [serde_json::Value],
    pub(crate) ime_cursor_area_assertions: &'a [serde_json::Value],
    pub(crate) file_drop_timings: &'a [serde_json::Value],
    pub(crate) ime_input_assertions: &'a [serde_json::Value],
    pub(crate) window_title_assertions: &'a [serde_json::Value],
    pub(crate) scroll_timings: &'a [serde_json::Value],
    pub(crate) reports: &'a mut Vec<serde_json::Value>,
    pub(crate) regression_failed: bool,
    pub(crate) centering_failed: bool,
    pub(crate) bounds_failed: bool,
    pub(crate) region_color_failed: bool,
    pub(crate) alignment_failed: bool,
    pub(crate) overlap_failed: bool,
    pub(crate) gap_failed: bool,
    pub(crate) stationary_failed: bool,
    pub(crate) motion_failed: bool,
    pub(crate) settled_failed: bool,
    pub(crate) click_budget_failed: bool,
    pub(crate) cursor_assertion_failed: bool,
    pub(crate) ime_cursor_area_failed: bool,
    pub(crate) ime_input_assertion_failed: bool,
    pub(crate) window_title_assertion_failed: bool,
    pub(crate) overflow_budget_failed: bool,
    pub(crate) overflow_assertion_failed: bool,
    pub(crate) paint_clip_assertion_failed: bool,
    pub(crate) text_clip_budget_failed: bool,
    pub(crate) visual_center_failed: bool,
    pub(crate) visual_changed_failed: bool,
    pub(crate) headless_frame_budget_passed: bool,
}

#[derive(Serialize)]
struct WindowConstraints<'a> {
    min_size: &'a [f64; 2],
}

#[derive(Serialize)]
struct MeasurementOutputCommon<'a> {
    compile_ms: f64,
    window_constraints: WindowConstraints<'a>,
    visual_center_assertions_passed: bool,
    visual_changed_passed: bool,
    scenario_passed: bool,
    bounds_assertions_passed: bool,
    region_color_assertions_passed: bool,
    text_assertions_passed: bool,
    focus_assertions_passed: bool,
    focus_order_assertions_passed: bool,
    target_state_assertions_passed: bool,
    state_assertions_passed: bool,
    size_range_assertions_passed: bool,
    actions: &'a [serde_json::Value],
    clicks: &'a [serde_json::Value],
    typing: &'a [serde_json::Value],
    key_presses: &'a [serde_json::Value],
    scale_changes: &'a [serde_json::Value],
    system_theme_changes: &'a [serde_json::Value],
    window_focus_changes: &'a [serde_json::Value],
    cursor_assertions: &'a [serde_json::Value],
    cursor_assertions_passed: bool,
    ime_cursor_area_assertions: &'a [serde_json::Value],
    ime_cursor_area_assertions_passed: bool,
    file_drops: &'a [serde_json::Value],
    ime_input_assertions: &'a [serde_json::Value],
    ime_input_assertions_passed: bool,
    window_title_assertions: &'a [serde_json::Value],
    window_title_assertions_passed: bool,
    focus_moves: &'a [serde_json::Value],
    click_dispatch_budget_ms: Option<f64>,
    click_dispatch_budget_passed: bool,
    headless_frame_budget_ms: Option<f64>,
    headless_frame_budget_passed: bool,
    headless_frame_max_ms: f64,
    motion_assertions_passed: bool,
    settled_assertions_passed: bool,
    overlap_assertions_passed: bool,
    gap_assertions_passed: bool,
    overflow_budget_passed: bool,
    overflow_assertions_passed: bool,
    paint_clip_assertions_passed: bool,
    text_clip_budget_passed: bool,
    pointer_moves: &'a [serde_json::Value],
    drags: &'a [serde_json::Value],
    gestures: &'a [serde_json::Value],
    scrolls: &'a [serde_json::Value],
    frames: &'a Option<serde_json::Value>,
    scenario: &'a Option<serde_json::Value>,
    headless_build_layout_and_record_ms: f64,
    timing_scope: &'static str,
}

#[derive(Serialize)]
struct SingleMeasurementOutput<'a> {
    #[serde(flatten)]
    common: MeasurementOutputCommon<'a>,
    viewport_within_minimum_window_size: &'a serde_json::Value,
    initial_build_layout_record_ms: &'a serde_json::Value,
    diagnostics_ms: &'a serde_json::Value,
    window_title: &'a serde_json::Value,
    content_max_width: &'a serde_json::Value,
    report: &'a serde_json::Value,
    visual_regression: &'a serde_json::Value,
    snapshot_state: &'a serde_json::Value,
    center_assertions: &'a serde_json::Value,
    bounds_assertions: &'a serde_json::Value,
    region_color_assertions: &'a serde_json::Value,
    text_assertions: &'a serde_json::Value,
    focus_assertions: &'a serde_json::Value,
    focus_order_probe: &'a serde_json::Value,
    target_state_assertions: &'a serde_json::Value,
    state_assertions: &'a serde_json::Value,
    size_range_assertions: &'a serde_json::Value,
    alignment_assertions: &'a serde_json::Value,
    overlap_assertions: &'a serde_json::Value,
    gap_assertions: &'a serde_json::Value,
    visual_alignment_assertions: &'a serde_json::Value,
    ink_center_assertions: &'a serde_json::Value,
    ink_layout_center_assertions: &'a serde_json::Value,
    visual_center_assertions: &'a serde_json::Value,
    layout_assertions: &'a serde_json::Value,
    overflow_assertions: &'a serde_json::Value,
    paint_clip_assertions: &'a serde_json::Value,
    text_clip_assertions: &'a serde_json::Value,
    quality_assertions: &'a serde_json::Value,
    contrast_audit: &'a serde_json::Value,
    a11y_audit: &'a serde_json::Value,
    inspect_hud: serde_json::Value,
    tracked_labels: &'a [String],
}

#[derive(Serialize)]
struct MultiMeasurementOutput<'a> {
    #[serde(flatten)]
    common: MeasurementOutputCommon<'a>,
    inspect_hud: serde_json::Value,
    reports: &'a [serde_json::Value],
    tracked_labels: &'a [String],
}

pub(crate) fn build_measurement_output(req: MeasurementOutputRequest<'_>) -> Result<(), String> {
    let MeasurementOutputRequest {
        max_click_dispatch_ms,
        max_headless_frame_ms,
        output_format,
        report_html_path,
        source_path,
        inspect_hud,
        text_assertion_failed,
        focus_assertion_failed,
        focus_order_failed,
        target_state_assertion_failed,
        state_assertion_failed,
        size_range_failed,
        tracked_labels,
        pointer_timings,
        drag_timings,
        gesture_timings,
        focus_timings,
        sample_times_ms,
        frames_summary,
        scenario_report,
        minimum_window_size,
        compile_ms_total,
        build_layout_ms,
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
        reports,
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
        visual_changed_failed,
        headless_frame_budget_passed,
    } = req;
    let scenario_passed = scenario_report.as_ref().is_none_or(|report| {
        report.get("passed").and_then(serde_json::Value::as_bool) != Some(false)
    });
    let mut frame_budget = serde_json::json!({
        "budget_ms": max_headless_frame_ms,
        "max_ms": headless_frame_max_ms,
        "passed": headless_frame_budget_passed,
        "scope": "CPU wall time from the existing headless measurement report",
    });
    let frame_timing = hud_frame_timing(&frame_budget, frames_summary.as_ref());
    // Keep the frame-budget HUD view useful on its own: FPS and GPU frame time
    // are the two numbers designers actually read in the overlay.
    frame_budget["fps"] = serde_json::json!(frame_timing.fps);
    frame_budget["gpu_frame_time_ms"] = serde_json::json!(frame_timing.gpu_frame_time_ms);
    super::source_spans::annotate_reports(source_path, reports);
    let common = MeasurementOutputCommon {
        compile_ms: compile_ms_total,
        window_constraints: WindowConstraints {
            min_size: minimum_window_size,
        },
        visual_center_assertions_passed: !visual_center_failed,
        visual_changed_passed: !visual_changed_failed,
        scenario_passed,
        bounds_assertions_passed: !bounds_failed,
        region_color_assertions_passed: !region_color_failed,
        text_assertions_passed: !text_assertion_failed,
        focus_assertions_passed: !focus_assertion_failed,
        focus_order_assertions_passed: !focus_order_failed,
        target_state_assertions_passed: !target_state_assertion_failed,
        state_assertions_passed: !state_assertion_failed,
        size_range_assertions_passed: !size_range_failed,
        actions: action_timings,
        clicks: click_timings,
        typing: type_timings,
        key_presses: key_press_timings,
        scale_changes: scale_change_timings,
        system_theme_changes: system_theme_timings,
        window_focus_changes: window_focus_timings,
        cursor_assertions,
        cursor_assertions_passed: !cursor_assertion_failed,
        ime_cursor_area_assertions,
        ime_cursor_area_assertions_passed: !ime_cursor_area_failed,
        file_drops: file_drop_timings,
        ime_input_assertions,
        ime_input_assertions_passed: !ime_input_assertion_failed,
        window_title_assertions,
        window_title_assertions_passed: !window_title_assertion_failed,
        focus_moves: focus_timings,
        click_dispatch_budget_ms: max_click_dispatch_ms,
        click_dispatch_budget_passed: !click_budget_failed,
        headless_frame_budget_ms: max_headless_frame_ms,
        headless_frame_budget_passed,
        headless_frame_max_ms,
        motion_assertions_passed: !motion_failed,
        settled_assertions_passed: !settled_failed,
        overlap_assertions_passed: !overlap_failed,
        gap_assertions_passed: !gap_failed,
        overflow_budget_passed: !overflow_budget_failed,
        overflow_assertions_passed: !overflow_assertion_failed,
        paint_clip_assertions_passed: !paint_clip_assertion_failed,
        text_clip_budget_passed: !text_clip_budget_failed,
        pointer_moves: pointer_timings,
        drags: drag_timings,
        gestures: gesture_timings,
        scrolls: scroll_timings,
        frames: frames_summary,
        scenario: scenario_report,
        headless_build_layout_and_record_ms: build_layout_ms,
        timing_scope: "CPU wall time; excludes GPU execution, native event loop and presentation",
    };
    let output = if reports.len() == 1 && sample_times_ms.is_empty() {
        let report = reports.remove(0);
        let inspect_hud = hud_or_null(inspect_hud, || {
            build_inspect_hud(&report["report"], &frame_budget, &frame_timing)
        });
        let single = SingleMeasurementOutput {
            common,
            viewport_within_minimum_window_size: &report["within_minimum_window_size"],
            initial_build_layout_record_ms: &report["initial_build_layout_record_ms"],
            diagnostics_ms: &report["diagnostics_ms"],
            window_title: &report["window_title"],
            content_max_width: &report["content_max_width"],
            report: &report["report"],
            visual_regression: &report["visual_regression"],
            snapshot_state: &report["snapshot_state"],
            center_assertions: &report["center_assertions"],
            bounds_assertions: &report["bounds_assertions"],
            region_color_assertions: &report["region_color_assertions"],
            text_assertions: &report["text_assertions"],
            focus_assertions: &report["focus_assertions"],
            focus_order_probe: &report["focus_order_probe"],
            target_state_assertions: &report["target_state_assertions"],
            state_assertions: &report["state_assertions"],
            size_range_assertions: &report["size_range_assertions"],
            alignment_assertions: &report["alignment_assertions"],
            overlap_assertions: &report["overlap_assertions"],
            gap_assertions: &report["gap_assertions"],
            visual_alignment_assertions: &report["visual_alignment_assertions"],
            ink_center_assertions: &report["ink_center_assertions"],
            ink_layout_center_assertions: &report["ink_layout_center_assertions"],
            visual_center_assertions: &report["visual_center_assertions"],
            layout_assertions: &report["layout_assertions"],
            overflow_assertions: &report["overflow_assertions"],
            paint_clip_assertions: &report["paint_clip_assertions"],
            text_clip_assertions: &report["text_clip_assertions"],
            quality_assertions: &report["quality_assertions"],
            contrast_audit: &report["contrast_audit"],
            a11y_audit: &report["a11y_audit"],
            inspect_hud,
            tracked_labels,
        };
        serde_json::to_value(&single).map_err(|error| error.to_string())?
    } else {
        let inspect_hud = hud_or_null(inspect_hud, || {
            build_aggregate_inspect_hud(reports, &frame_budget, &frame_timing)
        });
        let multi = MultiMeasurementOutput {
            common,
            inspect_hud,
            reports: reports.as_slice(),
            tracked_labels,
        };
        serde_json::to_value(&multi).map_err(|error| error.to_string())?
    };
    // Diagnose quality audit failures by name. They set `regression_failed`
    // through frame.rs, but blaming `--max-changed-ratio` hid the real cause.
    fn failed_kinds(value: &serde_json::Value) -> Vec<String> {
        value["quality_assertions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item.get("passed").and_then(serde_json::Value::as_bool) == Some(false))
            .filter_map(|item| {
                item.get("kind")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .collect()
    }
    let mut failed_quality = failed_kinds(&output);
    for report in output["reports"].as_array().into_iter().flatten() {
        failed_quality.extend(failed_kinds(report));
    }
    failed_quality.sort_unstable();
    failed_quality.dedup();
    let mut focus_order_details = Vec::new();
    if focus_order_failed {
        let collect_detail = |probe: &serde_json::Value, out: &mut Vec<String>| {
            if probe.is_null() {
                return;
            }
            if probe["disabled_or_hidden_included"].as_bool() == Some(true) {
                out.push(format!(
                    "disabled/hidden element reached in focus order (forward={})",
                    probe["forward_labels"]
                ));
            }
            for exp in probe["expectations"].as_array().into_iter().flatten() {
                if exp["passed"].as_bool() == Some(false) {
                    out.push(format!(
                        "direction={} mismatch_index={} expected={} actual={}",
                        exp["direction"].as_str().unwrap_or("?"),
                        exp["mismatch_index"],
                        exp["expected"],
                        exp["actual"]
                    ));
                }
            }
        };
        collect_detail(&output["focus_order_probe"], &mut focus_order_details);
        for report in output["reports"].as_array().into_iter().flatten() {
            collect_detail(&report["focus_order_probe"], &mut focus_order_details);
        }
    }
    let overall_passed = !regression_failed
        && scenario_passed
        && !visual_changed_failed
        && !focus_order_failed
        && !centering_failed
        && !bounds_failed
        && !region_color_failed
        && !text_assertion_failed
        && !focus_assertion_failed
        && !target_state_assertion_failed
        && !state_assertion_failed
        && !size_range_failed
        && !alignment_failed
        && !overlap_failed
        && !gap_failed
        && !stationary_failed
        && !motion_failed
        && !settled_failed
        && !click_budget_failed
        && !cursor_assertion_failed
        && !ime_cursor_area_failed
        && !ime_input_assertion_failed
        && !window_title_assertion_failed
        && !overflow_budget_failed
        && !overflow_assertion_failed
        && !paint_clip_assertion_failed
        && !text_clip_budget_failed
        && !visual_center_failed
        && headless_frame_budget_passed;
    if let Some(html_path) = report_html_path {
        let mut image_entries = Vec::new();
        let mut collect_vr = |vr: &serde_json::Value, prefix: &str| {
            for (k, label) in [
                ("snapshot", "Snapshot"),
                ("baseline", "Baseline"),
                ("diff_image", "Visual Diff"),
            ] {
                if let Some(p) = vr[k].as_str() {
                    image_entries.push((format!("{prefix}{label}"), std::path::PathBuf::from(p)));
                }
            }
        };
        collect_vr(&output["visual_regression"], "");
        for (idx, r) in output["reports"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            collect_vr(&r["visual_regression"], &format!("Case #{} ", idx + 1));
        }
        let cmd = format!("amec measure {source_path}");
        crate::html_report::write_offline_html_report(
            html_path,
            &cmd,
            &output,
            overall_passed,
            &image_entries,
        )?;
    }
    if output_format != "quiet" {
        let rendered = match output_format {
            "summary" => summarize_measurement_output(&output),
            "compact" => compact_measurement_output(&output),
            _ => output,
        };
        let rendered =
            serde_json::to_string_pretty(&rendered).map_err(|error| error.to_string())?;
        super::theme_override::emit_measurement_json(rendered);
    }
    if regression_failed {
        if !failed_quality.is_empty() {
            return Err(format!(
                "one or more quality audits failed: {}",
                failed_quality.join(", ")
            ));
        }
        return Err(
            "visual regression exceeded --max-changed-ratio for at least one viewport".into(),
        );
    }
    if centering_failed {
        return Err("one or more requested centering assertions failed".into());
    }
    if bounds_failed {
        return Err("one or more requested absolute-bounds assertions failed".into());
    }
    if region_color_failed {
        return Err("one or more requested region-color assertions failed".into());
    }
    if text_assertion_failed {
        return Err("one or more requested visible-text assertions failed".into());
    }
    if focus_assertion_failed {
        return Err("one or more requested keyboard-focus assertions failed".into());
    }
    if focus_order_failed {
        return Err(if focus_order_details.is_empty() {
            "focus order probe failed".into()
        } else {
            format!("focus order mismatch: {}", focus_order_details.join("; "))
        });
    }
    if target_state_assertion_failed {
        return Err("one or more requested target-state assertions failed".into());
    }
    if state_assertion_failed {
        return Err("one or more requested state-value assertions failed".into());
    }
    if size_range_failed {
        return Err("one or more requested size-range assertions failed".into());
    }
    if alignment_failed {
        return Err("one or more requested sibling-alignment assertions failed".into());
    }
    if overlap_failed {
        return Err("one or more requested no-overlap assertions failed".into());
    }
    if gap_failed {
        return Err("one or more requested spacing assertions failed".into());
    }
    if stationary_failed {
        return Err("one or more requested stationary-layout assertions failed".into());
    }
    if motion_failed {
        return Err("one or more requested motion assertions failed".into());
    }
    if settled_failed {
        return Err("one or more requested settled-layout assertions failed".into());
    }
    if click_budget_failed {
        return Err("one or more click dispatches exceeded --max-click-dispatch-ms".into());
    }
    if !headless_frame_budget_passed {
        return Err("one or more headless frames exceeded --max-headless-frame-ms".into());
    }
    if cursor_assertion_failed {
        return Err("one or more --assert-cursor checks failed".into());
    }
    if ime_cursor_area_failed {
        return Err("one or more --assert-ime-cursor-area checks failed".into());
    }
    if ime_input_assertion_failed {
        return Err("one or more IME allowed/purpose assertions failed".into());
    }
    if window_title_assertion_failed {
        return Err("one or more --assert-window-title checks failed".into());
    }
    if overflow_budget_failed {
        return Err("one or more viewports exceeded --max-overflows".into());
    }
    if overflow_assertion_failed {
        return Err("one or more --assert-no-overflow checks failed".into());
    }
    if paint_clip_assertion_failed {
        return Err("one or more --assert-no-clip checks failed".into());
    }
    if text_clip_budget_failed {
        return Err("one or more viewports exceeded --max-clipped-text-pixels".into());
    }
    if visual_center_failed {
        return Err("one or more visual-center assertions failed".into());
    }
    if let Some(report) = scenario_report
        && report.get("passed").and_then(serde_json::Value::as_bool) == Some(false)
    {
        let step = report
            .get("failed_step")
            .and_then(serde_json::Value::as_u64)
            .map_or_else(|| "?".to_owned(), |idx| idx.to_string());
        let reason = report
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown error");
        return Err(format!("scenario failed at step {step}: {reason}"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "measure/hud_tests.rs"]
mod hud_tests;
