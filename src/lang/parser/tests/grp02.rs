use super::*;

#[test]
fn keyframe_easing_is_reachable_from_ame() {
    let src = r#"
app SpringSlice {
  window { title: "Spring" size: 640, 480 min_size: 400, 300 }
  bind hot: Bool = true;
  view {
    VStack(spacing: 8) {
      Text("badge").scale(1.0).animate(duration_ms: 240, easing: spring(600))
    }
  }
  action noop;
}
"#;
    let runtime = parse("spring_slice.ame".into(), src).expect("spring easing parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_text(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_text)
    }
    let scale = find_text(&tree.root).expect("scale node must exist");
    match &scale.kind {
        crate::view::ViewKind::Scale { animation, .. } => {
            assert!(matches!(
                animation,
                Some(crate::view::AnimationSpec {
                    easing: crate::view::Easing::Spring {
                        damping_ratio_milli: 600
                    },
                    ..
                })
            ));
        }
        _ => panic!("expected scale node"),
    }
}

#[test]
fn dock_magnification_parses_and_lowers() {
    let src = r#"
app DockDemo {
  window { title: "Dock" size: 640, 360 min_size: 480, 240 }
  bind zoom: Float = 1.8;
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        IconButton("play", action: noop_action)
          .dock(max_scale: zoom, radius: 120.0)
      }
    }
  }
  action noop_action;
}
"#;
    let runtime = parse("dock.ame".into(), src).expect("dock modifier should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_magnify(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Magnify { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_magnify)
    }
    let id = find_magnify(&tree.root).expect("magnify node must exist");
    let node = tree.node(id).expect("magnify node exists");
    match &node.kind {
        crate::view::ViewKind::Magnify { max_scale, radius } => {
            assert!((max_scale - 1.8).abs() < 1e-6);
            assert!((radius - 120.0).abs() < 1e-6);
        }
        other => panic!("expected magnify node, got {other:?}"),
    }
}

#[test]
fn dock_rejects_invalid_arguments() {
    let bad = r#"
app DockBad {
  window { title: "Dock" size: 640, 360 min_size: 480, 240 }
  view {
    VStack(spacing: 8) {
      IconButton("play", action: noop_action)
        .dock(max_scale: 0.5, radius: 120.0)
    }
  }
  action noop_action;
}
"#;
    let err = parse("dock_bad.ame".into(), bad).unwrap_err();
    assert!(
        err.message.contains("max_scale"),
        "expected max_scale diagnostic, got: {}",
        err.message
    );
}

#[test]
fn shimmer_modifier_parses() {
    let src = r#"
app ShimDemo {
  window { title: "Shim" size: 640, 480 min_size: 400, 300 }
  action noop;
  view {
    VStack(spacing: 8) {
      Card { Text("placeholder") }.shimmer()
      Card { Text("other") }.shimmer(duration_ms: 2400)
    }
  }
}
"#;
    let runtime = parse("shim.ame".into(), src).expect("shimmer should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn count_shimmer(node: &crate::view::ViewNode) -> usize {
        let here = usize::from(matches!(node.kind, crate::view::ViewKind::Shimmer { .. }));
        here + node.children.iter().map(count_shimmer).sum::<usize>()
    }
    assert_eq!(count_shimmer(&tree.root), 2);
}

#[test]
fn liquid_modifier_parses_and_lowers() {
    let src = r#"
app LiquidDemo {
  window { title: "Liquid" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("content") }.liquid()
  }
}
"#;
    let runtime = parse("liquid.ame".into(), src).expect("liquid modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_liquid(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Liquid { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_liquid)
    }
    assert!(find_liquid(&tree.root).is_some());
}

#[test]
fn pendulum_modifier_parses_and_lowers() {
    let src = r#"
app PendDemo {
  window { title: "Pend" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("ornament") }.pendulum(frequency_hz: 1.5, amplitude_rad: 0.35, damping_seconds: 3.0)
  }
}
"#;
    let runtime = parse("pend.ame".into(), src).expect("pendulum modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_pendulum(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Pendulum { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pendulum)
    }
    assert!(find_pendulum(&tree.root).is_some());
}

#[test]
fn border_tracer_modifier_parses_and_lowers() {
    let src = r#"
app BtDemo {
  window { title: "Bt" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("tracer") }.border_tracer()
  }
}
"#;
    let runtime = parse("bt.ame".into(), src).expect("border_tracer modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_tracer(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::BorderTracer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_tracer)
    }
    assert!(find_tracer(&tree.root).is_some());
}

#[test]
fn reveal_modifier_parses_and_lowers() {
    let src = r#"
app RevDemo {
  window { title: "Rev" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Text("hello").reveal()
  }
}
"#;
    let runtime = parse("rev.ame".into(), src).expect("reveal modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_reveal(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Reveal { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_reveal)
    }
    assert!(find_reveal(&tree.root).is_some());
}

#[test]
fn parse_offset_modifier_lower_to_view_tree() {
    let src = r#"
app OffsetDemo {
  window { title: "Offset" size: 640, 480 min_size: 400, 300 }
  bind shift_x: Int = 20;
  view {
    VStack(spacing: 8) {
      Button("Static", action: noop)
      Button("Moved", action: noop).offset(shift_x, 12)
    }
  }
  action noop;
}
"#;
    let mut runtime = parse("offset.ame".into(), src).expect("offset modifier should parse");
    fn find_button(node: &crate::view::ViewNode, label: &str) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Button { label: value, .. } if value == label)
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_button(child, label))
    }
    fn find_offset(node: &crate::view::ViewNode) -> Option<(i32, i32)> {
        if let crate::view::ViewKind::Offset { x, y } = &node.kind {
            return Some((*x, *y));
        }
        node.children.iter().find_map(find_offset)
    }
    let tree = runtime.view_tree().unwrap();
    assert_eq!(find_offset(&tree.root), Some((20, 12)));

    runtime.set_binding("shift_x", Value::Int(64)).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert_eq!(find_offset(&tree.root), Some((64, 12)));
    let moved = find_button(&tree.root, "Moved").unwrap();
    assert!(find_button(&tree.root, "Static").is_some());
    let _ = moved;
}

#[test]
fn frosted_modifier_lowers_to_a_mounted_blur_shell() {
    let source = r##"
app FrostedDsl {
  window { title: "Frosted" size: 320, 240 min_size: 240, 180 }
  theme dark;
  view {
    Card { Text("Glass") }
      .frosted(blur: 28, alpha: 0.8, radius: 14, border: 1, highlight: 0.45)
  }
}
"##;
    let tree = crate::lang::compile("frosted_dsl.ame", source).expect("compiles");
    let tree = tree.view_tree().expect("tree");
    fn find(node: &crate::view::ViewNode, kind: &str, out: &mut usize) {
        if let crate::view::ViewKind::BackdropBlur { .. } = &node.kind
            && kind == "blur"
        {
            *out += 1;
        }
        if let crate::view::ViewKind::CardStyled { border, .. } = &node.kind
            && *border == Some(true)
            && kind == "border"
        {
            *out += 1;
        }
        for child in &node.children {
            find(child, kind, out);
        }
    }
    let mut blur = 0;
    let mut border = 0;
    find(&tree.root, "blur", &mut blur);
    find(&tree.root, "border", &mut border);
    assert!(blur >= 1, "frosted must mount a backdrop blur");
    assert!(border >= 1, "frosted must mount a bordered surface");
}

#[test]
fn transition_modifier_lowers_spring_and_ease_out_into_frame_animation() {
    let src = r#"
app TransitionSlice {
  window { title: "Transition" size: 640, 480 min_size: 400, 300 }
  bind shown: Bool = true;
  action toggle;
  view {
    VStack(spacing: 8) {
      Button("Panel", action: toggle).transition(spring(stiffness: 280, damping: 24))
      If(shown) {
        Text("Body").transition(ease_out(180ms))
      }
    }
  }
}
"#;
    let runtime = parse("transition_slice.ame".into(), src).expect("transition parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn collect(node: &crate::view::ViewNode, out: &mut Vec<crate::view::AnimationSpec>) {
        if let crate::view::ViewKind::Frame { animation, .. } = &node.kind
            && let Some(spec) = animation
        {
            out.push(spec.clone());
        }
        for child in &node.children {
            collect(child, out);
        }
    }
    let mut specs = Vec::new();
    collect(&tree.root, &mut specs);
    assert_eq!(specs.len(), 2, "both transitions must survive lowering");
    assert!(specs.iter().any(|spec| matches!(
        spec.easing,
        crate::view::Easing::SpringPhysics {
            stiffness: 280,
            damping: 24,
            ..
        }
    )));
    assert!(
        specs
            .iter()
            .any(|spec| spec.duration_ms == 180 && spec.easing == crate::view::Easing::EaseOut)
    );
}

#[test]
fn modifier_state_is_rejected_outside_action_blocks_after_an_action() {
    let source = r#"
app ModifierLeakProbe {
  window { title: "Leak" size: 320, 240 min_size: 200, 160 }
  bind pressed: Bool = false;
  action noop {
    pressed = ShiftPressed;
  }
  view {
    Button("x", action: noop, disabled: ShiftPressed)
  }
}
"#;
    let err =
        parse("modifier_leak.ame".into(), source).expect_err("modifier state must be action-only");
    assert!(
        err.message
            .contains("modifier state is only available inside action blocks"),
        "unexpected diagnostic: {}",
        err.message
    );
}

#[test]
fn scroll_observer_accepts_component_action_parameters() {
    let source = r#"
app ScrollObserverComponentProbe {
  window { title: "Scroll" size: 320, 240 min_size: 240, 160 }
  bind pos: Int = 0;
  bind max_pos: Int = 0;
  bind vp: Int = 0;
  bind at_end: Bool = false;
  action scrolled {}
  component Observer(on_scroll: Action) {
    ScrollView(200, offset: pos, max_offset: max_pos, viewport: vp, at_end: at_end, on_scroll: on_scroll) {
      Text("row")
    }
  }
  view {
    Observer(on_scroll: scrolled)
  }
}
"#;
    let runtime = parse("scroll_observer_component.ame".into(), source)
        .expect("component action parameter should be accepted for on_scroll");
    runtime.view_tree().expect("view tree lowers");
}

#[test]
fn out_of_range_i32_options_are_rejected_instead_of_truncated() {
    let source = r#"
app OutOfRangeOptionProbe {
  window { title: "Range" size: 320, 240 min_size: 200, 160 }
  view {
    Text("x").letter_spacing(-9223372036854775808)
  }
}
"#;
    assert!(parse("i32_range.ame".into(), source).is_err());
}
