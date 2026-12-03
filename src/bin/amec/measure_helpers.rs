use super::summary::summarize_measurement_output;
use ame_ui::lang::Value;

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
    DropFile(String),
    AssertImeAllowed(bool),
    AssertImePurpose(String),
    PinchZoom {
        scale: f64,
    },
}

pub(super) fn parse_key_press(
    specification: &str,
) -> Result<(String, ame_ui::event::KeyModifiers), String> {
    let mut parts = specification.split('+').peekable();
    let mut modifiers = ame_ui::event::KeyModifiers::default();
    while parts.peek().is_some_and(|part| {
        matches!(
            part.to_ascii_lowercase().as_str(),
            "primary" | "ctrl" | "control" | "super" | "cmd" | "shift" | "alt" | "option"
        )
    }) {
        let Some(modifier) = parts.next() else {
            break;
        };
        let modifier = modifier.to_ascii_lowercase();
        match modifier.as_str() {
            "primary" => match ame_ui::platform::DesktopPlatform::current() {
                ame_ui::platform::DesktopPlatform::MacOs => modifiers.super_key = true,
                _ => modifiers.control = true,
            },
            "ctrl" | "control" => modifiers.control = true,
            "super" | "cmd" => modifiers.super_key = true,
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            _ => unreachable!(),
        }
    }
    let key = parts.next().ok_or("key press must end with a key name")?;
    if parts.next().is_some() || key.is_empty() {
        return Err("key press may contain modifiers followed by one key".into());
    }
    let normalized = match key.to_ascii_lowercase().as_str() {
        "backspace" => "Named(Backspace)".to_owned(),
        "delete" => "Named(Delete)".to_owned(),
        "enter" | "return" => "Named(Enter)".to_owned(),
        "space" => "Named(Space)".to_owned(),
        "arrowleft" | "left" => "Named(ArrowLeft)".to_owned(),
        "arrowright" | "right" => "Named(ArrowRight)".to_owned(),
        "arrowup" | "up" => "Named(ArrowUp)".to_owned(),
        "arrowdown" | "down" => "Named(ArrowDown)".to_owned(),
        "home" => "Named(Home)".to_owned(),
        "end" => "Named(End)".to_owned(),
        _ if key.chars().count() == 1
            && matches!(key.to_ascii_lowercase().as_str(), "a" | "z" | "y")
            && modifiers.is_primary() =>
        {
            key.to_lowercase()
        }
        _ => {
            return Err(format!(
                "unsupported key `{key}`; use a named editing key or one character"
            ));
        }
    };
    if modifiers.control && modifiers.super_key {
        return Err("Ctrl and Super cannot be combined in a key press".into());
    }
    Ok((normalized, modifiers))
}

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

/// REQ-448: turn the painted (`visual_bounds`) nodes of a headless report into
/// library HUD nodes. Layout boxes are intentionally ignored: spacing lines
/// must describe what was actually painted after presentation transforms.
fn hud_nodes_from_report(report: &serde_json::Value) -> Vec<ame_ui::inspect_hud::HudNode> {
    use ame_ui::inspect_hud::{HudNode, PaintedBounds};

    let Some(nodes) = report.get("nodes").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let identity_key = |value: &serde_json::Value| value.to_string();
    let parent_identity = |value: &serde_json::Value| -> Option<serde_json::Value> {
        let mut parent = value.clone();
        let segments = parent.get_mut("segments")?.as_array_mut()?;
        if segments.is_empty() {
            return None;
        }
        segments.pop();
        Some(parent)
    };
    let ids_by_identity: std::collections::HashMap<String, String> = nodes
        .iter()
        .filter_map(|node| {
            let identity = node.get("identity")?;
            let id = node
                .get("id")
                .and_then(serde_json::Value::as_u64)
                .map(|id| id.to_string())
                .unwrap_or_else(|| identity_key(identity));
            Some((identity_key(identity), id))
        })
        .collect();
    nodes
        .iter()
        .filter_map(|node| {
            let bounds = node.get("visual_bounds")?.as_array()?;
            let [x, y, width, height] = bounds.as_slice() else {
                return None;
            };
            let bounds = PaintedBounds::new(
                x.as_f64()? as f32,
                y.as_f64()? as f32,
                width.as_f64()? as f32,
                height.as_f64()? as f32,
            );
            let identity = node.get("identity");
            let parent_id = identity
                .and_then(parent_identity)
                .and_then(|parent| ids_by_identity.get(&identity_key(&parent)).cloned());
            Some(HudNode {
                id: node
                    .get("id")
                    .and_then(serde_json::Value::as_u64)
                    .map(|id| id.to_string())
                    .or_else(|| identity.map(identity_key))
                    .unwrap_or_default(),
                label: node
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .or_else(|| node.get("kind").and_then(serde_json::Value::as_str))
                    .unwrap_or("node")
                    .to_owned(),
                bounds,
                parent_id,
            })
        })
        .collect()
}

/// Frame timing derived from the measurement data already present in the
/// report output. Headless runs have no GPU timestamp query, so the GPU field
/// carries a CPU wall-time proxy and says so in `gpu_timing_source`.
fn hud_frame_timing(
    frame_budget: &serde_json::Value,
    frames_summary: Option<&serde_json::Value>,
) -> ame_ui::inspect_hud::FrameTiming {
    use ame_ui::inspect_hud::{FrameTiming, GPU_TIMING_HEADLESS_PROXY};

    let budget_ms = frame_budget["budget_ms"].as_f64();
    // A static `measure` run has no frame observation; fall back to a clearly
    // labelled nominal display-refresh budget instead of claiming a fake FPS.
    let Some(measured_ms) = frame_budget["max_ms"]
        .as_f64()
        .filter(|value| *value > 0.0 && value.is_finite())
    else {
        return FrameTiming::unmeasured_budget(budget_ms);
    };
    let fps = frames_summary
        .and_then(|summary| summary["fps"].as_f64())
        .filter(|value| *value > 0.0 && value.is_finite())
        .unwrap_or(0.0);
    FrameTiming::new(
        fps,
        measured_ms,
        measured_ms,
        measured_ms,
        budget_ms,
        "headless_measurement_report",
        GPU_TIMING_HEADLESS_PROXY,
    )
}

/// Gate the whole HUD payload on the inspect flag. Disabled mode must produce
/// `null` (absent) rather than a zeroed/empty metadata object.
fn hud_or_null(enabled: bool, build: impl FnOnce() -> serde_json::Value) -> serde_json::Value {
    if enabled {
        build()
    } else {
        serde_json::Value::Null
    }
}

/// Build a report-only spacing/frame-budget HUD from a single serialized
/// `HeadlessMeasurementReport`. No new GPU painting is performed: every value
/// is derived from geometry that the existing measurement report already
/// contains. Margin/spacing values are the inset between a node's bounds and
/// its parent bounds, expressed in logical pixels (`[x, y, width, height]`).
pub(crate) fn build_inspect_hud(
    report: &serde_json::Value,
    frame_budget: &serde_json::Value,
    frame_timing: &ame_ui::inspect_hud::FrameTiming,
) -> serde_json::Value {
    let nodes = report.get("nodes").and_then(serde_json::Value::as_array);
    let total_nodes = nodes.map_or(0, Vec::len);
    let mut hud_nodes = Vec::new();
    let mut nodes_with_spacing = 0usize;
    if let Some(nodes) = nodes {
        for node in nodes.iter().take(512) {
            let geometry = node.get("geometry");
            let bounds = geometry.and_then(|geometry| geometry.get("bounds"));
            let parent_bounds = geometry.and_then(|geometry| geometry.get("parent_bounds"));
            let spacing = bounds.zip(parent_bounds).and_then(|(bounds, parent)| {
                let (bounds, parent) = (bounds.as_array()?, parent.as_array()?);
                if bounds.len() < 4 || parent.len() < 4 {
                    return None;
                }
                let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0);
                let left = number(&bounds[0]) - number(&parent[0]);
                let top = number(&bounds[1]) - number(&parent[1]);
                let right = number(&parent[0]) + number(&parent[2])
                    - number(&bounds[0])
                    - number(&bounds[2]);
                let bottom = number(&parent[1]) + number(&parent[3])
                    - number(&bounds[1])
                    - number(&bounds[3]);
                Some(serde_json::json!({
                    "left": left,
                    "top": top,
                    "right": right,
                    "bottom": bottom,
                }))
            });
            if spacing.as_ref().is_some_and(|spacing| {
                ["left", "top", "right", "bottom"].iter().any(|key| {
                    spacing[key]
                        .as_f64()
                        .is_some_and(|value| value.abs() > 0.01)
                })
            }) {
                nodes_with_spacing += 1;
            }
            hud_nodes.push(serde_json::json!({
                "id": node.get("id").cloned().unwrap_or(serde_json::Value::Null),
                "label": node.get("label").cloned().unwrap_or(serde_json::Value::Null),
                "kind": node.get("kind").cloned().unwrap_or(serde_json::Value::Null),
                "bounds": bounds.cloned().unwrap_or(serde_json::Value::Null),
                "parent_bounds": parent_bounds.cloned().unwrap_or(serde_json::Value::Null),
                "spacing": spacing.unwrap_or(serde_json::Value::Null),
            }));
        }
    }
    // REQ-448: the library builder supplies inter-element distances and frame
    // timing. Legacy `spacing`/`frame_budget` fields remain for older clients.
    let painted_nodes = hud_nodes_from_report(report);
    let metadata = serde_json::to_value(
        ame_ui::inspect_hud::InspectHudMetadata::build(&painted_nodes, *frame_timing, None, true)
            .expect("inspect HUD metadata must exist when inspect mode is on"),
    )
    .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "enabled": true,
        "source": "existing_measurement_report",
        "hud_source": ame_ui::inspect_hud::INSPECT_HUD_SOURCE,
        "overlay": "report_only",
        "painted": false,
        "node_count": total_nodes,
        "nodes_with_spacing": nodes_with_spacing,
        "nodes": hud_nodes,
        "distances": metadata["distances"],
        "frame_timing": metadata["frame_timing"],
        "frame_budget": frame_budget,
        "note": "report-only HUD data derived from the headless measurement report; no visual overlay is painted",
    })
}

/// Aggregate the per-viewport HUDs when a measurement spans multiple
/// viewports, scales, or animation samples.
pub(crate) fn build_aggregate_inspect_hud(
    reports: &[serde_json::Value],
    frame_budget: &serde_json::Value,
    frame_timing: &ame_ui::inspect_hud::FrameTiming,
) -> serde_json::Value {
    let per_report = reports
        .iter()
        .map(|report| build_inspect_hud(&report["report"], frame_budget, frame_timing))
        .collect::<Vec<_>>();
    let node_count = per_report
        .iter()
        .map(|hud| hud["node_count"].as_u64().unwrap_or(0))
        .sum::<u64>();
    let nodes_with_spacing = per_report
        .iter()
        .map(|hud| hud["nodes_with_spacing"].as_u64().unwrap_or(0))
        .sum::<u64>();
    serde_json::json!({
        "enabled": true,
        "source": "existing_measurement_report",
        "overlay": "report_only",
        "painted": false,
        "report_count": per_report.len(),
        "node_count": node_count,
        "nodes_with_spacing": nodes_with_spacing,
        "hud_source": ame_ui::inspect_hud::INSPECT_HUD_SOURCE,
        "distances": per_report
            .iter()
            .flat_map(|hud| {
                hud["distances"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>(),
        "frame_timing": serde_json::to_value(frame_timing).unwrap_or(serde_json::Value::Null),
        "per_report": per_report,
        "frame_budget": frame_budget,
        "note": "report-only HUD data derived from the headless measurement report; no visual overlay is painted",
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_measurement_output(
    _viewports: &Vec<ame_ui::app::Viewport>,
    max_click_dispatch_ms: Option<f64>,
    max_headless_frame_ms: Option<f64>,
    output_format: &str,
    inspect_hud: bool,
    text_assertion_failed: bool,
    focus_assertion_failed: bool,
    state_assertion_failed: bool,
    size_range_failed: bool,
    tracked_labels: &Vec<String>,
    pointer_timings: &Vec<serde_json::Value>,
    gesture_timings: &Vec<serde_json::Value>,
    focus_timings: &Vec<serde_json::Value>,
    sample_times_ms: &Vec<u64>,
    frames_summary: &Option<serde_json::Value>,
    _scrolls: &Vec<[f64; 4]>,
    minimum_window_size: &[f64; 2],
    compile_ms_total: f64,
    build_layout_ms: f64,
    headless_frame_max_ms: f64,
    action_timings: &Vec<serde_json::Value>,
    click_timings: &Vec<serde_json::Value>,
    type_timings: &Vec<serde_json::Value>,
    key_press_timings: &Vec<serde_json::Value>,
    scale_change_timings: &Vec<serde_json::Value>,
    system_theme_timings: &Vec<serde_json::Value>,
    window_focus_timings: &Vec<serde_json::Value>,
    cursor_assertions: &Vec<serde_json::Value>,
    ime_cursor_area_assertions: &Vec<serde_json::Value>,
    file_drop_timings: &Vec<serde_json::Value>,
    ime_input_assertions: &Vec<serde_json::Value>,
    window_title_assertions: &Vec<serde_json::Value>,
    scroll_timings: &Vec<serde_json::Value>,
    reports: &mut Vec<serde_json::Value>,
    regression_failed: bool,
    centering_failed: bool,
    bounds_failed: bool,
    alignment_failed: bool,
    overlap_failed: bool,
    gap_failed: bool,
    stationary_failed: bool,
    motion_failed: bool,
    settled_failed: bool,
    click_budget_failed: bool,
    cursor_assertion_failed: bool,
    ime_cursor_area_failed: bool,
    ime_input_assertion_failed: bool,
    window_title_assertion_failed: bool,
    overflow_budget_failed: bool,
    overflow_assertion_failed: bool,
    paint_clip_assertion_failed: bool,
    text_clip_budget_failed: bool,
    visual_center_failed: bool,
    headless_frame_budget_passed: bool,
) -> Result<(), String> {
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
    let output = if reports.len() == 1 && sample_times_ms.is_empty() {
        let report = reports.remove(0);
        let inspect_hud = hud_or_null(inspect_hud, || {
            build_inspect_hud(&report["report"], &frame_budget, &frame_timing)
        });
        serde_json::json!({
            "compile_ms": compile_ms_total,
            "window_constraints": { "min_size": minimum_window_size },
            "viewport_within_minimum_window_size": report["within_minimum_window_size"],
            "visual_center_assertions_passed": !visual_center_failed,
            "bounds_assertions_passed": !bounds_failed,
            "text_assertions_passed": !text_assertion_failed,
            "focus_assertions_passed": !focus_assertion_failed,
            "state_assertions_passed": !state_assertion_failed,
            "size_range_assertions_passed": !size_range_failed,
            "actions": action_timings,
            "clicks": click_timings,
            "typing": type_timings,
            "key_presses": key_press_timings,
            "scale_changes": scale_change_timings,
            "system_theme_changes": system_theme_timings,
            "window_focus_changes": window_focus_timings,
            "cursor_assertions": cursor_assertions,
            "cursor_assertions_passed": !cursor_assertion_failed,
            "ime_cursor_area_assertions": ime_cursor_area_assertions,
            "ime_cursor_area_assertions_passed": !ime_cursor_area_failed,
            "file_drops": file_drop_timings,
            "ime_input_assertions": ime_input_assertions,
            "ime_input_assertions_passed": !ime_input_assertion_failed,
            "window_title_assertions": window_title_assertions,
            "window_title_assertions_passed": !window_title_assertion_failed,
            "focus_moves": focus_timings,
            "click_dispatch_budget_ms": max_click_dispatch_ms,
            "click_dispatch_budget_passed": !click_budget_failed,
            "headless_frame_budget_ms": max_headless_frame_ms,
            "headless_frame_budget_passed": headless_frame_budget_passed,
            "headless_frame_max_ms": headless_frame_max_ms,
            "initial_build_layout_record_ms": report["initial_build_layout_record_ms"],
            "motion_assertions_passed": !motion_failed,
            "settled_assertions_passed": !settled_failed,
            "overlap_assertions_passed": !overlap_failed,
            "gap_assertions_passed": !gap_failed,
            "overflow_budget_passed": !overflow_budget_failed,
            "overflow_assertions_passed": !overflow_assertion_failed,
            "paint_clip_assertions_passed": !paint_clip_assertion_failed,
            "text_clip_budget_passed": !text_clip_budget_failed,
            "pointer_moves": pointer_timings,
            "gestures": gesture_timings,
            "scrolls": scroll_timings,
            "frames": frames_summary,
            "headless_build_layout_and_record_ms": build_layout_ms,
            "diagnostics_ms": report["diagnostics_ms"],
            "window_title": report["window_title"],
            "timing_scope": "CPU wall time; excludes GPU execution, native event loop and presentation",
            "inspect_hud": inspect_hud,
            "report": report["report"],
            "visual_regression": report["visual_regression"],
            "center_assertions": report["center_assertions"],
            "bounds_assertions": report["bounds_assertions"],
            "text_assertions": report["text_assertions"],
            "focus_assertions": report["focus_assertions"],
            "state_assertions": report["state_assertions"],
            "size_range_assertions": report["size_range_assertions"],
            "alignment_assertions": report["alignment_assertions"],
            "overlap_assertions": report["overlap_assertions"],
            "gap_assertions": report["gap_assertions"],
            "visual_alignment_assertions": report["visual_alignment_assertions"],
            "ink_center_assertions": report["ink_center_assertions"],
            "ink_layout_center_assertions": report["ink_layout_center_assertions"],
            "visual_center_assertions": report["visual_center_assertions"],
            "layout_assertions": report["layout_assertions"],
            "overflow_assertions": report["overflow_assertions"],
            "paint_clip_assertions": report["paint_clip_assertions"],
            "text_clip_assertions": report["text_clip_assertions"], "quality_assertions": report["quality_assertions"], "contrast_audit": report["contrast_audit"], "a11y_audit": report["a11y_audit"],
            "tracked_labels": tracked_labels,
        })
    } else {
        serde_json::json!({
            "compile_ms": compile_ms_total,
            "window_constraints": { "min_size": minimum_window_size },
            "visual_center_assertions_passed": !visual_center_failed,
            "bounds_assertions_passed": !bounds_failed,
            "text_assertions_passed": !text_assertion_failed,
            "focus_assertions_passed": !focus_assertion_failed,
            "state_assertions_passed": !state_assertion_failed,
            "size_range_assertions_passed": !size_range_failed,
            "actions": action_timings,
            "clicks": click_timings,
            "typing": type_timings,
            "key_presses": key_press_timings,
            "scale_changes": scale_change_timings,
            "system_theme_changes": system_theme_timings,
            "window_focus_changes": window_focus_timings,
            "cursor_assertions": cursor_assertions,
            "cursor_assertions_passed": !cursor_assertion_failed,
            "ime_cursor_area_assertions": ime_cursor_area_assertions,
            "ime_cursor_area_assertions_passed": !ime_cursor_area_failed,
            "file_drops": file_drop_timings,
            "ime_input_assertions": ime_input_assertions,
            "ime_input_assertions_passed": !ime_input_assertion_failed,
            "window_title_assertions": window_title_assertions,
            "window_title_assertions_passed": !window_title_assertion_failed,
            "focus_moves": focus_timings,
            "click_dispatch_budget_ms": max_click_dispatch_ms,
            "click_dispatch_budget_passed": !click_budget_failed,
            "headless_frame_budget_ms": max_headless_frame_ms,
            "headless_frame_budget_passed": headless_frame_budget_passed,
            "headless_frame_max_ms": headless_frame_max_ms,
            "motion_assertions_passed": !motion_failed,
            "settled_assertions_passed": !settled_failed,
            "overlap_assertions_passed": !overlap_failed,
            "gap_assertions_passed": !gap_failed,
            "overflow_budget_passed": !overflow_budget_failed,
            "overflow_assertions_passed": !overflow_assertion_failed,
            "paint_clip_assertions_passed": !paint_clip_assertion_failed,
            "text_clip_budget_passed": !text_clip_budget_failed,
            "pointer_moves": pointer_timings,
            "gestures": gesture_timings,
            "scrolls": scroll_timings,
            "frames": frames_summary,
            "headless_build_layout_and_record_ms": build_layout_ms,
            "timing_scope": "CPU wall time; excludes GPU execution, native event loop and presentation",
            "inspect_hud": hud_or_null(inspect_hud, || {
                build_aggregate_inspect_hud(&reports, &frame_budget, &frame_timing)
            }),
            "reports": reports,
            "tracked_labels": tracked_labels,
        })
    };
    // Diagnose quality audit failures by name. They set `regression_failed`
    // through frame.rs, but blaming `--max-changed-ratio` hid the real cause.
    fn failed_kinds(value: &serde_json::Value) -> Vec<String> {
        value["quality_assertions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| {
                item.get("passed").and_then(serde_json::Value::as_bool) == Some(false)
            })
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
    let output = if output_format == "summary" {
        summarize_measurement_output(&output)
    } else {
        output
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
    );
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
    if text_assertion_failed {
        return Err("one or more requested visible-text assertions failed".into());
    }
    if focus_assertion_failed {
        return Err("one or more requested keyboard-focus assertions failed".into());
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
    Ok(())
}

#[cfg(test)]
#[path = "measure/req448_hud_tests.rs"]
mod req448_hud_tests;
