use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::measure_args::{ParsedArgs, parse_arguments};
use super::measure_helpers::{MeasureInteraction, TextMatchMode, TextRequest, modifier_names};

const MAX_PROBE_LINE_BYTES: usize = 16 * 1024 * 1024;
const PROBE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn unsupported_probe_option(parsed: &ParsedArgs) -> Option<&'static str> {
    let default_quality = super::QualityAuditOptions::default();
    let checks: [(&'static str, bool); 44] = [
        ("--canvas-image", !parsed.canvas_images.is_empty()),
        ("--report-html", parsed.report_html_path.is_some()),
        ("--assets", parsed.assets_dir.is_some()),
        ("--content-max-width", parsed.content_max_width.is_some()),
        ("--scroll-x", parsed.scroll_x.is_some()),
        ("--scroll-y", parsed.scroll_y.is_some()),
        ("--frames-dir", parsed.frames_dir.is_some()),
        (
            "--frame-fps",
            parsed.frame_fps != super::measure_helpers::DEFAULT_FRAME_FPS,
        ),
        ("--scenario-dir", parsed.scenario_dir.is_some()),
        ("--sweep-scroll-dir", parsed.sweep_scroll_dir.is_some()),
        ("--baseline", parsed.baseline_path.is_some()),
        ("--approve-baseline", parsed.approve_baseline_path.is_some()),
        ("--diff", parsed.diff_path.is_some()),
        ("--mask", !parsed.baseline_masks.is_empty()),
        ("--max-changed-ratio", parsed.max_changed_ratio != 0.0),
        (
            "--max-click-dispatch-ms",
            parsed.max_click_dispatch_ms.is_some(),
        ),
        (
            "--max-headless-frame-ms",
            parsed.max_headless_frame_ms.is_some(),
        ),
        ("--max-overflows", parsed.max_overflows.is_some()),
        (
            "--max-clipped-text-pixels",
            parsed.max_clipped_text_pixels.is_some(),
        ),
        (
            "quality audit flags",
            parsed.quality_options != default_quality,
        ),
        (
            "--assert-no-overflow",
            !parsed.no_overflow_labels.is_empty(),
        ),
        ("--assert-no-clip", !parsed.no_clip_labels.is_empty()),
        ("--inspect", parsed.inspect_hud),
        ("--list-targets", parsed.list_targets),
        ("--bindings", !parsed.injection_bindings.is_empty()),
        (
            "--assert-window-title",
            parsed.expected_window_title.is_some(),
        ),
        (
            "--translations/--locales",
            !parsed.translation_sources.ame_files.is_empty()
                || !parsed.translation_sources.locales_dirs.is_empty(),
        ),
        ("--assert-centered", !parsed.centering_requests.is_empty()),
        ("--assert-bounds", !parsed.bounds_requests.is_empty()),
        ("--assert-focused", !parsed.focus_requests.is_empty()),
        ("--probe-focus-order", parsed.probe_focus_order),
        (
            "--expect-focus-order",
            !parsed.focus_order_expectations.is_empty(),
        ),
        (
            "--assert-enabled/--assert-visible/--assert-focusable",
            !parsed.target_state_requests.is_empty(),
        ),
        ("--assert-state", !parsed.state_requests.is_empty()),
        (
            "--assert-width-range/--assert-height-range",
            !parsed.size_range_requests.is_empty(),
        ),
        (
            "--assert-aligned-x/--assert-aligned-y",
            !parsed.alignment_requests.is_empty(),
        ),
        ("--assert-no-overlap", !parsed.overlap_requests.is_empty()),
        (
            "--assert-gap-x/--assert-gap-y",
            !parsed.gap_requests.is_empty(),
        ),
        (
            "--assert-visual-aligned-x/--assert-visual-aligned-y",
            !parsed.visual_alignment_requests.is_empty(),
        ),
        (
            "center/visual-center assertions",
            !parsed.ink_centered_labels.is_empty()
                || !parsed.ink_layout_centered_labels.is_empty()
                || !parsed.visual_center_labels.is_empty()
                || !parsed.visual_center_layout_labels.is_empty(),
        ),
        (
            "--track/--assert-stationary/--assert-motion/--assert-settled",
            !parsed.tracked_labels.is_empty()
                || !parsed.stationary_labels.is_empty()
                || !parsed.motion_labels.is_empty()
                || !parsed.settled_labels.is_empty(),
        ),
        ("--find-min-width", parsed.find_min_width.is_some()),
        ("--sweep-width", parsed.width_sweep.is_some()),
        ("--sample-ms", !parsed.sample_times_ms.is_empty()),
    ];
    checks
        .into_iter()
        .find_map(|(flag, enabled)| enabled.then_some(flag))
}

struct ProbeClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    reaped: bool,
}

impl ProbeClient {
    fn spawn(app_bin: &Path) -> Result<Self, String> {
        let mut child = Command::new(app_bin)
            .arg("--ame-headless-probe")
            .env("AME_HEADLESS_PROBE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|err| {
                format!(
                    "failed to launch host app binary `{}`: {err}",
                    app_bin.display()
                )
            })?;
        let Some(stdin) = child.stdin.take() else {
            kill_and_reap(&mut child);
            return Err("host app binary stdin was not piped".to_owned());
        };
        let Some(stdout) = child.stdout.take() else {
            kill_and_reap(&mut child);
            return Err("host app binary stdout was not piped".to_owned());
        };
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            reaped: false,
        })
    }

    fn call(&mut self, request: Value) -> Result<Value, String> {
        writeln!(self.stdin, "{request}").map_err(|err| format!("probe write failed: {err}"))?;
        self.stdin
            .flush()
            .map_err(|err| format!("probe flush failed: {err}"))?;
        let mut line = String::new();
        let limit = u64::try_from(MAX_PROBE_LINE_BYTES).unwrap_or(u64::MAX);
        let read = (&mut self.stdout)
            .take(limit.saturating_add(1))
            .read_line(&mut line)
            .map_err(|err| format!("probe read failed: {err}"))?;
        if read == 0 {
            return Err("host app binary closed probe stdout unexpectedly".to_owned());
        }
        if line.len() > MAX_PROBE_LINE_BYTES {
            return Err(format!(
                "probe response exceeded {MAX_PROBE_LINE_BYTES} bytes"
            ));
        }
        let resp: Value = serde_json::from_str(line.trim())
            .map_err(|err| format!("invalid probe JSON response `{}`: {err}", line.trim()))?;
        if resp["ok"].as_bool() != Some(true) {
            let msg = resp["error"]
                .as_str()
                .unwrap_or("unknown probe error")
                .to_owned();
            return Err(msg);
        }
        Ok(resp["data"].clone())
    }

    fn shutdown(mut self) -> Result<(), String> {
        let _ = self.call(json!({ "op": "quit" }));
        let deadline = Instant::now() + PROBE_SHUTDOWN_TIMEOUT;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    self.reaped = true;
                    return Ok(());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        kill_and_reap(&mut self.child);
        self.reaped = true;
        Ok(())
    }
}

impl Drop for ProbeClient {
    fn drop(&mut self) {
        if !self.reaped {
            kill_and_reap(&mut self.child);
            self.reaped = true;
        }
    }
}

fn text_assertion_passed(texts: &[String], request: &TextRequest) -> bool {
    match request.match_mode {
        TextMatchMode::Exact => texts.iter().any(|text| text == &request.expected),
        TextMatchMode::Contains => texts.iter().any(|text| text.contains(&request.expected)),
    }
}

fn interaction_name(interaction: &MeasureInteraction) -> &'static str {
    match interaction {
        MeasureInteraction::AppMessage(_) => "message",
        MeasureInteraction::Action(_) => "action",
        MeasureInteraction::Click(_) => "click",
        MeasureInteraction::Type { .. } => "type",
        MeasureInteraction::KeyPress { .. } => "key-press",
        MeasureInteraction::Tab { .. } => "tab",
        MeasureInteraction::PointerMove { .. } => "pointer",
        MeasureInteraction::Hover(_) => "hover",
        MeasureInteraction::Scrub { .. } => "scrub",
        MeasureInteraction::Drag { .. } => "drag",
        MeasureInteraction::DragCanvas { .. } => "drag-canvas",
        MeasureInteraction::DragWidget { .. } => "drag-widget",
        MeasureInteraction::ScaleChange { .. } => "change-scale",
        MeasureInteraction::SystemThemeChange { .. } => "system-theme",
        MeasureInteraction::WindowFocusChange { .. } => "window-focused",
        MeasureInteraction::AssertCursor(_) => "assert-cursor",
        MeasureInteraction::AssertImeCursorArea(_) => "assert-ime-cursor-area",
        MeasureInteraction::AssertImeWithinCanvas(_) => "assert-ime-within-canvas",
        MeasureInteraction::AssertEscapeDelivery => "assert-escape-delivery",
        MeasureInteraction::ImePreedit { .. } => "ime-preedit",
        MeasureInteraction::DropFile(_) => "drop-file",
        MeasureInteraction::AssertImeAllowed(_) => "assert-ime-allowed",
        MeasureInteraction::AssertImePurpose(_) => "assert-ime-purpose",
        MeasureInteraction::PinchZoom { .. } => "pinch-zoom",
    }
}

fn modifiers_at_json(schedule: &[(f64, ame_ui::event::KeyModifiers)]) -> Value {
    let mut map = serde_json::Map::new();
    for (at, modifiers) in schedule {
        map.insert(format!("{at}"), json!(modifier_names(*modifiers)));
    }
    Value::Object(map)
}

fn decode_snapshot(path: &Path, label: &str) -> Result<image::RgbaImage, String> {
    let (width, height, raw) = crate::visual::decode_rgba_sized(path)
        .map_err(|error| format!("failed to open {label} snapshot: {error}"))?;
    image::RgbaImage::from_raw(width, height, raw)
        .ok_or_else(|| format!("failed to open {label} snapshot: decoded buffer size mismatch"))
}

const MAX_SCENARIO_BYTES: usize = 16 * 1024 * 1024;

const SUPPORTED_PROBE_SCENARIO_OPS: &[&str] = &[
    "pointer",
    "click",
    "canvas_pointer",
    "drag",
    "scroll",
    "wait",
    "wait_for",
    "advance_ms",
    "snapshot",
    "screenshot",
    "assert_snap_stable",
    "assert_undo_coalesced",
    "assert_undo_label",
    "assert_undo_unchanged",
];

fn load_probe_scenario_steps(path: &Path) -> Result<Vec<Value>, String> {
    let bytes = ame_ui::atomic_file::read_file_bounded(path, MAX_SCENARIO_BYTES)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let raw = String::from_utf8(bytes)
        .map_err(|error| format!("{}: scenario is not valid UTF-8: {error}", path.display()))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("{}: invalid scenario JSON: {error}", path.display()))?;
    let steps: Vec<Value> = match &parsed {
        Value::Array(items) => items.clone(),
        Value::Object(obj) => obj
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "{}: scenario object must contain a `steps` array",
                    path.display()
                )
            })?,
        other => {
            return Err(format!(
                "{}: scenario must be a JSON array or object, got {other}",
                path.display()
            ));
        }
    };
    for (index, step) in steps.iter().enumerate() {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("kind"))
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{}: step {index} is missing `op`", path.display()))?;
        if !SUPPORTED_PROBE_SCENARIO_OPS.contains(&op) {
            return Err(format!(
                "unsupported step '{op}' for --app-bin (step {index} in {})",
                path.display()
            ));
        }
    }
    Ok(steps)
}

fn scenario_string_list(step: &Value, field: &str) -> Result<Option<Vec<String>>, String> {
    match step.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(
                    item.as_str()
                        .ok_or_else(|| format!("`{field}` entries must be strings"))?
                        .to_owned(),
                );
            }
            Ok(Some(out))
        }
        _ => Err(format!("`{field}` must be an array of strings")),
    }
}

fn scenario_undo_snapshot(client: &mut ProbeClient) -> Result<Option<Value>, String> {
    let state = client.call(json!({ "op": "state" }))?;
    Ok(state
        .get("history")
        .filter(|value| value.is_object())
        .cloned())
}

fn scenario_undo_assert(
    client: &mut ProbeClient,
    baseline: &Option<Value>,
    step: &Value,
) -> Result<(), String> {
    let expects_undo = step.get("assert_undo_coalesced").is_some()
        || step.get("assert_undo_label").is_some()
        || step
            .get("assert_undo_unchanged")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    if !expects_undo {
        return Ok(());
    }
    let after = scenario_undo_snapshot(client)?.ok_or_else(|| {
        "unsupported: host does not expose undo history (state.history is missing)".to_owned()
    })?;
    let before = baseline.as_ref().ok_or_else(|| {
        "unsupported: host does not expose undo history (state.history is missing)".to_owned()
    })?;
    let before_undo = before["undo_len"].as_u64().unwrap_or(0) as i64;
    let after_undo = after["undo_len"].as_u64().unwrap_or(0) as i64;
    let delta = after_undo - before_undo;
    if let Some(expected) = step.get("assert_undo_coalesced").and_then(Value::as_u64) {
        if delta != expected as i64 {
            return Err(format!(
                "assert_undo_coalesced failed: undo_len delta {delta} != {expected}"
            ));
        }
    }
    if step
        .get("assert_undo_unchanged")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && delta != 0
    {
        return Err(format!(
            "assert_undo_unchanged failed: undo_len delta {delta} != 0"
        ));
    }
    if let Some(prefix) = step.get("assert_undo_label").and_then(Value::as_str) {
        let label = after["last_undo_label"].as_str().unwrap_or("");
        if !label.starts_with(prefix) {
            return Err(format!(
                "assert_undo_label failed: `{label}` does not start with `{prefix}`"
            ));
        }
    }
    Ok(())
}

fn scenario_assert_no_jump(trace: &Value, max_px: f64) -> Result<(), String> {
    if !max_px.is_finite() || max_px < 0.0 {
        return Err("drag `assert_no_jump` must be a finite non-negative number".into());
    }
    let observed = trace["max_target_step_delta_px"]
        .as_f64()
        .or_else(|| trace["max_step_delta_px"].as_f64())
        .ok_or("probe drag response is missing step delta metadata")?;
    if observed > max_px {
        return Err(format!(
            "drag assert_no_jump failed: max step delta {observed:.3} > {max_px:.3}"
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_host_app_probe(app_bin: PathBuf, arguments: Vec<String>) -> Result<(), String> {
    let parsed = parse_arguments(arguments)?;
    if let Some(flag) = unsupported_probe_option(&parsed) {
        return Err(format!(
            "host app probe does not support `{flag}`; it would otherwise pass without being evaluated"
        ));
    }
    if parsed.viewports.len() > 1 || parsed.scales.len() > 1 {
        return Err("host app probe accepts only one viewport and one scale".into());
    }
    if !matches!(parsed.output_format, "json" | "quiet") {
        return Err("host app probe supports --output json or quiet only".into());
    }
    let viewport = parsed
        .viewports
        .first()
        .copied()
        .unwrap_or(ame_ui::app::Viewport {
            width: parsed.width,
            height: parsed.height,
        });
    let scale_factor = parsed.scales.first().copied().unwrap_or(1.0);

    let mut client = ProbeClient::spawn(&app_bin)?;
    let init_state = client.call(json!({
        "op": "init",
        "width": viewport.width,
        "height": viewport.height,
        "scale_factor": scale_factor,
    }))?;

    let needs_visual_diff = parsed.assert_visual_changed
        || parsed.min_changed_ratio.is_some()
        || !parsed.region_color_requests.is_empty()
        || !parsed.region_diff_requests.is_empty()
        || !parsed.region_diff_during_requests.is_empty()
        || parsed.snap_stable_frames.is_some()
        || parsed.scenario_path.is_some();
    let temp_dir_guard = if needs_visual_diff {
        Some(crate::io_guard::create_private_temp_dir(
            "amec-host-probe-",
        )?)
    } else {
        None
    };
    let temp_dir: Option<PathBuf> = temp_dir_guard
        .as_ref()
        .and_then(|guard| guard.path().map(Path::to_path_buf));

    let before_png_path = temp_dir.as_ref().map(|d| d.join("before.png"));
    if let Some(before_path) = &before_png_path {
        client.call(json!({
            "op": "snapshot",
            "path": before_path.to_string_lossy(),
            "full_page": parsed.full_page,
        }))?;
    }

    let mut click_timings = Vec::new();
    let mut pointer_timings = Vec::new();
    let mut drag_timings = Vec::new();
    let mut scroll_timings = Vec::new();
    let mut during_snapshots: Vec<(usize, f64, PathBuf)> = Vec::new();

    let during_fractions: Vec<f64> = if parsed.region_diff_during_requests.is_empty() {
        Vec::new()
    } else {
        vec![0.25, 0.5, 0.75]
    };
    let next_drag_snapshot_schedule =
        |drag_index: usize,
         temp_dir: Option<&PathBuf>,
         full_page: bool|
         -> Result<(Option<Value>, Vec<(usize, f64, PathBuf)>), String> {
            if during_fractions.is_empty() {
                return Ok((None, Vec::new()));
            }
            let dir =
                temp_dir.ok_or("--assert-region-diff-during requires a temporary directory")?;
            let mut map = serde_json::Map::new();
            let mut paths = Vec::new();
            for (index, fraction) in during_fractions.iter().enumerate() {
                let path = dir.join(format!("during-{drag_index}-{index}.png"));
                map.insert(fraction.to_string(), json!(path.to_string_lossy()));
                paths.push((drag_index, *fraction, path));
            }
            let _ = full_page;
            Ok((Some(Value::Object(map)), paths))
        };

    let mut scenario_steps: Vec<Value> = Vec::new();
    if let Some(scenario_path) = &parsed.scenario_path {
        if !parsed.interactions.is_empty() {
            return Err("--scenario cannot be combined with --click/--drag/--pointer".into());
        }
        scenario_steps = load_probe_scenario_steps(scenario_path)?;
    }
    if !scenario_steps.is_empty() {
        let dir = temp_dir
            .as_deref()
            .ok_or("--scenario requires a temporary snapshot directory")?;
        run_probe_scenario(
            &mut client,
            &scenario_steps,
            dir,
            viewport,
            parsed.full_page,
            parsed.pixel_threshold,
            &mut drag_timings,
            &mut during_snapshots,
        )?;
    }

    let mut drag_index = 0usize;
    for interaction in &parsed.interactions {
        match interaction {
            MeasureInteraction::Click(target) => {
                let data = if let Some((x_raw, y_raw)) = target.split_once(',')
                    && let (Ok(x), Ok(y)) =
                        (x_raw.trim().parse::<f64>(), y_raw.trim().parse::<f64>())
                {
                    client.call(json!({ "op": "click", "x": x, "y": y }))?
                } else {
                    client.call(json!({ "op": "click_label", "label": target }))?
                };
                click_timings.push(data);
            }
            MeasureInteraction::PointerMove { x, y } => {
                let data = client.call(json!({ "op": "move_pointer", "x": x, "y": y }))?;
                pointer_timings.push(data);
            }
            MeasureInteraction::Drag {
                start_x,
                start_y,
                end_x,
                end_y,
                steps,
                modifiers,
                modifiers_at,
            } => {
                let (snapshot_at, paths) =
                    next_drag_snapshot_schedule(drag_index, temp_dir.as_ref(), parsed.full_page)?;
                during_snapshots.extend(paths);
                drag_index += 1;
                let data = client.call(json!({
                    "op": "drag",
                    "x1": start_x,
                    "y1": start_y,
                    "x2": end_x,
                    "y2": end_y,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
                    "snapshot_at": snapshot_at,
                    "full_page": parsed.full_page,
                }))?;
                drag_timings.push(data);
            }
            MeasureInteraction::DragCanvas {
                canvas_id,
                dx,
                dy,
                steps,
                modifiers,
                modifiers_at,
            } => {
                let (snapshot_at, paths) =
                    next_drag_snapshot_schedule(drag_index, temp_dir.as_ref(), parsed.full_page)?;
                during_snapshots.extend(paths);
                drag_index += 1;
                let data = client.call(json!({
                    "op": "drag_canvas",
                    "canvas_id": canvas_id,
                    "dx": dx,
                    "dy": dy,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
                    "snapshot_at": snapshot_at,
                    "full_page": parsed.full_page,
                }))?;
                drag_timings.push(data);
            }
            MeasureInteraction::DragWidget {
                label,
                dx,
                dy,
                steps,
                modifiers,
                modifiers_at,
            } => {
                let (snapshot_at, paths) =
                    next_drag_snapshot_schedule(drag_index, temp_dir.as_ref(), parsed.full_page)?;
                during_snapshots.extend(paths);
                drag_index += 1;
                let data = client.call(json!({
                    "op": "drag_widget",
                    "label": label,
                    "dx": dx,
                    "dy": dy,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
                    "snapshot_at": snapshot_at,
                    "full_page": parsed.full_page,
                }))?;
                drag_timings.push(data);
            }
            other => {
                return Err(format!(
                    "host app probe does not support interaction `{}`",
                    interaction_name(other)
                ));
            }
        }
    }

    for [x, y, dx, dy] in &parsed.scrolls {
        let data = client.call(json!({
            "op": "scroll",
            "x": x,
            "y": y,
            "dx": dx,
            "dy": dy,
        }))?;
        scroll_timings.push(data);
    }

    let bench_frames = if parsed.frame_count > 0 {
        Some(client.call(json!({
            "op": "bench_frames",
            "frames": parsed.frame_count,
        }))?)
    } else {
        None
    };

    let final_snapshot_path = if let Some(path) = &parsed.snapshot_path {
        Some(path.clone())
    } else {
        temp_dir.as_ref().map(|d| d.join("after.png"))
    };
    let final_snapshot_info = if let Some(path) = &final_snapshot_path {
        Some(client.call(json!({
            "op": "snapshot",
            "path": path.to_string_lossy(),
            "full_page": parsed.full_page,
        }))?)
    } else {
        None
    };

    let mut snap_stability_frames: Vec<PathBuf> = Vec::new();
    let mut snap_stability_targets: Vec<Option<[f64; 2]>> = Vec::new();
    if let Some(frames) = parsed.snap_stable_frames {
        let dir = temp_dir
            .as_ref()
            .ok_or("--assert-snap-stable requires a temporary snapshot directory")?;
        for frame in 0..frames {
            if frame > 0 {
                client.call(json!({ "op": "advance_ms", "ms": 16 }))?;
            }
            let path = dir.join(format!("stable-{frame}.png"));
            client.call(json!({
                "op": "snapshot",
                "path": path.to_string_lossy(),
                "full_page": parsed.full_page,
            }))?;
            let state = client.call(json!({ "op": "state" }))?;
            let target = state["target_position"].as_array().and_then(|arr| {
                let x = arr.first()?.as_f64()?;
                let y = arr.get(1)?.as_f64()?;
                Some([x, y])
            });
            snap_stability_targets.push(target);
            snap_stability_frames.push(path);
        }
    }

    let final_state = client.call(json!({ "op": "state" }))?;
    client.shutdown()?;

    let mut visual_changed_ratio = None;
    let mut visual_changed_failed = false;
    let mut region_color_results = Vec::new();
    let mut region_color_failed = false;
    let mut region_diff_results = Vec::new();
    let mut region_diff_failed = false;
    let mut region_diff_during_results = Vec::new();
    let mut region_diff_during_failed = false;
    if let (Some(before_path), Some(after_path)) = (&before_png_path, &final_snapshot_path) {
        let before = decode_snapshot(before_path, "initial")?;
        let after = decode_snapshot(after_path, "final")?;
        let diff = ame_ui::testing::compare_snapshots(&before, &after, parsed.pixel_threshold)?;
        visual_changed_ratio = Some(diff.changed_ratio);
        if parsed.assert_visual_changed && diff.changed_ratio <= 0.0 {
            visual_changed_failed = true;
        }
        if let Some(min_ratio) = parsed.min_changed_ratio
            && diff.changed_ratio < min_ratio
        {
            visual_changed_failed = true;
        }
        if !parsed.region_color_requests.is_empty() {
            let (results, passed) = super::assertions::region_color_assertions(
                &after,
                scale_factor,
                &parsed.region_color_requests,
            );
            region_color_results = results;
            region_color_failed = !passed;
        }
        if !parsed.region_diff_requests.is_empty() {
            let (results, passed) = super::assertions::region_diff_assertions(
                &before,
                &after,
                scale_factor,
                &parsed.region_diff_requests,
                parsed.pixel_threshold,
            )?;
            region_diff_results = results;
            region_diff_failed = !passed;
        }
        if !parsed.region_diff_during_requests.is_empty() {
            if during_snapshots.is_empty() {
                return Err(
                    "--assert-region-diff-during requires at least one drag interaction".into(),
                );
            }
            for request in &parsed.region_diff_during_requests {
                let mut matched: Option<(usize, f64, f64)> = None;
                for (index, (drag_idx, fraction, path)) in during_snapshots.iter().enumerate() {
                    let during = decode_snapshot(path, "drag-during")?;
                    let single = [super::RegionDiffRequest {
                        rect: request.rect,
                        min_ratio: request.min_ratio,
                    }];
                    let (results, passed) = super::assertions::region_diff_assertions(
                        &before,
                        &during,
                        scale_factor,
                        &single,
                        parsed.pixel_threshold,
                    )?;
                    let ratio = results[0]["changed_ratio"].as_f64().unwrap_or(0.0);
                    if passed {
                        matched = Some((index, *fraction, ratio));
                        let _ = drag_idx;
                        break;
                    }
                }
                let passed = matched.is_some();
                region_diff_during_failed |= !passed;
                region_diff_during_results.push(json!({
                    "rect": request.rect,
                    "min_ratio": request.min_ratio,
                    "matched_frame": matched.map(|(index, _, _)| index),
                    "matched_step": matched.map(|(_, fraction, _)| fraction),
                    "matched_ratio": matched.map(|(_, _, ratio)| ratio),
                    "checked_frames": during_snapshots.len(),
                    "passed": passed,
                }));
            }
        }
    }
    if !parsed.region_diff_during_requests.is_empty()
        && !region_diff_during_failed
        && region_diff_during_results.is_empty()
    {
        return Err(
            "--assert-region-diff-during requires before/after snapshots and a drag".into(),
        );
    }

    let mut no_jump = None;
    let mut no_jump_failed = false;
    if let Some(max_px) = parsed.no_jump_max_px {
        let (report, failed) = evaluate_no_jump(&drag_timings, max_px)?;
        no_jump_failed = failed;
        no_jump = Some(report);
    }

    let mut snap_stability = None;
    let mut snap_stability_failed = false;
    if let Some(frames) = parsed.snap_stable_frames {
        let mut previous: Option<image::RgbaImage> = None;
        let mut frame_diffs = Vec::new();
        let mut max_changed_ratio = 0.0f64;
        let mut all_stable = true;
        for (index, path) in snap_stability_frames.iter().enumerate() {
            let image = decode_snapshot(path, "stability")?;
            if let Some(prev) = &previous {
                let diff =
                    ame_ui::testing::compare_snapshots(prev, &image, parsed.pixel_threshold)?;
                max_changed_ratio = max_changed_ratio.max(diff.changed_ratio);
                if diff.changed_pixels > 0 {
                    all_stable = false;
                }
                frame_diffs.push(json!({
                    "frame": index,
                    "changed_pixels": diff.changed_pixels,
                    "changed_ratio": diff.changed_ratio,
                }));
            }
            previous = Some(image);
        }
        let target_positions: Vec<Option<[f64; 2]>> = snap_stability_targets.clone();
        let reported_targets: Vec<Option<[f64; 2]>> = target_positions
            .iter()
            .copied()
            .filter(|target| target.is_some())
            .collect();
        let target_stable = if reported_targets.is_empty() {
            None
        } else {
            let first = reported_targets[0];
            Some(reported_targets.iter().all(|target| *target == first))
        };
        if target_stable == Some(false) {
            all_stable = false;
        }
        snap_stability_failed = !all_stable;
        snap_stability = Some(json!({
            "frames": frames,
            "max_changed_ratio": max_changed_ratio,
            "frame_diffs": frame_diffs,
            "target_positions": target_positions,
            "target_stable": target_stable,
            "passed": all_stable,
        }));
    }

    let mut undo_assertions = Vec::new();
    let mut undo_failed = false;
    if parsed.undo_coalesced_steps.is_some()
        || parsed.undo_label_prefix.is_some()
        || parsed.undo_unchanged
    {
        let before_history = init_state.get("history").filter(|value| value.is_object());
        let after_history = final_state.get("history").filter(|value| value.is_object());
        let (Some(before_history), Some(after_history)) = (before_history, after_history) else {
            return Err(
                "unsupported: host does not expose undo history (state.history is missing)".into(),
            );
        };
        let before_undo = before_history["undo_len"].as_u64().unwrap_or(0) as i64;
        let after_undo = after_history["undo_len"].as_u64().unwrap_or(0) as i64;
        let delta = after_undo - before_undo;
        if let Some(expected) = parsed.undo_coalesced_steps {
            let passed = delta == expected as i64;
            undo_failed |= !passed;
            undo_assertions.push(json!({
                "kind": "undo_coalesced",
                "expected": expected,
                "before_undo_len": before_undo,
                "after_undo_len": after_undo,
                "delta": delta,
                "passed": passed,
            }));
        }
        if parsed.undo_unchanged {
            let passed = delta == 0;
            undo_failed |= !passed;
            undo_assertions.push(json!({
                "kind": "undo_unchanged",
                "before_undo_len": before_undo,
                "after_undo_len": after_undo,
                "delta": delta,
                "passed": passed,
            }));
        }
        if let Some(prefix) = &parsed.undo_label_prefix {
            let label = after_history["last_undo_label"].as_str().unwrap_or("");
            let passed = label.starts_with(prefix.as_str());
            undo_failed |= !passed;
            undo_assertions.push(json!({
                "kind": "undo_label",
                "expected_prefix": prefix,
                "last_undo_label": label,
                "passed": passed,
            }));
        }
    }

    let mut text_failed = false;
    let texts: Vec<String> = final_state["texts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mut text_assertions = Vec::new();
    for req in &parsed.text_requests {
        let passed = text_assertion_passed(&texts, req);
        if !passed {
            text_failed = true;
        }
        text_assertions.push(json!({
            "expected": req.expected,
            "match_mode": match req.match_mode {
                TextMatchMode::Exact => "exact",
                TextMatchMode::Contains => "contains",
            },
            "passed": passed,
        }));
    }

    let report = json!({
        "mode": "host_app_probe",
        "app_bin": app_bin,
        "viewport": [viewport.width, viewport.height],
        "scale_factor": scale_factor,
        "initial_state": init_state,
        "final_state": final_state,
        "click_timings": click_timings,
        "pointer_timings": pointer_timings,
        "drag_timings": drag_timings,
        "scroll_timings": scroll_timings,
        "bench_frames": bench_frames,
        "snapshot": final_snapshot_info,
        "visual_changed_ratio": visual_changed_ratio,
        "visual_changed_failed": visual_changed_failed,
        "region_color_assertions": region_color_results,
        "region_diff_assertions": region_diff_results,
        "region_diff_during_assertions": region_diff_during_results,
        "no_jump": no_jump,
        "snap_stability": snap_stability,
        "undo_assertions": undo_assertions,
        "text_assertions": text_assertions,
    });

    if parsed.output_format == "json" {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
        );
    }

    if visual_changed_failed {
        return Err(format!(
            "visual-changed assertion failed (changed_ratio={:?}, min_required={:?})",
            visual_changed_ratio, parsed.min_changed_ratio
        ));
    }
    if region_color_failed {
        return Err("region color assertion failed in host app probe".to_owned());
    }
    if region_diff_failed {
        return Err("region diff assertion failed in host app probe".to_owned());
    }
    if region_diff_during_failed {
        return Err("region diff during-gesture assertion failed in host app probe".to_owned());
    }
    if undo_failed {
        return Err("undo assertion failed in host app probe".to_owned());
    }
    if no_jump_failed {
        return Err(format!(
            "--assert-no-jump failed (max_step_delta_px exceeded {})",
            parsed.no_jump_max_px.unwrap_or_default()
        ));
    }
    if snap_stability_failed {
        return Err("--assert-snap-stable failed: frames were not stable".to_owned());
    }
    if text_failed {
        return Err("one or more text assertions failed in host app probe".to_owned());
    }

    Ok(())
}

#[cfg(all(test, unix))]
#[path = "host_app_probe_tests.rs"]
mod tests;

#[path = "host_app_probe_scenario.rs"]
mod host_app_probe_scenario;
use host_app_probe_scenario::*;
