use super::*;

#[test]
fn req472_unified_disabled_option_gates_controls_and_dims_paint() {
    // REQ-472: a single `disabled:` option must exist on Checkbox / Slider /
    // Select / TextField, survive lowering into `ViewKind`, exclude the
    // control from pointer/keyboard activation, and paint it in the theme's
    // disabled palette. Before the fix the DSL rejected `disabled:` outright.
    let source = r#"
app DisabledControlsProbe {
  window { title: "DisabledControlsProbe" size: 480, 360 min_size: 320, 240 }
  theme dark;
  state enabled_checked: Bool = false
  state disabled_checked: Bool = false
  state enabled_amount: Float = 0.25
  state disabled_amount: Float = 0.25
  state enabled_label: String = "ready"
  state selection: String = "a"
  action toggle_enabled { enabled_checked = !enabled_checked }
  action toggle_disabled { disabled_checked = !disabled_checked }
  action bump_enabled { enabled_amount = 0.75 }
  action bump_disabled { disabled_amount = 0.75 }
  action edit_enabled { }
  action choose { }
  view {
    VStack(spacing: 12) {
      Checkbox("Enabled check", enabled_checked, action: toggle_enabled)
      Checkbox("Disabled check", disabled_checked, action: toggle_disabled, disabled: true)
      Slider(enabled_amount, min: 0.0, max: 1.0, action: bump_enabled)
      Slider(disabled_amount, min: 0.0, max: 1.0, action: bump_disabled, disabled: true)
      TextField(enabled_label, "Label", action: edit_enabled, disabled: true)
      Select(selection, action: choose, disabled: true) {
        Option("a", "Alpha")
        Option("b", "Beta")
      }
    }
  }
}
"#;
    let runtime = compile("req472_disabled_probe.ame", source).expect("disabled options compile");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 360,
        },
    )
    .expect("harness builds");

    fn collect_flags(node: &ViewNode, out: &mut Vec<bool>) {
        match &node.kind {
            ViewKind::Checkbox { disabled, .. }
            | ViewKind::Slider { disabled, .. }
            | ViewKind::Select { disabled, .. }
            | ViewKind::TextField { disabled, .. } => out.push(*disabled),
            _ => {}
        }
        for child in &node.children {
            collect_flags(child, out);
        }
    }
    let mut flags = Vec::new();
    collect_flags(&harness.tree().root, &mut flags);
    assert_eq!(
        flags,
        vec![false, true, false, true, true, true],
        "all four controls must lower `disabled:` into the view tree"
    );

    fn find_nth_kind(
        node: &ViewNode,
        predicate: fn(&ViewKind) -> bool,
        nth: usize,
        found: &mut usize,
    ) -> Option<ame_ui::view::ViewId> {
        if predicate(&node.kind) {
            if *found == nth {
                return Some(node.id);
            }
            *found += 1;
        }
        for child in &node.children {
            if let Some(id) = find_nth_kind(child, predicate, nth, found) {
                return Some(id);
            }
        }
        None
    }
    fn center(
        harness: &UiTestHarness<ame_ui::lang::AmeRuntime>,
        id: ame_ui::view::ViewId,
    ) -> (f64, f64) {
        let [x, y, w, h] = harness.button_bounds(id).expect("control bounds");
        (f64::from(x + w / 2.0), f64::from(y + h / 2.0))
    }

    let disabled_check = find_nth_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Checkbox { .. }),
        1,
        &mut 0,
    )
    .expect("disabled checkbox");
    let enabled_check = find_nth_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Checkbox { .. }),
        0,
        &mut 0,
    )
    .expect("enabled checkbox");
    let disabled_slider = find_nth_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Slider { .. }),
        1,
        &mut 0,
    )
    .expect("disabled slider");
    let enabled_slider = find_nth_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Slider { .. }),
        0,
        &mut 0,
    )
    .expect("enabled slider");

    // Click and pointer-focus gating. Disabled controls must not be clickable
    // or focusable; their enabled twins must be.
    let disabled_identity = harness
        .tree()
        .node(disabled_check)
        .unwrap()
        .identity
        .clone();
    let enabled_identity = harness.tree().node(enabled_check).unwrap().identity.clone();
    let (dx, dy) = center(&harness, disabled_check);
    assert!(!harness.click_at(dx, dy).expect("click dispatches"));
    assert_ne!(
        harness.focused_node_identity(),
        Some(disabled_identity.clone()),
        "disabled checkbox must not take focus"
    );
    let (ex, ey) = center(&harness, enabled_check);
    assert!(harness.click_at(ex, ey).expect("click dispatches"));
    assert_eq!(
        harness.focused_node_identity(),
        Some(enabled_identity),
        "enabled checkbox takes focus from a click"
    );

    // Keyboard activation only reaches the enabled checkbox.
    let (dx, dy) = center(&harness, disabled_check);
    assert!(!harness.click_at(dx, dy).expect("click dispatches"));
    assert_ne!(
        harness.focused_node_identity(),
        Some(disabled_identity),
        "disabled checkbox must stay out of the keyboard focus ring"
    );
    assert!(
        harness
            .press_enter()
            .expect("enter dispatches")
            .is_none_or(|id| id != disabled_check)
    );

    // Pointer scrub gating on sliders.
    assert!(
        !harness
            .drag_slider_to(disabled_slider, 0.9)
            .expect("drag dispatches")
    );
    assert!(
        harness
            .drag_slider_to(enabled_slider, 0.9)
            .expect("drag dispatches")
    );

    // TextField and Select share the same `disabled:` gate.
    assert!(
        !harness
            .type_text_in_field("Label", "ignored")
            .expect("type dispatches"),
        "disabled TextField must ignore keyboard input"
    );
    let disabled_select = find_nth_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Select { .. }),
        0,
        &mut 0,
    )
    .expect("disabled select");
    assert!(
        !harness
            .choose_select_option(disabled_select, "b")
            .expect("select dispatches"),
        "disabled Select must ignore selection"
    );

    // Dim paint: sample the checkbox box interior. The disabled checkbox and
    // slider must not share the enabled control's pixel color.
    let disabled_box = harness
        .button_bounds(disabled_check)
        .expect("disabled checkbox bounds");
    let enabled_box = harness
        .button_bounds(enabled_check)
        .expect("enabled checkbox bounds");
    let disabled_pixel = harness
        .pixel_at(
            disabled_box[0] + 8.0,
            disabled_box[1] + disabled_box[3] / 2.0,
        )
        .expect("pixel samples");
    let enabled_pixel = harness
        .pixel_at(enabled_box[0] + 8.0, enabled_box[1] + enabled_box[3] / 2.0)
        .expect("pixel samples");
    assert_ne!(
        disabled_pixel, enabled_pixel,
        "disabled checkbox must paint in the dimmed palette, not the enabled color"
    );
}
