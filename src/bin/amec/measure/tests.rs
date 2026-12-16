    use super::*;

    #[test]
    fn list_targets_reflects_state_after_action() {
        let source = r#"
app TargetsAfterAction {
  window { title: "Targets after action" size: 480, 240 min_size: 320, 180 }
  bind page: String = "home";
  action open_settings { page = "settings"; }
  action noop;
  view {
    If(page == "home") {
      Button("Open settings", action: open_settings)
    } else {
      VStack(spacing: 8) {
        Text("Settings page")
        Button("Save settings", action: noop)
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("targets_after_action.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 480,
            height: 240,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let mut headless_frame_max_ms = 0.0;
        let mut click_budget_failed = false;
        let mut cursor_assertion_failed = false;
        let mut ime_cursor_area_failed = false;
        let mut ime_input_assertion_failed = false;
        let mut pointer_timings = Vec::new();
        let mut drag_timings = Vec::new();
        let mut gesture_timings = Vec::new();
        let mut focus_timings = Vec::new();
        let mut action_timings = Vec::new();
        let mut click_timings = Vec::new();
        let mut type_timings = Vec::new();
        let mut key_press_timings = Vec::new();
        let mut scale_change_timings = Vec::new();
        let mut run_scale_changes = Vec::new();
        let mut system_theme_timings = Vec::new();
        let mut window_focus_timings = Vec::new();
        let mut cursor_assertions = Vec::new();
        let mut ime_cursor_area_assertions = Vec::new();
        let mut file_drop_timings = Vec::new();
        let mut ime_input_assertions = Vec::new();
        interactions::run_measure_interactions(
            &mut harness,
            &[MeasureInteraction::Action("open_settings".to_owned())],
            &mut interactions::MeasureInteractionRun {
                source,
                viewport,
                max_click_dispatch_ms: None,
                headless_frame_max_ms: &mut headless_frame_max_ms,
                click_budget_failed: &mut click_budget_failed,
                cursor_assertion_failed: &mut cursor_assertion_failed,
                ime_cursor_area_failed: &mut ime_cursor_area_failed,
                ime_input_assertion_failed: &mut ime_input_assertion_failed,
                pointer_timings: &mut pointer_timings,
                drag_timings: &mut drag_timings,
                drag_steps: 1,
                gpu_probe: false,
                gesture_timings: &mut gesture_timings,
                focus_timings: &mut focus_timings,
                action_timings: &mut action_timings,
                click_timings: &mut click_timings,
                type_timings: &mut type_timings,
                key_press_timings: &mut key_press_timings,
                scale_change_timings: &mut scale_change_timings,
                run_scale_changes: &mut run_scale_changes,
                system_theme_timings: &mut system_theme_timings,
                window_focus_timings: &mut window_focus_timings,
                cursor_assertions: &mut cursor_assertions,
                ime_cursor_area_assertions: &mut ime_cursor_area_assertions,
                file_drop_timings: &mut file_drop_timings,
                ime_input_assertions: &mut ime_input_assertions,
            },
        )
        .unwrap();
        let payload = crate::agent_cli::build_list_targets_payload(
            "targets_after_action.ame",
            source,
            &harness,
        );
        assert_eq!(payload["bindings"]["page"], "settings");
        let targets = payload["targets"].as_array().unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0]["label"], "Save settings");
        assert_eq!(targets[0]["action"], "noop");
        assert!(targets[0]["bounds"].as_array().unwrap().len() == 4);
    }

    #[test]
    fn list_targets_includes_virtual_list_rows_from_injected_bindings() {
        let source = r#"
app VirtualListVariableProbe {
  window { title: "Virtual list repro" size: 640, 480 min_size: 320, 240 }
  record Row { id: String; name: String; kind: String; }
  bind rows: List<Row> = [];
  action open_row;
  view {
    Padding(16) {
      VStack(spacing: 8) {
        Text("Virtual List Probe")
        VirtualList(rows, row, key: id, height: 240, row_height: 64, overscan: 4, variable_height: true) {
          HStack(spacing: 8, align_items: center) {
            IconButton("chevron_right", action: open_row)
            VStack(spacing: 4) {
              Button("{row.name}", action: open_row)
              Caption("{row.kind}")
            }
          }
        }
      }
    }
  }
}
"#;
        let mut runtime = ame_ui::lang::compile("vlist_measure_repro.ame", source).unwrap();
        runtime.initialize_lazy_windows_for_headless();
        let value = parse_binding_value(r#"[{"id":"folder-1","name":"Footage","kind":"Folder"}]"#);
        let list_len = match &value {
            ame_ui::lang::Value::List(items) => Some(items.len()),
            _ => None,
        };
        runtime.set_binding("rows", value).unwrap();
        if let Some(len) = list_len
            && runtime.virtual_list_size("rows").is_some()
        {
            runtime.set_virtual_list_size("rows", len);
        }
        let harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload = crate::agent_cli::build_list_targets_payload(
            "vlist_measure_repro.ame",
            source,
            &harness,
        );
        let targets = payload["targets"].as_array().unwrap();
        let labels: Vec<&str> = targets
            .iter()
            .filter_map(|target| target["label"].as_str())
            .collect();
        assert!(
            labels.contains(&"chevron_right") && labels.contains(&"Footage"),
            "expected VirtualList row targets, got {labels:?}"
        );
    }

    #[test]
    fn list_targets_reports_enabled_visible_focusable_and_hides_if_branch() {
        let source = r#"
app TargetStateProbe {
  window { title: "Target state probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind ready: Bool = false;
  action save;
  action toggle { ready = !ready; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, disabled: !ready)
      Checkbox("Ready", ready, action: toggle)
      If(ready) {
        Button("Hidden", action: save)
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("target_state.ame", source).unwrap();
        let mut harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload =
            crate::agent_cli::build_list_targets_payload("target_state.ame", source, &harness);
        let targets = payload["targets"].as_array().unwrap();
        let save = targets
            .iter()
            .find(|t| t["label"] == "Save")
            .expect("Save target");
        assert_eq!(save["clickable"], serde_json::json!(true));
        assert_eq!(save["enabled"], serde_json::json!(false));
        assert_eq!(save["visible"], serde_json::json!(true));
        assert_eq!(save["focusable"], serde_json::json!(false));

        let ready = targets
            .iter()
            .find(|t| t["label"] == "Ready")
            .expect("Ready target");
        assert_eq!(ready["enabled"], serde_json::json!(true));
        assert_eq!(ready["visible"], serde_json::json!(true));
        assert_eq!(ready["focusable"], serde_json::json!(true));

        assert!(
            !targets.iter().any(|t| t["label"] == "Hidden"),
            "If(false) branch should not be reported as a target"
        );

        let ready_target = harness
            .find_interactive("Ready")
            .expect("Ready interactive");
        assert!(harness.click_interactive(ready_target).unwrap());
        let payload_after =
            crate::agent_cli::build_list_targets_payload("target_state.ame", source, &harness);
        let targets_after = payload_after["targets"].as_array().unwrap();
        let save_after = targets_after
            .iter()
            .find(|t| t["label"] == "Save")
            .expect("Save target after toggle");
        assert_eq!(save_after["enabled"], serde_json::json!(true));
        assert_eq!(save_after["focusable"], serde_json::json!(true));
        let hidden_after = targets_after
            .iter()
            .find(|t| t["label"] == "Hidden")
            .expect("Hidden target after toggle");
        assert_eq!(hidden_after["visible"], serde_json::json!(true));
    }

    #[test]
    fn target_state_assertions_enforces_enabled_visible_focusable() {
        let source = r#"
app TargetStateProbe {
  window { title: "Target state probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind ready: Bool = false;
  action save;
  action toggle { ready = !ready; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, disabled: !ready)
      Checkbox("Ready", ready, action: toggle)
      If(ready) {
        Button("Hidden", action: save)
      }
    }
  }
}
"#;
        let compile = || ame_ui::lang::compile("target_state.ame", source).unwrap();
        run(
            "target_state.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--assert-enabled".into(),
                "Save=false".into(),
                "--assert-visible".into(),
                "Save".into(),
                "--assert-focusable".into(),
                "Save=false".into(),
                "--assert-visible".into(),
                "Hidden=false".into(),
                "--assert-enabled".into(),
                "Ready".into(),
                "--assert-focusable".into(),
                "Ready".into(),
            ],
        )
        .expect("matching target-state assertions should succeed");

        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-enabled".into(),
                    "Save".into(),
                ],
            )
            .is_err()
        );
        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-focusable".into(),
                    "Save".into(),
                ],
            )
            .is_err()
        );
        assert!(
            run(
                "target_state.ame".into(),
                source.into(),
                compile(),
                0.0,
                vec![
                    "--output".into(),
                    "quiet".into(),
                    "--assert-visible".into(),
                    "Hidden".into(),
                ],
            )
            .is_err()
        );
    }

    #[test]
    fn target_selectors_support_action_role_name_binding_id_and_reject_ambiguity() {
        let source = r#"
app TargetSelectorProbe {
  window { title: "Selector probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind picked: String = "none";
  bind email: String = "";
  bind backup_email: String = "";
  action save_left { picked = "left"; }
  action save_right { picked = "right"; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save_left).a11y_label("Save left")
      Button("Save", action: save_right).a11y_label("Save right")
      TextField(email, "Email")
      TextField(backup_email, "Email")
    }
  }
}
"#;
        let compile = || ame_ui::lang::compile("selector_probe.ame", source).unwrap();

        // 1. Click by action=save_right
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "action=save_right".into(),
                "--assert-state".into(),
                "picked=\"right\"".into(),
            ],
        )
        .expect("action=save_right should click right button");

        // 2. Click by role=button name=Save left
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "role=button name=Save left".into(),
                "--assert-state".into(),
                "picked=\"left\"".into(),
            ],
        )
        .expect("role=button name=Save left should click left button");

        // 3. Type by binding=email=hello@example.com even with duplicate placeholders
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--type".into(),
                "binding=email=hello@example.com".into(),
                "--assert-state".into(),
                "email=\"hello@example.com\"".into(),
                "--assert-state".into(),
                "backup_email=\"\"".into(),
            ],
        )
        .expect("binding=email should type into the primary email field only");

        // 4. Click by stable id from --list-targets
        let harness = ame_ui::testing::UiTestHarness::new(
            compile(),
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let payload =
            crate::agent_cli::build_list_targets_payload("selector_probe.ame", source, &harness);
        let right_id = payload["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["action"] == "save_right")
            .and_then(|t| t["id"].as_str())
            .expect("save_right id")
            .to_owned();
        run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                format!("id={right_id}"),
                "--assert-state".into(),
                "picked=\"right\"".into(),
            ],
        )
        .expect("id= selector from --list-targets should click right button");

        // 5. Ambiguous selector (matches 2 buttons) must fail, not pick first
        let err = run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "role=button".into(),
            ],
        )
        .unwrap_err();
        assert!(
            err.contains("ambiguous"),
            "expected ambiguity error, got: {err}"
        );

        // 6. Zero-match selector must fail with distinct no-match error
        let err = run(
            "selector_probe.ame".into(),
            source.into(),
            compile(),
            0.0,
            vec![
                "--output".into(),
                "quiet".into(),
                "--click".into(),
                "action=does_not_exist".into(),
            ],
        )
        .unwrap_err();
        assert!(
            err.contains("no target matched"),
            "expected no-match error, got: {err}"
        );
    }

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
    fn issue_267_scroll_sweep_passes_on_nested_scroll_views() {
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
        let mut args: Vec<String> = ["--width", "1600", "--height", "1000", "--full-bleed", "--output", "quiet"].into_iter().map(str::to_owned).collect();
        args.extend(extra.iter().map(|s| (*s).to_owned()));
        let rt = ame_ui::lang::compile("cw_probe.ame", source).unwrap();
        let parsed = parse_measure_args(args.clone(), rt, 0.0).unwrap();
        let expected_parsed = (!extra.is_empty()).then_some(expected_cap);
        assert_eq!(parsed.content_max_width, expected_parsed);
        let rt_cli = ame_ui::lang::compile("cw_probe.ame", source).unwrap();
        run("cw_probe.ame".into(), source.into(), rt_cli, 0.0, args).expect("CLI run succeeds");

        let mut harness = ame_ui::testing::UiTestHarness::new(
            ame_ui::lang::compile("cw_probe.ame", source).unwrap(),
            ame_ui::app::Viewport { width: 1600, height: 1000 },
        )
        .unwrap();
        harness.set_full_bleed(true).unwrap();
        if let Some(cap) = parsed.content_max_width {
            harness.set_content_max_width(cap).unwrap();
        }
        assert_eq!(harness.content_max_width(), expected_cap);
        harness.layout_metrics(harness.tree().root.id).unwrap().bounds[2]
    };

    assert_eq!(measure_root_width(&[], Some(1240.0)), 1240.0);
    assert_eq!(measure_root_width(&["--content-max-width", "800"], Some(800.0)), 800.0);
    assert_eq!(measure_root_width(&["--content-max-width", "none"], None), 1600.0);
}

#[test]
fn assert_no_overlap_pairwise_cli_syntax_works_end_to_end() {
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
        ame_ui::app::Viewport { width: 480, height: 240 },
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
fn issue_303_scrub_supports_drag_value_with_shift_and_alt() {
    let source = r#"
app DragValueScrubProbe {
  window { title: "DragValue scrub probe" size: 640, 480 min_size: 320, 240 }
  action width_changed;
  bind width_val: Float = 100.0;
  view {
    VStack(spacing: 8) {
      Caption("Width: {width_val}")
      DragValue(width_val, min: 1.0, max: 1000.0, action: width_changed, compact: false)
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("issue_303.ame", source).unwrap();
    run(
        "issue_303.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--scrub".into(),
            "width_changed=24".into(),
            "--shift".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --scrub --shift succeeds");

    let rt_alt = ame_ui::lang::compile("issue_303.ame", source).unwrap();
    run(
        "issue_303.ame".into(),
        source.into(),
        rt_alt,
        0.0,
        vec![
            "--scrub".into(),
            "width_changed=0".into(),
            "--alt".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --scrub --alt succeeds");
}

#[test]
fn issue_314_hover_reports_feedback_tooltip_cursor_and_no_jitter() {
    let source = r#"
app HoverFeedbackProbe {
  window { title: "Hover feedback probe" size: 480, 240 min_size: 320, 160 }
  action noop;
  theme dark;
  view {
    Center {
      Button("Hover Target", action: noop, tone: secondary)
        .tooltip("Hover tooltip")
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("issue_314.ame", source).unwrap();
    run(
        "issue_314.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--hover".into(),
            "Hover Target".into(),
            "--assert-cursor".into(),
            "default".into(),
            "--assert-no-jitter".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --hover succeeds");
}

#[test]
fn issue_315_bench_interaction_measures_active_steps_and_enforces_p95() {
    let source = r#"
app InteractionBenchProbe {
  window { title: "Interaction bench probe" size: 640, 480 min_size: 320, 240 }
  bind open_modal: Bool = false;
  action toggle_modal;
  theme dark;
  view {
    VStack(spacing: 8) {
      Button("Toggle", action: toggle_modal, tone: primary)
      If(open_modal) {
        Card(padding: 12, spacing: 6) {
          Text("Modal Content")
        }
      }
      ScrollView(200) {
        VStack(spacing: 4) {
          Text("Row 1") Text("Row 2") Text("Row 3") Text("Row 4")
          Text("Row 5") Text("Row 6") Text("Row 7") Text("Row 8")
        }
      }
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("issue_315.ame", source).unwrap();
    run(
        "issue_315.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--action".into(),
            "toggle_modal".into(),
            "--sweep-scroll".into(),
            "--bench-interaction".into(),
            "--max-p95-ms".into(),
            "5000".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --bench-interaction succeeds");
}

#[test]
fn issue_316_sweep_focus_audits_tab_traversal_and_focus_rings() {
    let source = r#"
app FocusSweepProbe {
  window { title: "Focus sweep probe" size: 480, 320 min_size: 320, 240 }
  bind open: Bool = false;
  action toggle;
  action noop;
  theme dark;
  view {
    VStack(spacing: 8) {
      Button("First", action: noop)
      Button("Open Modal", action: toggle, tone: primary)
      If(open) {
        Card(padding: 12, spacing: 6) {
          Button("Inside Modal", action: toggle)
        }
      }
      Button("Last", action: noop)
    }
  }
}
"#;
    let rt = ame_ui::lang::compile("issue_316.ame", source).unwrap();
    run(
        "issue_316.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--sweep-focus".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --sweep-focus succeeds");
}

#[test]
fn issue_317_sweep_scroll_reports_per_step_delta_offset_and_frame_ms() {
    let source = r#"
app ScrollPhysicsProbe {
  window { title: "Scroll physics probe" size: 480, 320 min_size: 320, 240 }
  theme dark;
  view {
    ScrollView(160) {
      VStack(spacing: 6) {
        Text("Item 01") Text("Item 02") Text("Item 03") Text("Item 04")
        Text("Item 05") Text("Item 06") Text("Item 07") Text("Item 08")
        Text("Item 09") Text("Item 10") Text("Item 11") Text("Item 12")
      }
    }
  }
}
"#;
    let mut harness = ame_ui::testing::UiTestHarness::new(
        ame_ui::lang::compile("issue_317.ame", source).unwrap(),
        ame_ui::app::Viewport { width: 480, height: 320 },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let (entry, passed) = super::quality_audits::sweep_scroll_audit::run_sweep_scroll_audit(
        &mut harness,
        &report,
        super::quality_audits::sweep_scroll_audit::SweepScrollAuditConfig {
            selectors: &[],
            assert_isolated: false,
            max_p95_ms: Some(5000.0),
            viewport: ame_ui::app::Viewport { width: 480, height: 320 },
            scale: 1.0,
            sweep_scroll_dir: None,
        },
    )
    .unwrap();
    assert!(passed, "expected scroll sweep to pass: {entry}");
    assert_eq!(entry["monotonic"], true);
    let steps = entry["containers"][0]["steps"].as_array().unwrap();
    assert!(!steps.is_empty());
    assert!(steps[0]["delta_y"].as_f64().is_some());
    assert!(steps[0]["scroll_offset"].as_f64().is_some());
    assert!(steps[0]["frame_ms"].as_f64().is_some());
}

#[test]
fn issue_318_assert_pixel_snapped_checks_retina_hairline_and_icon() {
    let source = r##"
app RetinaCrispProbe {
  window { title: "Retina crisp probe" size: 480, 240 min_size: 320, 160 }
  action noop;
  theme dark;
  view {
    VStack(spacing: 8) {
      IconButton("search", action: noop, tone: ghost, size: small)
      Surface(padding: 0, spacing: 0, radius: 0, border: false, background: "#1b212c") { Spacer }.frame(height: 1)
      Text("Retina 2x Crispness")
    }
  }
}
"##;
    let rt = ame_ui::lang::compile("issue_318.ame", source).unwrap();
    run(
        "issue_318.ame".into(),
        source.into(),
        rt,
        0.0,
        vec![
            "--scale".into(),
            "2.0".into(),
            "--assert-pixel-snapped".into(),
            "--output".into(),
            "quiet".into(),
        ],
    )
    .expect("measure with --scale 2.0 --assert-pixel-snapped succeeds");
}
