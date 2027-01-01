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
    let checks: [(&'static str, bool); 45] = [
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
        ("--scenario", parsed.scenario_path.is_some()),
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
        || parsed.snap_stable_frames.is_some();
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
                let data = client.call(json!({
                    "op": "drag",
                    "x1": start_x,
                    "y1": start_y,
                    "x2": end_x,
                    "y2": end_y,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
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
                let data = client.call(json!({
                    "op": "drag_canvas",
                    "canvas_id": canvas_id,
                    "dx": dx,
                    "dy": dy,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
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
                let data = client.call(json!({
                    "op": "drag_widget",
                    "label": label,
                    "dx": dx,
                    "dy": dy,
                    "steps": steps.unwrap_or(parsed.drag_steps),
                    "modifiers": modifier_names(*modifiers),
                    "modifiers_at": modifiers_at_json(modifiers_at),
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
    }

    let mut no_jump = None;
    let mut no_jump_failed = false;
    if let Some(max_px) = parsed.no_jump_max_px {
        let mut observed = 0.0f64;
        let mut checked = 0usize;
        for entry in &drag_timings {
            if let Some(step_max) = entry["max_step_delta_px"].as_f64() {
                observed = observed.max(step_max);
                checked += 1;
            }
        }
        if checked == 0 {
            return Err(
                "--assert-no-jump requires at least one drag interaction with step metadata".into(),
            );
        }
        no_jump_failed = observed > max_px;
        no_jump = Some(json!({
            "max_px": max_px,
            "max_step_delta_px": observed,
            "checked_drags": checked,
            "passed": !no_jump_failed,
        }));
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
        snap_stability_failed = !all_stable;
        snap_stability = Some(json!({
            "frames": frames,
            "max_changed_ratio": max_changed_ratio,
            "frame_diffs": frame_diffs,
            "passed": all_stable,
        }));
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
        "no_jump": no_jump,
        "snap_stability": snap_stability,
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
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    static PROBE_TEMP_LOCK: Mutex<()> = Mutex::new(());

    fn write_probe_script(name: &str, body: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "amec-host-probe-test-{name}-{}.sh",
            std::process::id()
        ));
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    fn process_alive(pid: u32) -> bool {
        Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[test]
    fn returns_parsed_probe_response() {
        let script = write_probe_script(
            "ok",
            "read line\necho '{\"ok\":true,\"data\":{\"value\":7}}'",
        );
        let mut client = ProbeClient::spawn(&script).unwrap();
        let data = client.call(json!({ "op": "state" })).unwrap();
        assert_eq!(data["value"], 7);
        assert!(client.shutdown().is_ok());
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn rejects_oversized_probe_response() {
        let script = write_probe_script(
            "oversized",
            &format!("read line\nhead -c {} /dev/zero", MAX_PROBE_LINE_BYTES + 16),
        );
        let mut client = ProbeClient::spawn(&script).unwrap();
        let err = client.call(json!({ "op": "state" })).unwrap_err();
        assert!(err.contains("exceeded"), "unexpected error: {err}");
        assert!(client.shutdown().is_ok());
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn shutdown_kills_hanging_child() {
        let script = write_probe_script("hang", "read line\nexec sleep 30 1>/dev/null");
        let client = ProbeClient::spawn(&script).unwrap();
        let pid = client.child.id();
        let started = Instant::now();
        client.shutdown().unwrap();
        assert!(
            started.elapsed() < PROBE_SHUTDOWN_TIMEOUT + Duration::from_secs(2),
            "shutdown took {:?}",
            started.elapsed()
        );
        assert!(!process_alive(pid), "child {pid} survived shutdown");
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn drop_kills_child_without_shutdown() {
        let script = write_probe_script("drop", "exec sleep 30");
        let client = ProbeClient::spawn(&script).unwrap();
        let pid = client.child.id();
        drop(client);
        assert!(!process_alive(pid), "child {pid} survived drop");
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn text_assertions_honor_exact_atomically() {
        let texts = vec!["Hello world".to_owned(), "Other".to_owned()];
        let exact = TextRequest {
            expected: "Hello".to_owned(),
            match_mode: TextMatchMode::Exact,
        };
        let exact_full = TextRequest {
            expected: "Hello world".to_owned(),
            match_mode: TextMatchMode::Exact,
        };
        let contains = TextRequest {
            expected: "Hello".to_owned(),
            match_mode: TextMatchMode::Contains,
        };
        assert!(!text_assertion_passed(&texts, &exact));
        assert!(text_assertion_passed(&texts, &exact_full));
        assert!(text_assertion_passed(&texts, &contains));
    }

    #[test]
    fn rejects_unsupported_interaction() {
        let script = write_probe_script(
            "unsupported",
            "while read line; do echo '{\"ok\":true,\"data\":{}}'; done",
        );
        let err =
            run_host_app_probe(script.clone(), vec!["--tab".into(), "next".into()]).unwrap_err();
        assert!(err.contains("does not support"), "unexpected error: {err}");
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn rejects_assertions_the_probe_does_not_evaluate() {
        let script = write_probe_script(
            "unused",
            "while read line; do echo '{\"ok\":true,\"data\":{}}'; done",
        );
        for args in [
            vec!["--assert-bounds".to_owned(), "Save=0,0,10,10".to_owned()],
            vec!["--assert-state".to_owned(), "count=1".to_owned()],
            vec!["--assert-focused".to_owned(), "Save".to_owned()],
            vec!["--assert-centered".to_owned(), "Save".to_owned()],
            vec!["--assert-a11y-complete".to_owned()],
            vec!["--find-min-width".to_owned(), "100:400:50:10".to_owned()],
            vec![
                "--click".to_owned(),
                "10,10".to_owned(),
                "--sample-ms".to_owned(),
                "100".to_owned(),
            ],
        ] {
            let err = run_host_app_probe(script.clone(), args.clone()).unwrap_err();
            assert!(
                err.contains("does not support"),
                "{args:?}: unexpected error: {err}"
            );
        }
        let _ = std::fs::remove_file(script);
    }

    #[cfg(unix)]
    #[test]
    fn removes_probe_temp_dir_when_a_probe_call_fails() {
        let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let probe_dirs = || {
            std::fs::read_dir(std::env::temp_dir())
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("amec-host-probe-")
                        && entry.file_type().is_ok_and(|kind| kind.is_dir())
                })
                .count()
        };
        let before = probe_dirs();
        let script = write_probe_script(
            "snapshot_fail",
            "while read line; do case \"$line\" in *snapshot*) echo '{\"ok\":false,\"error\":\"boom\"}';; *) echo '{\"ok\":true,\"data\":{}}';; esac; done",
        );
        let err =
            run_host_app_probe(script.clone(), vec!["--assert-visual-changed".into()]).unwrap_err();
        assert!(err.contains("boom"), "unexpected error: {err}");
        assert_eq!(before, probe_dirs(), "probe temp directory leaked");
        let _ = std::fs::remove_file(script);
    }

    #[test]
    fn drag_modifiers_are_sent_and_no_jump_is_evaluated() {
        let log = std::env::temp_dir().join(format!(
            "amec-host-probe-drag-modifiers-{}.log",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&log);
        let body = format!(
            r#"while read line; do
  printf '%s\n' "$line" >> '{log}'
  case "$line" in
    *'"op":"drag_canvas"'*) echo '{{"ok":true,"data":{{"steps":4,"per_step_delta_px":[2.5,2.5,2.5,2.5],"max_step_delta_px":2.5}}}}' ;;
    *) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
            log = log.display()
        );
        let script = write_probe_script("drag_modifiers", &body);
        let args = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@4".to_owned(),
            "--drag-modifiers".to_owned(),
            "shift".to_owned(),
            "--drag-modifiers-at".to_owned(),
            "0.5=".to_owned(),
            "--assert-no-jump".to_owned(),
            "5".to_owned(),
        ];
        run_host_app_probe(script.clone(), args).expect("probe should pass");
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(
            recorded.contains("\"modifiers\":[\"shift\"]"),
            "drag request missing modifiers: {recorded}"
        );
        assert!(
            recorded.contains("\"modifiers_at\":{\"0.5\":[]}"),
            "drag request missing modifiers_at: {recorded}"
        );
        let failing_args = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@4".to_owned(),
            "--assert-no-jump".to_owned(),
            "1".to_owned(),
        ];
        let err = run_host_app_probe(script.clone(), failing_args).unwrap_err();
        assert!(err.contains("--assert-no-jump failed"), "unexpected: {err}");
        let _ = std::fs::remove_file(script);
        let _ = std::fs::remove_file(log);
    }

    fn write_snapshot_region_script(
        name: &str,
        before: &Path,
        after: &Path,
        alternate: bool,
    ) -> PathBuf {
        let dir = before.parent().unwrap();
        let count = dir.join(format!("snapshot-count-{name}"));
        let _ = std::fs::remove_file(&count);
        let tail = if alternate {
            format!(
                "      if [ \"$n\" -eq 1 ]; then cp '{}' \"$path\"; elif [ \"$n\" -eq 2 ]; then cp '{}' \"$path\"; elif [ $((n % 2)) -eq 0 ]; then cp '{}' \"$path\"; else cp '{}' \"$path\"; fi",
                before.display(),
                after.display(),
                before.display(),
                after.display()
            )
        } else {
            format!(
                "      if [ \"$n\" -eq 1 ]; then cp '{}' \"$path\"; else cp '{}' \"$path\"; fi",
                before.display(),
                after.display()
            )
        };
        let body = format!(
            r#"while read line; do
  case "$line" in
    *'"op":"snapshot"'*)
      path=$(printf '%s' "$line" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
      n=$(cat '{count}' 2>/dev/null || echo 0)
      n=$((n + 1))
      printf '%s' "$n" > '{count}'
{tail}
      echo '{{"ok":true,"data":{{}}}}'
      ;;
    *) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
            count = count.display(),
            tail = tail,
        );
        write_probe_script(name, &body)
    }

    fn write_test_snapshots() -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("amec-region-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let before_path = dir.join("fixture-before.png");
        let after_path = dir.join("fixture-after.png");
        let before = image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
        let mut after = before.clone();
        for y in 10..30 {
            for x in 10..30 {
                after.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        ame_ui::testing::save_snapshot_png(&before, &before_path).unwrap();
        ame_ui::testing::save_snapshot_png(&after, &after_path).unwrap();
        (dir, before_path, after_path)
    }

    #[test]
    fn region_color_and_region_diff_are_evaluated() {
        let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, before_path, after_path) = write_test_snapshots();
        let script = write_snapshot_region_script("region_ok", &before_path, &after_path, false);
        let args = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@2".to_owned(),
            "--assert-region-diff".to_owned(),
            "10,10,20,20=0.9".to_owned(),
            "--assert-region-color".to_owned(),
            "10,10,20,20=#ff0000,2,0.9".to_owned(),
        ];
        run_host_app_probe(script.clone(), args).expect("region assertions should pass");
        let _ = std::fs::remove_file(&dir.join(format!("snapshot-count-region_ok")));
        let bad_diff = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@2".to_owned(),
            "--assert-region-diff".to_owned(),
            "40,40,10,10=0.5".to_owned(),
        ];
        let err = run_host_app_probe(script.clone(), bad_diff).unwrap_err();
        assert!(
            err.contains("region diff assertion failed"),
            "unexpected: {err}"
        );
        let _ = std::fs::remove_file(&dir.join("snapshot-count-region_ok"));
        let bad_color = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@2".to_owned(),
            "--assert-region-color".to_owned(),
            "10,10,20,20=#00ff00,2,0.9".to_owned(),
        ];
        let err = run_host_app_probe(script.clone(), bad_color).unwrap_err();
        assert!(
            err.contains("region color assertion failed"),
            "unexpected: {err}"
        );
        let _ = std::fs::remove_file(script);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn snap_stability_requires_identical_frames() {
        let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, before_path, after_path) = write_test_snapshots();
        let script = write_snapshot_region_script("stable", &before_path, &after_path, false);
        let args = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@2".to_owned(),
            "--assert-snap-stable".to_owned(),
            "3".to_owned(),
        ];
        run_host_app_probe(script.clone(), args).expect("stable frames should pass");
        let _ = std::fs::remove_file(dir.join("snapshot-count-stable"));
        let wobble_script = write_snapshot_region_script("wobble", &before_path, &after_path, true);
        let wobble_args = vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@2".to_owned(),
            "--assert-snap-stable".to_owned(),
            "4".to_owned(),
        ];
        let err = run_host_app_probe(wobble_script.clone(), wobble_args).unwrap_err();
        assert!(
            err.contains("--assert-snap-stable failed"),
            "unexpected: {err}"
        );
        let _ = std::fs::remove_file(script);
        let _ = std::fs::remove_file(wobble_script);
        let _ = std::fs::remove_dir_all(dir);
    }
}
