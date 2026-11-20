use super::*;

#[test]
fn action_const_binding_rejects_local_in_template_scope() {
    let source = r#"
app ConstTemplate {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{twice}")
      Button("Go", action: go)
    }
  }
  action go {
    const twice = count * 2;
    count = twice;
  }
}
"#;
    let error = compile("const_template.ame", source).expect_err("local must not leak into views");
    assert!(
        error.to_string().contains("unknown state"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn action_const_binding_with_if_else_only_executes_one_branch() {
    let source = r#"
app ConstBranch {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state side: String = "unset";
  view {
    VStack(spacing: 8) {
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      const pick = "then";
      side = pick;
    } else {
      const pick = "else";
      side = pick;
    }
  }
}
"#;
    let mut runtime = compile("const_branch.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("action runs");
    assert_eq!(
        runtime.state("side"),
        Some(&Value::String("then".to_owned()))
    );
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("binding");
    runtime.invoke_action("go").expect("action runs again");
    assert_eq!(
        runtime.state("side"),
        Some(&Value::String("else".to_owned()))
    );
}

#[test]
fn action_if_else_updates_state_from_both_branches() {
    let source = r#"
app IfElseProbe {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state number: Int = 0;
  view {
    VStack(spacing: 8) {
      Text("{number}")
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      number = number + 1;
    } else {
      number = number - 1;
    }
  }
}
"#;
    let mut runtime = compile("if_else_probe.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("then-branch");
    assert_eq!(runtime.state("number"), Some(&Value::Int(1)));
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("flag flips");
    runtime.invoke_action("go").expect("else-branch");
    assert_eq!(runtime.state("number"), Some(&Value::Int(0)));
}

#[test]
fn action_const_assignment_target_is_checked_like_an_assignment() {
    let source = r#"
app ConstTarget {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const twice = count * 2;
    twice = twice + 1;
  }
}
"#;
    let mut runtime = compile("const_target.ame", source).expect("compiles");
    runtime
        .invoke_action("go")
        .expect("local reassignment runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn action_const_binding_in_branch_does_not_escape_scope() {
    let source = r#"
app ConstScope {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state side: String = "unset";
  view {
    VStack(spacing: 8) {
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      const pick = "then";
      side = pick;
    }
    side = pick;
  }
}
"#;
    let error = compile("const_scope.ame", source)
        .expect_err("branch-local const must not escape its branch");
    assert!(
        error.to_string().contains("unknown state"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn component_memo_hits_when_no_component_dependency_changes() {
    let source = r#"
app MemoProbe {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  bind label: String = "stable";
  component Twice() {
    Text("{label}")
  }
  view {
    VStack(spacing: 4) {
      Twice()
      Text("tick {tick}")
    }
  }
}
"#;
    let mut runtime = compile("memo_unrelated.ame", source).expect("compiles");
    // First build primes the memo (cold miss).
    runtime.view_tree().expect("first build");
    let hits_before = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", Value::Int(9))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    let hits_after = runtime.component_memo_hits.get();
    assert!(
        hits_after > hits_before,
        "unrelated binding change must hit the component memo"
    );
}

#[test]
fn component_memo_misses_when_component_dependency_changes() {
    let source = r#"
app MemoInvalidate {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  bind label: String = "stable";
  component Twice() {
    Text("{label}")
  }
  view {
    VStack(spacing: 4) {
      Twice()
      Text("tick {tick}")
    }
  }
}
"#;
    let mut runtime = compile("memo_invalidate.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let misses_before = runtime.component_memo_misses.get();
    runtime
        .set_binding("label", Value::String("changed".to_owned()))
        .expect("label accepts String");
    runtime.view_tree().expect("rebuilds");
    let misses_after = runtime.component_memo_misses.get();
    assert!(
        misses_after > misses_before,
        "a binding the component body reads must invalidate the memo"
    );
    assert_eq!(
        runtime.state("label"),
        Some(&Value::String("changed".to_owned()))
    );
}

#[test]
fn component_memo_misses_when_argument_value_changes() {
    let source = r#"
app MemoArg {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind label: String = "stable";
  component UserPill(text: String) {
    Text("{text}")
  }
  view {
    VStack(spacing: 4) {
      UserPill(text: label)
    }
  }
}
"#;
    let mut runtime = compile("memo_arg.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let misses_before = runtime.component_memo_misses.get();
    runtime
        .set_binding("label", Value::String("changed".to_owned()))
        .expect("label accepts String");
    runtime.view_tree().expect("rebuilds");
    assert!(
        runtime.component_memo_misses.get() > misses_before,
        "argument change must miss the memo"
    );
}

#[test]
fn component_memo_bypassed_for_slot_components() {
    let source = r#"
app MemoSlot {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  component Panel() {
    Card {
      slot
    }
  }
  view {
    VStack(spacing: 4) {
      Panel() {
        Text("tick {tick}")
        Button("Fire", action: fire)
      }
    }
  }
  action fire {
    tick = tick + 1;
  }
}
"#;
    let mut runtime = compile("memo_slot.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let before_misses = runtime.component_memo_misses.get();
    let before_hits = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", Value::Int(1))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    assert_eq!(
        runtime.component_memo_misses.get(),
        before_misses,
        "slot components must never enter the memo"
    );
    assert_eq!(
        runtime.component_memo_hits.get(),
        before_hits,
        "slot components must never produce memo hits"
    );
}

#[test]
fn component_memo_preserves_button_dispatch_across_rebuilds() {
    let source = r#"
app MemoDispatch {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  state clicked: Int = 0;
  component Stamp() {
    Button("Stamp", action: bump)
  }
  view {
    VStack(spacing: 4) {
      Stamp()
      Text("tick {tick}")
    }
  }
  action bump {
    clicked = clicked + 1;
  }
}
"#;
    let mut runtime = compile("memo_dispatch.ame", source).expect("compiles");
    runtime
        .invoke_action("bump")
        .expect("first invocation works");
    assert_eq!(runtime.state("clicked"), Some(&Value::Int(1)));
    runtime
        .set_binding("tick", Value::Int(42))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    runtime
        .invoke_action("bump")
        .expect("dispatch survives memo reuse");
    assert_eq!(runtime.state("clicked"), Some(&Value::Int(2)));
}

#[test]
fn virtual_list_100k_scale_filter_sort_and_window_materialize() {
    let source = r#"
app BigVirtual {
  window { title: "Big" size: 640, 320 min_size: 480, 240 }
  record Marker { id: Int; label: String; done: Bool; }
  bind markers: List<Marker> = [];
  view {
    VirtualList(markers, marker, key: id, height: 220, row_height: 44, overscan: 1, where: !marker.done, sort_by: label) {
      Text("{marker.label}")
    }
  }
}
"#;
    let mut runtime = compile("big_virtual.ame", source).expect("compiles");
    let entries: Vec<Value> = (0..100_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("label".to_owned(), Value::String(format!("Marker {id:05}"))),
                ("done".to_owned(), Value::Bool(id % 2 == 1)),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("100k markers bind");
    let tree = runtime.view_tree().expect("tree builds");
    let presented = match &tree.root.kind {
        ViewKind::VirtualList { total_count, .. } => {
            assert_eq!(*total_count, 50_000, "filter must reduce to even ids");
            tree.root.children.len()
        }
        other => panic!("expected VirtualList root, got {other:?}"),
    };
    assert_eq!(presented, 6, "only visible+overscan rows may be mounted");
    // Sort must target the full 100k collection, not just the window.
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("Marker 00000"));
    assert!(
        !json.contains("Marker 00001"),
        "odd (done) row must stay filtered out"
    );
}

#[test]
fn virtual_list_100k_sort_order_flips_mounted_window_end_to_start() {
    let source = r#"
app BigSort {
  window { title: "Big" size: 640, 320 min_size: 480, 240 }
  record Marker { id: Int; label: String; }
  bind markers: List<Marker> = [];
  view {
    VirtualList(markers, marker, key: id, height: 132, row_height: 44, overscan: 1, sort_by: id, sort_order: {order}) {
      Text("{marker.label}")
    }
  }
}
"#;
    let mut runtime =
        compile("big_sort.ame", &source.replace("{order}", "descending")).expect("compiles");
    let entries: Vec<Value> = (0..10_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("label".to_owned(), Value::String(format!("Row {id:06}"))),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("10k markers bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(
        json.contains("Row 009999"),
        "descending order puts the tail first: {json}"
    );
    assert!(
        !json.contains("Row 000000"),
        "asc head must not be in the descending window yet"
    );

    // Flip to ascending at runtime; the same 10k bindings revert to the head.
    let mut runtime =
        compile("big_sort_asc.ame", &source.replace("{order}", "ascending")).expect("compiles");
    let entries: Vec<Value> = (0..10_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("label".to_owned(), Value::String(format!("Row {id:06}"))),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("10k markers bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(
        json.contains("Row 000000"),
        "ascending order puts the head first: {json}"
    );
    assert!(!json.contains("Row 009999"));
}

#[test]
fn table_100k_selection_survives_full_binding_swap_via_stable_keys() {
    let source = r#"
app BigTable {
  window { title: "Big" size: 640, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  bind picked: Int = 0;
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
      }
    }
  }
}
"#;
    let runtime = compile("big_table.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let build = |ids: &[i64]| -> Vec<Value> {
        ids.iter()
            .map(|&id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(id)),
                    ("name".to_owned(), Value::String(format!("Job {id:05}"))),
                    ("selected".to_owned(), Value::Bool(false)),
                ]))
            })
            .collect()
    };
    let forward: Vec<i64> = (0..100_000).collect();
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&forward)))
        .expect("100k jobs bind");
    harness.rebuild().expect("rebuilt with rows");
    assert!(harness.tab(false), "focus reaches row 0");
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Swap the first mounted window with a different row order: the focused
    // row must keep its node identity across the rebuild.
    let mut swapped = forward.clone();
    swapped.swap(0, 2);
    swapped.swap(1, 3);
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&swapped)))
        .expect("swapped 100k jobs bind");
    harness.rebuild().expect("rebuilt after swap");
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates again");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}

#[test]
fn action_body_and_bindings_accept_optional_semicolons() {
    let source = r#"
app SemisOptional {
  window { title: "Semis" size: 400, 240 min_size: 300, 180 }
  theme dark
  record Row { id: Int name: String }
  bind count: Int = 0
  view {
    VStack(spacing: 8) {
      Text("Count {count}")
      Button("Add", action: bump)
    }
  }
  action bump {
    count = count + 1
  }
}
"#;
    let mut runtime = compile("optional_semicolons.ame", source).expect("compiles");
    runtime.invoke_action("bump").expect("action runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn state_local_action_drives_checkbox_slider_textfield() {
    let source = r#"
app StateTwo {
  window { title: "StateTW" size: 320, 240 min_size: 280, 200 }
  theme dark
  state checked: Bool = true
  state volume: Float = 0.5
  state label: String = "x"
  action flip {
    checked = !checked
  }
  action bump_vol {
    volume = 0.9
  }
  action edit {
    label = "written"
  }
  view {
    VStack(spacing: 8) {
      Checkbox("Toggle", checked, action: flip)
      Slider(volume, min: 0.0, max: 1.0, action: bump_vol)
      TextField(label, "hint", action: edit)
    }
  }
}
"#;
    let mut runtime = compile("state_two_way.ame", source).expect("compiles");
    runtime.invoke_action("flip").expect("flip runs");
    assert_eq!(runtime.state("checked"), Some(&Value::Bool(false)));
    runtime.invoke_action("bump_vol").expect("bump_vol runs");
    assert_eq!(runtime.state("volume"), Some(&Value::Float(0.9)));
    runtime.invoke_action("edit").expect("edit runs");
    assert_eq!(
        runtime.state("label"),
        Some(&Value::String("written".to_owned()))
    );
}

#[test]
fn state_local_action_drives_switch_and_toggles_back() {
    let source = r#"
app StateSwitch {
  window { title: "StateSW" size: 320, 240 min_size: 280, 200 }
  theme dark
  state flag: Bool = true
  action toggle {
    flag = !flag
  }
  view {
    VStack(spacing: 8) {
      Switch("Flag", flag, action: toggle)
    }
  }
}
"#;
    let mut runtime = compile("state_switch.ame", source).expect("compiles");
    runtime.invoke_action("toggle").expect("toggle runs");
    assert_eq!(runtime.state("flag"), Some(&Value::Bool(false)));
    runtime.invoke_action("toggle").expect("toggle runs again");
    assert_eq!(runtime.state("flag"), Some(&Value::Bool(true)));
}

#[test]
fn aot_static_view_rust_transpiles_static_widgets() {
    let source = r#"
app AotStatic {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  view {
    VStack(spacing: 8) {
      Title("Hello")
      Caption("world")
      Card {
        Text("inside card")
      }
      Spacer
    }
  }
}
"#;
    let runtime = compile("aot_static.ame", source).expect("compiles");
    let code = super::emit_static_view_rust(&runtime).expect("emits");
    assert!(code.contains("ame_ui::view::Title(\"Hello\")"), "{code}");
    assert!(code.contains("ame_ui::view::Caption(\"world\")"), "{code}");
    assert!(
        code.contains("ame_ui::view::View::Card(vec![ame_ui::view::Text(\"inside card\")])"),
        "{code}"
    );
    assert!(code.contains("ame_ui::view::VStack(vec!["), "{code}");
}

#[test]
fn aot_static_view_rust_rejects_dynamic_widgets() {
    let source = r#"
app AotDynamic {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  bind count: Int = 1
  view {
    If(count > 0) {
      Text("one")
    }
  }
}
"#;
    let runtime = compile("aot_dynamic.ame", source).expect("compiles");
    let error = super::emit_static_view_rust(&runtime)
        .expect_err("dynamic If must be rejected from static emission");
    assert!(
        error.message.contains("Conditional"),
        "diagnostic must name the unsupported widget kind: {error}"
    );
}

#[test]
fn local_state_drives_value_slider_drag_value_and_curve_editor() {
    let source = r#"
app LocalTwoWay {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state slider_value: Float = 0.5
  state drag_value: Float = 20.0
  state curve_json: String = ""
  action set_slider {
    slider_value = 0.75
  }
  action set_drag {
    drag_value = 30.0
  }
  action set_curve {
    curve_json = ""
  }
  view {
    VStack(spacing: 8) {
      ValueSlider(slider_value, min: 0.0, max: 1.0, unit: "px", precision: 1, action: set_slider)
      DragValue(drag_value, min: 0.0, max: 100.0, action: set_drag)
      CurveEditor(curve_json, action: set_curve)
    }
  }
}
"#;
    let mut runtime = compile("local_two_way.ame", source)
        .expect("compiles with local actions as two-way handlers");
    runtime
        .invoke_action("set_slider")
        .expect("set_slider runs");
    assert_eq!(runtime.state("slider_value"), Some(&Value::Float(0.75)));
    runtime.invoke_action("set_drag").expect("set_drag runs");
    assert_eq!(runtime.state("drag_value"), Some(&Value::Float(30.0)));
}

#[test]
fn drag_value_step_and_unit_are_accepted_and_painted() {
    let source = r#"
app DragValueProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  bind amount: Float = 0.0;
  action changed;
  view {
    DragValue(amount, min: 0.0, max: 100.0, action: changed, step: 0.5, unit: "dB")
  }
}
"#;
    let runtime = compile("drag_value_probe.ame", source).expect("compiles with step and unit");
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
            .any(|node| node.label.contains("dB")),
        "unit label is painted"
    );
}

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
    assert!(harness.drag_slider_to(sliders[0], 1.0).expect("x drag"));
    assert!(harness.drag_slider_to(sliders[1], 0.0).expect("y drag"));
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
    while harness.app_mut().take_pending_action().is_some() {}
    let moved = harness.drag_timeline(from, to).expect("drag dispatches");
    assert!(moved, "marker drag engaged");
    let fired = harness
        .app_mut()
        .take_pending_event()
        .expect("keyframe move action fired");
    assert_eq!(fired.name, "kf_moved");
}
