use super::*;

#[test]
fn measure_command_samples_animated_geometry_after_an_action() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-animation-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ANIMATED_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--viewport",
            "800x360",
            "--click",
            "Reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let reports = output["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(output["clicks"][0]["label"], "Reveal");
    assert!(
        output["clicks"][0]["dispatch_and_rebuild_ms"]
            .as_f64()
            .unwrap()
            >= 0.0
    );
    for viewport_report in reports {
        let samples = viewport_report["animation_samples"].as_array().unwrap();
        let panel_x = samples
            .iter()
            .map(|sample| {
                sample["frame"]["report"]["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|node| node["label"].as_str() == Some("Panel"))
                    .unwrap()["geometry"]["bounds"][0]
                    .as_f64()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(panel_x.len(), 3);
        assert!(panel_x[0] < panel_x[1], "{panel_x:?}");
        assert!(panel_x[1] > panel_x[0] && panel_x[1] < panel_x[2]);
        assert!((panel_x[2] - panel_x[0] - 240.0).abs() < 1.0, "{panel_x:?}");
        assert_eq!(
            samples
                .iter()
                .map(|sample| sample["time_ms"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, 120, 240]
        );
    }
}

#[test]
fn measure_command_checks_panel_collisions_at_each_animation_sample() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-overlap-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OVERLAP_ANIMATION).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--action",
            "reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "240",
            "--assert-no-overlap",
            "Base::Panel",
            "--output",
            "summary",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        !output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stdout.is_empty(),
        "measure emitted no report: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], false);
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0]["sample_ms"], 0);
    assert_eq!(
        samples[0]["overlap_assertions"][0]["passed"], true,
        "{}",
        report
    );
    assert_eq!(samples[1]["sample_ms"], 240);
    assert_eq!(samples[1]["overlap_assertions"][0]["overlaps"], true);
    assert_eq!(samples[1]["overlap_assertions"][0]["passed"], false);
}

#[test]
fn overlap_assertion_detects_scale_transforms_that_cross_layout_slots() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-overlap-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, SCALE_OVERLAP).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "enlarge",
            "--sample-ms",
            "0",
            "--sample-ms",
            "200",
            "--assert-no-overlap",
            "Base::Panel",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        !output.status.success(),
        "expected scaled buttons to overlap; stderr={} stdout={}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stdout.is_empty(),
        "measure emitted no report: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples[0]["overlap_assertions"][0]["passed"], true);
    let overlap = &samples[1]["overlap_assertions"][0];
    assert_eq!(overlap["overlaps"], true);
    assert_eq!(
        overlap["coordinate_space"],
        "logical_pixels_after_presentation_transform"
    );
}

#[test]
fn measure_command_checks_design_spacing_at_each_animation_sample() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-gap-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OVERLAP_ANIMATION).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--action",
            "reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "240",
            "--assert-gap-x",
            "Base::Panel=277",
            "--gap-tolerance",
            "0.5",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();

    assert!(
        !output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], false);
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0]["gap_assertions"][0]["actual_gap"], 277.0);
    assert_eq!(samples[0]["gap_assertions"][0]["passed"], true);
    assert_eq!(samples[1]["gap_assertions"][0]["actual_gap"], -13.0);
    assert_eq!(samples[1]["gap_assertions"][0]["passed"], false);
}

#[test]
fn measure_summary_tracks_node_bounds_and_motion_without_opening_a_window() {
    let path = std::env::temp_dir().join(format!("ameui-measure-track-{}.ame", std::process::id()));
    std::fs::write(&path, ANIMATED_OFFSET).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "move_item",
            "--sample-ms",
            "50",
            "--sample-ms",
            "100",
            "--track",
            "Offset",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output["tracked_labels"], serde_json::json!(["Offset"]));
    let samples = output["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    let first = &samples[0]["tracked_nodes"][0];
    let second = &samples[1]["tracked_nodes"][0];
    assert_eq!(first["label"], "Offset");
    assert!(first["bounds"][0].as_f64().unwrap() < second["bounds"][0].as_f64().unwrap());
    assert!(second["delta_from_previous_sample"][0].as_f64().unwrap() > 0.0);
}

#[test]
fn animated_offset_moves_view_hit_geometry_without_moving_flow_anchor() {
    let mut harness = UiTestHarness::new(
        compile("animated_offset.ame", ANIMATED_OFFSET).unwrap(),
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let bounds = |harness: &mut UiTestHarness<_>, label: &str| {
        harness
            .measurement_report()
            .unwrap()
            .nodes
            .into_iter()
            .find(|node| node.label.as_deref() == Some(label))
            .and_then(|node| node.geometry)
            .unwrap()
            .bounds
    };
    let initial = bounds(&mut harness, "Shifted");
    let anchor_before = bounds(&mut harness, "Flow anchor");
    let button = harness.find_button("Move").unwrap();
    assert!(harness.click_button(button).unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let middle = bounds(&mut harness, "Shifted");
    let anchor_middle = bounds(&mut harness, "Flow anchor");
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let final_bounds = bounds(&mut harness, "Shifted");
    let anchor_after = bounds(&mut harness, "Flow anchor");

    assert!(
        (middle[0] - initial[0] - 50.0).abs() < 1.0,
        "{initial:?} -> {middle:?}"
    );
    assert!(
        (final_bounds[0] - initial[0] - 100.0).abs() < 1.0,
        "{initial:?} -> {final_bounds:?}"
    );
    assert_eq!(anchor_before[1], anchor_middle[1]);
    assert_eq!(anchor_before[1], anchor_after[1]);
}

#[test]
fn ame_hover_actions_drive_stateful_motion_and_headless_measurement() {
    use ame_ui::{
        event::AmeEvent,
        lang::Value,
        view::{ViewKind, ViewNode},
    };
    use std::{cell::RefCell, rc::Rc};

    const HOVER_CARD: &str = r#"
app HoverCard {
  window { title: "Hover card" size: 640, 480 min_size: 320, 240 }
  bind control_offset: Int = -64;
  action reveal_controls { control_offset = 0; }
  action hide_controls { control_offset = -64; }
  view {
    Center {
      ZStack {
        Card { Text("Artwork") }
          .frame(width: 220, height: 140)
          .on_hover(enter: reveal_controls, exit: hide_controls, exit_delay_ms: 420)
        Positioned(left: control_offset, top: 0, width: 84, height: 40) {
          Text("Play")
        }.animate(duration_ms: 200, easing: ease_out_cubic)
      }
    }
  }
}
"#;

    fn find_hover(node: &ViewNode) -> Option<ame_ui::view::ViewId> {
        if matches!(node.kind, ViewKind::HoverAction { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_hover)
    }

    fn play_x(report: &ame_ui::testing::HeadlessMeasurementReport) -> f32 {
        report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Play"))
            .and_then(|node| node.geometry)
            .expect("Play text should be measured")
            .bounds[0]
    }

    struct EventCapture {
        runtime: ame_ui::lang::AmeRuntime,
        events: Rc<RefCell<Vec<String>>>,
    }
    impl ame_ui::app::App for EventCapture {
        fn view(&mut self) -> ame_ui::view::View {
            ame_ui::app::App::view(&mut self.runtime)
        }

        fn try_shared_view_tree_arc(
            &mut self,
        ) -> Result<Option<std::sync::Arc<ame_ui::view::ViewTree>>, String> {
            ame_ui::app::App::try_shared_view_tree_arc(&mut self.runtime)
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked { action_id, .. } = event {
                self.events.borrow_mut().push(action_id.clone());
            }
            ame_ui::app::App::on_event(&mut self.runtime, event);
        }
    }

    let runtime = compile("hover_card.ame", HOVER_CARD).unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let app = EventCapture {
        runtime,
        events: Rc::clone(&events),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 640,
            height: 480,
        },
    )
    .unwrap();
    let hover_id = find_hover(&harness.tree().root).unwrap_or_else(|| {
        panic!(
            "missing hover wrapper in tree: {}",
            serde_json::to_string_pretty(harness.tree()).unwrap()
        )
    });
    let metrics = harness.layout_metrics(hover_id).unwrap();
    let initial_x = play_x(&harness.measurement_report().unwrap());
    let report = harness.measurement_report().unwrap();
    let positioned = report
        .nodes
        .iter()
        .find(|node| node.kind == "positioned")
        .expect("animated panel position should be reported");
    assert_eq!(
        positioned.animation,
        Some(ame_ui::view::AnimationSpec::new(
            200,
            ame_ui::view::Easing::EaseOutCubic
        ))
    );

    harness
        .move_pointer(
            f64::from(metrics.bounds[0] + metrics.bounds[2] / 2.0),
            f64::from(metrics.bounds[1] + metrics.bounds[3] / 2.0),
        )
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0))
    );
    assert_eq!(events.borrow().as_slice(), ["reveal_controls"]);

    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let halfway_x = play_x(&harness.measurement_report().unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let final_x = play_x(&harness.measurement_report().unwrap());
    assert_ne!(initial_x, halfway_x);
    assert_ne!(halfway_x, final_x);

    harness.pointer_leave().unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "pointer exit should wait for its configured grace period"
    );
    harness
        .advance_animation_time(std::time::Duration::from_millis(200))
        .unwrap();
    harness
        .move_pointer(
            f64::from(metrics.bounds[0] + metrics.bounds[2] / 2.0),
            f64::from(metrics.bounds[1] + metrics.bounds[3] / 2.0),
        )
        .unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(500))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "re-entering before the deadline should cancel the pending exit"
    );
    harness.pointer_leave().unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(419))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "the panel should remain open until the full delay elapses"
    );
    harness
        .advance_animation_time(std::time::Duration::from_millis(1))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(-64))
    );
    assert_eq!(
        events.borrow().as_slice(),
        ["reveal_controls", "hide_controls"]
    );

    let path = std::env::temp_dir().join(format!("ameui-measure-hover-{}.ame", std::process::id()));
    std::fs::write(&path, HOVER_CARD).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x480",
            "--pointer",
            "320,240",
            "--sample-ms",
            "0",
            "--sample-ms",
            "200",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output["pointer_moves"][0]["hover_changed"], true);
    let samples = output["reports"][0]["animation_samples"]
        .as_array()
        .unwrap();
    let sampled_x = samples
        .iter()
        .map(|sample| {
            sample["frame"]["report"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["label"].as_str() == Some("Play"))
                .unwrap()["geometry"]["bounds"][0]
                .as_f64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(sampled_x[0] < sampled_x[1], "{sampled_x:?}");
}

#[test]
fn grouped_hover_actions_keep_a_revealed_panel_open_across_hit_regions() {
    use ame_ui::{
        lang::Value,
        view::{ViewKind, ViewNode},
    };

    const GROUPED_HOVER: &str = r#"
app GroupedHover {
  window { title: "Grouped hover" size: 480, 240 min_size: 320, 200 }
  state enter_count: Int = 0;
  state exit_count: Int = 0;
  action reveal { enter_count = enter_count + 1; }
  action conceal { exit_count = exit_count + 1; }
  view {
    HStack(spacing: 0) {
      Text("Edge trigger").frame(width: 80, height: 48)
        .on_hover(group: sidebar, enter: reveal, exit: conceal, exit_delay_ms: 420)
      Spacer.frame(width: 24, height: 48)
      Text("Panel body").frame(width: 160, height: 48)
        .on_hover(group: sidebar, enter: reveal, exit: conceal, exit_delay_ms: 420)
    }
  }
}
"#;

    fn hover_nodes(node: &ViewNode, output: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ViewKind::HoverAction { .. }) {
            output.push(node.id);
        }
        for child in &node.children {
            hover_nodes(child, output);
        }
    }

    let runtime = compile("grouped_hover.ame", GROUPED_HOVER).unwrap();
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();
    let mut ids = Vec::new();
    hover_nodes(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 2);
    let trigger = harness.layout_metrics(ids[0]).unwrap().bounds;
    let panel = harness.layout_metrics(ids[1]).unwrap().bounds;
    let report = harness.measurement_report().unwrap();
    for id in &ids {
        let node = report.nodes.iter().find(|node| node.id == *id).unwrap();
        let hover = node
            .hover_action
            .as_ref()
            .expect("hover configuration should be visible to measurement tools");
        assert_eq!(hover.group_id.as_deref(), Some("sidebar"));
        assert_eq!(hover.exit_delay_ms, 420);
    }
    let center = |bounds: [f32; 4]| {
        (
            f64::from(bounds[0] + bounds[2] / 2.0),
            f64::from(bounds[1] + bounds[3] / 2.0),
        )
    };

    let (x, y) = center(trigger);
    harness.move_pointer(x, y).unwrap();
    assert_eq!(harness.app().state("enter_count"), Some(&Value::Int(1)));

    // Crossing a real gap schedules an exit. Entering the panel before the
    // grace period expires must cancel it without firing a second enter.
    harness
        .move_pointer(f64::from(trigger[0] + trigger[2] + 12.0), y)
        .unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(180))
        .unwrap();
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(0)));
    let (x, y) = center(panel);
    harness.move_pointer(x, y).unwrap();
    assert_eq!(
        harness.app().state("enter_count"),
        Some(&Value::Int(1)),
        "crossing into a second wrapper in the same group must not re-enter"
    );
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(0)));

    harness
        .advance_animation_time(std::time::Duration::from_millis(420))
        .unwrap();
    assert_eq!(
        harness.app().state("exit_count"),
        Some(&Value::Int(0)),
        "entering another hit region in the group must cancel the pending exit"
    );

    harness.pointer_leave().unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(420))
        .unwrap();
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(1)));
}

#[test]
fn measure_command_can_sample_focus_driven_motion_without_a_window() {
    let path = std::env::temp_dir().join(format!("ameui-measure-focus-{}.ame", std::process::id()));
    std::fs::write(&path, FOCUS_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--tab",
            "next",
            "--sample-ms",
            "0",
            "--sample-ms",
            "300",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output["focus_moves"][0]["focus_changed"], true);
    let samples = output["reports"][0]["animation_samples"]
        .as_array()
        .unwrap();
    let panel_x = samples
        .iter()
        .map(|sample| {
            sample["frame"]["report"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["label"].as_str() == Some("Panel"))
                .unwrap()["geometry"]["bounds"][0]
                .as_f64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(panel_x[0] < panel_x[1], "{panel_x:?}");
}

