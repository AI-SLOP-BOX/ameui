use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::*;
use crate::view::{ViewId, ViewKind, ViewNode};

/// Returns `true` when the host binary was launched for headless probing by
/// `amec measure --app-bin` (`AME_HEADLESS_PROBE=1` or `--ame-headless-probe`).
pub fn headless_probe_requested() -> bool {
    std::env::var_os("AME_HEADLESS_PROBE").is_some_and(|v| v != "0" && !v.is_empty())
        || std::env::args().any(|arg| arg == "--ame-headless-probe")
}

/// Serve the newline-delimited JSON-RPC headless probe protocol over stdio for
/// a compiled Rust `App`, allowing `amec measure --app-bin <path>` to drive
/// interactions, capture snapshots, and benchmark frames.
pub fn serve_headless_probe_stdio<A: App>(app: A) -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = std::io::BufWriter::new(stdout.lock());
    serve_headless_probe_io(app, reader, writer)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ProbeRequest {
    Init {
        width: Option<u32>,
        height: Option<u32>,
        scale_factor: Option<f32>,
    },
    Click {
        x: f64,
        y: f64,
    },
    ClickLabel {
        label: String,
    },
    MovePointer {
        x: f64,
        y: f64,
    },
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        steps: Option<usize>,
        modifiers: Option<Vec<String>>,
        modifiers_at: Option<serde_json::Value>,
        snapshot_at: Option<serde_json::Value>,
        full_page: Option<bool>,
    },
    DragCanvas {
        canvas_id: String,
        dx: f64,
        dy: f64,
        steps: Option<usize>,
        modifiers: Option<Vec<String>>,
        modifiers_at: Option<serde_json::Value>,
        snapshot_at: Option<serde_json::Value>,
        full_page: Option<bool>,
    },
    DragWidget {
        label: String,
        dx: f64,
        dy: f64,
        steps: Option<usize>,
        modifiers: Option<Vec<String>>,
        modifiers_at: Option<serde_json::Value>,
        snapshot_at: Option<serde_json::Value>,
        full_page: Option<bool>,
    },
    CanvasPointer {
        canvas_id: String,
        phase: String,
        x: f64,
        y: f64,
        button: Option<String>,
        click_count: Option<u32>,
        modifiers: Option<Vec<String>>,
        pressure: Option<f32>,
        coalesced_samples: Option<Vec<Vec<f64>>>,
        pointer_id: Option<u64>,
        tilt: Option<Vec<f64>>,
        kind: Option<String>,
        delta_x: Option<f64>,
        delta_y: Option<f64>,
        space_pressed: Option<bool>,
        locked: Option<bool>,
    },
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    AdvanceMs {
        ms: u64,
    },
    Snapshot {
        path: Option<String>,
        full_page: Option<bool>,
    },
    BenchFrames {
        frames: usize,
    },
    State,
    Quit,
}

#[derive(Debug, Serialize)]
struct ProbeResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<serde_json::Value>,
}

impl ProbeResponse {
    fn ok(data: serde_json::Value) -> Self {
        Self {
            ok: true,
            error: None,
            data: Some(data),
        }
    }

    fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            data: None,
        }
    }
}

pub fn parse_modifiers_json(
    names: Option<&Vec<String>>,
) -> Result<crate::event::KeyModifiers, String> {
    let mut modifiers = crate::event::KeyModifiers::default();
    for raw in names.into_iter().flatten() {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" => {}
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            "ctrl" | "control" => modifiers.control = true,
            "meta" | "super" | "cmd" | "command" => modifiers.super_key = true,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    Ok(modifiers)
}

/// Accepts either `{ "0.5": ["shift"] }` or
/// `[{"at": 0.5, "modifiers": ["shift"]}]` and returns a sorted schedule.
pub fn parse_modifier_schedule_json(
    value: Option<&serde_json::Value>,
) -> Result<Vec<(f64, crate::event::KeyModifiers)>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let mut schedule = Vec::new();
    match value {
        serde_json::Value::Object(map) => {
            for (key, raw) in map {
                let at = key
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| format!("invalid modifiers_at fraction `{key}`"))?;
                let names: Vec<String> = serde_json::from_value(raw.clone()).map_err(|_| {
                    "modifiers_at values must be arrays of modifier names".to_owned()
                })?;
                schedule.push((at, parse_modifiers_json(Some(&names))?));
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                let at = item
                    .get("at")
                    .and_then(serde_json::Value::as_f64)
                    .ok_or("modifiers_at entries require a numeric `at`")?;
                let names: Vec<String> = serde_json::from_value(
                    item.get("modifiers")
                        .cloned()
                        .unwrap_or_else(|| serde_json::json!([])),
                )
                .map_err(|_| "modifiers_at `modifiers` must be an array of names".to_owned())?;
                schedule.push((at, parse_modifiers_json(Some(&names))?));
            }
        }
        _ => return Err("modifiers_at must be an object or array".into()),
    }
    for (at, _) in &schedule {
        if !at.is_finite() || !(0.0..=1.0).contains(at) {
            return Err("modifiers_at fraction must be between 0.0 and 1.0".into());
        }
    }
    schedule.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(schedule)
}

pub fn parse_pointer_phase_name(phase: &str) -> Result<crate::app::CanvasPointerPhase, String> {
    use crate::app::CanvasPointerPhase as Phase;
    match phase.trim().to_ascii_lowercase().as_str() {
        "down" | "press" => Ok(Phase::Down),
        "move" | "moved" => Ok(Phase::Moved),
        "up" | "release" => Ok(Phase::Up),
        "enter" => Ok(Phase::Enter),
        "leave" | "left" => Ok(Phase::Leave),
        "cancel" | "cancelled" | "canceled" => Ok(Phase::Cancelled),
        other => Err(format!(
            "unknown canvas_pointer phase `{other}` (expected down, move, up, enter, leave, or cancel)"
        )),
    }
}

pub fn parse_pointer_kind_name(
    kind: Option<&str>,
) -> Result<Option<crate::app::CanvasPointerKind>, String> {
    use crate::app::CanvasPointerKind as Kind;
    match kind.map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "mouse" => Ok(Some(Kind::Mouse)),
            "touch" => Ok(Some(Kind::Touch)),
            "stylus" | "pen" => Ok(Some(Kind::Stylus)),
            other => Err(format!("unknown canvas pointer kind `{other}`")),
        },
    }
}

pub fn parse_pointer_tilt(raw: Option<&Vec<f64>>) -> Result<Option<[f32; 2]>, String> {
    let Some(values) = raw else {
        return Ok(None);
    };
    let [x, y] = values.as_slice() else {
        return Err("canvas pointer tilt must be [x, y]".into());
    };
    if !x.is_finite() || !y.is_finite() || !(-1.0..=1.0).contains(x) || !(-1.0..=1.0).contains(y) {
        return Err("canvas pointer tilt must be finite and between -1.0 and 1.0".into());
    }
    Ok(Some([*x as f32, *y as f32]))
}

/// Accepts `{ "0.5": "mid.png" }` or `[{ "at": 0.5, "path": "mid.png" }]`
/// and returns a sorted snapshot schedule.
pub fn parse_snapshot_schedule_json(
    value: Option<&serde_json::Value>,
) -> Result<Vec<(f64, std::path::PathBuf)>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let mut schedule = Vec::new();
    match value {
        serde_json::Value::Object(map) => {
            for (key, raw) in map {
                let at = key
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| format!("invalid snapshot_at fraction `{key}`"))?;
                let path = raw.as_str().ok_or("snapshot_at paths must be strings")?;
                if path.is_empty() {
                    return Err("snapshot_at path cannot be empty".into());
                }
                schedule.push((at, std::path::PathBuf::from(path)));
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                let at = item
                    .get("at")
                    .and_then(serde_json::Value::as_f64)
                    .ok_or("snapshot_at entries require a numeric `at`")?;
                let path = item
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .ok_or("snapshot_at entries require a string `path`")?;
                if path.is_empty() {
                    return Err("snapshot_at path cannot be empty".into());
                }
                schedule.push((at, std::path::PathBuf::from(path)));
            }
        }
        _ => return Err("snapshot_at must be an object or array".into()),
    }
    for (at, _) in &schedule {
        if !at.is_finite() || !(0.0..=1.0).contains(at) {
            return Err("snapshot_at fraction must be between 0.0 and 1.0".into());
        }
    }
    schedule.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(schedule)
}

pub fn parse_pointer_button_name(
    button: Option<&str>,
) -> Result<Option<crate::event::PointerButton>, String> {
    use crate::event::PointerButton;
    match button.map(str::trim) {
        None | Some("") | Some("none") => Ok(None),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "primary" | "left" => Ok(Some(PointerButton::Primary)),
            "secondary" | "right" => Ok(Some(PointerButton::Secondary)),
            "middle" => Ok(Some(PointerButton::Middle)),
            other => Err(format!("unknown pointer button `{other}`")),
        },
    }
}

pub fn parse_coalesced_samples(
    samples: Option<&Vec<Vec<f64>>>,
) -> Result<Vec<crate::app::CanvasPointerSample>, String> {
    let mut parsed = Vec::new();
    for sample in samples.into_iter().flatten() {
        let (x, y, pressure) = match sample.as_slice() {
            [x, y] => (*x, *y, None),
            [x, y, pressure] => (*x, *y, Some(*pressure as f32)),
            _ => {
                return Err("coalesced_samples entries must be [x, y] or [x, y, pressure]".into());
            }
        };
        if !x.is_finite() || !y.is_finite() {
            return Err("coalesced_samples values must be finite".into());
        }
        if pressure.is_some_and(|p| !p.is_finite() || !(0.0..=1.0).contains(&p)) {
            return Err("coalesced_samples pressure must be between 0.0 and 1.0".into());
        }
        parsed.push(crate::app::CanvasPointerSample {
            x,
            y,
            pressure,
            tilt: None,
        });
    }
    Ok(parsed)
}

fn find_canvas_at<A: App>(
    harness: &UiTestHarness<A>,
    node: &ViewNode,
    x: f32,
    y: f32,
) -> Option<(String, [f32; 4])> {
    for child in node.children.iter().rev() {
        if let Some(hit) = find_canvas_at(harness, child, x, y) {
            return Some(hit);
        }
    }
    if let ViewKind::Canvas { canvas_id } = &node.kind
        && let Some(bounds) = harness.layout_bounds(node.id)
        && x >= bounds[0]
        && x <= bounds[0] + bounds[2]
        && y >= bounds[1]
        && y <= bounds[1] + bounds[3]
    {
        return Some((canvas_id.clone(), bounds));
    }
    None
}

pub(crate) fn find_canvas_node_id(node: &ViewNode, wanted: &str) -> Option<ViewId> {
    if let ViewKind::Canvas { canvas_id } = &node.kind
        && (wanted == "*" || canvas_id == wanted)
    {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_canvas_node_id(child, wanted))
}

pub(crate) fn find_widget_by_label<A: App>(
    harness: &UiTestHarness<A>,
    label: &str,
) -> Option<ViewId> {
    if let Some(id) = harness.find_button(label) {
        return Some(id);
    }
    fn find_text_or_label(node: &ViewNode, wanted: &str) -> Option<ViewId> {
        let matched = match &node.kind {
            ViewKind::Text(text) | ViewKind::SelectableText(text) => text == wanted,
            ViewKind::Button { label, .. } => label == wanted,
            ViewKind::Badge { text, .. } => text == wanted,
            ViewKind::TextField {
                value, placeholder, ..
            } => value == wanted || placeholder == wanted,
            ViewKind::TextArea {
                value, placeholder, ..
            } => value == wanted || placeholder == wanted,
            ViewKind::Checkbox { label, .. } | ViewKind::Switch { label, .. } => label == wanted,
            _ => false,
        };
        if matched {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_text_or_label(child, wanted))
    }
    find_text_or_label(&harness.tree().root, label)
}

pub fn resolve_canvas_bounds_any<A: App>(
    harness: &UiTestHarness<A>,
    canvas_id: &str,
) -> Result<[f32; 4], String> {
    if canvas_id != "*"
        && let Some(bounds) = harness.renderer().canvas_bounds(canvas_id)
    {
        return Ok([bounds.x, bounds.y, bounds.width, bounds.height]);
    }
    let node_id = find_canvas_node_id(&harness.tree().root, canvas_id)
        .ok_or_else(|| format!("canvas `{canvas_id}` not found in view tree"))?;
    harness
        .layout_bounds(node_id)
        .ok_or_else(|| format!("canvas `{canvas_id}` has no layout bounds"))
}

pub fn resolve_widget_bounds_any<A: App>(
    harness: &UiTestHarness<A>,
    label: &str,
) -> Result<[f32; 4], String> {
    let node_id = find_widget_by_label(harness, label)
        .ok_or_else(|| format!("widget `{label}` not found in view tree"))?;
    harness
        .layout_bounds(node_id)
        .ok_or_else(|| format!("widget `{label}` has no layout bounds"))
}

pub fn serve_headless_probe_io<A: App, R: BufRead, W: Write>(
    app: A,
    reader: R,
    mut writer: W,
) -> Result<(), String> {
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 1280,
            height: 800,
        },
    )
    .map_err(|e| format!("failed to initialize headless harness: {e}"))?;

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| format!("failed reading probe stdin: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: ProbeRequest = match serde_json::from_str(trimmed) {
            Ok(req) => req,
            Err(err) => {
                let resp = ProbeResponse::err(format!("invalid probe request: {err}"));
                writeln!(
                    writer,
                    "{}",
                    serde_json::to_string(&resp).map_err(|e| e.to_string())?
                )
                .map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                continue;
            }
        };

        let should_quit = matches!(req, ProbeRequest::Quit);
        let resp = handle_request(&mut harness, req);
        writeln!(
            writer,
            "{}",
            serde_json::to_string(&resp).map_err(|e| e.to_string())?
        )
        .map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
        if should_quit {
            break;
        }
    }

    Ok(())
}

fn handle_request<A: App>(harness: &mut UiTestHarness<A>, req: ProbeRequest) -> ProbeResponse {
    match req {
        ProbeRequest::Init {
            width,
            height,
            scale_factor,
        } => {
            if let Some(scale) = scale_factor
                && let Err(err) = harness.set_scale_factor(scale)
            {
                return ProbeResponse::err(err.to_string());
            }
            if width.is_some() || height.is_some() {
                let current = harness.viewport;
                let next = Viewport {
                    width: width.unwrap_or(current.width),
                    height: height.unwrap_or(current.height),
                };
                if let Err(err) = harness.resize(next) {
                    return ProbeResponse::err(err.to_string());
                }
            }
            ProbeResponse::ok(state_json(harness))
        }
        ProbeRequest::Click { x, y } => {
            let started = Instant::now();
            match harness.click_at(x, y) {
                Ok(changed) => ProbeResponse::ok(serde_json::json!({
                    "changed": changed,
                    "dispatch_ms": started.elapsed().as_secs_f64() * 1000.0,
                })),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::ClickLabel { label } => {
            let bounds = match resolve_widget_bounds_any(harness, &label) {
                Ok(b) => b,
                Err(err) => return ProbeResponse::err(err),
            };
            let cx = f64::from(bounds[0] + bounds[2] * 0.5);
            let cy = f64::from(bounds[1] + bounds[3] * 0.5);
            let started = Instant::now();
            match harness.click_at(cx, cy) {
                Ok(changed) => ProbeResponse::ok(serde_json::json!({
                    "position": [cx, cy],
                    "changed": changed,
                    "dispatch_ms": started.elapsed().as_secs_f64() * 1000.0,
                })),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::MovePointer { x, y } => {
            let started = Instant::now();
            match harness.move_pointer(x, y) {
                Ok(hover_changed) => ProbeResponse::ok(serde_json::json!({
                    "hover_changed": hover_changed,
                    "dispatch_ms": started.elapsed().as_secs_f64() * 1000.0,
                })),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::Drag {
            x1,
            y1,
            x2,
            y2,
            steps,
            modifiers,
            modifiers_at,
            snapshot_at,
            full_page,
        } => {
            let steps = steps.unwrap_or(16).clamp(1, 500);
            let modifiers = match parse_modifiers_json(modifiers.as_ref()) {
                Ok(m) => m,
                Err(err) => return ProbeResponse::err(err),
            };
            let schedule = match parse_modifier_schedule_json(modifiers_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let snapshots = match parse_snapshot_schedule_json(snapshot_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            match harness.drag_pointer_timed_with_modifier_schedule_snapshots(
                x1,
                y1,
                x2,
                y2,
                steps,
                false,
                modifiers,
                &schedule,
                &snapshots,
                full_page.unwrap_or(false),
            ) {
                Ok(trace) => ProbeResponse::ok(drag_trace_json([x1, y1], [x2, y2], &trace)),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::DragCanvas {
            canvas_id,
            dx,
            dy,
            steps,
            modifiers,
            modifiers_at,
            snapshot_at,
            full_page,
        } => {
            let bounds = match resolve_canvas_bounds_any(harness, &canvas_id) {
                Ok(b) => b,
                Err(err) => return ProbeResponse::err(err),
            };
            let modifiers = match parse_modifiers_json(modifiers.as_ref()) {
                Ok(m) => m,
                Err(err) => return ProbeResponse::err(err),
            };
            let schedule = match parse_modifier_schedule_json(modifiers_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let snapshots = match parse_snapshot_schedule_json(snapshot_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let cx = f64::from(bounds[0] + bounds[2] * 0.5);
            let cy = f64::from(bounds[1] + bounds[3] * 0.5);
            let ex = cx + dx;
            let ey = cy + dy;
            let steps = steps.unwrap_or(16).clamp(1, 500);
            match harness.drag_pointer_timed_with_modifier_schedule_snapshots(
                cx,
                cy,
                ex,
                ey,
                steps,
                false,
                modifiers,
                &schedule,
                &snapshots,
                full_page.unwrap_or(false),
            ) {
                Ok(trace) => ProbeResponse::ok(drag_trace_json([cx, cy], [ex, ey], &trace)),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::DragWidget {
            label,
            dx,
            dy,
            steps,
            modifiers,
            modifiers_at,
            snapshot_at,
            full_page,
        } => {
            let bounds = match resolve_widget_bounds_any(harness, &label) {
                Ok(b) => b,
                Err(err) => return ProbeResponse::err(err),
            };
            let modifiers = match parse_modifiers_json(modifiers.as_ref()) {
                Ok(m) => m,
                Err(err) => return ProbeResponse::err(err),
            };
            let schedule = match parse_modifier_schedule_json(modifiers_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let snapshots = match parse_snapshot_schedule_json(snapshot_at.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let cx = f64::from(bounds[0] + bounds[2] * 0.5);
            let cy = f64::from(bounds[1] + bounds[3] * 0.5);
            let ex = cx + dx;
            let ey = cy + dy;
            let steps = steps.unwrap_or(16).clamp(1, 500);
            match harness.drag_pointer_timed_with_modifier_schedule_snapshots(
                cx,
                cy,
                ex,
                ey,
                steps,
                false,
                modifiers,
                &schedule,
                &snapshots,
                full_page.unwrap_or(false),
            ) {
                Ok(trace) => ProbeResponse::ok(drag_trace_json([cx, cy], [ex, ey], &trace)),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::CanvasPointer {
            canvas_id,
            phase,
            x,
            y,
            button,
            click_count,
            modifiers,
            pressure,
            coalesced_samples,
            pointer_id,
            tilt,
            kind,
            delta_x,
            delta_y,
            space_pressed,
            locked,
        } => {
            let phase = match parse_pointer_phase_name(&phase) {
                Ok(p) => p,
                Err(err) => return ProbeResponse::err(err),
            };
            let modifiers = match parse_modifiers_json(modifiers.as_ref()) {
                Ok(m) => m,
                Err(err) => return ProbeResponse::err(err),
            };
            let button = match parse_pointer_button_name(button.as_deref()) {
                Ok(b) => b,
                Err(err) => return ProbeResponse::err(err),
            };
            let coalesced_samples = match parse_coalesced_samples(coalesced_samples.as_ref()) {
                Ok(s) => s,
                Err(err) => return ProbeResponse::err(err),
            };
            let kind = match parse_pointer_kind_name(kind.as_deref()) {
                Ok(k) => k,
                Err(err) => return ProbeResponse::err(err),
            };
            let tilt = match parse_pointer_tilt(tilt.as_ref()) {
                Ok(t) => t,
                Err(err) => return ProbeResponse::err(err),
            };
            if let Some(pressure) = pressure
                && (!pressure.is_finite() || !(0.0..=1.0).contains(&pressure))
            {
                return ProbeResponse::err("pressure must be between 0.0 and 1.0");
            }
            if !x.is_finite() || !y.is_finite() {
                return ProbeResponse::err("canvas_pointer coordinates must be finite");
            }
            let delta_x = delta_x.unwrap_or(0.0);
            let delta_y = delta_y.unwrap_or(0.0);
            if !delta_x.is_finite() || !delta_y.is_finite() {
                return ProbeResponse::err("canvas_pointer delta must be finite");
            }
            let mut input = CanvasPointerInput::mouse(phase, x, y, modifiers);
            input.button = button;
            input.click_count = click_count.unwrap_or(1);
            input.pressure = pressure;
            input.coalesced_samples = coalesced_samples;
            input.pointer_id = pointer_id;
            input.tilt = tilt;
            input.kind = kind;
            input.delta_x = delta_x;
            input.delta_y = delta_y;
            input.space_pressed = space_pressed.unwrap_or(false);
            input.locked = locked.unwrap_or(false);
            match harness.canvas_pointer_with(&canvas_id, input) {
                Ok(consumed) => ProbeResponse::ok(serde_json::json!({
                    "canvas_id": canvas_id,
                    "consumed": consumed,
                })),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::Scroll { x, y, dx, dy } => {
            let started = Instant::now();
            let canvas_consumed = if let Some((canvas_id, bounds)) =
                find_canvas_at(harness, &harness.tree().root, x as f32, y as f32)
            {
                let local_x = x - f64::from(bounds[0]);
                let local_y = y - f64::from(bounds[1]);
                match harness.canvas_scroll(
                    &canvas_id,
                    local_x,
                    local_y,
                    dx,
                    dy,
                    crate::event::KeyModifiers::default(),
                ) {
                    Ok(consumed) => consumed,
                    Err(err) => return ProbeResponse::err(err.to_string()),
                }
            } else {
                false
            };
            if canvas_consumed {
                ProbeResponse::ok(serde_json::json!({
                    "changed": true,
                    "dispatch_ms": started.elapsed().as_secs_f64() * 1000.0,
                }))
            } else {
                match harness.scroll_at(x, y, dx, dy, true) {
                    Ok(changed) => ProbeResponse::ok(serde_json::json!({
                        "changed": changed,
                        "dispatch_ms": started.elapsed().as_secs_f64() * 1000.0,
                    })),
                    Err(err) => ProbeResponse::err(err.to_string()),
                }
            }
        }
        ProbeRequest::AdvanceMs { ms } => {
            match harness.advance_time_by(Duration::from_millis(ms)) {
                Ok(changed) => ProbeResponse::ok(serde_json::json!({ "changed": changed })),
                Err(err) => ProbeResponse::err(err.to_string()),
            }
        }
        ProbeRequest::Snapshot { path, full_page } => {
            let img = if full_page.unwrap_or(false) {
                harness.capture_full_page_snapshot()
            } else {
                harness.capture_snapshot()
            };
            let img = match img {
                Ok(img) => img,
                Err(err) => return ProbeResponse::err(err.to_string()),
            };
            let (width, height) = img.dimensions();
            if let Some(out_path) = path {
                if let Err(err) = save_snapshot_png(&img, Path::new(&out_path)) {
                    return ProbeResponse::err(err);
                }
                ProbeResponse::ok(serde_json::json!({
                    "path": out_path,
                    "width": width,
                    "height": height,
                }))
            } else {
                let mut png_bytes = Vec::new();
                if let Err(err) = image::DynamicImage::ImageRgba8(img).write_to(
                    &mut std::io::Cursor::new(&mut png_bytes),
                    image::ImageFormat::Png,
                ) {
                    return ProbeResponse::err(format!("failed to encode png: {err}"));
                }
                let encoded =
                    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png_bytes);
                ProbeResponse::ok(serde_json::json!({
                    "width": width,
                    "height": height,
                    "png_base64": encoded,
                }))
            }
        }
        ProbeRequest::BenchFrames { frames } => {
            let count = frames.max(1);
            let mut times = Vec::with_capacity(count);
            for _ in 0..count {
                harness.invalidate_for_benchmark_frame();
                let started = Instant::now();
                if let Err(err) = harness.refresh() {
                    return ProbeResponse::err(err.to_string());
                }
                times.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(|a, b| a.total_cmp(b));
            let sum: f64 = times.iter().sum();
            let mean_ms = sum / times.len() as f64;
            let p50_ms = times[times.len() / 2];
            let p95_idx = ((times.len() as f64) * 0.95).ceil() as usize;
            let p95_ms = times[p95_idx.saturating_sub(1).min(times.len() - 1)];
            let max_ms = *times.last().unwrap_or(&0.0);
            ProbeResponse::ok(serde_json::json!({
                "frames": count,
                "p50_ms": p50_ms,
                "p95_ms": p95_ms,
                "max_ms": max_ms,
                "mean_ms": mean_ms,
            }))
        }
        ProbeRequest::State => ProbeResponse::ok(state_json(harness)),
        ProbeRequest::Quit => ProbeResponse::ok(serde_json::json!({ "bye": true })),
    }
}

fn state_json<A: App>(harness: &UiTestHarness<A>) -> serde_json::Value {
    let vp = harness.viewport;
    let history = harness.app().undo_history_state().map(|history| {
        serde_json::json!({
            "undo_len": history.undo_len,
            "redo_len": history.redo_len,
            "last_undo_label": history.last_undo_label,
            "last_redo_label": history.last_redo_label,
        })
    });
    serde_json::json!({
        "viewport": [vp.width, vp.height],
        "scale_factor": harness.scale_factor(),
        "content_max_width": harness.content_max_width(),
        "texts": harness.texts(),
        "overflow_count": harness.layout_overflows().len(),
        "target_position": harness.app().gesture_target_position(),
        "history": history,
    })
}

fn drag_trace_json(from: [f64; 2], to: [f64; 2], trace: &DragStepTrace) -> serde_json::Value {
    serde_json::json!({
        "from": from,
        "to": to,
        "steps": trace.steps,
        "p50_ms": trace.p50_ms,
        "p95_ms": trace.p95_ms,
        "pointer_to_paint_p95_ms": trace.p95_ms,
        "max_ms": trace.max_ms,
        "mean_ms": trace.mean_ms,
        "layout_jitter_count": trace.layout_jitter_count,
        "layout_overflow_steps": trace.layout_overflow_steps,
        "per_step_delta_px": trace.per_step_delta_px,
        "max_step_delta_px": trace.max_step_delta_px,
        "target_positions": trace.target_positions,
        "max_target_step_delta_px": trace.max_target_step_delta_px,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;

    struct CanvasProbeApp {
        scrubbed_x: f32,
        scroll_y: f32,
    }

    impl App for CanvasProbeApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::Text(format!("x={:.0},y={:.0}", self.scrubbed_x, self.scroll_y)),
                View::canvas("probe.timeline").frame(None, Some(120)),
            ])
            .padding(12)
        }

        fn draw_canvas(
            &mut self,
            canvas_id: &str,
            scene: &mut vello::Scene,
            bounds: crate::app::CanvasBounds,
            _context: &mut crate::app::CanvasContext<'_>,
            _viewport: Viewport,
            _tree: &ViewTree,
        ) {
            if canvas_id == "probe.timeline" {
                let x = self.scrubbed_x.clamp(4.0, (bounds.width - 20.0).max(4.0));
                let rect = vello::kurbo::Rect::new(
                    f64::from(bounds.x + x),
                    f64::from(bounds.y + 12.0),
                    f64::from(bounds.x + x + 16.0),
                    f64::from(bounds.y + 92.0),
                );
                scene.fill(
                    vello::peniko::Fill::NonZero,
                    vello::kurbo::Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(240, 90, 40, 255),
                    None,
                    &rect,
                );
            }
        }

        fn on_canvas_pointer_event(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            if canvas_id == "probe.timeline" {
                match event.phase {
                    crate::app::CanvasPointerPhase::Down
                    | crate::app::CanvasPointerPhase::Moved => {
                        self.scrubbed_x = event.x as f32;
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }

        fn on_canvas_scroll(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasScrollEvent,
        ) -> bool {
            if canvas_id == "probe.timeline" {
                self.scroll_y += (event.delta_y + event.delta_x) as f32;
                return true;
            }
            false
        }
    }

    #[test]
    fn headless_probe_drives_canvas_drag_scroll_and_snapshot_diff() {
        let dir = std::env::temp_dir().join(format!(
            "ame-headless-probe-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let before_png = dir.join("before.png");
        let after_png = dir.join("after.png");

        let commands = [
            serde_json::json!({"op": "init", "width": 640, "height": 360}),
            serde_json::json!({"op": "snapshot", "path": before_png.to_string_lossy()}),
            serde_json::json!({"op": "drag_canvas", "canvas_id": "probe.timeline", "dx": 80.0, "dy": 0.0, "steps": 6}),
            serde_json::json!({"op": "scroll", "x": 100.0, "y": 80.0, "dx": 0.0, "dy": 24.0}),
            serde_json::json!({"op": "snapshot", "path": after_png.to_string_lossy()}),
            serde_json::json!({"op": "bench_frames", "frames": 3}),
            serde_json::json!({"op": "state"}),
            serde_json::json!({"op": "quit"}),
        ]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");

        let mut output = Vec::new();
        serve_headless_probe_io(
            CanvasProbeApp {
                scrubbed_x: 10.0,
                scroll_y: 0.0,
            },
            std::io::Cursor::new(commands.into_bytes()),
            &mut output,
        )
        .expect("probe io must succeed");

        let lines: Vec<serde_json::Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();
        assert_eq!(lines.len(), 8);
        assert!(
            lines.iter().all(|l| l["ok"] == true),
            "responses: {lines:?}"
        );

        let before = image::open(&before_png).expect("before png").to_rgba8();
        let after = image::open(&after_png).expect("after png").to_rgba8();
        let diff = compare_snapshots(&before, &after, 2).expect("diff");
        assert!(
            diff.changed_ratio > 0.0,
            "canvas drag should change rendered pixels"
        );
        let state_texts = lines[6]["data"]["texts"].as_array().expect("texts");
        assert!(
            state_texts
                .iter()
                .any(|t| t.as_str().unwrap_or("").contains("y=24")),
            "expected scroll state in texts: {state_texts:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_probe_drives_canvas_pointer_phases_and_modifier_drag() {
        struct PhaseProbeApp {
            summary: String,
        }
        impl App for PhaseProbeApp {
            fn view(&mut self) -> View {
                View::VStack(vec![
                    View::Text(self.summary.clone()),
                    View::canvas("probe.canvas").frame(None, Some(120)),
                ])
                .padding(12)
            }
            fn on_canvas_pointer_event(
                &mut self,
                canvas_id: &str,
                event: crate::app::CanvasPointerEvent,
            ) -> bool {
                if canvas_id != "probe.canvas" {
                    return false;
                }
                let phase = match event.phase {
                    crate::app::CanvasPointerPhase::Down => "Down",
                    crate::app::CanvasPointerPhase::Moved => "Moved",
                    crate::app::CanvasPointerPhase::Up => "Up",
                    crate::app::CanvasPointerPhase::Enter => "Enter",
                    crate::app::CanvasPointerPhase::Leave => "Leave",
                    crate::app::CanvasPointerPhase::Cancelled => "Cancelled",
                };
                let mut names = Vec::new();
                if event.modifiers.shift {
                    names.push("shift");
                }
                if event.modifiers.alt {
                    names.push("alt");
                }
                if event.modifiers.control {
                    names.push("ctrl");
                }
                if event.modifiers.super_key {
                    names.push("meta");
                }
                let mods = if names.is_empty() {
                    "-".to_owned()
                } else {
                    names.join("+")
                };
                self.summary = format!(
                    "phase={} mods={} pressure={:.2} clicks={} coalesced={}",
                    phase,
                    mods,
                    event.pressure.unwrap_or(-1.0),
                    event.click_count,
                    event.coalesced_samples.len()
                );
                true
            }
        }

        let commands = [
            serde_json::json!({"op": "init", "width": 640, "height": 360}),
            serde_json::json!({
                "op": "canvas_pointer",
                "canvas_id": "probe.canvas",
                "phase": "down",
                "x": 20.0,
                "y": 30.0,
                "button": "primary",
                "click_count": 2,
                "modifiers": ["shift"],
                "pressure": 0.5,
                "coalesced_samples": [[18.0, 28.0, 0.4], [19.0, 29.0, 0.5]],
            }),
            serde_json::json!({"op": "state"}),
            serde_json::json!({
                "op": "canvas_pointer",
                "canvas_id": "probe.canvas",
                "phase": "move",
                "x": 40.0,
                "y": 30.0,
                "modifiers": [],
                "pressure": 0.75,
            }),
            serde_json::json!({"op": "state"}),
            serde_json::json!({
                "op": "drag_canvas",
                "canvas_id": "probe.canvas",
                "dx": 10.0,
                "dy": 0.0,
                "steps": 2,
                "modifiers": ["alt"],
                "modifiers_at": {"0.5": ["shift"]},
            }),
            serde_json::json!({"op": "quit"}),
        ]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");

        let mut output = Vec::new();
        serve_headless_probe_io(
            PhaseProbeApp {
                summary: String::new(),
            },
            std::io::Cursor::new(commands.into_bytes()),
            &mut output,
        )
        .expect("probe io must succeed");
        let lines: Vec<serde_json::Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();
        assert_eq!(lines.len(), 7);
        assert!(
            lines.iter().all(|l| l["ok"] == true),
            "responses: {lines:?}"
        );
        let down_texts = lines[2]["data"]["texts"].as_array().expect("texts");
        assert!(
            down_texts.iter().any(|t| t.as_str().is_some_and(
                |s| s.contains("phase=Down mods=shift pressure=0.50 clicks=2 coalesced=2")
            )),
            "unexpected down state: {down_texts:?}"
        );
        let move_texts = lines[4]["data"]["texts"].as_array().expect("texts");
        assert!(
            move_texts.iter().any(|t| t.as_str().is_some_and(
                |s| s.contains("phase=Moved mods=- pressure=0.75 clicks=1 coalesced=0")
            )),
            "unexpected move state: {move_texts:?}"
        );
        let drag = &lines[5]["data"];
        assert_eq!(drag["per_step_delta_px"], serde_json::json!([5.0, 5.0]));
        assert_eq!(drag["max_step_delta_px"], 5.0);
        assert!(drag["pointer_to_paint_p95_ms"].is_number());
    }

    #[test]
    fn coalesced_samples_pressure_must_be_within_unit_range() {
        for bad in [
            vec![90.0, 100.0, 5.0],
            vec![95.0, 100.0, -2.0],
            vec![90.0, 100.0, 1e40],
        ] {
            let err = parse_coalesced_samples(Some(&vec![bad.clone()])).unwrap_err();
            assert_eq!(
                err,
                "coalesced_samples pressure must be between 0.0 and 1.0"
            );
        }
        let err = parse_coalesced_samples(Some(&vec![vec![f64::NAN, 0.0]])).unwrap_err();
        assert_eq!(err, "coalesced_samples values must be finite");
        for ok in [0.0, 0.5, 1.0] {
            let parsed = parse_coalesced_samples(Some(&vec![vec![10.0, 20.0, ok]])).unwrap();
            assert_eq!(parsed[0].pressure, Some(ok as f32));
        }
        let parsed = parse_coalesced_samples(Some(&vec![vec![10.0, 20.0]])).unwrap();
        assert_eq!(parsed[0].pressure, None);
    }
}

#[cfg(test)]
mod pointer_input_tests {
    use super::*;
    use crate::view::View;

    struct PointerCaptureApp {
        events: Vec<crate::app::CanvasPointerEvent>,
    }

    impl App for PointerCaptureApp {
        fn view(&mut self) -> View {
            View::canvas("probe.input").frame(None, Some(120))
        }

        fn on_canvas_pointer_event(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            if canvas_id == "probe.input" {
                self.events.push(event);
                return true;
            }
            false
        }
    }

    #[test]
    fn harness_can_send_pressure_tilt_and_pointer_id() {
        let mut harness = UiTestHarness::new(
            PointerCaptureApp { events: Vec::new() },
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .unwrap();
        let mut input = CanvasPointerInput::mouse(
            crate::app::CanvasPointerPhase::Down,
            12.0,
            34.0,
            crate::event::KeyModifiers::default(),
        );
        input.pressure = Some(0.5);
        input.tilt = Some([0.3, -0.2]);
        input.pointer_id = Some(7);
        input.kind = Some(crate::app::CanvasPointerKind::Stylus);
        harness.canvas_pointer_with("probe.input", input).unwrap();
        let event = harness.app().events.last().expect("pointer event recorded");
        assert_eq!(event.pressure, Some(0.5));
        assert_eq!(event.tilt, Some([0.3, -0.2]));
        assert_eq!(event.pointer_id, Some(7));
        assert_eq!(event.kind, crate::app::CanvasPointerKind::Stylus);
        assert_eq!((event.x, event.y), (12.0, 34.0));
    }

    #[test]
    fn existing_canvas_pointer_api_stays_source_compatible() {
        let mut harness = UiTestHarness::new(
            PointerCaptureApp { events: Vec::new() },
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .unwrap();
        harness
            .canvas_pointer(
                "probe.input",
                crate::app::CanvasPointerPhase::Moved,
                5.0,
                6.0,
                crate::event::KeyModifiers::default(),
            )
            .unwrap();
        let event = harness.app().events.last().expect("pointer event recorded");
        assert_eq!(event.kind, crate::app::CanvasPointerKind::Mouse);
        assert_eq!(event.pointer_id, None);
        assert_eq!(event.tilt, None);
    }
}
