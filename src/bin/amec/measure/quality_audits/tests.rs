use super::*;

#[test]
fn sweep_scroll_dir_saves_per_step_pngs_with_offsets() {
    let source = r#"
app ScrollSweepProbe {
  window { title: "Scroll sweep" size: 320, 200 min_size: 240, 160 }
  view {
ScrollView(120) {
  VStack(spacing: 30) {
    Text("Row 1") Text("Row 2") Text("Row 3") Text("Row 4")
    Text("Row 5") Text("Row 6") Text("Row 7") Text("Row 8")
  }
}
  }
}
"#;
    let runtime = ame_ui::lang::compile("scroll_sweep_test.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "ame_sweep_scroll_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let opts = QualityAuditOptions {
        sweep_scroll: true,
        ..Default::default()
    };
    let (json, passed, _) = evaluate_frame(
        &mut harness,
        &report,
        None,
        &opts,
        viewport,
        1.0,
        Some(&dir),
    )
    .unwrap();
    assert!(passed);
    let sweep = &json["quality_assertions"][0];
    assert_eq!(sweep["kind"], "scroll_sweep");
    let snapshots = sweep["snapshots"].as_array().unwrap();
    assert!(snapshots.len() >= 2);
    assert_eq!(snapshots[0]["step"], 0);
    assert_eq!(snapshots[0]["offset_y"], 0.0);
    assert_eq!(snapshots[0]["viewport"], serde_json::json!([320, 200]));
    assert_eq!(snapshots[0]["scale_factor"], 1.0);
    let first_path = std::path::Path::new(snapshots[0]["path"].as_str().unwrap());
    let second_path = std::path::Path::new(snapshots[1]["path"].as_str().unwrap());
    assert!(first_path.exists());
    assert!(second_path.exists());
    assert!(snapshots[1]["offset_y"].as_f64().unwrap() > 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_scroll_all_and_selector_audits_multiple_and_nested_scroll_views() {
    let source = r#"
app NestedScrollProbe {
  window { title: "Nested scroll probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  view {
HStack(spacing: 8) {
  ScrollView(160) {
    VStack(spacing: 30) {
      Text("Left 1") Text("Left 2") Text("Left 3") Text("Left 4")
      Text("Left 5") Text("Left 6") Text("Left 7") Text("Left 8")
    }
  }
  ScrollView(160) {
    VStack(spacing: 30) {
      Text("Right 1") Text("Right 2") Text("Right 3") Text("Right 4")
      Text("Right 5") Text("Right 6") Text("Right 7") Text("Right 8")
    }
  }
}
  }
}
"#;
    let runtime = ame_ui::lang::compile("nested_scroll_probe.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 640,
        height: 480,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();

    let opts_all = QualityAuditOptions {
        sweep_scroll: true,
        sweep_scroll_selectors: vec!["all".into()],
        assert_scroll_isolated: true,
        ..Default::default()
    };
    let (json_all, passed_all, _) =
        evaluate_frame(&mut harness, &report, None, &opts_all, viewport, 1.0, None).unwrap();
    assert!(passed_all, "all scroll audit failed: {json_all}");
    let containers = json_all["quality_assertions"][0]["containers"]
        .as_array()
        .unwrap();
    assert_eq!(containers.len(), 2);
    assert_eq!(containers[0]["viewport"], serde_json::json!([640, 480]));
    assert_eq!(containers[0]["positions"].as_array().unwrap().len(), 3);
    assert_eq!(containers[0]["positions"][0]["position"], "top");
    assert_eq!(containers[0]["positions"][1]["position"], "middle");
    assert_eq!(containers[0]["positions"][2]["position"], "bottom");

    let opts_left = QualityAuditOptions {
        sweep_scroll: true,
        sweep_scroll_selectors: vec!["Left 1".into()],
        assert_scroll_isolated: true,
        ..Default::default()
    };
    let (json_left, passed_left, _) =
        evaluate_frame(&mut harness, &report, None, &opts_left, viewport, 1.0, None).unwrap();
    assert!(passed_left);
    let left_containers = json_left["quality_assertions"][0]["containers"]
        .as_array()
        .unwrap();
    assert_eq!(left_containers.len(), 1);
    assert_eq!(left_containers[0]["container_selector"], "Left 1");
}

#[test]
fn sweep_scroll_nested_scroll_views_track_parent_and_isolation() {
    let source = r#"
app DeepNestedScroll {
  window { title: "Deep nested scroll" size: 480, 400 min_size: 320, 240 }
  view {
ScrollView(300) {
  VStack(spacing: 20) {
    Text("Outer Header")
    ScrollView(120) {
      VStack(spacing: 28) {
        Text("Inner 1") Text("Inner 2") Text("Inner 3")
        Text("Inner 4") Text("Inner 5") Text("Inner 6")
      }
    }
    Text("Outer Footer 1")
    Text("Outer Footer 2")
    Text("Outer Footer 3")
    Text("Outer Footer 4")
    Text("Outer Footer 5")
    Text("Outer Footer 6")
  }
}
  }
}
"#;
    let runtime = ame_ui::lang::compile("deep_nested.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 480,
        height: 400,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();

    let opts = QualityAuditOptions {
        sweep_scroll: true,
        sweep_scroll_selectors: vec!["Inner 1".into()],
        assert_scroll_isolated: true,
        ..Default::default()
    };
    let (json, passed, _) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    let c = &json["quality_assertions"][0]["containers"][0];
    assert_eq!(c["container_selector"], "Inner 1");
    assert_eq!(c["is_nested"], serde_json::json!(true));
    assert!(c["parent_selector"].as_str().is_some());
    assert!(passed, "nested scroll isolation failed: {json}");
}

#[test]
fn probe_motion_and_microinteractions_parse_flags_and_emit_reports() {
    let mut opts = QualityAuditOptions::default();
    assert!(is_boolean_flag("--probe-motion"));
    assert!(is_boolean_flag("--probe-microinteractions"));
    let out_dir = std::env::temp_dir().join("amec_motion_probe_test");
    let _ = std::fs::remove_dir_all(&out_dir);
    assert!(parse_flag("--probe-motion-frames", "6", &mut opts).unwrap());
    assert!(
        parse_flag(
            "--probe-motion-out-dir",
            out_dir.to_str().unwrap(),
            &mut opts
        )
        .unwrap()
    );
    assert!(parse_flag("--max-gpu-p95-ms", "12.5", &mut opts).unwrap());
    assert!(parse_flag("--probe-microinteractions", "true", &mut opts).unwrap());
    assert_eq!(opts.probe_motion_frames, Some(6));
    assert_eq!(opts.max_gpu_p95_ms, Some(12.5));
    assert!(opts.probe_motion);
    assert!(opts.probe_microinteractions);

    let source = r#"
app MotionAndMicroProbe {
  window { title: "Probe" size: 320, 200 min_size: 240, 160 }
  view {
VStack(spacing: 8) {
  Card { Text("Card body") }
  Button("Trigger") {}
}
  }
}
"#;
    let runtime = ame_ui::lang::compile("motion_micro_probe.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();
    let (json, passed, _) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    assert!(passed, "motion+microinteractions probe failed: {json}");
    let list = json["quality_assertions"].as_array().unwrap();
    let motion = list.iter().find(|a| a["kind"] == "motion_probe").unwrap();
    assert_eq!(motion["frames_stepped"], 6);
    assert_eq!(motion["timeline"].as_array().unwrap().len(), 7);
    assert_eq!(motion["step_ms"], 16.667);
    assert_eq!(motion["saved_frames"].as_array().unwrap().len(), 7);
    let _ = std::fs::remove_dir_all(&out_dir);
    let micro = list
        .iter()
        .find(|a| a["kind"] == "microinteractions_probe")
        .unwrap();
    assert!(micro["targets_checked"].as_u64().unwrap() >= 1);
    assert_eq!(micro["layout_jitter_violations"], 0);
    assert!(micro.get("press_feedback_count").is_some());
    assert!(micro.get("focus_feedback_count").is_some());
}
#[test]
fn media_ink_scroll_dead_space_and_selection_contrast_audits() {
    let source = r##"
app AmecAuditGapsProbe {
  theme {
mode: dark;
selection: "#F28B3C";
  }
  window { title: "Audit Gaps Probe" size: 640, 480 min_size: 320, 240 }
  bind query: String = "日本語テスト文字列";
  view {
VStack(spacing: 12) {
  TextField(query, "入力...")
  ScrollView(100) {
    VStack(spacing: 24) {
      Text("Item 1") Text("Item 2") Text("Item 3")
      Text("Item 4") Text("Item 5") Text("Item 6")
    }
  }
}
  }
}
"##;
    let runtime = ame_ui::lang::compile("audit_gaps_probe.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 640,
        height: 480,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 2.0).unwrap();
    let report = harness.measurement_report().unwrap();
    let img = harness.capture_snapshot().unwrap();

    let opts = QualityAuditOptions {
        assert_media_ink: true,
        assert_no_scroll_dead_space: true,
        assert_selection_contrast: true,
        probe_ime: true,
        ..Default::default()
    };
    let (json, passed, failed) = evaluate_frame(
        &mut harness,
        &report,
        Some(&img),
        &opts,
        viewport,
        2.0,
        None,
    )
    .unwrap();
    assert!(
        !passed,
        "expected audit gaps probe to catch scroll_dead_space: {json}"
    );
    assert!(
        failed.contains(&"scroll_dead_space".to_owned()),
        "fixed ScrollView(100) with spare height must fail scroll_dead_space: {json}"
    );
    let list = json["quality_assertions"].as_array().unwrap();
    let ime = list.iter().find(|a| a["kind"] == "ime_probe").unwrap();
    assert_eq!(
        ime["retina_coord_ok"],
        serde_json::json!(true),
        "Retina 2x coord check must pass: {ime}"
    );
    assert_eq!(
        ime["mid_insert_ok"],
        serde_json::json!(true),
        "mid-text IME insertion must pass: {ime}"
    );
    assert_eq!(
        ime["post_commit_esc_bs_ok"],
        serde_json::json!(true),
        "post-commit Esc+Backspace must pass: {ime}"
    );

    // Opaque #F28B3C selection on dark theme text must fail WCAG contrast.
    let mut bad_theme = ame_ui::theme::Theme::dark();
    bad_theme.selection = vello::peniko::Color::from_rgb8(0xF2, 0x8B, 0x3C);
    let sel_bad = visual_gap_audits::audit_selection_contrast(&bad_theme, 4.5);
    assert_eq!(
        sel_bad["passed"],
        serde_json::json!(false),
        "opaque #F28B3C selection must fail: {sel_bad}"
    );

    // Blank synthetic SVG box must be flagged by audit_media_ink.
    let blank_img = image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 20, 24, 255]));
    let mut svg_report = report.clone();
    svg_report.scale_factor = 1.0;
    svg_report.nodes = vec![ame_ui::testing::HeadlessNodeMeasurement {
        id: ame_ui::view::ViewId(99),
        identity: Default::default(),
        kind: "svg".into(),
        label: Some("empty_icon".into()),
        input_text: None,
        accessibility_name: None,
        geometry: Some(ame_ui::testing::LayoutMetrics {
            bounds: [10.0, 10.0, 20.0, 20.0],
            center: [20.0, 20.0],
            parent_bounds: None,
            parent_center_delta: None,
            alignment_reference_bounds: None,
            alignment_center_delta: None,
        }),
        visual_bounds: Some([10.0, 10.0, 20.0, 20.0]),
        animation: None,
        animation_progress: None,
        adaptive_grid: None,
        text_baseline: None,
        paint_centered: false,
    }];
    let media = visual_gap_audits::audit_media_ink(&blank_img, &svg_report);
    assert_eq!(media["checked_media"], 1);
    assert_eq!(media["blank_media_count"], 1);
    assert_eq!(media["passed"], serde_json::json!(false));
}

#[test]
fn ellipsis_multiline_and_modal_occlusion_audits() {
    let mut opts = QualityAuditOptions::default();
    assert!(is_boolean_flag("--assert-no-ellipsis"));
    assert!(is_boolean_flag("--assert-no-unexpected-multiline"));
    assert!(is_boolean_flag("--audit-modal-occlusion"));
    assert!(parse_flag("--assert-no-ellipsis", "true", &mut opts).unwrap());
    assert!(parse_flag("--max-unexpected-multiline", "0", &mut opts).unwrap());
    assert!(parse_flag("--audit-modal-occlusion", "true", &mut opts).unwrap());
    assert!(opts.assert_no_ellipsis);
    assert_eq!(opts.max_unexpected_multiline, Some(0));
    assert!(opts.audit_modal_occlusion);

    let source = r#"
app ModalAndEllipsisAuditProbe {
  theme dark;
  window { title: "Audit Probe" size: 480, 320 min_size: 320, 240 }
  bind modal_open: Bool = true;
  action noop {}
  material GlassCard { kind: liquid_glass specular_border: 24 elevation: 16 }
  view {
Modal(is_open: modal_open, on_close: noop) {
  base: Center {
    VStack(spacing: 8) {
      Text("Background text behind modal")
      Caption("Very long background caption content behind modal card")
    }
  }
  content: Center {
    MaxWidth(400) {
      Card(hover_strength: 0.0, hover_elevation: 0.0) {
        Padding(16) {
          VStack(spacing: 12) {
            Text("Unsaved changes", size: 18)
            Caption("Save before closing.")
            HStack(spacing: 8) {
              Spacer
              Button("Cancel", action: noop, tone: secondary)
              Button("Save", action: noop, tone: primary)
            }
          }
        }
      }.material(GlassCard)
    }
  }
}
  }
}
"#;
    let runtime = ame_ui::lang::compile("quality_probe.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 480,
        height: 320,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();

    let (json, _passed, _failed) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    let list = json["quality_assertions"].as_array().unwrap();
    let ellipsis = list.iter().find(|a| a["kind"] == "no_ellipsis").unwrap();
    assert!(ellipsis["checked_nodes"].as_u64().unwrap() >= 1);
    let multiline = list
        .iter()
        .find(|a| a["kind"] == "unexpected_multiline_labels")
        .unwrap();
    assert!(multiline["checked_nodes"].as_u64().unwrap() >= 1);
    let modal = list
        .iter()
        .find(|a| a["kind"] == "modal_occlusion")
        .unwrap();
    assert_eq!(modal["overlay_count"], 1);
    assert!(modal["checked_cards"].as_u64().unwrap() >= 1);
    assert_eq!(
        modal["passed"],
        serde_json::json!(false),
        "expected glass card over bg text to fail modal_occlusion: {modal}"
    );
}

#[test]
fn bench_interaction_reports_p95_and_enforces_budget() {
    let source = r#"
app BenchInteractionProbe {
  window { title: "Bench" size: 320, 200 min_size: 240, 160 }
  view { VStack(spacing: 8) { Card { Text("Card") } Button("Go") {} } }
}
"#;
    let runtime = ame_ui::lang::compile("bench_interaction_probe.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();
    let opts = QualityAuditOptions {
        bench_interaction: true,
        bench_interaction_samples: vec![1.0, 2.0, 3.0],
        max_p95_ms: Some(3.0),
        ..Default::default()
    };
    let (json, passed, _) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    assert!(passed, "benchmark should pass under budget: {json}");
    let bench = json["quality_assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|assertion| assertion["kind"] == "interaction_benchmark")
        .expect("interaction benchmark assertion");
    assert_eq!(bench["samples"], 3);
    assert_eq!(bench["max_p95_ms"], 3.0);
    assert!(bench["p95_ms"].as_f64().unwrap() >= 2.0);

    let tight = QualityAuditOptions {
        max_p95_ms: Some(2.5),
        ..opts
    };
    let (json_fail, passed_fail, failed_kinds) =
        evaluate_frame(&mut harness, &report, None, &tight, viewport, 1.0, None).unwrap();
    assert!(!passed_fail);
    assert!(
        failed_kinds
            .iter()
            .any(|kind| kind == "interaction_benchmark")
    );
    assert!(
        json_fail["quality_assertions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|assertion| assertion["kind"] == "interaction_benchmark"
                && assertion["passed"] == false)
    );

    let empty = QualityAuditOptions {
        bench_interaction: true,
        max_p95_ms: Some(3.0),
        ..Default::default()
    };
    let (_, passed_empty, failed_empty) =
        evaluate_frame(&mut harness, &report, None, &empty, viewport, 1.0, None).unwrap();
    assert!(
        !passed_empty,
        "--bench-interaction without measured samples must not silently pass"
    );
    assert!(
        failed_empty
            .iter()
            .any(|kind| kind == "interaction_benchmark")
    );
}

#[test]
fn frame_benchmark_gpu_metrics_use_gpu_samples_not_total_frame_time() {
    let mut total_ms = vec![10.0, 20.0, 30.0, 40.0];
    let mut layout_ms = vec![4.0, 5.0, 6.0, 7.0];
    let mut record_ms = vec![5.0, 6.0, 7.0, 8.0];
    let mut gpu_ms = vec![1.0, 2.0, 3.0, 4.0];
    let opts = QualityAuditOptions {
        gpu_probe: true,
        max_gpu_p95_ms: Some(4.0),
        ..Default::default()
    };
    let (entry, passed) = frame_benchmark_assertion(
        &mut total_ms,
        &mut layout_ms,
        &mut record_ms,
        &mut gpu_ms,
        &opts,
        true,
    );
    assert!(passed, "benchmark should pass under budget: {entry}");
    assert_eq!(entry["layout_p50_ms"], 6.0);
    assert_eq!(entry["paint_p50_ms"], 7.0);
    assert_eq!(entry["raster_p50_ms"], 3.0);
    assert_eq!(entry["p50_ms"], 30.0);
    assert_eq!(entry["p95_ms"], 40.0);
    assert_eq!(entry["max_ms"], 40.0);
    assert_eq!(entry["gpu_p50_ms"], 3.0);
    assert_eq!(entry["gpu_p95_ms"], 4.0);
    assert_eq!(entry["gpu_max_ms"], 4.0);
    assert_eq!(entry["gpu_p50_ms"], entry["gpu_render_p50_ms"]);
    assert_eq!(entry["gpu_p95_ms"], entry["gpu_render_p95_ms"]);
    assert_ne!(entry["gpu_p95_ms"], entry["p95_ms"]);

    let mut total_ms = vec![10.0, 20.0, 30.0, 40.0];
    let mut layout_ms = vec![4.0, 5.0, 6.0, 7.0];
    let mut record_ms = vec![5.0, 6.0, 7.0, 8.0];
    let mut gpu_ms = vec![1.0, 2.0, 3.0, 4.0];
    let tight = QualityAuditOptions {
        max_gpu_p95_ms: Some(3.5),
        ..opts
    };
    let (_, passed_tight) = frame_benchmark_assertion(
        &mut total_ms,
        &mut layout_ms,
        &mut record_ms,
        &mut gpu_ms,
        &tight,
        true,
    );
    assert!(
        !passed_tight,
        "gpu p95 above budget must fail the benchmark"
    );
}

fn simple_harness() -> (
    UiTestHarness<ame_ui::lang::AmeRuntime>,
    ame_ui::app::Viewport,
) {
    let source = r#"
app QualityAuditProbe {
  window { title: "Quality" size: 200, 120 min_size: 100, 80 }
  view { Text("Hello") }
}
"#;
    let runtime = ame_ui::lang::compile("quality_audit_test.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 200,
        height: 120,
    };
    let harness = UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    (harness, viewport)
}

#[test]
fn media_ink_without_snapshot_fails_loudly() {
    let (mut harness, viewport) = simple_harness();
    let report = harness.measurement_report().unwrap();
    let opts = QualityAuditOptions {
        assert_media_ink: true,
        ..Default::default()
    };
    let (json, passed, failed_kinds) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    assert!(!passed);
    assert!(failed_kinds.iter().any(|kind| kind == "media_ink"));
    assert_eq!(json["quality_assertions"][0]["passed"], false);
}

#[test]
fn text_contrast_without_snapshot_fails_loudly() {
    let (mut harness, viewport) = simple_harness();
    let report = harness.measurement_report().unwrap();
    let opts = QualityAuditOptions {
        max_low_contrast_texts: Some(0),
        ..Default::default()
    };
    let (json, passed, failed_kinds) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    assert!(!passed);
    assert!(failed_kinds.iter().any(|kind| kind == "text_contrast"));
    assert_eq!(json["quality_assertions"][0]["passed"], false);
}

#[test]
fn annotate_without_snapshot_returns_error() {
    let (mut harness, viewport) = simple_harness();
    let report = harness.measurement_report().unwrap();
    let opts = QualityAuditOptions {
        annotate_path: Some(std::env::temp_dir().join("amec-annotate-missing.png")),
        ..Default::default()
    };
    let err = evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None)
        .expect_err("annotate without snapshot must fail");
    assert!(err.contains("annotate"), "unexpected error: {err}");
}

#[test]
fn no_jitter_reports_measurement_error_as_failure() {
    let (mut harness, _viewport) = simple_harness();
    let report = harness.measurement_report().unwrap();
    let (assertion, passed) = no_jitter_assertion(&report, Err("measurement failed".to_owned()));
    assert!(!passed);
    assert_eq!(assertion["passed"], false);
    assert_eq!(assertion["error"], "measurement failed");
}

#[test]
fn focus_sweep_fails_when_focus_rings_are_invisible() {
    let (visible, passed) = focus_sweep_verdict(false, true, 0, &[0.0, 0.0]);
    assert!(!visible);
    assert!(!passed);

    let (visible, passed) = focus_sweep_verdict(false, true, 0, &[]);
    assert!(!visible);
    assert!(!passed);

    let (visible, passed) = focus_sweep_verdict(false, true, 0, &[0.01, 0.25]);
    assert!(visible);
    assert!(passed);

    let (visible, passed) = focus_sweep_verdict(true, false, 0, &[]);
    assert!(visible);
    assert!(passed);
}

#[test]
fn focus_sweep_reports_wrap_keys_instead_of_null() {
    let source = r#"
app FocusSweepProbe {
  window { title: "Focus sweep" size: 320, 200 min_size: 240, 160 }
  bind name: String = "";
  action submit;
  view {
    VStack(spacing: 8) {
      TextField(name, "Name")
      Button("Continue", action: submit)
    }
  }
}
"#;
    let runtime = ame_ui::lang::compile("focus_sweep_test.ame", source).unwrap();
    let viewport = ame_ui::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
    let report = harness.measurement_report().unwrap();
    let opts = QualityAuditOptions {
        sweep_focus: true,
        ..Default::default()
    };
    let (json, _passed, _) =
        evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
    let sweep = json["quality_assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "focus_sweep")
        .expect("focus_sweep assertion");
    assert_eq!(sweep["forward_wraps"], serde_json::json!(true));
    assert_eq!(sweep["reverse_wraps"], serde_json::json!(true));
    assert_eq!(sweep["wraps"], serde_json::json!(true));
    assert!(sweep.get("dialog_restore_passed").is_none());
}
