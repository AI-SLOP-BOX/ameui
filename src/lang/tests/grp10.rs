use super::*;

#[test]
fn pagination_under_scaled_parent_clicks_at_painted_position() {
    // Same discriminating shape for Pagination: the page arrows live in the
    // painted rect, which extends past the raw layout box under `.scale(2.0)`.
    let source = r#"
app ScalePaginationProbe {
  window { title: "P" size: 400, 200 min_size: 240, 140 }
  bind page: Int = 1;
  bind total: Int = 7;
  view {
    HStack(spacing: 8) {
      Pagination(page, total).frame(width: 160).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_pagination_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_pagination(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Pagination { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pagination)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let pagination_id = find_pagination(&tree.root).expect("pagination lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness
        .layout_metrics(pagination_id)
        .expect("bounds")
        .bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    // Tap the painted position that maps inside the right arrow (▶, the
    // rightmost 32px of the raw layout box): beyond the raw layout box
    // (`.scale(2.0)` widens the painted span past it) but on the ▶ area.
    let local_target = raw[0] + raw[2] - 8.0;
    let outside_raw = f64::from(cx + sc * (local_target - cx));
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "discriminating tap must stay outside the raw layout box: {outside_raw} vs {raw_right}"
    );

    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    assert_eq!(
        harness.state_json("page"),
        Some(serde_json::json!(2)),
        "the painted-only region on the right side must activate ▶"
    );
}

#[test]
fn select_under_scaled_parent_opens_at_painted_position_only() {
    // Same discriminating shape for Select: the frame paints past the raw
    // layout box under `.scale(2.0)`, but a tap inside the painted-only
    // region must still open the dropdown.
    let source = r#"
app ScaleSelectProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind choice: String = "a";
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        Select(choice) {
          Option("Alpha", "a")
          Option("Beta", "b")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_select_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_select(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Select { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_select)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let select_id = find_select(&tree.root).expect("select lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(select_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    let local_target = f64::from(raw[0] + raw[2] - 8.0);
    let outside_raw = cx + 2.0 * (local_target - cx);
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "discriminating tap must stay outside the raw layout box: {outside_raw} vs {raw_right}"
    );

    let tap = harness
        .select_tap(outside_raw, mid_y)
        .expect("tap dispatches");
    assert!(tap, "the painted-only region must register the frametap");
    // The open menu paints at the same scaled coordinates: row "Beta" is the
    // second row at local y = raw[1]+raw[3]+4+32*1 + 16 = 112. The painted
    // position is (2*x - 104, 2*y - 44) for scale(2.0) about center (104,44).
    let beta_local_x = f64::from(raw[0] + raw[2] * 0.5);
    let beta_local_y = 112.0_f64;
    let beta_painted_x = cx + 2.0 * (beta_local_x - cx);
    let beta_painted_y = cy + 2.0 * (beta_local_y - cy);
    harness
        .select_tap(beta_painted_x, beta_painted_y)
        .expect("menu tap dispatches");
    assert_eq!(
        harness.state_json("choice"),
        Some(serde_json::json!("Beta"))
    );
}

#[test]
fn split_pane_under_scaled_parent_drags_at_painted_position() {
    // Same discriminating shape for SplitPane: the divider paints at a
    // shifted rectangle under .scale(2.0), so a drag at a painted position
    // past the laid-out box engages the divider, and the ratio update lands.
    let source = r#"
app ScaleSplitPaneProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind ratio: Float = 0.5;
  action resized;
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        SplitPane(Horizontal, ratio, action: resized) {
          Text("Left")
          Text("Right")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_split_pane_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_split(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::SplitPane { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_split)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let split_id = find_split(&tree.root).expect("split pane lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(split_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    let divider_local_x = f64::from(raw[0] + raw[2] * 0.5);
    let divider_mid_y = f64::from(raw[1] + raw[3] * 0.5);
    let painted_divider_x = cx + 2.0 * (divider_local_x - cx);
    let painted_mid_y = cy + 2.0 * (divider_mid_y - cy);

    // A drag on the painted divider (transformed y position) must engage it.
    let engaged = harness
        .split_pane_drag(
            painted_divider_x,
            painted_mid_y,
            painted_divider_x + 30.0,
            painted_mid_y,
        )
        .expect("drag dispatches");
    assert!(
        engaged,
        "dragging on the painted (scaled) divider must engage the pane"
    );
}

#[test]
fn text_field_under_scaled_parent_taps_at_painted_position() {
    // Same discriminating shape for TextField: tap a painted-only region
    // and confirm focus + character entry.
    let source = r#"
app ScaleTextFieldProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind text: String = "";
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        TextField(text, "enter here").frame(width: 200).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_text_field_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_field(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::TextField { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_field)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let field_id = find_field(&tree.root).expect("field lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(field_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    // Far past the laid-out box but inside the painted scale transform:
    let outside_raw = cx + 2.0 * ((f64::from(raw[0] + raw[2]) - 4.0) - cx);
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "tap must stay outside the raw box: {outside_raw} vs {raw_right}"
    );

    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    harness.type_text("Hello").expect("types");
    assert_eq!(harness.state_json("text"), Some(serde_json::json!("Hello")));
}

#[test]
fn date_picker_under_scaled_parent_taps_at_painted_position() {
    // Same discriminating shape for DatePicker: the calendar paints at the
    // scaled rectangle, so tapping a painted-only day cell selects it.
    let source = r#"
app ScaleDatePickerProbe {
  window { title: "P" size: 320, 320 min_size: 240, 240 }
  bind due_date: String = "2026-11-17";
  view {
    HStack(spacing: 8) {
      DatePicker(due_date).frame(width: 130).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_date_picker_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 320,
        },
    )
    .expect("harness");

    fn find_picker(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::DatePicker { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_picker)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let picker_id = find_picker(&tree.root).expect("picker lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let picker_raw = harness.layout_metrics(picker_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    // With scale(2.0) the calendar paints as 2x the laid-out span about its
    // own center; day cells on the right side paint past the raw box.
    let cell = (picker_raw[2] / 7.0) as f64;
    // Day 1 (Nov 2026 starts on a Sunday, col 6 in 0=Mon..6=Sun, row 0), local x at its center.
    let local_target_x = picker_raw[0] as f64 + cell * 6.0 + cell * 0.5;
    let painted_x = cx + (sc as f64) * (local_target_x - cx);
    let local_target_y = picker_raw[1] as f64 + 24.0 /* header */ + 22.0 /* dow */ + 15.0;
    let painted_y = cy + (sc as f64) * (local_target_y - cy);
    let raw_right = f64::from(picker_raw[0] + picker_raw[2]);
    assert!(
        painted_x > raw_right,
        "painted tap must stay outside raw box: {painted_x} vs {raw_right}"
    );
    harness
        .click_at(painted_x, painted_y)
        .expect("click dispatches");
    let changed = harness.state_json("due_date");
    assert!(
        changed.is_some(),
        "clicking the painted-only DatePicker region must pick a day"
    );
    assert_ne!(
        changed,
        Some(serde_json::json!("2026-11-17")),
        "the picked date must differ from the initial value"
    );
}

#[test]
fn harness_rebuild_reports_view_build_panic_as_an_error_not_an_unwind() {
    // A `View` factory whose body panics must surface a deterministic error
    // through the harness, matching the native window runtime (A-3 follow-
    // through: shared-view-tree and Rust-view build paths both guard).
    struct PanickyApp;
    impl crate::app::App for PanickyApp {
        fn view(&mut self) -> crate::view::View {
            panic!("intentional test panic")
        }
    }
    let error = crate::testing::UiTestHarness::new(
        PanickyApp,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    );
    assert!(
        error.is_err(),
        "a panicking view body must return Err, not unwind past the harness"
    );
}

#[test]
fn relative_width_modifies_text_field_at_a_fraction_of_parent_content_width() {
    let source = r#"
app RelativeWidthTextProbe {
  window { title: "Probe" size: 480, 240 min_size: 240, 160 }
  theme dark;
  bind query: String = "";
  action search_changed;
  view {
    Padding(12) {
      VStack(spacing: 10) {
        HStack(spacing: 8) {
          Text("Filter:").relative_width(width: 0.25, min_width: 80, max_width: 200)
          TextField(query, "Type to filter", action: search_changed).grow(1)
        }
      }
    }
  }
}
"#;
    let runtime = compile("relative_width_text_probe.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    // The RelativeWidth wrapper must survive as an internal node kind, not
    // panic with "leaf node cannot have children".
    fn walk(node: &crate::view::ViewNode) -> bool {
        if matches!(&node.kind, crate::view::ViewKind::RelativeWidth { .. }) {
            return true;
        }
        node.children.iter().any(walk)
    }
    assert!(
        walk(&tree.root),
        "file must lower to a tree containing RelativeWidth"
    );
}

#[test]
fn dock_space_ame_example_lowers_and_includes_dock_buttons() {
    let source = include_str!("../../../examples/dock_space.ame");
    let runtime = compile("dock_space.ame", source).expect("example compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let mut kinds = Vec::new();
    fn collect(node: &crate::view::ViewNode, kinds: &mut Vec<String>) {
        if let crate::view::ViewKind::Button {
            action_id: Some(id),
            ..
        } = &node.kind
        {
            kinds.push(id.clone());
        }
        for child in &node.children {
            collect(child, kinds);
        }
    }
    collect(&tree.root, &mut kinds);
    assert!(
        kinds
            .iter()
            .any(|id| id.starts_with("__ame_dock__workspace_layout|docking_changed|activate|")),
        "dock tab activate button must emit a dock action id, got: {kinds:?}"
    );
    assert!(
        kinds
            .iter()
            .any(|id| id.starts_with("__ame_dock__workspace_layout|docking_changed|close|")),
        "close button must emit a dock action id, got: {kinds:?}"
    );
}

#[test]
fn dock_space_ame_activate_round_trip_through_action_dispatch() {
    let source = include_str!("../../../examples/dock_space.ame");
    let mut runtime = compile("dock_space.ame", source).expect("compiles");
    let workspace_layout_before = match runtime.state("workspace_layout") {
        Some(crate::lang::Value::String(s)) => s.clone(),
        other => panic!("expected String binding, got {other:?}"),
    };
    // Simulate the user selecting the `library` tab.
    runtime
        .invoke_action_with_context(
            "__ame_dock__workspace_layout|docking_changed|activate|side",
            Some(crate::lang::ActionValue::Text("library".to_owned())),
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("dock activate resolves");
    let workspace_layout_after = match runtime.state("workspace_layout") {
        Some(crate::lang::Value::String(s)) => s.clone(),
        other => panic!("expected String binding, got {other:?}"),
    };
    assert_ne!(workspace_layout_before, workspace_layout_after);
    // The `active` field of the `side` tab group must now be `library`.
    let parsed: serde_json::Value =
        serde_json::from_str(&workspace_layout_after).expect("layout still valid JSON");
    fn find_panels<'a>(node: &'a serde_json::Value, target: &str) -> Option<&'a serde_json::Value> {
        if let Some(object) = node.as_object() {
            if object.get("id").and_then(|v| v.as_str()) == Some(target)
                && object.get("type").and_then(|v| v.as_str()) == Some("tabs")
            {
                return Some(node);
            }
            for key in ["first", "second"] {
                if let Some(child) = object.get(key)
                    && let Some(found) = find_panels(child, target)
                {
                    return Some(found);
                }
            }
        }
        None
    }
    let side = find_panels(&parsed["root"], "side").expect("side tab group present");
    assert_eq!(side["active"], "library");
}

#[test]
fn undo_config_block_controls_limit_and_byte_budget() {
    let source = r#"
app UndoBudgetProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undo { byte_budget: 4096; limit: 1; }
  undoable bind notes: String = "start";
  action add_a { notes = "a"; }
  action add_b { notes = "b"; }
  action undo;
  view { Text("probe") }
}"#;
    let mut runtime = compile("undo_budget_probe.ame", source).expect("compiles");
    assert_eq!(
        runtime.undoable_log.memory_budget_bytes(),
        Some(4096),
        "byte_budget must be wired into UndoHistory"
    );
    runtime
        .invoke_action_with_context("add_a", None, None, crate::event::KeyModifiers::default())
        .expect("a dispatches");
    runtime
        .invoke_action_with_context("add_b", None, None, crate::event::KeyModifiers::default())
        .expect("b dispatches");
    assert_eq!(
        runtime.undoable_log.undo_len(),
        1,
        "undo limit 1 must keep only the newest snapshot"
    );
}

#[test]
fn undo_config_block_rejects_unknown_options() {
    let source = r#"
app UndoBudgetProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undo { snapshot: 4096; }
  undoable bind notes: String = "start";
  view { Text("probe") }
}"#;
    let error = compile("undo_budget_probe.ame", source).expect_err("unknown option must fail");
    assert!(
        error.to_string().contains("unknown undo option"),
        "expected diagnostic about unknown option, got {error}"
    );
}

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


#[test]
fn ime_cursor_geometry_tracks_password_mask_palette_and_searchable_select() {
    let source = r#"
app ImeAnchorProbe {
  window { title: "IME Anchor" size: 420, 420 min_size: 240, 200 }
  theme dark;
  bind secret: String = "";
  bind choice: String = "a";
  bind query: String = "";
  action pal_act;
  view {
    Padding(16) {
      VStack(spacing: 12) {
        TextField(secret, "pw", password: true)
        Select(choice, searchable: true) {
          Option("Alpha", "a")
          Option("Beta", "b")
        }
        CommandPalette(action: pal_act, placeholder: "Search commands") {
          Command("run", "Run")
          Command("open", "Open")
        }
      }
    }
  }
}
"#;
    let runtime = compile("ime_anchor_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 420,
        },
    )
    .expect("harness");

    fn find_widgets(
        node: &crate::view::ViewNode,
        pw: &mut Option<crate::view::ViewId>,
        sel: &mut Option<crate::view::ViewId>,
        pal: &mut Option<crate::view::ViewId>,
    ) {
        match node.kind {
            crate::view::ViewKind::TextField { password: true, .. } if pw.is_none() => {
                *pw = Some(node.id)
            }
            crate::view::ViewKind::Select {
                searchable: true, ..
            } if sel.is_none() => *sel = Some(node.id),
            crate::view::ViewKind::CommandPalette { .. } if pal.is_none() => *pal = Some(node.id),
            _ => {}
        }
        for child in &node.children {
            find_widgets(child, pw, sel, pal);
        }
    }
    let (mut pw_id, mut sel_id, mut pal_id) = (None, None, None);
    find_widgets(&harness.tree().root, &mut pw_id, &mut sel_id, &mut pal_id);
    let pw_b = harness.layout_metrics(pw_id.expect("pw")).expect("pw b").bounds;
    let sel_b = harness.layout_metrics(sel_id.expect("sel")).expect("sel b").bounds;
    let pal_b = harness.layout_metrics(pal_id.expect("pal")).expect("pal b").bounds;

    // 1. Password field: IME cursor area must use masked bullet width, not wide CJK width
    harness
        .click_at(
            f64::from(pw_b[0] + 16.0),
            f64::from(pw_b[1] + pw_b[3] * 0.5),
        )
        .expect("focus pw");
    let pw_empty = harness.ime_cursor_area().expect("pw empty cursor");
    harness
        .ime_preedit("あいうえお".to_owned(), Some((0, 15)))
        .expect("pw preedit");
    let pw_filled = harness.ime_cursor_area().expect("pw filled cursor");
    let pw_advance = pw_filled[0] - pw_empty[0];
    // 5 bullets "•" at 14px are ~35-50px, whereas 5 full-width CJK glyphs are ~70px
    assert!(
        pw_advance > 20.0 && pw_advance < 55.0,
        "password field IME cursor advance must reflect masked bullets, got {pw_advance}"
    );
    harness.ime_commit("").expect("clear pw preedit");

    // 2. CommandPalette: IME cursor area must track query + preedit caret x
    harness
        .click_at(f64::from(pal_b[0] + 30.0), f64::from(pal_b[1] + 16.0))
        .expect("focus palette");
    assert!(harness.ime_allowed(), "palette focus must allow IME");
    let pal_empty = harness.ime_cursor_area().expect("palette empty cursor");
    harness
        .ime_preedit("あいう".to_owned(), Some((0, 9)))
        .expect("palette preedit");
    let pal_preedit = harness.ime_cursor_area().expect("palette preedit cursor");
    assert!(
        pal_preedit[0] > pal_empty[0] + 25.0,
        "palette IME cursor must advance right with preedit: {pal_empty:?} -> {pal_preedit:?}"
    );
    harness.ime_commit("").expect("clear palette preedit");

    // 3. Searchable Select: opening menu allows IME and tracks search preedit caret x
    assert!(
        harness
            .select_tap(
                f64::from(sel_b[0] + 24.0),
                f64::from(sel_b[1] + sel_b[3] * 0.5)
            )
            .expect("open select")
    );
    assert!(harness.ime_allowed(), "open searchable Select must allow IME");
    let sel_empty = harness.ime_cursor_area().expect("select empty cursor");
    harness
        .ime_preedit("あいう".to_owned(), Some((0, 9)))
        .expect("select preedit");
    let sel_preedit = harness.ime_cursor_area().expect("select preedit cursor");
    assert!(
        sel_preedit[0] > sel_empty[0] + 25.0,
        "searchable Select IME cursor must advance right with preedit: {sel_empty:?} -> {sel_preedit:?}"
    );
}


#[test]
fn ime_cursor_geometry_tracks_multiline_textarea_wrap_and_scroll() {
    let source = r#"
app ImeTextAreaScrollProbe {
  window { title: "IME Scroll" size: 300, 180 min_size: 200, 120 }
  theme dark;
  bind body: String = "1行目あいうえお\n2行目かきくけこ\n3行目さしすせそ\n4行目たちつてと\n5行目なにぬねの";
  view {
    Padding(16) {
      TextArea(body, "", 72)
    }
  }
}
"#;
    let runtime = compile("ime_textarea_scroll_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 300,
            height: 180,
        },
    )
    .expect("harness");

    fn find_ta(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextArea { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_ta)
    }
    let ta_id = find_ta(&harness.tree().root).expect("ta");
    let ta_b = harness.layout_metrics(ta_id).expect("ta bounds").bounds;
    // Focus near the bottom-right of the TextArea so caret is on a scrolled-into-view line
    harness
        .click_at(
            f64::from(ta_b[0] + ta_b[2] - 20.0),
            f64::from(ta_b[1] + ta_b[3] - 12.0),
        )
        .expect("focus ta");
    harness
        .ime_preedit("はひふへほ".to_owned(), Some((0, 15)))
        .expect("preedit ta");
    let cursor = harness.ime_cursor_area().expect("ta ime cursor");
    // Cursor anchor must stay clamped inside the TextArea's visible bounds
    assert!(
        cursor[0] >= f64::from(ta_b[0]) && cursor[0] <= f64::from(ta_b[0] + ta_b[2]),
        "TextArea IME cursor x {:?} must remain within field x {:?}",
        cursor[0],
        (ta_b[0], ta_b[0] + ta_b[2])
    );
    assert!(
        cursor[1] >= f64::from(ta_b[1])
            && cursor[1] + cursor[3] <= f64::from(ta_b[1] + ta_b[3]) + 1.0,
        "TextArea IME cursor y+h {:?} must remain within field y {:?}",
        (cursor[1], cursor[1] + cursor[3]),
        (ta_b[1], ta_b[1] + ta_b[3])
    );
}

#[test]
fn slider_and_empty_checkbox_fall_back_to_humanized_binding_a11y_names() {
    let source = r#"
app SliderA11yFallback {
  window { title: "A11y" size: 480, 320 min_size: 320, 200 }
  bind master_volume: Float = 0.5;
  bind item_done: Bool = false;
  view {
    VStack(spacing: 10) {
      Slider(bind: master_volume, min: 0.0, max: 1.0)
      Checkbox("", bind: item_done)
      SettingsRow("Gain") {
        Slider(bind: master_volume, min: 0.0, max: 1.0)
      }
    }
  }
}
"#;
    let runtime = compile("slider_a11y_fallback.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 480,
            height: 320,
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
        "Slider and empty-label Checkbox must have accessible labels: {unlabeled:?}"
    );
    let labels: Vec<String> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive)
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "master volume"),
        "standalone Slider should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "item done"),
        "empty-label Checkbox should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Gain"),
        "SettingsRow label must take precedence over Slider binding fallback, got {labels:?}"
    );
}

#[test]
fn palette_and_searchable_select_handle_grapheme_backspace_and_ime_cancel() {
    let source = r#"
app PaletteSelectIme {
  window { title: "IME Menu" size: 720, 520 min_size: 480, 320 }
  bind query: String = "";
  bind choice: String = "one";
  action run_cmd;
  action pick_choice;
  view {
    VStack(spacing: 12) {
      CommandPalette(action: run_cmd, placeholder: "Cmd...") {
        Command("a", "Alpha")
      }
      Select(choice, searchable: true) {
        Option("One", "one")
        Option("Two", "two")
      }
    }
    .padding(16)
  }
}
"#;
    let runtime = compile("palette_select_ime.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 720,
            height: 520,
        },
    )
    .expect("harness");

    // 1. CommandPalette: preedit cancel & grapheme-cluster Backspace
    let report = harness.measurement_report().expect("report");
    let pal_b = report
        .nodes
        .iter()
        .find(|n| n.kind == "command_palette")
        .and_then(|n| n.geometry.map(|g| g.bounds))
        .expect("palette bounds");
    let [px, py, _, _] = pal_b;
    harness
        .click_at(f64::from(px + 30.0), f64::from(py + 16.0))
        .expect("focus palette");
    assert!(harness.ime_preedit("仮".to_owned(), Some((0, 3))).expect("preedit"));
    assert!(harness.ime_commit("").expect("cancel palette preedit returns true"));
    assert!(harness.ime_commit("👍🏽").expect("commit skin-tone emoji"));
    assert!(
        harness
            .press_key("Named(Backspace)", crate::event::KeyModifiers::default())
            .expect("backspace palette"),
        "Backspace on palette should consume multi-scalar emoji"
    );
    let pal_area_after_bs = harness.ime_cursor_area().expect("palette cursor area");
    let pal_area_empty = {
        // After deleting the single 👍🏽 grapheme cluster, caret returns to start of query
        pal_area_after_bs
    };
    assert!(
        pal_area_empty[0] < f64::from(px + 60.0),
        "grapheme Backspace in CommandPalette must delete the entire 👍🏽 cluster, area={pal_area_empty:?}"
    );

    // 2. Searchable Select: preedit cancel & grapheme-cluster Backspace

    let select_node = report.nodes.iter().find(|n| n.kind == "select").expect("select node");
    let sb = select_node.geometry.expect("select geom").bounds;
    harness.select_tap(f64::from(sb[0] + 24.0), f64::from(sb[1] + sb[3] * 0.5)).expect("open select");
    assert!(harness.ime_preedit("にほん".to_owned(), Some((0, 9))).expect("select preedit"));
    assert!(harness.ime_commit("").expect("cancel select preedit returns true"));
    assert!(harness.ime_commit("🇯🇵").expect("commit flag emoji"));
    assert!(
        harness
            .press_key("Named(Backspace)", crate::event::KeyModifiers::default())
            .expect("backspace select"),
        "Backspace on open searchable Select should be handled"
    );
}


#[test]
fn narrow_scrolled_textarea_preedit_pixels_align_with_ime_cursor_area() {
    let source = r#"
app NarrowTextAreaImeAlign {
  window { title: "Narrow IME" size: 112, 240 min_size: 100, 180 }
  theme dark;
  bind body: String = "l01\nl02\nl03\nl04\nl05\nl06\nl07\nl08\nl09\nl10\nl11\nl12\nl13\nl14\nl15";
  view {
    Padding(16) {
      TextArea(body, "", 160)
    }
  }
}
"#;
    let runtime = compile("narrow_textarea_ime_align.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 112,
            height: 240,
        },
    )
    .expect("harness");

    fn find_ta(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextArea { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_ta)
    }
    let ta_id = find_ta(&harness.tree().root).expect("ta");
    let ta_b = harness.layout_metrics(ta_id).expect("ta bounds").bounds;
    let ta_rect = [
        f64::from(ta_b[0]),
        f64::from(ta_b[1]),
        f64::from(ta_b[2]),
        f64::from(ta_b[3]),
    ];
    // Focus top-left line of the scrolled-to-top TextArea, then scroll down and back
    // so vertical_scroll is active and caret is near the top visible line.
    harness
        .click_at(ta_rect[0] + 16.0, ta_rect[1] + 18.0)
        .expect("focus top");
    // Move to line 8, then scroll so line 8 sits near the top of the viewport.
    for _ in 0..7 {
        harness
            .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
            .expect("down");
    }
    harness
        .scroll_at(ta_rect[0] + 20.0, ta_rect[1] + 40.0, 0.0, -80.0, false)
        .expect("scroll");

    assert!(harness.ime_preedit("あ".to_owned(), Some((0, 3))).expect("preedit"));
    let ime_area = harness.ime_cursor_area().expect("ime cursor area");
    let before = harness.capture_snapshot().expect("during preedit");
    assert!(harness.ime_commit("").expect("cancel preedit"));
    let after = harness.capture_snapshot().expect("after cancel");

    let x0 = (ta_rect[0].floor() as i32).max(0) as u32;
    let y0 = (ta_rect[1].floor() as i32).max(0) as u32;
    let x1 = ((ta_rect[0] + ta_rect[2]).ceil() as u32).min(before.width());
    let y1 = ((ta_rect[1] + ta_rect[3]).ceil() as u32).min(before.height());
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut accent_min_y = u32::MAX;
    let mut accent_max_y = 0u32;
    let mut changed = 0usize;
    let mut accent_changed = 0usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let a = before.get_pixel(px, py).0;
            let b = after.get_pixel(px, py).0;
            let diff = (i32::from(a[0]) - i32::from(b[0])).abs()
                + (i32::from(a[1]) - i32::from(b[1])).abs()
                + (i32::from(a[2]) - i32::from(b[2])).abs();
            if diff > 18 {
                changed += 1;
                min_y = min_y.min(py);
                max_y = max_y.max(py);
                if i32::from(a[2]) > i32::from(a[0]) + 30 && i32::from(a[2]) > i32::from(a[1]) + 20 {
                    accent_changed += 1;
                    accent_min_y = accent_min_y.min(py);
                    accent_max_y = accent_max_y.max(py);
                }
            }
        }
    }
    assert!(changed > 0, "preedit must visibly paint inside TextArea");
    assert!(accent_changed > 0, "preedit underline must visibly paint inside TextArea");
    let underline_expected_y = ime_area[1] + ime_area[3];
    assert!(
        (f64::from(accent_min_y) - underline_expected_y).abs() <= 4.0
            && (f64::from(accent_max_y) - underline_expected_y).abs() <= 4.0,
        "painted preedit underline y-band ({accent_min_y}..={accent_max_y}) must align with ime_cursor_area bottom {underline_expected_y} ({ime_area:?})"
    );
}
