use super::super::*;

#[test]
fn scenario_executes_steps_saves_pngs_and_reports_failures() {
    let source = r#"
app ScenarioProbe {
  window { title: "Scenario Probe" size: 640, 480 min_size: 320, 240 }
  bind step_count: Int = 0;
  bind note: String = "";
  bind unlocked: Bool = false;
  action bump { step_count = step_count + 1; }
  action unlock { unlocked = true; }
  action noop;
  view {
    VStack(spacing: 8) {
      Button("Unlock", action: unlock)
      Button("Bump", action: bump)
      TextField(note, "Note")
      If(unlocked) {
        Text("Unlocked!")
        Button("Unlocked action", action: noop)
      }
    }
  }
}
"#;
    let compile = || ame_ui::lang::compile("scenario_probe.ame", source).unwrap();
    let temp_dir = std::env::temp_dir().join(format!(
        "amec_scenario_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let ok_scenario_path = temp_dir.join("ok_scenario.json");
    let ok_dir = temp_dir.join("ok_out");
    let explicit_png = temp_dir.join("explicit_step.png");
    let ok_scenario = serde_json::json!({
        "steps": [
            { "op": "click", "target": "action=unlock" },
            { "op": "wait_for", "text": "Unlocked!", "timeout_ms": 500 },
            { "op": "assert_text", "text": "Unlocked!" },
            { "op": "assert_visible", "target": "Unlocked action" },
            { "op": "type", "target": "Note", "text": "hello" },
            { "op": "action", "name": "bump" },
            { "op": "screenshot", "path": explicit_png.display().to_string() },
            { "op": "assert_state", "name": "step_count", "expected": 1 },
            { "op": "assert_state", "name": "note", "expected": "hello" }
        ]
    });
    std::fs::write(
        &ok_scenario_path,
        serde_json::to_string_pretty(&ok_scenario).unwrap(),
    )
    .unwrap();

    run(
        "scenario_probe.ame".into(),
        source.into(),
        compile(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--scenario".into(),
            ok_scenario_path.display().to_string(),
            "--scenario-dir".into(),
            ok_dir.display().to_string(),
        ],
    )
    .expect("passing scenario should succeed");

    assert!(
        explicit_png.exists(),
        "explicit screenshot step should save PNG"
    );
    assert!(
        ok_dir.join("step_0000.png").exists(),
        "step_0000.png should be created in scenario_dir"
    );
    let report_raw = std::fs::read_to_string(ok_dir.join("scenario_report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_str(&report_raw).unwrap();
    assert_eq!(report["passed"], true);
    assert_eq!(report["total_steps"], 9);
    assert_eq!(report["executed_steps"], 9);
    assert!(report["failed_step"].is_null());

    // Failing step stops execution and records failed_step + cause + failure PNG
    let fail_scenario_path = temp_dir.join("fail_scenario.json");
    let fail_dir = temp_dir.join("fail_out");
    let fail_scenario = serde_json::json!([
        { "op": "action", "name": "bump" },
        { "op": "assert_state", "name": "step_count", "expected": 99 },
        { "op": "action", "name": "bump" }
    ]);
    std::fs::write(
        &fail_scenario_path,
        serde_json::to_string_pretty(&fail_scenario).unwrap(),
    )
    .unwrap();

    let err = run(
        "scenario_probe.ame".into(),
        source.into(),
        compile(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--scenario".into(),
            fail_scenario_path.display().to_string(),
            "--scenario-dir".into(),
            fail_dir.display().to_string(),
        ],
    )
    .unwrap_err();
    assert!(
        err.contains("step 1"),
        "expected failed step index 1 in error, got: {err}"
    );
    assert!(
        fail_dir.join("step_0001_failed.png").exists(),
        "failed step PNG should be written"
    );
    let fail_report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fail_dir.join("scenario_report.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(fail_report["passed"], false);
    assert_eq!(fail_report["failed_step"], 1);
    assert_eq!(fail_report["executed_steps"], 2);
    assert_eq!(fail_report["total_steps"], 3);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn scroll_sweep_passes_on_nested_scroll_views() {
    let source = r#"
app NestedScrollProbe {
  window { title: "Nested scroll probe" size: 640, 480 min_size: 640, 480 }
  view {
    ScrollView(180) {
      VStack(spacing: 6) {
        Text("Parent before")
        Text("Parent 1")
        Text("Parent 2")
        ScrollView(100) {
          VStack(spacing: 4) {
            Text("Nested 1")
            Text("Nested 2")
            Text("Nested 3")
            Text("Nested 4")
            Text("Nested 5")
            Text("Nested 6")
            Text("Nested 7")
            Text("Nested 8")
            Text("Nested 9")
            Text("Nested 10")
            Text("Nested 11")
            Text("Nested 12")
          }
        }
        Text("Parent after 1")
        Text("Parent after 2")
        Text("Parent after 3")
        Text("Parent after 4")
        Text("Parent after 5")
        Text("Parent after 6")
      }
    }
  }
}
"#;
    let compile = || ame_ui::lang::compile("nested_scroll_267.ame", source).unwrap();
    run(
        "nested_scroll_267.ame".into(),
        source.into(),
        compile(),
        0.0,
        vec![
            "--viewport".into(),
            "640x480".into(),
            "--sweep-scroll".into(),
            "all".into(),
            "--assert-scroll-isolated".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("nested scroll sweep should pass");
}
#[test]
fn content_max_width_supports_default_numeric_and_unbounded_modes() {
    let source = r#"
app MeasureContentWidthProbe {
  window { title: "Measure content width probe" size: 1600, 1000 min_size: 320, 240 }
  action noop;
  theme dark;
  view {
    HStack(spacing: 8) {
      Button("Left", action: noop)
      Spacer
      Button("Right", action: noop)
    }
  }
}
"#;
    let measure_root_width = |extra: &[&str], expected_cap: Option<f32>| -> f32 {
        let mut args: Vec<String> = [
            "--width",
            "1600",
            "--height",
            "1000",
            "--full-bleed",
            "--output",
            "quiet",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        args.extend(extra.iter().map(|s| (*s).to_owned()));
        let rt = ame_ui::lang::compile("cw_probe.ame", source).unwrap();
        let parsed = parse_measure_args(args.clone(), rt, 0.0).unwrap();
        let expected_parsed = (!extra.is_empty()).then_some(expected_cap);
        assert_eq!(parsed.content_max_width, expected_parsed);
        let rt_cli = ame_ui::lang::compile("cw_probe.ame", source).unwrap();
        run("cw_probe.ame".into(), source.into(), rt_cli, 0.0, args).expect("CLI run succeeds");

        let mut harness = ame_ui::testing::UiTestHarness::new(
            ame_ui::lang::compile("cw_probe.ame", source).unwrap(),
            ame_ui::app::Viewport {
                width: 1600,
                height: 1000,
            },
        )
        .unwrap();
        harness.set_full_bleed(true).unwrap();
        if let Some(cap) = parsed.content_max_width {
            harness.set_content_max_width(cap).unwrap();
        }
        assert_eq!(harness.content_max_width(), expected_cap);
        harness
            .layout_metrics(harness.tree().root.id)
            .unwrap()
            .bounds[2]
    };

    assert_eq!(measure_root_width(&[], Some(1240.0)), 1240.0);
    assert_eq!(
        measure_root_width(&["--content-max-width", "800"], Some(800.0)),
        800.0
    );
    assert_eq!(
        measure_root_width(&["--content-max-width", "none"], None),
        1600.0
    );
}

#[test]
fn assert_no_overlap_pairwise_cli_syntax_passes_end_to_end() {
    let source = r#"
app OverlapSyntaxProbe {
  window { title: "Overlap syntax probe" size: 480, 240 min_size: 320, 120 }
  action noop;
  view {
    HStack(spacing: 12) {
      Button("Left", action: noop)
      Button("Right", action: noop)
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("overlap_probe.ame", source).unwrap();
    run(
        "overlap_probe.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--assert-no-overlap".into(),
            "Left::Right".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("pairwise --assert-no-overlap FIRST::SECOND should pass");
}

#[test]
fn hit_area_a11y_label_overrides_button_name_in_measure_dump_a11y() {
    let source = r#"
app HitAreaA11yLabelProbe {
  window { title: "HitArea accessibility label probe" size: 480, 240 min_size: 320, 120 }
  action go_home;
  theme dark;
  view {
    VStack(spacing: 8) {
      HitArea("ホーム", action: go_home) { Text("⌂") }
        .a11y_label("Home")
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("hitarea_probe.ame", source).unwrap();
    run(
        "hitarea_probe.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--width".into(),
            "480".into(),
            "--height".into(),
            "240".into(),
            "--dump-a11y".into(),
            "--assert-a11y-complete".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --dump-a11y succeeds");

    let mut harness = ame_ui::testing::UiTestHarness::new(
        ame_ui::lang::compile("hitarea_probe.ame", source).unwrap(),
        ame_ui::app::Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();
    let audit_val = serde_json::to_value(harness.audit_accessibility()).unwrap();
    let audit_str = audit_val.to_string();
    assert!(
        audit_str.contains("\"Home\"") && audit_str.contains("Button"),
        "expected interactive Button named Home in a11y_audit: {audit_str}"
    );
    assert!(
        !audit_str.contains("ホーム"),
        "old HitArea name must be overridden by .a11y_label: {audit_str}"
    );
}

#[test]
fn wait_for_target_state_without_target_is_rejected() {
    let source = r#"
app WaitForProbe {
  window { title: "Wait for probe" size: 480, 320 min_size: 320, 240 }
  action noop;
  view { VStack(spacing: 8) { Button("Save", action: noop) } }
}
"#;
    let dir = std::env::temp_dir().join(format!(
        "amec_wait_for_missing_target_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scenario_path = dir.join("scenario.json");
    let scenario = serde_json::json!({
        "steps": [ { "op": "wait_for", "enabled": false } ]
    });
    std::fs::write(&scenario_path, serde_json::to_string(&scenario).unwrap()).unwrap();
    let err = run(
        "wait_for_probe.ame".into(),
        source.into(),
        ame_ui::lang::compile("wait_for_probe.ame", source).unwrap(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--scenario".into(),
            scenario_path.display().to_string(),
        ],
    )
    .unwrap_err();
    assert!(
        err.contains("requires a `target`"),
        "unexpected error: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scenario_canvas_pointer_modifier_drag_and_snap_stability_succeed() {
    use super::run;
    let source = r#"
app CanvasPointerScenario {
  window { title: "Canvas Pointer" size: 480, 320 min_size: 320, 200 }
  view {
    Grow(1) { Canvas("kagari.viewport") }
  }
}
"#;
    let dir = std::env::temp_dir().join(format!(
        "amec_canvas_pointer_scenario_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let scenario_path = dir.join("scenario.json");
    let scenario = serde_json::json!({
        "steps": [
            { "op": "canvas_pointer", "canvas_id": "kagari.viewport", "phase": "down", "x": 20, "y": 20, "button": "primary", "click_count": 1, "modifiers": ["shift"] },
            { "op": "canvas_pointer", "canvas_id": "kagari.viewport", "phase": "move", "x": 40, "y": 20, "modifiers": [], "pressure": 0.5, "coalesced_samples": [[30, 20, 0.4]] },
            { "op": "canvas_pointer", "canvas_id": "kagari.viewport", "phase": "up", "x": 40, "y": 20, "modifiers": [] },
            { "op": "pointer", "x": 100, "y": 100, "modifiers": ["shift"] },
            { "op": "drag", "from": [10, 10], "to": [60, 10], "steps": 5, "modifiers": ["shift"], "modifiers_at": {"0.5": []}, "assert_no_jump": 20 },
            { "op": "assert_snap_stable", "frames": 2 }
        ]
    });
    std::fs::write(&scenario_path, serde_json::to_string(&scenario).unwrap()).unwrap();
    run(
        "canvas_pointer_scenario.ame".into(),
        source.into(),
        ame_ui::lang::compile("canvas_pointer_scenario.ame", source).unwrap(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--scenario".into(),
            scenario_path.display().to_string(),
        ],
    )
    .expect("canvas pointer scenario should pass");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scenario_rejects_unknown_inline_assertion_op() {
    let source = r#"
app ScenarioAssertTypo {
  window { title: "Assert typo" size: 320, 200 min_size: 240, 160 }
  action noop;
  view { VStack(spacing: 8) { Button("Save", action: noop) } }
}
"#;
    let dir =
        std::env::temp_dir().join(format!("amec_scenario_assert_typo_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scenario_path = dir.join("scenario.json");
    let scenario = serde_json::json!({
        "steps": [
            { "op": "action", "name": "noop", "assert": { "op": "assert_typo", "equals": "x" } }
        ]
    });
    std::fs::write(&scenario_path, serde_json::to_string(&scenario).unwrap()).unwrap();
    let err = run(
        "scenario_assert_typo.ame".into(),
        source.into(),
        ame_ui::lang::compile("scenario_assert_typo.ame", source).unwrap(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--scenario".into(),
            scenario_path.display().to_string(),
        ],
    )
    .unwrap_err();
    assert!(
        err.contains("unknown scenario assertion op `assert_typo`"),
        "unexpected error: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_image_with_unknown_canvas_id_fails_instead_of_being_ignored() {
    let source = r#"
app CanvasImageMissingProbe {
  window { title: "Canvas image missing probe" size: 320, 200 min_size: 240, 160 }
  view { Grow(1) { Canvas("probe.canvas") } }
}
"#;
    let dir =
        std::env::temp_dir().join(format!("amec_canvas_image_missing_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let image_path = dir.join("tile.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
        .save(&image_path)
        .unwrap();
    let snapshot_path = dir.join("shot.png");
    let err = run(
        "canvas_image_missing_probe.ame".into(),
        source.into(),
        ame_ui::lang::compile("canvas_image_missing_probe.ame", source).unwrap(),
        0.0,
        vec![
            "--output".into(),
            "quiet".into(),
            "--canvas-image".into(),
            format!("missing.canvas={}", image_path.display()),
            "--snapshot".into(),
            snapshot_path.display().to_string(),
        ],
    )
    .unwrap_err();
    assert!(err.contains("missing.canvas"), "unexpected error: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scenario_snap_stable_rejects_single_frame() {
    let err = super::super::scenario::validate_snap_stable_frames(1)
        .expect_err("a single frame has nothing to compare");
    assert!(err.contains("between 2 and 600"), "{err}");
    assert!(super::super::scenario::validate_snap_stable_frames(2).is_ok());
    assert!(super::super::scenario::validate_snap_stable_frames(0).is_err());
    assert!(super::super::scenario::validate_snap_stable_frames(601).is_err());
}
