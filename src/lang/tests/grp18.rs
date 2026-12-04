use super::*;

#[test]
fn host_action_payload_conflict_names_both_widgets() {
    let source = r#"
app NotifyTwice {
  window { title: "Notify" size: 400, 320 min_size: 240, 200 }
  bind enabled: Bool = true;
  bind email: String = "";
  action notify;
  view {
    VStack(spacing: 8) {
      TextField(email, "notify@example.com", action: notify)
      Checkbox("Enabled", enabled, action: notify)
    }
  }
}
"#;
    let error = compile("notify_twice.ame", source)
        .expect_err("mixed payload types on one host action must be rejected");
    let message = error.to_string();
    assert!(
        message.contains("TextField"),
        "the prior use site must be named: {message}"
    );
    assert!(
        message.contains("Checkbox"),
        "the conflicting use site must be named: {message}"
    );
    assert!(
        message.contains("String") && message.contains("Bool"),
        "both payload types must be named: {message}"
    );
}

#[test]
fn host_action_payload_conflict_points_at_conflicting_widget() {
    // Leading lines push the widget declarations away from 1:1 so a
    // hardcoded/fallback location is easy to spot.
    let source = r#"
// leading line 1
// leading line 2
// leading line 3
app NotifyTwice {
  window { title: "Notify" size: 400, 320 min_size: 240, 200 }
  bind enabled: Bool = true;
  bind email: String = "";
  action notify;
  view {
    VStack(spacing: 8) {
      TextField(email, "notify@example.com", action: notify)
      Checkbox("Enabled", enabled, action: notify)
    }
  }
}
"#;
    let error = compile("notify_twice.ame", source)
        .expect_err("mixed payload types on one host action must be rejected");
    // `TextField` (the widget whose payload triggered the conflict) is
    // declared on line 12, column 7 — not at 1:1, and not at the shared
    // `action notify;` declaration (line 9).
    assert!(
        error.line > 1,
        "diagnostic must not fall back to line 1: {error}"
    );
    assert_eq!(
        error.line, 12,
        "diagnostic must point at the conflicting TextField declaration: {error}"
    );
    assert_eq!(
        error.column, 7,
        "diagnostic must point at the TextField token column: {error}"
    );
    assert!(
        error.message.contains("TextField") && error.message.contains("Checkbox"),
        "both widgets must still be named: {error}"
    );
}

#[test]
fn action_const_binding_is_local_and_flows_into_app_state() {
    let source = r#"
app ConstProbe {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 2;
  bind doubled: Int = 0;
  bind health: String = "unset";
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Text("{doubled}")
      Text("{health}")
      Button("Bump", action: bump)
    }
  }
  action bump {
    const twice = count * 2;
    doubled = twice + 1;
    if (twice > 5) {
      health = "high";
    } else {
      health = "low";
    }
  }
}
"#;
    let mut runtime = compile("const_probe.ame", source).expect("compiles");
    runtime.invoke_action("bump").expect("action runs");
    assert_eq!(runtime.state("doubled"), Some(&Value::Int(5)));
    assert_eq!(
        runtime.state("health"),
        Some(&Value::String("low".to_owned()))
    );
    assert_eq!(runtime.state("count"), Some(&Value::Int(2)));
    // The local itself must not leak into the app state namespace.
    assert!(runtime.state("twice").is_none());
}

#[test]
fn action_const_binding_reads_staged_updates_from_earlier_assignments() {
    let source = r#"
app ConstOrder {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const base = count;
    count = count + 10;
    const sum = base + 100;
    count = sum;
  }
}
"#;
    let mut runtime = compile("const_order.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("action runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(101)));
}

#[test]
fn action_const_binding_rejects_shadowing_app_state_and_duplicates() {
    let source = r#"
app ConstShadow {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const count = 99;
  }
}
"#;
    let error = compile("const_shadow.ame", source).expect_err("must reject shadowed state");
    assert!(
        error.to_string().contains("shadows"),
        "unexpected diagnostic: {error}"
    );

    let duplicate = r#"
app ConstDuplicate {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const value = 1;
    const value = 2;
  }
}
"#;
    let error = compile("const_duplicate.ame", duplicate).expect_err("must reject duplicate local");
    assert!(
        error.to_string().contains("more than once"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn split_pane_clamps_scroll_view_child_to_viewport_height() {
    let source = r#"
app SplitClamp {
  window { title: "Clamp" size: 400, 240 min_size: 300, 200 }
  bind ratio: Float = 0.5;
  action resized;
  view {
    SplitPane(Vertical, ratio, action: resized) {
      Card { Text("tall content") }.frame(height: 1200)
      Text("side")
    }
  }
}
"#;
    let runtime = compile("split_clamp.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");
    let root = harness.tree().root.id;
    let metrics = harness.layout_metrics(root).expect("root metrics");
    assert!(
        metrics.bounds[3] <= 240.0 + 1.0,
        "SplitPane must not inflate root past viewport height"
    );

    // The SplitPane node itself must stay inside the bounds its parent gave
    // it, even though its first child requests 1200px (REQ-405).
    fn find_split(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::SplitPane { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_split)
    }
    let split = find_split(&harness.tree().root).expect("split pane node");
    let metrics = harness.layout_metrics(split).expect("split metrics");
    let parent_height = metrics
        .parent_bounds
        .map(|bounds| bounds[3])
        .unwrap_or(240.0);
    eprintln!(
        "split height={} parent_height={}",
        metrics.bounds[3], parent_height
    );
    assert!(
        metrics.bounds[3] <= parent_height + 1.0,
        "split height {} must not exceed parent {}",
        metrics.bounds[3],
        parent_height
    );
}

#[test]
fn relative_width_on_leaf_does_not_inflate_height_and_settings_row_labels_controls() {
    let source = r#"
app SizingAndA11yProbe {
  window { title: "Probe" size: 640, 400 min_size: 320, 200 }
  bind query: String = "";
  bind enabled: Bool = false;
  bind volume: Float = 0.5;
  action q_changed;
  action e_changed;
  action v_changed;
  view {
    Padding(16) {
      VStack(spacing: 12) {
        TextField(query, "Bounded", action: q_changed).relative_width(width: 0.4, min_width: 140, max_width: 320)
        SettingsRow("Enable feature") {
          Checkbox("", enabled, action: e_changed)
        }
        SettingsRow("Volume") {
          Slider(volume, min: 0.0, max: 1.0, action: v_changed)
        }
      }
    }
  }
}
"#;
    let runtime = compile("sizing_a11y_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 400,
        },
    )
    .expect("harness");
    let overflows = harness.layout_overflows();
    assert!(
        overflows.is_empty(),
        "RelativeWidth TextField must not overflow VStack: {:?}",
        overflows
    );
    let audit = harness.audit_accessibility();
    let unlabeled: Vec<_> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive && !n.has_label)
        .collect();
    assert!(
        unlabeled.is_empty(),
        "SettingsRow controls must inherit accessible labels: {unlabeled:?}"
    );
}

#[test]
fn table_horizontal_scroll_and_virtual_list_report_zero_layout_overflows() {
    for (name, source) in [
        (
            "table_horizontal_scroll.ame",
            include_str!("../../../examples/table_horizontal_scroll.ame"),
        ),
        (
            "table_pagination.ame",
            include_str!("../../../examples/table_pagination.ame"),
        ),
    ] {
        let runtime = compile(name, source).expect("example compiles");
        let harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 1080,
                height: 640,
            },
        )
        .expect("harness");
        let overflows = harness.layout_overflows();
        assert!(
            overflows.is_empty(),
            "{name} must not report layout overflows: {overflows:?}"
        );
    }
}

#[test]
fn drag_value_and_stepper_use_binding_fallback_labels_without_clobbering_settings_row() {
    let source = r#"
app FallbackA11yProbe {
  window { title: "Probe" size: 640, 400 min_size: 320, 200 }
  bind pos_x: Float = 10.0;
  bind step_val: Float = 2.0;
  bind custom_val: Float = 5.0;
  action pos_changed;
  action step_changed;
  action custom_changed;
  view {
    Padding(16) {
      VStack(spacing: 12) {
        DragValue(pos_x, min: -100.0, max: 100.0, action: pos_changed, compact: true)
        Stepper(step_val, step: 1.0, min: 0.0, max: 10.0, action: step_changed)
        SettingsRow("Custom Label") {
          DragValue(custom_val, min: 0.0, max: 10.0, action: custom_changed, compact: true)
        }
      }
    }
  }
}
"#;
    let runtime = compile("fallback_a11y_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 400,
        },
    )
    .expect("harness");
    let audit = harness.audit_accessibility();
    let unlabeled: Vec<_> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive && !n.has_label)
        .collect();
    assert!(
        unlabeled.is_empty(),
        "DragValue and Stepper must have accessible labels: {unlabeled:?}"
    );
    let labels: Vec<String> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive)
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "pos x"),
        "standalone DragValue should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "step val"),
        "standalone Stepper should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Custom Label"),
        "SettingsRow label must take precedence over binding fallback, got {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l == "custom val"),
        "binding fallback must not clobber SettingsRow label, got {labels:?}"
    );
}

#[test]
fn ime_preedit_underline_sits_directly_under_preedit_glyphs() {
    let source = r#"
app ImeUnderlineProbe {
  window { title: "IME" size: 360, 140 min_size: 200, 100 }
  theme dark;
  bind text: String = "";
  view {
    Padding(16) {
      VStack(spacing: 8) {
        TextField(text, "")
      }
    }
  }
}
"#;
    let runtime = compile("ime_underline_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 360,
            height: 140,
        },
    )
    .expect("harness");
    fn find_tf(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_tf)
    }
    let tf_id = find_tf(&harness.tree().root).expect("tf");
    let metrics = harness.layout_metrics(tf_id).expect("metrics");
    let cx = f64::from(metrics.bounds[0] + 20.0);
    let cy = f64::from(metrics.bounds[1] + metrics.bounds[3] * 0.5);
    harness.click_at(cx, cy).expect("focus tf");
    harness.ime_preedit("ら".to_owned(), Some((0, "ら".len()))).expect("preedit");
    let img = harness.capture_snapshot().expect("snapshot");

    // Inspect pixels inside the TextField interior (excluding border 2px)
    let x0 = (metrics.bounds[0] + 4.0) as u32;
    let y0 = (metrics.bounds[1] + 4.0) as u32;
    let x1 = (metrics.bounds[0] + metrics.bounds[2] - 4.0) as u32;
    let y1 = (metrics.bounds[1] + metrics.bounds[3] - 4.0) as u32;

    let mut glyph_box = [u32::MAX, u32::MAX, 0, 0];
    let mut underline_box = [u32::MAX, u32::MAX, 0, 0];
    for py in y0..y1 {
        for px in x0..x1 {
            let [r, g, b, _] = img.get_pixel(px, py).0;
            // Accent underline is strongly blue (b > r + 40, b > 140)
            if b > r.saturating_add(40) && b > 140 {
                underline_box[0] = underline_box[0].min(px);
                underline_box[1] = underline_box[1].min(py);
                underline_box[2] = underline_box[2].max(px);
                underline_box[3] = underline_box[3].max(py);
            } else if r > 150 && g > 150 && b > 150 {
                // White text/caret ink
                glyph_box[0] = glyph_box[0].min(px);
                glyph_box[1] = glyph_box[1].min(py);
                glyph_box[2] = glyph_box[2].max(px);
                glyph_box[3] = glyph_box[3].max(py);
            }
        }
    }
    eprintln!(
        "tf_bounds={:?} glyph_box={:?} underline_box={:?}",
        metrics.bounds, glyph_box, underline_box
    );
    assert!(underline_box[2] > underline_box[0], "underline must be painted");
    assert!(glyph_box[2] > glyph_box[0], "preedit glyph must be painted");
    // Underline must horizontally span under the glyph and sit below its top, within 4px of its bottom
    assert!(
        underline_box[0] <= glyph_box[0] + 2 && underline_box[2] + 2 >= glyph_box[2],
        "underline x {:?} must sit directly under glyph x {:?}",
        (underline_box[0], underline_box[2]),
        (glyph_box[0], glyph_box[2])
    );
    assert!(
        underline_box[1] >= glyph_box[1] && underline_box[1] <= glyph_box[3] + 5,
        "underline y {:?} must sit just below glyph bottom {:?}",
        underline_box[1],
        glyph_box[3]
    );
}

#[test]
fn ime_preedit_underline_tracks_committed_prefix_and_multiline_wrap() {
    let source = r#"
app ImeMultiProbe {
  window { title: "IME" size: 320, 220 min_size: 200, 120 }
  theme dark;
  bind single: String = "あいう";
  bind multi: String = "あいうえおかきくけこさしすせそ";
  view {
    Padding(16) {
      VStack(spacing: 12) {
        TextField(single, "")
        TextArea(multi, "", 96)
      }
    }
  }
}
"#;
    let runtime = compile("ime_multi_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 220,
        },
    )
    .expect("harness");

    fn find_all(
        node: &crate::view::ViewNode,
        tf: &mut Option<crate::view::ViewId>,
        ta: &mut Option<crate::view::ViewId>,
    ) {
        match node.kind {
            crate::view::ViewKind::TextField { .. } if tf.is_none() => *tf = Some(node.id),
            crate::view::ViewKind::TextArea { .. } if ta.is_none() => *ta = Some(node.id),
            _ => {}
        }
        for child in &node.children {
            find_all(child, tf, ta);
        }
    }
    let (mut tf_id, mut ta_id) = (None, None);
    find_all(&harness.tree().root, &mut tf_id, &mut ta_id);
    let tf_metrics = harness.layout_metrics(tf_id.expect("tf")).expect("tf metrics");
    let ta_metrics = harness.layout_metrics(ta_id.expect("ta")).expect("ta metrics");

    // 1. Single-line TextField with committed prefix "あいう" + preedit "ら"
    harness
        .click_at(
            f64::from(tf_metrics.bounds[0] + tf_metrics.bounds[2] - 20.0),
            f64::from(tf_metrics.bounds[1] + tf_metrics.bounds[3] * 0.5),
        )
        .expect("focus tf");
    harness
        .ime_preedit("ら".to_owned(), Some((0, "ら".len())))
        .expect("preedit tf");
    let img = harness.capture_snapshot().expect("snapshot tf");
    let mut underline_x = (u32::MAX, 0u32);
    for py in (tf_metrics.bounds[1] as u32 + 4)..(tf_metrics.bounds[1] + tf_metrics.bounds[3] - 3.0) as u32 {
        for px in (tf_metrics.bounds[0] as u32 + 4)..(tf_metrics.bounds[0] + tf_metrics.bounds[2] - 4.0) as u32 {
            let [r, _, b, _] = img.get_pixel(px, py).0;
            if b > r.saturating_add(40) && b > 140 {
                underline_x.0 = underline_x.0.min(px);
                underline_x.1 = underline_x.1.max(px);
            }
        }
    }
    // "あいう" takes ~42px past text_x (tf.x + 12 = 52), so underline must start around x >= 85
    assert!(
        underline_x.0 >= tf_metrics.bounds[0] as u32 + 40 && underline_x.1 > underline_x.0,
        "underline must sit after committed prefix, got {underline_x:?}"
    );

    // 2. Multiline TextArea with wrapped text + preedit
    harness
        .click_at(
            f64::from(ta_metrics.bounds[0] + ta_metrics.bounds[2] - 20.0),
            f64::from(ta_metrics.bounds[1] + 24.0),
        )
        .expect("focus ta");
    harness
        .ime_preedit("たちつてとなにぬねの".to_owned(), Some((0, 6)))
        .expect("preedit ta");
    let img = harness.capture_snapshot().expect("snapshot ta");
    let mut ta_underline_y = (u32::MAX, 0u32);
    for py in (ta_metrics.bounds[1] as u32 + 4)..(ta_metrics.bounds[1] + ta_metrics.bounds[3] - 4.0) as u32 {
        for px in (ta_metrics.bounds[0] as u32 + 4)..(ta_metrics.bounds[0] + ta_metrics.bounds[2] - 4.0) as u32 {
            let [r, _, b, _] = img.get_pixel(px, py).0;
            if b > r.saturating_add(40) && b > 140 {
                ta_underline_y.0 = ta_underline_y.0.min(py);
                ta_underline_y.1 = ta_underline_y.1.max(py);
            }
        }
    }
    assert!(
        ta_underline_y.1 >= ta_underline_y.0 && ta_underline_y.0 != u32::MAX,
        "TextArea must paint IME preedit underline across wrapped spans, got {ta_underline_y:?}"
    );
}
