use super::*;

#[test]
fn measure_command_reports_multiple_viewports_in_one_headless_run() {
    let path = std::env::temp_dir().join(format!("ameui-measure-multi-{}.ame", std::process::id()));
    std::fs::write(&path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--viewport", "800x600", "--viewport", "420x360"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let reports = report["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["viewport"], serde_json::json!([800, 600]));
    assert_eq!(reports[1]["viewport"], serde_json::json!([420, 360]));
    assert_eq!(
        reports[0]["report"]["nodes"].as_array().unwrap().len(),
        reports[1]["report"]["nodes"].as_array().unwrap().len()
    );
    assert_ne!(
        reports[0]["report"]["nodes"][0]["geometry"]["bounds"],
        reports[1]["report"]["nodes"][0]["geometry"]["bounds"],
        "resizing should change measured root geometry"
    );
}

#[test]
fn measure_command_asserts_layout_and_glyph_centering_across_viewports() {
    let path =
        std::env::temp_dir().join(format!("ameui-measure-center-{}.ame", std::process::id()));
    std::fs::write(&path, BALANCED_TRANSPORT).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "1280x800",
            "--viewport",
            "640x800",
            "--assert-centered",
            "Play",
            "--assert-ink-centered",
            "Play",
            "--ink-center-tolerance",
            "5",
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
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let reports = report["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    for viewport in reports {
        assert_eq!(viewport["center_assertions"][0]["centered"], true);
        assert_eq!(viewport["ink_center_assertions"][0]["centered"], true);
        assert_eq!(
            viewport["center_assertions"][0]["coordinate_space"],
            "logical_pixels"
        );
        assert_eq!(
            viewport["ink_center_assertions"][0]["coordinate_space"],
            "physical_pixels"
        );
    }
}

#[test]
fn measure_command_asserts_responsive_size_ranges_across_viewports() {
    const RESPONSIVE_PANEL: &str = r#"
app ResponsivePanelRange {
  window { title: "Responsive panel range" size: 800, 480 min_size: 320, 240 }
  fn panel_width(): Int { Clamp(ViewportWidth() / 2, 180, 320) }
  view {
    Card { Text("Inspector") }
      .frame(width: panel_width())
      .accessible(role: group, name: "Inspector panel")
  }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-size-range-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, RESPONSIVE_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "480x360",
            "--viewport",
            "800x480",
            "--viewport",
            "1440x900",
            "--assert-width-range",
            "Inspector panel=180,320",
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
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 3);
    let widths = viewports
        .iter()
        .map(|viewport| {
            let assertion = &viewport["size_range_assertions"][0];
            assert_eq!(assertion["dimension"], "width");
            assert_eq!(assertion["passed"], true);
            assertion["actual"].as_f64().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(widths, [240.0, 320.0, 320.0]);

    let failed_path = std::env::temp_dir().join(format!(
        "ameui-measure-size-range-failed-{}.ame",
        std::process::id()
    ));
    std::fs::write(&failed_path, RESPONSIVE_PANEL).unwrap();
    let failed = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&failed_path)
        .args([
            "--viewport",
            "480x360",
            "--assert-width-range",
            "Inspector panel=300,400",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(failed_path).unwrap();
    assert!(!failed.status.success());
    let failed_report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(failed_report["passed"], false);
    assert_eq!(
        failed_report["viewports"][0]["size_range_assertions"][0]["actual"],
        240.0
    );
}

#[test]
fn measure_command_asserts_size_ranges_during_animation_samples() {
    const ANIMATED_PANEL: &str = r#"
app AnimatedPanelRange {
  window { title: "Animated panel range" size: 800, 480 min_size: 320, 240 }
  bind panel_width: Int = 180;
  action expand { panel_width = 320; }
  view {
    Card { Text("Inspector") }
      .frame(width: panel_width)
      .animate(duration_ms: 240, easing: ease_out_cubic)
      .accessible(role: group, name: "Inspector panel")
  }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-animated-size-range-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ANIMATED_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "expand",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
            "--assert-width-range",
            "Inspector panel=180,320",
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
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 3);
    let widths = samples
        .iter()
        .map(|sample| {
            let assertion = &sample["size_range_assertions"][0];
            assert_eq!(assertion["passed"], true);
            assertion["actual"].as_f64().unwrap()
        })
        .collect::<Vec<_>>();
    assert!(widths[0] < widths[1] && widths[1] < widths[2]);
    assert_eq!(widths[2], 320.0);
}

#[test]
fn measure_command_fails_when_a_requested_centering_assertion_is_off() {
    const OFF_CENTER: &str = r#"
app OffCenter {
  window { title: "Off center" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 0) { Text("Play") Spacer } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-off-center-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OFF_CENTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered", "Play"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["centered"], false);
    assert!(String::from_utf8_lossy(&output.stderr).contains("centering assertions failed"));
}

#[test]
fn measure_command_can_assert_horizontal_and_vertical_centering_separately() {
    const OFF_CENTER: &str = r#"
app AxisCenter {
  window { title: "Axis center" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 0) { Text("Play") Spacer } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-axis-center-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OFF_CENTER).unwrap();

    let vertical = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered-y", "Play"])
        .output()
        .unwrap();
    assert!(
        vertical.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&vertical.stderr),
        String::from_utf8_lossy(&vertical.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&vertical.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["axis"], "y");
    assert_eq!(report["center_assertions"][0]["centered"], true);

    let horizontal = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered-x", "Play"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!horizontal.status.success());
    let report: serde_json::Value = serde_json::from_slice(&horizontal.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["axis"], "x");
    assert_eq!(report["center_assertions"][0]["centered"], false);
}

#[test]
fn measure_command_asserts_alignment_between_distinct_nodes() {
    const ALIGNED: &str = r#"
app Alignment {
  window { title: "Alignment" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 12) { Text("Icon") Text("Library") } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-alignment-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ALIGNED).unwrap();

    let aligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x480",
            "--viewport",
            "720x480",
            "--output",
            "summary",
            "--assert-aligned-y",
            "Icon::Library",
        ])
        .output()
        .unwrap();
    assert!(
        aligned.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&aligned.stderr),
        String::from_utf8_lossy(&aligned.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&aligned.stdout).unwrap();
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 2);
    for viewport in viewports {
        assert_eq!(viewport["alignment_assertions"][0]["aligned"], true);
        assert_eq!(viewport["alignment_assertions"][0]["axis"], "y");
    }

    let misaligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-aligned-x", "Icon::Library"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!misaligned.status.success());
    let report: serde_json::Value = serde_json::from_slice(&misaligned.stdout).unwrap();
    assert_eq!(report["alignment_assertions"][0]["aligned"], false);
    assert!(
        String::from_utf8_lossy(&misaligned.stderr).contains("sibling-alignment assertions failed")
    );
}

#[test]
fn measure_command_asserts_visual_alignment_from_offscreen_pixels_at_each_scale() {
    const VISUAL_ALIGNMENT: &str = r#"
app VisualAlignment {
  window { title: "Visual alignment" size: 400, 200 min_size: 320, 180 }
  view { HStack(spacing: 24) { Text("A").font_size(24) Text("B").font_size(24) } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-visual-alignment-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, VISUAL_ALIGNMENT).unwrap();

    let aligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "400x200",
            "--scale",
            "1",
            "--scale",
            "2",
            "--assert-visual-aligned-y",
            "A::B",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    assert!(
        aligned.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&aligned.stderr),
        String::from_utf8_lossy(&aligned.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&aligned.stdout).unwrap();
    assert_eq!(report["passed"], true);
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 2);
    for viewport in viewports {
        let assertion = &viewport["visual_alignment_assertions"][0];
        assert_eq!(assertion["aligned"], true);
        assert_eq!(assertion["axis"], "y");
        assert!(assertion["centroid_delta_px"][1].as_f64().is_some());
    }

    let misaligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-visual-aligned-x", "A::B"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!misaligned.status.success());
    let report: serde_json::Value = serde_json::from_slice(&misaligned.stdout).unwrap();
    assert_eq!(report["visual_alignment_assertions"][0]["aligned"], false);
}

#[test]
fn measure_diff_requires_a_baseline_before_attempting_gpu_capture() {
    let path = std::env::temp_dir().join(format!("ameui-measure-args-{}.ame", std::process::id()));
    std::fs::write(&path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--diff", "changed.png"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--diff requires --baseline"));
}

#[test]
fn measure_rejects_ambiguous_baseline_approval_before_gpu_capture() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-baseline-args-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--baseline", "old.png", "--approve-baseline", "new.png"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("use either --baseline or --approve-baseline, not both")
    );
}

#[test]
fn measure_click_dispatch_budget_fails_when_a_synthetic_click_exceeds_it() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-click-budget-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--click", "Add", "--max-click-dispatch-ms", "0"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["click_dispatch_budget_passed"], false);
    assert!(
        report["clicks"][0]["dispatch_and_rebuild_ms"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("exceeded --max-click-dispatch-ms"));
}

#[test]
fn measure_runs_each_requested_scale_factor() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-sweep-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--scale", "1", "--scale", "2", "--click", "Add"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["reports"].as_array().unwrap().len(), 2);
    assert_eq!(report["reports"][0]["scale_factor"], 1.0);
    assert_eq!(report["reports"][1]["scale_factor"], 2.0);
    assert_eq!(report["clicks"][0]["scale_factor"], 1.0);
    assert_eq!(report["clicks"][1]["scale_factor"], 2.0);
}

#[test]
fn measure_requires_scale_placeholder_for_multiple_scale_snapshots() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-path-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--scale", "1", "--scale", "2", "--snapshot", "capture.png"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("multiple scale factors require {scale} in image paths")
    );
}



#[test]
fn amec_measure_can_assert_that_a_named_element_moves_during_animation() {
    let source_path =
        std::env::temp_dir().join(format!("ameui-measure-motion-{}.ame", std::process::id()));
    std::fs::write(&source_path, ANIMATED_OFFSET).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args([
            "--action",
            "move_item",
            "--sample-ms",
            "0",
            "--sample-ms",
            "100",
            "--sample-ms",
            "200",
            "--sample-ms",
            "240",
            "--assert-motion",
            "Shifted",
            "--assert-settled",
            "Shifted",
            "--track",
            "Shifted",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let assertion = &report["viewports"][0]["motion_assertions"][0];
    assert_eq!(assertion["label"], "Shifted");
    assert_eq!(assertion["found_uniquely_in_every_sample"], true);
    assert_eq!(assertion["moved"], true);
    assert!(assertion["max_center_displacement"].as_f64().unwrap() > 90.0);
    let progress = &report["viewports"][1]["tracked_nodes"][0]["animation_progress"];
    assert_eq!(progress["property"], "position");
    assert_eq!(progress["elapsed_ms"], 100);
    assert_eq!(progress["duration_ms"], 200);
    assert_eq!(progress["time_fraction"], 0.5);
    assert_eq!(progress["eased_fraction"], 0.5);
    let settled = &report["viewports"][0]["settled_assertions"][0];
    assert_eq!(settled["settled"], true);
    assert_eq!(settled["last_sample_center_displacement"], 0.0);
}

#[test]
fn amec_measure_motion_assertion_tracks_transformed_bounds_for_scale_animation() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-motion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, ANIMATED_SCALE).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args([
            "--action",
            "enlarge",
            "--sample-ms",
            "0",
            "--sample-ms",
            "100",
            "--sample-ms",
            "200",
            "--sample-ms",
            "220",
            "--assert-motion",
            "Scale probe",
            "--assert-settled",
            "Scale probe",
            "--track",
            "Scale probe",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let motion = &report["viewports"][0]["motion_assertions"][0];
    assert_eq!(motion["moved"], true);
    assert_eq!(
        motion["coordinate_space"],
        "logical_pixels_after_presentation_transform"
    );
    assert!(motion["max_bounds_delta"].as_f64().unwrap() > 10.0);
    let settled = &report["viewports"][0]["settled_assertions"][0];
    assert_eq!(settled["settled"], true);
    let samples = report["viewports"].as_array().unwrap();
    let first = &samples[0]["tracked_nodes"][0];
    let middle = &samples[1]["tracked_nodes"][0];
    assert_eq!(first["bounds"], middle["bounds"]);
    assert!(
        middle["visual_bounds"][2].as_f64().unwrap()
            > first["visual_bounds"][2].as_f64().unwrap() + 10.0
    );
    assert!(middle["visual_delta_from_previous_sample"].is_array());
}
