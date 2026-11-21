use super::*;

/// Narrow control panels must clamp fixed-width controls to the available
/// width (REQ-415/419/420 approach, applied to REQ-485/486/489).
fn assert_fits_panel(
    harness: &UiTestHarness<Preview>,
    id: ame_ui::view::ViewId,
    panel_width: f32,
    req: &str,
) {
    let [_, _, width, _] = harness
        .layout_bounds(id)
        .unwrap_or_else(|| panic!("control bounds missing ({req})"));
    assert!(
        width <= panel_width + 0.5,
        "control width {width} must not exceed panel width {panel_width} ({req})"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "narrow panel must not overflow: {:?} ({req})",
        harness.layout_overflows()
    );
}

#[test]
fn req485_switch_long_label_respects_narrow_panel() {
    let source = r#"
app SwitchLongProbe {
  window { title: "SwitchLongProbe" size: 220, 160 min_size: 220, 160 }
  bind on: Bool = true;
  action sc;
  view {
    Padding(8) {
      Switch("ハードウェアアクセラレーションを優先使用する設定", on, action: sc)
    }
  }
}
"#;
    let runtime = compile("switch_long_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 220,
            height: 160,
        },
    )
    .expect("harness builds");
    let switch = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Switch { .. })
    })
    .expect("switch exists");
    let metrics = harness.layout_metrics(switch).expect("switch metrics");
    let panel_width = metrics.parent_bounds.expect("narrow panel")[2];
    assert_fits_panel(&harness, switch, panel_width, "REQ-485");
}

#[test]
fn req486_stepper_respects_narrow_panel() {
    let source = r#"
app StepperNarrowProbe {
  window { title: "StepperNarrowProbe" size: 180, 140 min_size: 180, 140 }
  bind v: Float = 1.0;
  action vc;
  view {
    Padding(8) { Stepper(v, step: 0.5, min: 0.0, max: 99999.0, action: vc) }
  }
}
"#;
    let runtime = compile("stepper_narrow_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 180,
            height: 140,
        },
    )
    .expect("harness builds");
    let stepper = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Stepper { .. })
    })
    .expect("stepper exists");
    let metrics = harness.layout_metrics(stepper).expect("stepper metrics");
    let panel_width = metrics.parent_bounds.expect("parent panel")[2];
    assert_fits_panel(&harness, stepper, panel_width, "REQ-486");
}

#[test]
fn req489_radio_group_long_labels_respect_narrow_panel() {
    let source = r#"
app RadioLongProbe {
  window { title: "RadioLongProbe" size: 220, 200 min_size: 220, 200 }
  bind choice: String = "a";
  action picked;
  view {
    RadioGroup(choice, action: picked) {
      Radio("a", "ハードウェアアクセラレーションを優先使用する長いオプション")
      Radio("b", "an extraordinarily long radio option label for narrow panels")
    }
  }
}
"#;
    let runtime = compile("radio_long_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 220,
            height: 200,
        },
    )
    .expect("harness builds");
    let buttons = collect_kinds(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Button { .. })
    });
    assert_eq!(buttons.len(), 2, "RadioGroup lowers to two buttons");
    for id in buttons {
        let metrics = harness.layout_metrics(id).expect("button metrics");
        let panel_width = metrics.parent_bounds.expect("radio group panel")[2];
        assert_fits_panel(&harness, id, panel_width, "REQ-489");
    }
}
