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
fn req478_table_narrow_cells_respect_panel() {
    let source = r#"
app TableNarrowProbe {
  window { title: "TableNarrowProbe" size: 280, 260 min_size: 280, 260 }
  theme dark;
  record Row { id: Int; name: String; kind: String; }
  bind rows: List<Row> = [];
  view {
    Table(rows, key: id, height: 240, row_height: 40) {
      Column(name, "Name")
      Column(kind, "Kind")
    }
  }
}
"#;
    let runtime = compile("table_narrow_probe.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 280,
            height: 260,
        },
    )
    .expect("harness builds");
    let rows: Vec<ame_ui::lang::Value> = [
        (
            1,
            "Particle System Emitter Configuration Preset",
            "Scripted Animation Modifier",
        ),
        (
            2,
            "Long Name That Cannot Possibly Fit In A Narrow Column",
            "Procedural Visual Effect Kind",
        ),
    ]
    .into_iter()
    .map(|(id, name, kind)| {
        ame_ui::lang::Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), ame_ui::lang::Value::Int(id)),
            (
                "name".to_owned(),
                ame_ui::lang::Value::String(name.to_owned()),
            ),
            (
                "kind".to_owned(),
                ame_ui::lang::Value::String(kind.to_owned()),
            ),
        ]))
    })
    .collect();
    harness
        .app_mut()
        .0
        .set_binding("rows", ame_ui::lang::Value::List(rows))
        .expect("rows bind");
    harness.refresh().expect("rebuilt with rows");
    let table = harness
        .tree()
        .root
        .accessibility
        .as_ref()
        .and_then(|a| a.name.as_deref())
        .filter(|name| *name == "Table")
        .map(|_| harness.tree().root.id)
        .expect("Table lowers to an accessible group");
    assert_fits_panel(&harness, table, 280.0, "REQ-478");
}

#[test]
fn req481_command_palette_narrow_commands_respect_panel() {
    let source = r#"
app CmdPaletteNarrowProbe {
  window { title: "CmdPaletteNarrowProbe" size: 260, 300 min_size: 260, 300 }
  action run;
  view {
    CommandPalette(action: run, placeholder: "Search commands…") {
      Command("a", "An extraordinarily long command label for a narrow palette", hint: "⌘1")
      Command("b", "Save Project With An Overly Verbose Command Name")
    }
  }
}
"#;
    let runtime = compile("cmd_palette_narrow_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 260,
            height: 300,
        },
    )
    .expect("harness builds");
    let palette = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("palette exists");
    assert_fits_panel(&harness, palette, 260.0, "REQ-481");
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
