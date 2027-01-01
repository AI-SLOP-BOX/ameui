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
