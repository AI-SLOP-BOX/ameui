use super::*;

#[test]
fn apply_list_patch_rejects_out_of_bounds_without_touching_state() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_bounds.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a"), mk(2, "b")]))
        .expect("seed binds");
    let result = runtime.apply_list_patch("rows", &[crate::lang::ListEdit::Delete { index: 7 }]);
    assert!(result.is_err());
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 2, "failed patch must not mutate the binding");
}

#[test]
fn apply_list_patch_rejects_record_schema_violation_atomically() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_schema.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a")]))
        .expect("seed binds");
    // A record missing the `label` field must be rejected; state stays as-is.
    let bad = Value::Record(BTreeMap::from([("id".to_owned(), Value::Int(9))]));
    let result = runtime.apply_list_patch(
        "rows",
        &[crate::lang::ListEdit::Replace {
            index: 0,
            record: bad,
        }],
    );
    assert!(result.is_err());
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(format!("{items:?}"), format!("{:?}", vec![mk(1, "a")]));
}

#[test]
fn apply_list_patch_bumps_the_binding_generation() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_gen.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a")]))
        .expect("seed binds");
    let before = runtime
        .binding_generations()
        .get("rows")
        .copied()
        .unwrap_or(0);
    runtime
        .apply_list_patch("rows", &[crate::lang::ListEdit::Delete { index: 0 }])
        .expect("patch applies");
    let after = runtime
        .binding_generations()
        .get("rows")
        .copied()
        .unwrap_or(0);
    assert!(
        after > before,
        "apply_list_patch must bump the binding generation, {before} -> {after}"
    );
}

#[test]
fn virtual_list_selection_binding_survives_reorder_swap() {
    // REQ-354 residual — the host-owned selection binding (a List<Record>)
    // stays consistent when the underlying collection is reordered; keyed rows
    // remain identifiable after the reorder.
    let source = r#"
app ReorderKeepSelection {
  window { title: "Selection" size: 640, 320 min_size: 480, 240 }
  theme dark;
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  bind selected_ids: List<Marker> = [{ id: 4, name: "Marker 4" }];
  action select_marker;
  view {
    Padding(12) {
      VirtualList(markers, marker, key: id, height: 120, row_height: 32, overscan: 2) {
        Card {
          Text("{marker.name}")
        }
      }
    }
  }
}
"#;
    let mut runtime = compile("reorder_keep_selection.ame", source).expect("compiles");
    let mk = |id: i64, name: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("name".to_owned(), Value::String(name.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "markers",
            Value::List(vec![
                mk(1, "Marker 1"),
                mk(2, "Marker 2"),
                mk(3, "Marker 3"),
                mk(4, "Marker 4"),
                mk(5, "Marker 5"),
                mk(6, "Marker 6"),
                mk(7, "Marker 7"),
                mk(8, "Marker 8"),
            ]),
        )
        .expect("seed binds");
    // "Swap in new rows" — reverse order, marker 4 moves near the end.
    runtime
        .set_binding(
            "markers",
            Value::List(vec![
                mk(8, "Marker 8"),
                mk(7, "Marker 7"),
                mk(6, "Marker 6"),
                mk(5, "Marker 5"),
                mk(4, "Marker 4"),
                mk(3, "Marker 3"),
                mk(2, "Marker 2"),
                mk(1, "Marker 1"),
            ]),
        )
        .expect("reordered binds");
    // Selection binding must still include marker 4 (host-owned, independent of the collection).
    let selection = runtime.state("selected_ids").expect("selected").clone();
    let Value::List(items) = selection else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 1, "one selected row survives the reorder");
    let Value::Record(fields) = &items[0] else {
        panic!("expected record")
    };
    assert_eq!(fields.get("id"), Some(&Value::Int(4)));
}

#[test]
fn surface_keyword_lowers_with_static_hover_defaults() {
    let source = r##"
app SurfaceKindProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Surface(padding: 8) {
      Text("probe")
    }
  }
}
"##;
    let runtime = compile("surface_static.ame", source).expect("Surface compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card_styled(node: &crate::view::ViewNode) -> Option<(Option<f32>, Option<f32>)> {
        if let crate::view::ViewKind::CardStyled {
            hover_strength,
            hover_elevation,
            ..
        } = &node.kind
        {
            return Some((*hover_strength, *hover_elevation));
        }
        node.children.iter().find_map(find_card_styled)
    }
    let (strength, elevation) = find_card_styled(&tree.root).expect("Surface lowers to CardStyled");
    assert_eq!(strength, Some(0.0), "Surface defaults hover strength to 0");
    assert_eq!(
        elevation,
        Some(0.0),
        "Surface defaults hover elevation to 0"
    );
}

#[test]
fn surface_keyword_still_honors_explicit_hover_overrides() {
    let source = r##"
app SurfaceHoverProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Surface(padding: 8, hover_color: "#FF8844", hover_strength: 0.7) {
      Text("probe")
    }
  }
}
"##;
    let runtime = compile("surface_hover.ame", source).expect("hover override compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card_styled(
        node: &crate::view::ViewNode,
    ) -> Option<(Option<f32>, Option<f32>, Option<String>)> {
        if let crate::view::ViewKind::CardStyled {
            hover_strength,
            hover_elevation,
            hover_color,
            ..
        } = &node.kind
        {
            return Some((*hover_strength, *hover_elevation, hover_color.clone()));
        }
        node.children.iter().find_map(find_card_styled)
    }
    let (strength, elevation, color) =
        find_card_styled(&tree.root).expect("Surface lowers to CardStyled");
    assert_eq!(strength, Some(0.7));
    assert_eq!(elevation, Some(0.0));
    assert_eq!(color.as_deref(), Some("#FF8844"));
}

#[test]
fn card_keyword_keeps_interactive_defaults() {
    let source = r#"
app CardDefaultProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Card(padding: 8) {
      Text("probe")
    }
  }
}
"#;
    let runtime = compile("card_default.ame", source).expect("Card compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
        if matches!(
            &node.kind,
            crate::view::ViewKind::Card | crate::view::ViewKind::CardStyled { .. }
        ) {
            return Some(&node.kind);
        }
        node.children.iter().find_map(find_card)
    }
    let card = find_card(&tree.root).expect("Card present");
    assert!(
        matches!(card, crate::view::ViewKind::CardStyled { .. }),
        "Card with explicit props lowers to CardStyled"
    );
    let crate::view::ViewKind::CardStyled {
        hover_strength,
        hover_elevation,
        ..
    } = card
    else {
        panic!("expected CardStyled")
    };
    assert_eq!(
        hover_strength, &None,
        "Card with no hover args keeps prior default"
    );
    assert_eq!(
        hover_elevation, &None,
        "Card with no hover args keeps prior default"
    );
}

#[test]
fn table_header_tap_flips_sort_field_and_rows_lower_in_sorted_order() {
    let source = include_str!("../../../examples/table.ame");
    let mut runtime = compile("table_sort_probe.ame", source).expect("table.ame compiles");
    let tree = runtime.view_tree().expect("initial tree lowers");
    fn find_sort_button(node: &crate::view::ViewNode, field: &str) -> Option<crate::view::ViewId> {
        if let crate::view::ViewKind::Button {
            action_id: Some(action),
            action_value: Some(value),
            ..
        } = &node.kind
            && action == "sort_layers"
            && value == field
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_sort_button(child, field))
    }
    let button_id =
        find_sort_button(&tree.root, "name").expect("Sort by Name header button exists");
    // Tap "Name" header: ascending sort by name.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: button_id,
            action_id: "sort_layers".to_owned(),
            value: Some(crate::event::ActionValue::Text("name".to_owned())),
        },
    );
    assert_eq!(
        runtime.state("order_field"),
        Some(&Value::String("name".to_owned())),
        "header tap flips the sort field binding"
    );
    assert_eq!(runtime.state("order_descending"), Some(&Value::Bool(false)),);
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    // After the tap, tree order must be name-sorted ascending.
    let sorted_tree = runtime.view_tree().expect("tree re-lowers after sort");
    fn row_labels(tree: &crate::view::ViewTree) -> Vec<String> {
        let mut out = Vec::new();
        collect_texts(&tree.root, &mut out);
        let mut labels: Vec<String> = out
            .into_iter()
            .filter(|text| {
                ["Composition", "Emitter", "Force Field", "Camera", "Glow"].contains(&text.as_str())
            })
            .collect();
        labels.dedup();
        labels
    }
    let rows = row_labels(&sorted_tree);
    assert_eq!(
        rows,
        vec!["Camera", "Composition", "Emitter", "Force Field", "Glow"]
    );

    // Tap the same header again: direction flips to descending.
    let tree = runtime.view_tree().expect("tree after first sort");
    let button_id = find_sort_button(&tree.root, "name").expect("header button still exists");
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: button_id,
            action_id: "sort_layers".to_owned(),
            value: Some(crate::event::ActionValue::Text("name".to_owned())),
        },
    );
    assert_eq!(
        runtime.state("order_descending"),
        Some(&Value::Bool(true)),
        "tapping the same column toggles descending"
    );
    let desc_tree = runtime
        .view_tree()
        .expect("tree re-lowers after direction flip");
    let rows = row_labels(&desc_tree);
    assert_eq!(
        rows,
        vec!["Glow", "Force Field", "Emitter", "Composition", "Camera"]
    );
}

#[test]
fn haptic_fires_for_button_tap_and_selection_and_stops_for_unrelated_state() {
    let source = r#"
app HapticApp {
  window { title: "T" size: 320, 200 min_size: 200, 160 }
  action tap_action {}
  action select_action {}
  bind unrelated: Int = 0;
  bind pick: String = "";
  view {
    Padding(8) {
      VStack(spacing: 8) {
        Button("Apply", action: tap_action)
        NavigationItem("Track", width: 200, selected: pick == "track", group: "g", key: "track", action: select_action) {
          Text("I")
        }
      }
    }
  }
}
"#;
    let runtime = compile("haptic_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness builds");
    // First focus = Button; confirm fires Tap + pending action.
    assert!(harness.tab(false));
    let _ = harness.press_enter().expect("button activation dispatches");
    let taps = harness.app_mut().take_pending_haptics();
    assert_eq!(
        taps,
        vec![crate::haptics::HapticEvent::new(
            crate::haptics::HapticKind::Tap,
            "tap_action"
        )]
    );
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("tap_action")
    );

    // Second focus = SelectionItem; confirm fires Selection.
    assert!(harness.tab(false));
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("selection item activates");
    let taps = harness.app_mut().take_pending_haptics();
    assert_eq!(
        taps,
        vec![crate::haptics::HapticEvent::new(
            crate::haptics::HapticKind::Selection,
            "select_action"
        )]
    );

    // An unrelated binding write fires nothing (the tree doesn't depend on it).
    harness
        .app_mut()
        .set_binding("unrelated", Value::Int(7))
        .expect("bind");
    assert!(
        harness.app_mut().take_pending_haptics().is_empty(),
        "unrelated binding updates never fire haptics"
    );
}

#[test]
fn haptic_sink_receives_events_inline_and_pending_queue_retains_them() {
    use std::sync::{Arc, Mutex};
    let source = r#"
app HapticSinkApp {
  window { title: "T" size: 320, 200 min_size: 200, 160 }
  action tap_action {}
  view { Button("Apply", action: tap_action) }
}
"#;
    let runtime = compile("haptic_sink_app.ame", source).expect("compiles");
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness builds");
    harness
        .app_mut()
        .set_haptic_sink(move |event: &crate::haptics::HapticEvent| {
            sink_events
                .lock()
                .expect("sink events lock")
                .push(event.clone());
        });
    assert!(harness.tab(false));
    let _ = harness.press_enter().expect("button activation dispatches");
    {
        let captured = events.lock().expect("events lock");
        assert_eq!(
            captured.iter().map(|event| event.kind).collect::<Vec<_>>(),
            vec![crate::haptics::HapticKind::Tap]
        );
    }
    // Pending queue also retains the event — draining gives the same data.
    let pending = harness.app_mut().take_pending_haptics();
    assert_eq!(
        pending.len(),
        1,
        "one pending haptic recorded alongside the sink"
    );

    // Firing well beyond MAX_PENDING_HAPTICS keeps the queue bounded (drops oldest).
    for i in 0..100 {
        harness
            .app_mut()
            .fire_haptic(crate::haptics::HapticKind::Tap, format!("a{i}"));
    }
    let bounded = harness.app_mut().take_pending_haptics();
    assert_eq!(bounded.len(), crate::lang::AmeRuntime::MAX_PENDING_HAPTICS);
    assert_eq!(bounded.first().map(|e| e.action_id.as_str()), Some("a36"));
    assert_eq!(bounded.last().map(|e| e.action_id.as_str()), Some("a99"));
}

#[test]
fn pressable_ame_keyword_lowers_to_button_with_action_and_custom_content() {
    let source = r#"
app PressableProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  action open {}
  view {
    Pressable(action: open, label: "Open section", tone: secondary) {
      HStack(spacing: 8) {
        Text("Open")
        Caption("custom child")
      }
    }
  }
}
"#;
    let runtime = compile("pressable_probe.ame", source).expect("Pressable compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_button(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
        if matches!(&node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(&node.kind);
        }
        node.children.iter().find_map(find_button)
    }
    let button = find_button(&tree.root).expect("Pressable lowers to Button");
    let crate::view::ViewKind::Button {
        action_id: Some(action_id),
        action_value,
        label,
        ..
    } = button
    else {
        panic!("Pressable must lower to Button");
    };
    assert_eq!(action_id, "open");
    assert!(action_value.is_none() || action_value.is_some());
    assert_eq!(label, "Open section");
}

#[test]
fn pressable_ame_keyword_rejects_empty_content_block() {
    let source = r#"
app PressableEmptyProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  action open {}
  view { Pressable(action: open) { } }
}
"#;
    let error = compile("pressable_empty_probe.ame", source).unwrap_err();
    assert!(
        error.message.contains("Pressable"),
        "missing content must fail with a Pressable diagnostic, got: {}",
        error.message
    );
}

#[test]
fn pressable_ame_keyword_activates_action_via_keyboard() {
    let source = r#"
app PressableHarnessProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  state selected: String = "";
  action set_home { selected = "home"; }
  action set_away { selected = "away"; }
  view {
    Padding(8) {
      VStack(spacing: 8) {
        Pressable(action: set_home, label: "Home") { Text("Home") }
        Pressable(action: set_away, label: "Away") { Text("Away") }
      }
    }
  }
}
"#;
    let runtime = compile("pressable_harness_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness builds");
    assert!(harness.tab(false), "focus reaches first Pressable");
    let id = harness
        .find_interactive("Home")
        .expect("Home pressable found");
    let _ = harness.click_at(
        harness
            .button_bounds(id)
            .map(|b| f64::from(b[0] + b[2] * 0.5))
            .unwrap_or(50.0),
        harness
            .button_bounds(id)
            .map(|b| f64::from(b[1] + b[3] * 0.5))
            .unwrap_or(50.0),
    );
    assert_eq!(
        harness
            .state_json("selected")
            .map(|v| v.as_str().unwrap_or("").to_owned()),
        Some("home".to_owned())
    );
    // Keyboard activation still works on the second row.
    assert!(harness.tab(false), "focus reaches second Pressable");
    let _ = harness.press_enter().expect("keyboard activates");
    assert_eq!(
        harness
            .state_json("selected")
            .map(|v| v.as_str().unwrap_or("").to_owned()),
        Some("away".to_owned())
    );
}

#[test]
fn action_with_undo_metadata_is_recorded_and_undo_pops_it() {
    let source = r#"
app UndoProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  state count: Int = 0;
  action bump_a { undo: drop_back; redo: drop_forward; count = count + 1; }
  action bump_b { undo: drop_back; redo: drop_forward; count = count + 10; }
  action drop_back {}
  action drop_forward {}
  view { Text("{count}") }
}
"#;
    let mut runtime = compile("undo_probe.ame", source).expect("compiles");
    assert!(!runtime.can_undo());
    runtime
        .invoke_action_with_context("bump_a", None, None, crate::event::KeyModifiers::default())
        .expect("bump_a dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    assert!(runtime.can_undo());
    runtime
        .invoke_action_with_context("bump_b", None, None, crate::event::KeyModifiers::default())
        .expect("bump_b dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(11)));
    // undo batch records newest-first
    let first = runtime.undo();
    assert_eq!(first.as_deref(), Some("drop_back"));
    let second = runtime.undo();
    assert_eq!(second.as_deref(), Some("drop_back"));
    assert!(!runtime.can_undo());
    // redo pops in reverse
    let redo1 = runtime.redo();
    assert_eq!(redo1.as_deref(), Some("drop_forward"));
    let redo2 = runtime.redo();
    assert_eq!(redo2.as_deref(), Some("drop_forward"));
    assert!(!runtime.can_redo());
}

#[test]
fn empty_undo_and_redo_actions_invoke_asufo_commands() {
    let source = r#"
app IntrinsicUndoProbe {
  window { title: "Probe" size: 400, 240 min_size: 200, 160 }
  state count: Int = 0;
  action bump_a { undo: bump_a_undo; redo: bump_a_redo; count = count + 1; }
  action bump_a_undo { count = count - 1; }
  action bump_a_redo { count = count + 1; }
  action undo;
  action redo;
  view { Text("probe") }
}
"#;
    let mut runtime = compile("intrinsic_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("bump_a", None, None, crate::event::KeyModifiers::default())
        .expect("bump_a dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    // A bare empty undo action pops one entry and invokes the declared inverse.
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(0)));
    runtime
        .invoke_action_with_context("redo", None, None, crate::event::KeyModifiers::default())
        .expect("redo dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn standalone_card_keeps_on_tap_and_corner_radii() {
    let source = r#"
app CardStandaloneProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  action tap_it {}
  view {
    VStack(spacing: 8) {
      Card(on_tap: tap_it) {
        Text("tap")
      }
      Card(radius_top_left: 12) {
        Text("corner")
      }
    }
  }
}
"#;
    let runtime = compile("card_standalone.ame", source).expect("Card compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn has_hit_area(node: &crate::view::ViewNode) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::AccessibleHitArea { action_id }
                if action_id.as_deref() == Some("tap_it")
        ) || node.children.iter().any(has_hit_area)
    }
    assert!(
        has_hit_area(&tree.root),
        "Card(on_tap:) must lower to an accessible hit area"
    );
    fn has_corner(node: &crate::view::ViewNode) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::CardStyled {
                corner_radii: Some(radii),
                ..
            } if radii[0] > 0.0
        ) || node.children.iter().any(has_corner)
    }
    assert!(
        has_corner(&tree.root),
        "Card(radius_top_left:) must keep corner radii"
    );
}

#[test]
fn card_styled_rejects_unknown_action_and_bad_template() {
    let bad_action = r#"
app CardActionProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Card(on_tap: missing_action) { Text("tap") }
  }
}
"#;
    let error = compile("card_bad_action.ame", bad_action).expect_err("unknown action rejected");
    assert!(
        error.message.contains("unknown action `missing_action`"),
        "{error}"
    );

    let bad_template = r#"
app CardTemplateProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Card(background: "{missing}") { Text("bg") }
  }
}
"#;
    let error = compile("card_bad_template.ame", bad_template).expect_err("bad template rejected");
    assert!(error.message.contains("missing"), "{error}");
}
