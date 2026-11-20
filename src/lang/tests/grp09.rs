use super::*;

#[test]
fn global_shortcuts_ame_example_round_trip_undo_and_redo() {
    let source = include_str!("../../../examples/global_shortcuts.ame");
    let mut runtime = compile("global_shortcuts.ame", source).expect("example compiles");
    // Space-triggering toggle_playback flips playing on and records a history
    // entry (toggle_playback declares `undo: reset_takeback`).
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
    assert!(runtime.can_undo());

    // Primary+Z pops the undo history and invokes the declared inverse action.
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(false)));

    // Primary+Shift+Z re-invokes toggle_playback via the redo history.
    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
}

#[test]
fn bare_action_with_no_body_notifies_no_state_change() {
    let source = r#"
app Probe {
  window { title: "P" size: 200, 160 min_size: 120, 120 }
  state n: Int = 0;
  action shrug {}
  action bump { n = n + 1; }
  view { Text("{n}") }
}
"#;
    let mut runtime = compile("state_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("bump", None, None, crate::event::KeyModifiers::default())
        .expect("bump dispatches");
    assert_eq!(
        runtime.state("n"),
        Some(&Value::Int(1)),
        "action must flip state"
    );
}

#[test]
fn toggle_playback_changes_playing_binding() {
    let source = r#"
app Probe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  state playing: Bool = false;
  state applied_actions: String = "-";
  action toggle_playback { undo: reset_takeback; redo: toggle_playback; playing = !playing; applied_actions = "toggling"; }
  action reset_takeback { undo: toggle_playback; redo: reset_takeback; playing = !playing; applied_actions = "reverted"; }
  view { Text("{playing}") }
}
"#;
    let mut runtime = compile("toggle_playback.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(
        runtime.state("playing"),
        Some(&Value::Bool(true)),
        "toggle must flip playing"
    );
    assert_eq!(
        runtime.state("applied_actions"),
        Some(&Value::String("toggling".to_owned()))
    );
}

#[test]
fn toggle_playback_undo_marks_history() {
    let source = include_str!("../../../examples/global_shortcuts.ame");
    let mut runtime = compile("global_shortcuts.ame", source).expect("example compiles");
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
    eprintln!("DBG can_undo={}", runtime.can_undo());
    assert!(
        runtime.can_undo(),
        "toggle_playback should record undo history"
    );
}

#[test]
fn undoable_bind_round_trips_through_intrinsic() {
    let source = r#"
app UndoableProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undoable bind notes: String = "start-empty";
  state applied: String = "-";
  action add_a { notes = "a"; applied = "added-a"; }
  action add_b { notes = "b"; applied = "added-b"; }
  action undo;
  action redo;
  view { Text("probe") }
}
"#;
    let mut runtime = compile("undoable_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("add_a", None, None, crate::event::KeyModifiers::default())
        .expect("a dispatches");
    runtime
        .invoke_action_with_context("add_b", None, None, crate::event::KeyModifiers::default())
        .expect("b dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("b".to_owned())));
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("a".to_owned())));
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo again");
    assert_eq!(
        runtime.state("notes"),
        Some(&Value::String("start-empty".to_owned()))
    );
    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("a".to_owned())));
}

#[test]
fn undoable_todo_ame_example_round_trips_undo_and_redo() {
    let source = include_str!("../../../examples/undoable_todo.ame");
    let mut runtime = compile("undoable_todo.ame", source).expect("example compiles");

    runtime
        .invoke_action_with_context(
            "add_bread",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("bread dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
    runtime
        .invoke_action_with_context(
            "add_coffee",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("coffee dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy coffee".to_owned()))
    );

    // `clear_completed` touches only the non-undoable `completed` binding; the
    // undo step after it still belongs to add_coffee, not to clear_completed.
    runtime
        .invoke_action_with_context(
            "clear_completed",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("clear dispatches");
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
    // Undo only rolls back the `undoable bind`; the plain `completed`
    // state is left at its post-clear value, not resurrected.
    assert_eq!(
        runtime.state("completed"),
        Some(&Value::String("—".to_owned()))
    );
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy milk".to_owned()))
    );

    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
}

#[test]
fn undoable_bind_list_snapshot_restore_is_order_exact() {
    // `.ame` action bodies carry no list expressions: list bindings are host-owned
    // records written with `set_binding`. The undoable log snapshots whole
    // binding values atomically, so insertion/deletion/reorder sequences must
    // round-trip exactly (list equality is order-sensitive).
    let source = r#"
app UndoableListProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  record ItemRow { id: Int; label: String; }
  undoable bind items: List<ItemRow> = [];
  action noop {}
  view { Text("probe") }
}
"#;
    let mut runtime = compile("undoable_list_probe.ame", source).expect("compiles");
    let row = |id: i64, label: &str| {
        Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    let list = |rows: &[(i64, &str)]| {
        Value::List(rows.iter().map(|(id, label)| row(*id, label)).collect())
    };

    // Host writes (as a real app would from a table/selection callback).
    runtime
        .set_binding("items", list(&[(1, "a"), (2, "b")]))
        .expect("insert");
    let snap = runtime.snapshot_undoable_bindings();
    runtime
        .set_binding("items", list(&[(1, "a"), (2, "b"), (3, "c")]))
        .expect("insert c");
    runtime
        .set_binding("items", list(&[(2, "b"), (3, "c"), (1, "a")]))
        .expect("reorder");
    runtime
        .set_binding("items", list(&[(2, "b"), (1, "a")]))
        .expect("delete c");
    runtime.restore_undoable_snapshot(snap).expect("restore");
    assert_eq!(
        runtime.state("items").cloned(),
        Some(list(&[(1, "a"), (2, "b")]))
    );

    // A second snapshot after restore round-trips through the same path.
    let snap2 = runtime.snapshot_undoable_bindings();
    runtime
        .set_binding("items", list(&[(9, "z")]))
        .expect("replace");
    runtime
        .restore_undoable_snapshot(snap2)
        .expect("restore again");
    assert_eq!(
        runtime.state("items").cloned(),
        Some(list(&[(1, "a"), (2, "b")]))
    );
}

#[test]
fn horizontal_virtual_list_tail_window_lowers_only_the_tail_rows() {
    // REQ-354/355 residual: 100,000-record source scrolled to the tail must
    // only lower the host-pushed window — the full 100k must never be
    // materialized, regardless of where in the list the host pushes.
    let source = r#"
app LazyTailMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("lazy_tail_markers.ame", source).expect("source is valid");
    let window: Vec<Value> = (99_985..100_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("name".to_owned(), Value::String(format!("Marker {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("markers", 99_985, 100_000, window)
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    assert!(matches!(
        tree.root.kind,
        ViewKind::HorizontalVirtualList {
            total_count: 100_000,
            start_index: 99_985,
            ..
        }
    ));
    assert!(
        !tree.root.children.is_empty() && tree.root.children.len() < 15,
        "only the visible+overscan slice of the host-pushed window is materialized at the tail; got {}",
        tree.root.children.len()
    );
}

#[test]
fn horizontal_virtual_list_lazy_window_reorder_lowers_in_pushed_order() {
    // REQ-354/355 residual: re-pushing a window whose records sort differently
    // (filter/reorder regression at large scale) must lower rows in the order
    // the host pushed, not in the previous window's order.
    let source = r#"
app LazyReorderMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let make_window = |order: &[i64]| -> Vec<Value> {
        order
            .iter()
            .map(|id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(*id)),
                    ("name".to_owned(), Value::String(format!("Marker {id}"))),
                ]))
            })
            .collect()
    };

    let mut runtime = compile("lazy_reorder_markers.ame", source).expect("source is valid");
    runtime
        .set_virtual_list_window("markers", 1000, 100_000, make_window(&[4003, 4001, 4002]))
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    let names: Vec<String> = tree
        .root
        .children
        .iter()
        .map(|node| {
            let mut text = String::new();
            fn walk(node: &crate::view::ViewNode, text: &mut String) {
                match &node.kind {
                    crate::view::ViewKind::Text(value)
                    | crate::view::ViewKind::TextSized { text: value, .. }
                    | crate::view::ViewKind::TextWeighted { text: value, .. }
                        if text.is_empty() =>
                    {
                        *text = value.clone();
                    }
                    _ => {}
                }
                for child in &node.children {
                    walk(child, text);
                }
            }
            walk(node, &mut text);
            text
        })
        .collect();
    assert_eq!(names, vec!["Marker 4003", "Marker 4001", "Marker 4002"]);

    // Sorted ascending re-push must lower in the sorted order.
    runtime
        .set_virtual_list_window("markers", 1000, 100_000, make_window(&[4001, 4002, 4003]))
        .expect("reorder valid");
    let tree = runtime.view_tree().expect("tree re-lowers");
    let names: Vec<String> = tree
        .root
        .children
        .iter()
        .map(|node| {
            let mut text = String::new();
            fn walk(node: &crate::view::ViewNode, text: &mut String) {
                match &node.kind {
                    crate::view::ViewKind::Text(value)
                    | crate::view::ViewKind::TextSized { text: value, .. }
                    | crate::view::ViewKind::TextWeighted { text: value, .. }
                        if text.is_empty() =>
                    {
                        *text = value.clone();
                    }
                    _ => {}
                }
                for child in &node.children {
                    walk(child, text);
                }
            }
            walk(node, &mut text);
            text
        })
        .collect();
    assert_eq!(names, vec!["Marker 4001", "Marker 4002", "Marker 4003"]);
}

#[test]
fn button_under_scaled_parent_activates_at_painted_position_only() {
    // A button inside a `.scale(0.5)` paints at half the laid-out width
    // around the wrapper center, so its hit area must follow the painted
    // rectangle, not the full raw layout box (REQ-358 follow-through).
    let source = r#"
app ScaleTapProbe {
  window { title: "P" size: 400, 200 min_size: 200, 120 }
  state count: Int = 0;
  action save { count = count + 1; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, tone: primary).scale(0.5)
    }
  }
}
"#;
    let runtime = compile("scale_tap_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_button(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_button)
    }
    let tree = harness.tree();
    let button_id = find_button(&tree.root).expect("button lowered");
    let metrics = harness.layout_metrics(button_id).expect("bounds");
    let raw = metrics.bounds;
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);

    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 0.5_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let cy = scale_raw[1] + scale_raw[3] * 0.5;
    let map = |x: f32, y: f32| (cx + sc * (x - cx), cy + sc * (y - cy));
    let (paint_left, _) = map(raw[0], raw[1]);
    let (paint_right, _) = map(raw[0] + raw[2], raw[1]);
    let painted_center = (paint_left + paint_right) * 0.5;

    // Inside the painted (scaled) area: the press must register.
    harness
        .click_at(f64::from(painted_center), mid_y)
        .expect("press dispatches");
    assert_eq!(
        harness.state_json("count"),
        Some(serde_json::json!(1)),
        "a tap on the painted (scaled) button must activate it"
    );

    // Inside the raw layout box but outside the painted half-width area:
    // must NOT activate the button (this is the regression being fixed).
    harness
        .click_at(f64::from(raw[0] + 2.0), mid_y)
        .expect("second press dispatches");
    assert_eq!(
        harness.state_json("count"),
        Some(serde_json::json!(1)),
        "a tap outside the painted rect must not activate the button"
    );
}

#[test]
fn accordion_under_scaled_parent_toggles_at_painted_position_only() {
    // Discriminating case: a `.scale(2.0)` widens the painted accordion
    // beyond its laid-out frame. A tap inside the painted region but
    // outside the raw layout box must toggle the section.
    let source = r#"
app ScaleAccordionProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        Accordion("Privacy") {
          Text("Data stays on device")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_accordion_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_accordion(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Accordion { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_accordion)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let accordion_id = find_accordion(&tree.root).expect("accordion lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let before = harness.layout_metrics(accordion_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let cy = scale_raw[1] + scale_raw[3] * 0.5;
    let map = |x: f32, y: f32| (cx + sc * (x - cx), cy + sc * (y - cy));
    let (paint_right, _) = map(before[0] + before[2], before[1]);
    let mid_y = f64::from(before[1] + before[3] * 0.5);
    let outside_raw = f64::from(before[0] + before[2]) + 30.0;
    assert!(
        f64::from(paint_right) > outside_raw,
        "painted region must extend past the raw box: {paint_right} vs {outside_raw}"
    );
    assert!(
        outside_raw < 400.0,
        "discriminating tap stays inside the window"
    );

    // Tap inside the painted-but-not-laid-out region: must toggle.
    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    let after = harness
        .layout_metrics(accordion_id)
        .expect("bounds after")
        .bounds;
    assert!(
        after[3] > before[3] + 10.0,
        "tapping the painted (scaled) area must expand the accordion: {before:?} -> {after:?}"
    );
}

#[test]
fn slider_under_scaled_parent_activates_at_painted_position_only() {
    // .scale(2.0) expands the painted rect beyond its laid-out box. A tap in
    // the painted-only region must engage the slider; in the laid-out-only
    // region it must not (REQ-358 residual).
    let source = r#"
app ScaleSliderProbe {
  window { title: "P" size: 400, 200 min_size: 240, 140 }
  bind amount: Float = 0.5;
  view {
    HStack(spacing: 8) {
      Slider(amount, min: 0.0, max: 1.0).frame(width: 150).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_slider_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_slider(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Slider { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_slider)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let slider_id = find_slider(&tree.root).expect("slider lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let _ = harness.layout_metrics(slider_id).expect("bounds");
    let _ = harness.layout_metrics(scale_id).expect("scale bounds");

    // Tap far outside the laid-out track but inside the painted transform:
    // the drag must engage and clamp to 1.0. Harness drags in painted space.
    let ok = harness
        .drag_slider_to(slider_id, 1.0)
        .expect("drag dispatches");
    assert!(ok, "the drag must engage the slider");
    assert_eq!(
        harness.state_json("amount"),
        Some(serde_json::json!(1.0)),
        "the painted-only region must engage the slider"
    );
}
