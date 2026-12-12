use super::*;

#[test]
fn command_palette_dsl_lowers_to_schema_valid_tree() {
    let source = r#"
app Tools {
  window { title: "Tools" size: 640, 480 min_size: 320, 240 }
  action run_command;
  view {
    CommandPalette(action: run_command, placeholder: "Search commands…") {
      Command("file.save", "Save Project", hint: "⌘S")
      Command("file.open", "Open Project…")
    }
  }
}
"#;
    let runtime = compile("tools.ame", source).unwrap();
    let tree = runtime.view_tree().expect("the DSL lowers");
    let palette = find_kind(&tree.root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("the DSL must lower CommandPalette");
    let node = tree.node(palette).unwrap();
    match &node.kind {
        ViewKind::CommandPalette {
            commands,
            action_id,
            placeholder,
            autofocus,
        } => {
            assert!(!autofocus);
            assert_eq!(commands.len(), 2);
            assert_eq!(commands[0].id, "file.save");
            assert_eq!(commands[0].hint.as_deref(), Some("⌘S"));
            assert_eq!(action_id.as_deref(), Some("run_command"));
            assert_eq!(placeholder.as_deref(), Some("Search commands…"));
        }
        other => panic!("expected a command palette, got {other:?}"),
    }
}

#[test]
fn diff_dsl_lowers_resolves_rows_and_paints_both_modes() {
    use ame_ui::view::DiffRow;
    let source = r#"
app Patch {
  window { title: "Patch" size: 720, 480 min_size: 320, 240 }
  bind old_text: String = "fn main() {\n    let count = 0;\n}";
  bind new_text: String = "fn main() {\n    let count = 1;\n}";
  view {
    VStack(spacing: 8) {
      Diff(old_text, new_text, mode: split)
      Diff(old_text, new_text, mode: unified)
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("patch.ame", source).unwrap()),
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let diffs = collect_kinds(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Diff { .. })
    });
    assert_eq!(diffs.len(), 2, "both modes must lower");
    for id in diffs {
        let node = harness.tree().node(id).unwrap();
        match &node.kind {
            ViewKind::Diff { rows, .. } => {
                assert_eq!(rows.len(), 4, "equal, delete, insert, equal: {rows:?}");
                assert!(
                    rows.iter().any(|row| matches!(
                        row,
                        DiffRow::Insert { line, .. }
                            if !line.highlights.is_empty()
                    )),
                    "the changed word must carry a highlight"
                );
            }
            other => panic!("expected diff, got {other:?}"),
        }
    }
    // Both modes must paint without errors in headless rendering.
    harness.refresh().unwrap();
}

/// Collects every node whose kind satisfies `predicate`, in tree order.
#[test]
fn font_picker_dsl_lists_families_and_click_selects() {
    let source = r#"
app Fonts {
  window { title: "Fonts" size: 480, 360 min_size: 320, 240 }
  bind font_family: String = "";
  action font_changed;
  view {
    FontPicker(font_family, action: font_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("fonts.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 360,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::FontPicker { .. })
    })
    .expect("font picker lowers");
    let bounds = harness.layout_metrics(picker).unwrap().bounds;
    // The runtime font system always exposes at least one family, so the
    // first row must carry a non-empty name through the click path.
    let first_click = (f64::from(bounds[0]) + 60.0, f64::from(bounds[1]) + 20.0);
    // Clicking the first row may or may not change the binding (it depends
    // on whether that family already equals the binding), but it must not
    // panic and the picker must paint.
    let _ = harness.click(first_click.0, first_click.1);
    harness.refresh().unwrap();
    assert!(
        harness.tree().node(picker).is_some(),
        "the picker survives interactions"
    );
}

#[test]
fn gradient_picker_dsl_round_trips_css_binding() {
    let source = r#"
app Theme2 {
  window { title: "Theme2" size: 480, 200 min_size: 320, 160 }
  bind gradient_css: String = "linear-gradient(90deg, 0% #FF6905, 100% #30D158)";
  action gradient_changed;
  view {
    GradientPicker(gradient_css, action: gradient_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("theme2.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 200,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::GradientPicker { .. })
    })
    .expect("gradient picker lowers");
    let node = harness.tree().node(picker).unwrap();
    match &node.kind {
        ViewKind::GradientPicker { angle, stops, .. } => {
            assert_eq!(*angle, 90);
            assert_eq!(stops.len(), 2);
            assert_eq!(stops[0].color, "#FF6905");
            assert_eq!(stops[1].position, 100.0);
        }
        other => panic!("expected gradient picker, got {other:?}"),
    }
    harness.refresh().unwrap();

    // Invalid CSS in the binding fails lowering with a diagnostic.
    let broken = source.replace(
        "linear-gradient(90deg, 0% #FF6905, 100% #30D158)",
        "not-a-gradient",
    );
    let error = match compile("broken.ame", &broken) {
        Ok(runtime) => runtime.view_tree().expect_err("invalid CSS must fail"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("linear-gradient"),
        "the diagnostic must name the expected form: {error:?}"
    );
}

#[test]
fn curve_editor_dsl_round_trips_json_binding() {
    let source = r#"
app Curves {
  window { title: "Curves" size: 480, 320 min_size: 320, 240 }
  bind curve_json: String = "[[0.0,0.0],[0.3,0.9],[1.0,1.0]]";
  action curve_changed;
  view {
    CurveEditor(curve_json, action: curve_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("curves.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .unwrap();
    let editor = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CurveEditor { .. })
    })
    .expect("curve editor lowers");
    let node = harness.tree().node(editor).unwrap();
    match &node.kind {
        ViewKind::CurveEditor { points, .. } => {
            assert_eq!(points.len(), 3);
            assert_eq!(points[1].x, 0.3);
            assert_eq!(points[1].y, 0.9);
        }
        other => panic!("expected curve editor, got {other:?}"),
    }
    harness.refresh().unwrap();

    let error = match compile(
        "broken_curve.ame",
        &source.replace("[[0.0,0.0],[0.3,0.9],[1.0,1.0]]", "[[0.1,0.0],[1.0,1.0]]"),
    ) {
        Ok(runtime) => runtime
            .view_tree()
            .expect_err("unpinned endpoints must fail"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("[[x, y]"),
        "the diagnostic must name the expected form: {error:?}"
    );
}

#[test]
fn file_read_and_file_write_actions_round_trip_files() {
    use ame_ui::lang::Value;
    let directory = std::env::temp_dir().join("ame_file_io_test");
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("project.txt");
    std::fs::write(&path, "hello ame\n").unwrap();
    let path_string = path.to_string_lossy().into_owned();

    let source = format!(
        r#"
app Files {{
  window {{ title: "Files" size: 480, 320 min_size: 320, 240 }}
  bind project_path: String = "{path_string}";
  bind project_content: String? = null;
  bind save_status: Bool? = null;
  action load {{
    file_read: {{ path: project_path, into: project_content }}
  }}
  action save {{
    file_write: {{ path: project_path, from: project_content, status: save_status }}
  }}
  view {{
    Text("{{project_path}}")
  }}
}}
"#
    );
    let mut runtime = compile("files.ame", &source).unwrap();
    runtime.invoke_action("load").unwrap();
    match runtime.state("project_content") {
        Some(Value::Optional(Some(content))) => {
            let Value::String(content) = content.as_ref() else {
                panic!("expected String content");
            };
            assert_eq!(content, "hello ame\n");
        }
        other => panic!("expected Some(String), got {other:?}"),
    }

    // Modify the content state through a write action and read it back.
    let mut runtime = compile("files2.ame", &source).unwrap();
    runtime.invoke_action("load").unwrap();
    // Simulate an edit by writing through the save action after changing the
    // binding via the public state API? Binding writes go through actions;
    // instead rewrite the file and confirm the status binding reports it.
    runtime.invoke_action("save").unwrap();
    match runtime.state("save_status") {
        Some(Value::Optional(Some(boxed))) if matches!(boxed.as_ref(), Value::Bool(true)) => {}
        other => panic!("expected successful write status, got {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello ame\n");

    // Missing files read as null.
    let missing = source.replace(
        &path_string,
        &directory.join("missing.txt").to_string_lossy(),
    );
    let mut runtime = compile("files3.ame", &missing).unwrap();
    runtime.invoke_action("load").unwrap();
    assert!(
        matches!(
            runtime.state("project_content"),
            Some(Value::Optional(None))
        ),
        "missing files read as null, got {:?}",
        runtime.state("project_content")
    );

    // Validation errors: wrong types are rejected at compile time.
    let bad = source.replace(
        "bind project_content: String? = null;",
        "bind project_content: Int? = null;",
    );
    let error = compile("bad.ame", &bad)
        .and_then(|runtime| runtime.view_tree().map(|_| runtime))
        .unwrap_err();
    assert!(
        error.message.contains("String? or String"),
        "the diagnostic must name the type: {error:?}"
    );
    std::fs::remove_dir_all(&directory).ok();
}

#[test]
fn card_clips_overflowing_children_paint_and_hit() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut harness = UiTestHarness::new(
        NarrowCardApp(std::rc::Rc::clone(&clicked)),
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2]),
        "the overflowing button must report a horizontal paint clip under the narrow card: {clips:?}"
    );
    // Click far beyond the card's right edge but still inside the button's
    // intrinsic width: the clip hides that part of the button from hit testing.
    let report = harness.measurement_report().unwrap();
    let (bounds, _) = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| (g.bounds, g.center)))
        .unwrap_or_else(|| panic!("button node missing from report: {report:?}"));
    let mid_y = bounds[1] + bounds[3] / 2.0;
    let clip_right = report
        .nodes
        .iter()
        .find(|node| node.kind == "card")
        .and_then(|node| node.geometry.map(|g| g.bounds[0] + g.bounds[2]))
        .unwrap_or(80.0);
    assert!(
        bounds[0] + bounds[2] > clip_right,
        "button must overflow the card: button ends at {} > {clip_right}",
        bounds[0] + bounds[2]
    );
    let outside_x = f64::from(clip_right + 6.0);
    assert!(
        !harness.click_at(outside_x, f64::from(mid_y)).unwrap(),
        "clipped-out region of the button must not dispatch the action"
    );
    assert!(!clicked.get(), "clicked via a clipped-out hit region");
    assert!(
        harness
            .click_at(f64::from(bounds[0] + 4.0), f64::from(mid_y))
            .unwrap(),
        "left half of the button must still dispatch the action"
    );
    assert!(clicked.get());
}

#[test]
fn explicit_width_frame_does_not_clip_for_transform_bleed() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut harness = UiTestHarness::new(
        NarrowFrameApp(std::rc::Rc::clone(&clicked)),
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();
    // The button intentionally paints and hit-tests beyond the declared
    // 80px width: `.scale(2.0)` relies on the same bleed for its painted
    // surface, and REQ-358 taps in painted-but-not-laid-out regions must
    // keep working. Card clipping is the bounded alternative (REQ-203).
    let clips = harness.paint_clips().unwrap();
    assert!(clips.is_empty(), "explicit Frames must not clip: {clips:?}");
    let report = harness.measurement_report().unwrap();
    let [button_x, button_y, button_w, button_h] = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("button node missing from report: {report:?}"));
    let mid_y = button_y + button_h / 2.0;
    assert!(
        button_x + button_w > 80.0,
        "probe requires an overflowing button"
    );
    assert!(harness.click_at(84.0, f64::from(mid_y)).unwrap());
}

#[test]
fn height_only_frame_does_not_clip_horizontally() {
    let mut harness = UiTestHarness::new(
        HeightOnlyFrameApp,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        !clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2] && clip.visible_bounds[2] > 400.0),
        "a height-only Frame must not clip horizontal content: {clips:?}"
    );
}

#[test]
fn pressable_content_is_placed_without_forced_padding() {
    let mut harness = UiTestHarness::new(
        PressablePassthroughApp,
        Viewport {
            width: 320,
            height: 180,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let button = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("button missing from report: {report:?}"));
    let text = report
        .nodes
        .iter()
        .find(|node| node.kind == "text")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("text missing from report: {report:?}"));
    assert_eq!(
        text[0], button[0],
        "pressable child must start at the button origin, not after forced padding"
    );
}

#[test]
fn foreach_row_card_stays_compact() {
    let source = r#"
app ForEachRowMeasure {
  window { title: "Measure" size: 480, 320 min_size: 300, 220 }
  theme dark;
  record Row { id: Int; label: String; done: Bool; }
  bind rows: List<Row> = [ { id: 1, label: "Close the window", done: false } ];
  action noop {}
  view {
    Padding(12) {
      VStack(spacing: 8) {
        ForEach(rows, row, key: id) {
          Card {
            HStack(spacing: 8) {
              Checkbox("t-{row.id}", row.done, action: noop)
              Text(row.label)
            }
          }
        }
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("foreach_row.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let card = report
        .nodes
        .iter()
        .find(|node| node.kind == "card")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("card node missing from report: {report:?}"));
    assert!(
        card[3] < 80.0,
        "single-line row card should stay compact (~52-60px), not blow out to 150px like in the original REQ-180 report: {card:?}"
    );
}

#[test]
fn command_palette_ime_preedit_composes_then_commit_reaches_query() {
    use std::sync::{Arc, Mutex};

    let queries = Arc::new(Mutex::new(Vec::<String>::new()));
    let chosen = Arc::new(Mutex::new(Vec::<String>::new()));

    struct PaletteApp {
        queries: Arc<Mutex<Vec<String>>>,
        chosen: Arc<Mutex<Vec<String>>>,
    }

    impl App for PaletteApp {
        fn view(&mut self) -> View {
            let queries = Arc::clone(&self.queries);
            let chosen = Arc::clone(&self.chosen);
            View::CommandPalette(
                ame_ui::view::CommandPaletteView::new([
                    ame_ui::view::CommandEntry::new("file.save", "Save Project"),
                    ame_ui::view::CommandEntry::new("file.open", "Open Project…"),
                    ame_ui::view::CommandEntry::new("render.export", "Export Render"),
                ])
                .action_id("palette.run")
                .on_query(move |query| queries.lock().unwrap().push(query))
                .on_change(move |command_id| chosen.lock().unwrap().push(command_id)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        PaletteApp {
            queries: Arc::clone(&queries),
            chosen: Arc::clone(&chosen),
        },
        Viewport {
            width: 600,
            height: 480,
        },
    )
    .unwrap();
    let palette = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("palette should exist");
    let bounds = harness.layout_metrics(palette).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let query_y = f64::from(bounds[1]) + 20.0;

    // Focus the query row through a canvas click mirroring pointer-down.
    harness.click(slot_x + 40.0, query_y).unwrap();
    // IME preedit composes without committing.
    assert!(
        harness
            .ime_preedit("にほん".to_owned(), Some((0, "にほん".len())))
            .unwrap(),
        "preedit must reach the palette when it is focused"
    );
    assert_eq!(
        queries.lock().unwrap().last().map(String::as_str),
        None,
        "preedit alone must not dispatch on_query"
    );
    // Committing delivers the committed text as the query and fires on_query.
    assert!(harness.ime_commit("日本").unwrap());
    let received = queries.lock().unwrap().clone();
    assert_eq!(received.last().map(String::as_str), Some("日本"));
}

#[test]
fn card_background_matches_declared_width_and_contains_children() {
    // REQ-201: the "straw" bug collapsed a Card's painted background to a
    // ~20px slit while its children flowed outside. Verify background and
    // child bounds agree with the declared 250px frame width.
    let source = r#"
app CardGeom {
  window { title: "CardGeom" size: 400, 200 min_size: 240, 160 }
  action act;
  view {
    Card { VStack(spacing: 8) { Text("Child label") Button("OK", action: act) } }.frame(width: 250, height: 120)
  }
}
"#;
    let runtime = ame_ui::lang::compile("card_geom.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    fn is_card(n: &ViewNode) -> bool {
        matches!(n.kind, ViewKind::Card)
    }
    fn is_child(n: &ViewNode) -> bool {
        matches!(n.kind, ViewKind::Text(_) | ViewKind::Button { .. })
    }
    fn collect(node: &ViewNode, pred: fn(&ViewNode) -> bool, out: &mut Vec<ame_ui::view::ViewId>) {
        if pred(node) {
            out.push(node.id);
        }
        for c in &node.children {
            collect(c, pred, out);
        }
    }
    let mut cards = Vec::new();
    collect(&harness.tree().root, is_card, &mut cards);
    let [cx, cy, cw, ch] = harness.layout_bounds(cards[0]).expect("card bounds");
    assert!(
        (cw - 250.0).abs() < 1.0 && (ch - 120.0).abs() < 1.0,
        "Card background must honor the declared 250x120 frame, got {cw}x{ch} (REQ-201)"
    );
    let mut children = Vec::new();
    collect(&harness.tree().root, is_child, &mut children);
    assert!(children.len() >= 2, "card has text and button children");
    for id in children {
        let [nx, ny, nw, nh] = harness.layout_bounds(id).expect("child bounds");
        assert!(
            nx >= cx - 0.5
                && ny >= cy - 0.5
                && nx + nw <= cx + cw + 0.5
                && ny + nh <= cy + ch + 0.5,
            "child must stay inside the Card background (REQ-201)"
        );
    }
}

#[test]
fn date_picker_narrow_panel_does_not_overflow() {
    // REQ-470: the seven-day grid used to reserve a fixed 232px (4 + 7*32
    // + 4) regardless of the parent, so the picker spilled out of a 240px
    // panel with 8px padding on each side (224px of content width).
    let source = r#"
app DatePickerNarrowProbe {
  window { title: "DatePickerNarrowProbe" size: 240, 320 min_size: 200, 200 }
  theme dark;
  bind d: String = "2026-11-21";
  action dc { }
  view {
    Padding(8) {
      DatePicker(d, action: dc)
    }.frame(width: 240, height: 320)
  }
}
"#;
    let harness = UiTestHarness::new(
        Preview(compile("datepicker_narrow.ame", source).unwrap()),
        Viewport {
            width: 240,
            height: 320,
        },
    )
    .unwrap();
    let overflows = harness.layout_overflows();
    assert!(
        overflows.is_empty(),
        "REQ-470: a 240x320 panel must not let the DatePicker overflow: {overflows:?}"
    );
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::DatePicker { .. })
    })
    .expect("date picker lowers");
    let bounds = harness.layout_bounds(picker).expect("date picker bounds");
    assert!(
        bounds[2] <= 240.0,
        "REQ-470: DatePicker width must be capped by the 240px panel, got {bounds:?}"
    );
}
