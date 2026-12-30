use super::*;

#[test]
fn vec2_pad_and_color_wheel_compile_and_drag_updates_coordinates() {
    let source = r#"
app TwoAxisProbe {
  window { title: "2D" size: 400, 300 min_size: 300, 200 }
  bind px: Float = 0.5;
  bind py: Float = 0.5;
  action moved;
  view {
    VStack(spacing: 8) {
      Vec2Pad(px, py, min: 0.0, max: 1.0, action: moved)
      ColorWheel(px, py, label: "Lift", action: moved)
    }
  }
}
"#;
    let runtime = compile("two_axis_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    assert!(
        harness
            .painted_nodes()
            .expect("painted")
            .iter()
            .any(|node| node.label.contains("Lift")),
        "color wheel label painted"
    );

    fn find_sliders(node: &crate::view::ViewNode, out: &mut Vec<crate::view::ViewId>) {
        if matches!(node.kind, crate::view::ViewKind::Slider { .. }) {
            out.push(node.id);
        }
        for child in &node.children {
            find_sliders(child, out);
        }
    }
    let mut sliders = Vec::new();
    find_sliders(&harness.tree().root, &mut sliders);
    assert_eq!(sliders.len(), 4, "two sliders per 2D widget");
    while harness.app_mut().take_pending_event().is_some() {}
    assert!(harness.drag_slider_to(sliders[0], 1.0).expect("x drag"));
    let x_event = harness
        .app_mut()
        .take_pending_event()
        .expect("x drag fires the moved action");
    assert_eq!(x_event.name, "moved");
    assert!(harness.drag_slider_to(sliders[1], 0.0).expect("y drag"));
    let y_event = harness
        .app_mut()
        .take_pending_event()
        .expect("y drag fires the moved action");
    assert_eq!(y_event.name, "moved");
}

#[test]
fn rejects_slider_and_vec2_bounds_that_overflow_f32() {
    let huge = "300000000000000000000000000000000000000.0";
    let slider = format!(
        r#"
app OverflowSlider {{
  window {{ title: "Overflow" size: 400, 300 min_size: 300, 200 }}
  bind value: Float = 0.0;
  action changed;
  view {{
    Slider(value, min: -{huge}, max: {huge}, action: changed)
  }}
}}
"#
    );
    assert!(compile("overflow_slider.ame", &slider).is_err());

    let vec2 = format!(
        r#"
app OverflowVec2 {{
  window {{ title: "Overflow" size: 400, 300 min_size: 300, 200 }}
  bind x: Float = 0.0;
  bind y: Float = 0.0;
  action moved;
  view {{
    Vec2Pad(x, y, min: -{huge}, max: {huge}, action: moved)
  }}
}}
"#
    );
    assert!(compile("overflow_vec2.ame", &vec2).is_err());
}

#[test]
fn timeline_keyframe_move_fires_ame_action() {
    let source = r#"
app TimelineKfDemo {
  window { title: "T" size: 640, 200 min_size: 400, 160 }
  record Key { time: Float; label: String; }
  bind playhead: Float = 0.0;
  bind markers: List<Key> = [
    { time: 2.0, label: "A" },
    { time: 5.0, label: "B" }
  ];
  action kf_moved;
  view {
    Timeline(playhead, duration: 10.0, markers: markers, on_keyframe_move: kf_moved)
  }
}
"#;
    let runtime = compile("timeline_kf_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 200,
        },
    )
    .expect("harness builds");
    fn find_timeline(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Timeline { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_timeline)
    }
    let tl = find_timeline(&harness.tree().root).expect("timeline node");
    let painted = harness.painted_nodes().expect("painted");
    let node = painted
        .iter()
        .find(|node| node.id == tl)
        .expect("painted timeline");
    let [tx, ty, tw, _] = node.bounds;
    let from = (f64::from(tx) + f64::from(tw) * 0.20, f64::from(ty) + 8.0);
    let to = (f64::from(tx) + f64::from(tw) * 0.40, f64::from(ty) + 8.0);
    // Drain startup actions, then drag the marker flag toward a later time.
    while harness.app_mut().take_pending_event().is_some() {}
    let moved = harness.drag_timeline(from, to).expect("drag dispatches");
    assert!(moved, "marker drag engaged");
    let fired = harness
        .app_mut()
        .take_pending_event()
        .expect("keyframe move action fired");
    assert_eq!(fired.name, "kf_moved");
}

#[test]
fn node_graph_node_move_and_wire_connect_actions_fire() {
    let source = r#"
app NodeDemo {
  window { title: "Nodes" size: 640, 400 min_size: 400, 240 }
  record Node { id: Int; label: String; x: Float; y: Float; }
  bind nodes: List<Node> = [
    { id: 1, label: "Source", x: 0.0, y: 0.0 },
    { id: 2, label: "Blend", x: 120.0, y: 0.0 }
  ];
  action node_moved;
  action wire_connected;
  view {
    NodeGraph(nodes, on_move: node_moved, on_connect: wire_connected)
  }
}
"#;
    let runtime = compile("node_graph_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 400,
        },
    )
    .expect("harness builds");
    while harness.app_mut().take_pending_action().is_some() {}

    let source_node = harness.find_button("Source").expect("node button");
    let [x, y, w, h] = harness.button_bounds(source_node).expect("node bounds");
    harness
        .click(f64::from(x + w * 0.5), f64::from(y + h * 0.5))
        .expect("node click dispatches");
    let fired = harness
        .app_mut()
        .take_pending_event()
        .expect("node move action fired");
    assert_eq!(fired.name, "node_moved");

    let connect = harness.find_button("Connect").expect("connect button");
    let [x, y, w, h] = harness.button_bounds(connect).expect("connect bounds");
    harness
        .click(f64::from(x + w * 0.5), f64::from(y + h * 0.5))
        .expect("connect click dispatches");
    let fired = harness
        .app_mut()
        .take_pending_event()
        .expect("wire connect action fired");
    assert_eq!(fired.name, "wire_connected");
}

#[test]
fn split_pane_inside_scroll_view_does_not_inflate_root() {
    let source = r#"
app SplitScroll {
  window { title: "S" size: 400, 300 min_size: 300, 200 }
  bind ratio: Float = 0.5;
  action resized;
  view {
    ScrollView(300) {
      SplitPane(Vertical, ratio, action: resized) {
        Text("tall content").frame(height: 1200)
        Text("side")
      }
    }
  }
}
"#;
    let runtime = compile("split_scroll_probe.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness");
    let root = harness.tree().root.id;
    let metrics = harness.layout_metrics(root).expect("root metrics");
    assert!(
        metrics.bounds[3] <= 301.0,
        "root height must stay within viewport, got {}",
        metrics.bounds[3]
    );
}

#[test]
fn virtual_list_source_ordinal_stays_zero_across_hot_rebuilds() {
    let source = r#"
app StableOrdinal {
  window { title: "Stable" size: 400, 300 min_size: 300, 200 }
  record Row { id: Int; }
  bind rows: List<Row> = [];
  bind extra: Float = 0.0;
  view {
    VStack(spacing: 4) {
      VirtualList(rows, row, key: id, height: 120, row_height: 20, overscan: 1) { Text("{row.id}") }
      Text("{extra}")
    }
  }
}
"#;
    let mut runtime = compile("stable_ordinal.ame", source).expect("compiles");
    let rows: Vec<Value> = (0..8)
        .map(|id| {
            Value::Record(std::collections::BTreeMap::from([(
                "id".to_owned(),
                Value::Int(id),
            )]))
        })
        .collect();
    runtime.set_binding("rows", Value::List(rows)).unwrap();

    let first = runtime.view_tree().expect("first tree");
    let find_source_id = |tree: &crate::view::ViewTree| -> Option<String> {
        fn walk(node: &crate::view::ViewNode, out: &mut Option<String>) {
            if let crate::view::ViewKind::VirtualList { source_id, .. } = &node.kind {
                *out = source_id.clone();
            }
            for child in &node.children {
                walk(child, out);
            }
        }
        let mut out = None;
        walk(&tree.root, &mut out);
        out
    };
    let first_id = find_source_id(&first).expect("source id");
    assert_eq!(first_id, "ame-vl-0-0");

    // An unrelated binding change rebuilds the tree; the ordinal must not drift.
    runtime.set_binding("extra", Value::Float(1.0)).unwrap();
    let second = runtime.view_tree().expect("second tree");
    assert_eq!(find_source_id(&second), Some(first_id));
}

#[test]
fn horizontal_virtual_list_explicit_id_is_stable_in_view_tree() {
    let source = r#"
app HorizontalVirtualListProbe {
  window { title: "HorizontalVirtualListProbe" size: 600, 200 min_size: 320, 120 }
  record Item { id: String; label: String; }
  bind items: List<Item> = [];
  action pick;
  view {
    HorizontalVirtualList(items, item, key: id, width: 400, height: 32, item_width: auto, overscan: 4, id: "item_list") {
      Button("{item.label}", action: pick)
    }
  }
}
"#;
    let mut runtime = compile("horizontal_virtual_list.ame", source).expect("compiles");
    let items: Vec<Value> = (0..4)
        .map(|id| {
            Value::Record(std::collections::BTreeMap::from([
                ("id".to_owned(), Value::String(format!("r{id}"))),
                ("label".to_owned(), Value::String(format!("Row {id}"))),
            ]))
        })
        .collect();
    runtime.set_binding("items", Value::List(items)).unwrap();

    fn find_source_id(tree: &crate::view::ViewTree) -> Option<String> {
        fn walk(node: &crate::view::ViewNode, out: &mut Option<String>) {
            if let crate::view::ViewKind::HorizontalVirtualList { source_id, .. } = &node.kind {
                *out = source_id.clone();
            }
            for child in &node.children {
                walk(child, out);
            }
        }
        let mut out = None;
        walk(&tree.root, &mut out);
        out
    }

    let first = runtime.view_tree().expect("tree builds");
    assert_eq!(
        find_source_id(&first),
        Some("item_list".to_owned()),
        "HorizontalVirtualList must carry its explicit id (REQ-409)"
    );
    // The identifier stays stable across a rebuild triggered by an unrelated
    // binding change.
    runtime.set_binding("extra", Value::Float(1.0)).ok();
    let second = runtime.view_tree().expect("tree rebuilds");
    assert_eq!(find_source_id(&second), Some("item_list".to_owned()));
}

#[test]
fn split_pane_ratio_out_of_range_is_clamped_at_lowering() {
    // REQ-474: a hostile/corrupted ratio binding must never take down the
    // whole view tree. Lowering clamps the value used by View::SplitPane while
    // leaving the host-owned binding value itself untouched.
    let source = r#"
app SplitRatioClampProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind r: Float = 1.5;
  action resized;
  view {
    SplitPane(Horizontal, r, action: resized) {
      Text("Left")
      Text("Right")
    }
  }
}
"#;
    let mut runtime = compile("split_ratio_clamp_probe.ame", source).expect("compiles");

    fn lowered_ratio(tree: &crate::view::ViewTree) -> Option<f32> {
        fn walk(node: &crate::view::ViewNode) -> Option<f32> {
            if let ViewKind::SplitPane { ratio, .. } = node.kind {
                return Some(ratio);
            }
            node.children.iter().find_map(walk)
        }
        walk(&tree.root)
    }

    for value in [1.5_f64, -0.5, 0.0] {
        runtime
            .set_binding("r", Value::Float(value))
            .unwrap_or_else(|error| panic!("r={value} must be accepted by set_binding: {error}"));
        let tree = runtime
            .view_tree()
            .unwrap_or_else(|error| panic!("r={value} must still build a view tree: {error}"));
        let ratio = lowered_ratio(&tree).expect("split pane lowered");
        assert!(ratio.is_finite(), "r={value} produced a non-finite ratio");
        assert!(
            (0.05..=0.95).contains(&ratio),
            "r={value} produced out-of-range ratio {ratio}"
        );
        // The declared binding value is unchanged by the clamp.
        assert_eq!(runtime.state("r"), Some(&Value::Float(value)));
    }
}

#[test]
fn text_field_secure_option_lowers_to_password_with_reveal() {
    // REQ-475: `secure: true` is DSL sugar for a masked TextField whose
    // built-in reveal control is enabled. The binding itself stays plaintext.
    let source = r#"
app SecureProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind pw: String = "s3cret";
  view {
    TextField(pw, "Password", secure: true)
  }
}
"#;
    let runtime = compile("secure_probe.ame", source).expect("compiles");
    assert_eq!(
        runtime.state("pw"),
        Some(&Value::String("s3cret".to_owned()))
    );
    let tree = runtime.view_tree().expect("view tree builds");

    fn find_text_field(node: &crate::view::ViewNode) -> Option<(bool, bool)> {
        if let ViewKind::TextField {
            password,
            allow_reveal,
            ..
        } = node.kind
        {
            return Some((password, allow_reveal));
        }
        node.children.iter().find_map(find_text_field)
    }

    let (password, allow_reveal) = find_text_field(&tree.root).expect("TextField in view tree");
    assert!(password, "secure: true must mask rendered text");
    assert!(
        allow_reveal,
        "secure: true must enable the built-in show/hide control"
    );
}

#[test]
fn radio_group_lowers_to_tone_switched_buttons() {
    let source = r#"
app RadioProbe {
  window { title: "R" size: 400, 300 min_size: 300, 200 }
  bind choice: String = "b";
  action picked;
  view {
    RadioGroup(choice, action: picked) {
      Radio("a", "Alpha")
      Radio("b", "Beta")
      Radio("c", "Gamma")
    }
  }
}
"#;
    let runtime = compile("radio_probe.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("lowers to view tree");

    #[derive(Debug)]
    struct RadioButton {
        label: String,
        action_value: Option<String>,
        selected: bool,
        group: Option<String>,
    }
    fn collect_radio_buttons(node: &crate::view::ViewNode, out: &mut Vec<RadioButton>) {
        if let ViewKind::Button {
            label,
            action_value,
            selection_group,
            selected,
            ..
        } = &node.kind
        {
            out.push(RadioButton {
                label: label.clone(),
                action_value: action_value.clone(),
                selected: *selected,
                group: selection_group.clone(),
            });
        }
        for child in &node.children {
            collect_radio_buttons(child, out);
        }
    }
    let mut buttons = Vec::new();
    collect_radio_buttons(&tree.root, &mut buttons);

    assert_eq!(buttons.len(), 3, "one button per Radio");
    assert_eq!(buttons[0].label, "Alpha");
    assert_eq!(buttons[1].label, "Beta");
    assert_eq!(buttons[2].label, "Gamma");
    assert_eq!(buttons[0].action_value.as_deref(), Some("a"));
    assert_eq!(buttons[1].action_value.as_deref(), Some("b"));
    assert_eq!(buttons[2].action_value.as_deref(), Some("c"));
    assert_eq!(
        buttons.iter().filter(|button| button.selected).count(),
        1,
        "exactly one radio is selected (REQ-476)"
    );
    assert!(
        buttons[1].selected,
        "the bound radio id is the selected one"
    );
    assert!(
        buttons
            .iter()
            .all(|b| b.group.as_deref() == Some("radio:choice")),
        "all radios share one selection group for exclusive/arrow-key navigation"
    );

    fn find_radio_group(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if node.accessibility.as_ref().and_then(|a| a.role)
            == Some(crate::view::AccessibilityRole::RadioGroup)
        {
            return Some(node);
        }
        node.children.iter().find_map(find_radio_group)
    }
    let group_node = find_radio_group(&tree.root).expect("RadioGroup accessibility role");
    assert_eq!(
        group_node
            .accessibility
            .as_ref()
            .and_then(|a| a.name.as_deref()),
        Some("choice")
    );
    assert_eq!(group_node.children.len(), 3);
    for (child, expected_label) in group_node.children.iter().zip(["Alpha", "Beta", "Gamma"]) {
        let a11y = child
            .accessibility
            .as_ref()
            .expect("RadioButton accessibility properties");
        assert_eq!(a11y.role, Some(crate::view::AccessibilityRole::RadioButton));
        assert_eq!(a11y.name.as_deref(), Some(expected_label));
    }

    let mut renderer = crate::widgets::WidgetRenderer::new();
    let update =
        renderer.accessibility_tree_update(&tree, "RadioProbe", &std::collections::HashMap::new());
    let has_radio_group = update
        .nodes
        .iter()
        .any(|(_, node)| node.role() == accesskit::Role::RadioGroup);
    assert!(
        has_radio_group,
        "AccessKit tree must contain Role::RadioGroup"
    );
    let radio_nodes: Vec<_> = update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role() == accesskit::Role::RadioButton)
        .collect();
    assert_eq!(
        radio_nodes.len(),
        3,
        "AccessKit tree must contain 3 RadioButtons"
    );
    assert_eq!(radio_nodes[0].label(), Some("Alpha"));
    assert_eq!(radio_nodes[0].toggled(), Some(accesskit::Toggled::False));
    assert_eq!(radio_nodes[1].label(), Some("Beta"));
    assert_eq!(radio_nodes[1].toggled(), Some(accesskit::Toggled::True));
    assert_eq!(radio_nodes[2].label(), Some("Gamma"));
    assert_eq!(radio_nodes[2].toggled(), Some(accesskit::Toggled::False));
    assert!(radio_nodes[0].supports_action(accesskit::Action::Click));
    assert!(radio_nodes[0].supports_action(accesskit::Action::Focus));

    let semantics = crate::semantic_export::semantic_tree(&tree, 1.0);
    let json = serde_json::to_string(&semantics).expect("serialize semantic export");
    assert!(
        json.contains("\"radio_group\""),
        "semantic export must include radio_group"
    );
    assert!(
        json.contains("\"radio_button\""),
        "semantic export must include radio_button"
    );
}

/// REQ-488 pin: `read_only: true` on TextField/TextArea must compile, reach the
/// view tree, and keep the bound value intact when the harness types into it.
/// The DSL used to reject `read_only` as an unknown option, which this pin
/// catches at the very first `compile` call.
#[test]
fn read_only_text_inputs_compile_and_reject_typing() {
    let source = r#"
app ReadOnlyProbe {
  window { title: "RO" size: 420, 260 min_size: 240, 160 }
  bind title: String = "fixed";
  bind notes: String = "pinned";
  view {
    VStack(spacing: 8) {
      TextField(title, "Read-only title", read_only: true)
      TextArea(notes, "Read-only notes", 120, read_only: true)
    }
  }
}
"#;
    let runtime = compile("read_only_probe.ame", source).expect("read_only DSL option compiles");
    let tree = runtime.view_tree().expect("view tree builds");

    fn collect_read_only(node: &crate::view::ViewNode, out: &mut Vec<bool>) {
        match &node.kind {
            ViewKind::TextField { read_only, .. } | ViewKind::TextArea { read_only, .. } => {
                out.push(*read_only);
            }
            _ => {}
        }
        for child in &node.children {
            collect_read_only(child, out);
        }
    }
    let mut flags = Vec::new();
    collect_read_only(&tree.root, &mut flags);
    assert_eq!(
        flags,
        vec![true, true],
        "both text inputs must carry the read_only flag in the view tree"
    );

    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 260,
        },
    )
    .expect("harness builds");
    assert!(
        !harness
            .type_text_in_field("Read-only title", "X")
            .expect("typing into read-only TextField is handled"),
        "read-only TextField must not accept typed text"
    );
    assert!(
        !harness
            .type_text_in_field("Read-only notes", "Y")
            .expect("typing into read-only TextArea is handled"),
        "read-only TextArea must not accept typed text"
    );
    assert_eq!(
        harness.app().state("title"),
        Some(&Value::String("fixed".to_owned())),
        "read-only TextField binding is unchanged"
    );
    assert_eq!(
        harness.app().state("notes"),
        Some(&Value::String("pinned".to_owned())),
        "read-only TextArea binding is unchanged"
    );
}
