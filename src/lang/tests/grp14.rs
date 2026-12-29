use super::*;

/// REQ-477 pin: `Skeleton(width, height, radius: r)` must compile, lower, and
/// appear in the built view tree as a real `ViewKind::Skeleton` leaf carrying
/// its declared dimensions. This fails if the parser branch is removed
/// (the widget becomes an unresolved component call) or if lowering is stubbed.
#[test]
fn skeleton_widget_lowers_to_a_view_kind_with_dimensions() {
    let source = r#"
app SkeletonApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 4) {
      Skeleton(240, 16, radius: 4)
    }
  }
}
"#;
    let runtime = compile("skeleton_app.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn find_skeleton(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, ViewKind::Skeleton { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_skeleton)
    }

    let skeleton = find_skeleton(&tree.root).expect("ViewKind::Skeleton exists");
    match &skeleton.kind {
        ViewKind::Skeleton {
            width,
            height,
            radius,
        } => {
            assert_eq!(*width, 240);
            assert_eq!(*height, 16);
            assert_eq!(*radius, 4);
        }
        other => panic!("expected ViewKind::Skeleton, got {other:?}"),
    }
    assert!(skeleton.children.is_empty(), "skeleton is a single leaf");
}

#[test]
fn attached_button_command_palette_and_menu_bar_interpolate_templates() {
    let source = r#"
app TemplateApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  bind btn_label: String = "参照"
  bind cmd_label: String = "ホームへ"
  bind ph: String = "検索..."
  bind menu_title: String = "ファイル"
  bind item_title: String = "新規作成"
  bind val: String = ""
  action browse;
  action exec;
  action new_doc;

  view {
    VStack(spacing: 8) {
      MenuBar {
        MenuBarMenu("{menu_title}") {
          MenuBarItem("{item_title}", action: new_doc)
        }
      }
      AttachedButton("{btn_label}", action: browse) {
        TextField(val, "...")
      }
      CommandPalette(action: exec, placeholder: "{ph}") {
        Command("go_home", "{cmd_label}")
      }
    }
  }
}
"#;
    let runtime = compile("template_app.ame", source).expect("valid app");
    let built = runtime.view_tree().expect("lowers to a tree");

    fn walk(
        node: &crate::view::ViewNode,
        found_btn: &mut bool,
        found_palette: &mut bool,
        found_menu: &mut bool,
        found_menu_item: &mut bool,
    ) {
        match &node.kind {
            ViewKind::Button { label, .. } if label == "参照" => *found_btn = true,
            ViewKind::Button { label, .. } if label == "ファイル" => *found_menu = true,
            ViewKind::ContextMenu { items }
                if items.iter().any(|item| item.label == "新規作成") =>
            {
                *found_menu_item = true;
            }
            ViewKind::CommandPalette {
                commands,
                placeholder,
                ..
            } => {
                assert_eq!(placeholder.as_deref(), Some("検索..."));
                assert_eq!(commands[0].label, "ホームへ");
                *found_palette = true;
            }
            _ => {}
        }
        for child in &node.children {
            walk(child, found_btn, found_palette, found_menu, found_menu_item);
        }
    }

    let (mut found_btn, mut found_palette, mut found_menu, mut found_menu_item) =
        (false, false, false, false);
    walk(
        &built.root,
        &mut found_btn,
        &mut found_palette,
        &mut found_menu,
        &mut found_menu_item,
    );
    assert!(found_btn, "AttachedButton label interpolated");
    assert!(
        found_palette,
        "CommandPalette label & placeholder interpolated"
    );
    assert!(found_menu, "MenuBar menu label interpolated");
    assert!(found_menu_item, "MenuBar item label interpolated");
}

#[test]
fn horizontal_scroll_view_fill_adapts_to_grow_container_without_overflow() {
    let source = r#"
app HScrollFillApp {
  window { title: "T" size: 640, 240 min_size: 400, 200 }
  action tap;

  view {
    HStack(spacing: 8) {
      Button("L", action: tap)
      Grow(1) {
        HorizontalScrollView(fill) {
          HStack(spacing: 8) {
            Button("Tab 01", action: tap)
            Button("Tab 02", action: tap)
            Button("Tab 03", action: tap)
            Button("Tab 04", action: tap)
            Button("Tab 05", action: tap)
            Button("Tab 06", action: tap)
            Button("Tab 07", action: tap)
            Button("Tab 08", action: tap)
          }
        }
      }
      Button("R", action: tap)
    }
  }
}
"#;
    let runtime = compile("hscroll_fill.ame", source).expect("valid app");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 240,
        },
    )
    .expect("harness builds");

    fn find_hscroll(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, ViewKind::HorizontalScrollView { width: 0, .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_hscroll)
    }
    let id = find_hscroll(&harness.tree().root).expect("HorizontalScrollView(fill) exists");

    let metrics = harness.layout_metrics(id).expect("metrics");
    let width = metrics.bounds[2];
    assert!(
        width > 350.0 && width < 600.0,
        "fill viewport adapts to remaining width (got {width})"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no overflows: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn scroll_view_fill_adapts_to_grow_container_without_overflow() {
    let source = r#"
app ScrollFillProbe {
  window { title: "Scroll fill" size: 1600, 1000 min_size: 640, 480 }
  view {
    VStack(spacing: 0) {
      Text("Header")
      Grow(1) {
        ScrollView(fill) {
          VStack(spacing: 20) {
            Text("A") Text("B") Text("C") Text("D") Text("E")
            Text("F") Text("G") Text("H") Text("I") Text("J")
            Text("K") Text("L") Text("M") Text("N") Text("O")
          }
        }
      }
      Text("Footer")
    }
  }
}
"#;
    let runtime = compile("scroll_fill.ame", source).expect("valid app");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 320,
        },
    )
    .expect("harness builds");

    fn find_scroll(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(
            &node.kind,
            ViewKind::ScrollView {
                height: 0,
                auto_height: false,
                ..
            }
        ) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scroll)
    }
    let id = find_scroll(&harness.tree().root).expect("ScrollView(fill) exists");
    let metrics = harness.layout_metrics(id).expect("metrics");
    let height = metrics.bounds[3];
    assert!(
        height > 200.0 && height < 310.0,
        "fill viewport adapts to remaining height (got {height})"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no overflows: {:?}",
        harness.layout_overflows()
    );
    let cx = f64::from(metrics.bounds[0] + metrics.bounds[2] * 0.5);
    let cy = f64::from(metrics.bounds[1] + metrics.bounds[3] * 0.5);
    let (_offset, max_offset) = harness.scroll_offset_at(cx, cy).expect("scroll region");
    assert!(
        max_offset > 0.0,
        "overflowing content inside ScrollView(fill) should be scrollable (max_offset={max_offset})"
    );
    harness
        .set_primary_scroll_y(50.0)
        .expect("scroll offset updates");
    let (offset_after, _) = harness.scroll_offset_at(cx, cy).expect("scroll region");
    assert!(
        (offset_after - 50.0).abs() < 1.0,
        "expected scroll offset ~50.0, got {offset_after}"
    );
}

#[test]
fn scroll_view_fill_inside_vstack_without_grow_adapts_to_remaining_height() {
    let source = r#"
app ScrollFillDirect {
  window { title: "Scroll fill direct" size: 1280, 800 min_size: 640, 480 }
  view {
    VStack(spacing: 0) {
      Text("Header")
      ScrollView(fill) {
        VStack(spacing: 20) {
          Text("A") Text("B") Text("C") Text("D") Text("E")
          Text("F") Text("G") Text("H") Text("I") Text("J")
          Text("K") Text("L") Text("M") Text("N") Text("O")
        }
      }
      Text("Footer")
    }
  }
}
"#;
    let runtime = compile("scroll_fill_direct.ame", source).expect("valid app");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 320,
        },
    )
    .expect("harness builds");

    fn find_scroll(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(
            &node.kind,
            ViewKind::ScrollView {
                height: 0,
                auto_height: false,
                ..
            }
        ) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scroll)
    }
    let id = find_scroll(&harness.tree().root).expect("ScrollView(fill) exists");
    let metrics = harness.layout_metrics(id).expect("metrics");
    let height = metrics.bounds[3];
    assert!(
        height > 200.0 && height < 310.0,
        "direct ScrollView(fill) adapts to remaining height (got {height})"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no overflows: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn scroll_view_omitted_parens_fills_and_zero_height_errors() {
    let ok_source = r#"
app ScrollFillBare {
  window { title: "T" size: 400, 300 min_size: 320, 200 }
  view {
    VStack(spacing: 4) {
      ScrollView {
        Text("Item")
      }
    }
  }
}
"#;
    compile("scroll_fill_bare.ame", ok_source).expect("ScrollView without parens compiles");

    let err_source = r#"
app ScrollZeroErr {
  window { title: "T" size: 400, 300 min_size: 320, 200 }
  view {
    ScrollView(0) {
      Text("Item")
    }
  }
}
"#;
    assert!(
        compile("scroll_zero_err.ame", err_source).is_err(),
        "ScrollView(0) should fail parsing"
    );
}

#[test]
fn nested_max_width_and_wrap_inside_grow_do_not_overflow_siblings() {
    let source_max = r#"
app NestedMaxWidthApp {
  window { title: "T" size: 420, 240 min_size: 320, 200 }
  bind val: String = "0"
  action tap;

  view {
    MaxWidth(238) {
      HStack(spacing: 4) {
        MaxWidth(170) {
          Caption("非常に長い日本語のエフェクトパラメータ名 (100%)")
        }
        Spacer
        TextField(val, "...")
        Button("R", action: tap)
      }
    }
  }
}
"#;
    let runtime = compile("nested_max.ame", source_max).expect("valid app");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 240,
        },
    )
    .expect("harness builds");
    fn find_caption(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, ViewKind::Caption { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_caption)
    }
    let caption_id = find_caption(&harness.tree().root).expect("Caption exists");
    let caption_metrics = harness.layout_metrics(caption_id).expect("caption metrics");
    assert!(
        caption_metrics.bounds[2] <= 170.5,
        "inner MaxWidth(170) preserved under outer MaxWidth(238) (got {})",
        caption_metrics.bounds[2]
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "nested MaxWidth must have 0 overflows: {:?}",
        harness.layout_overflows()
    );

    // Issue #20.2: Wrap inside Grow(1) must not shrink flex_shrink=1.0 sibling buttons
    let wrap_harness = crate::testing::UiTestHarness::from_view_factory(
        || {
            crate::view::View::HStack(vec![
                crate::view::View::Button(
                    crate::view::Button("1")
                        .action_id("tool")
                        .action_value("v1"),
                ),
                crate::view::View::Button(
                    crate::view::Button("2")
                        .action_id("tool")
                        .action_value("v2"),
                ),
                crate::view::View::Button(
                    crate::view::Button("3")
                        .action_id("tool")
                        .action_value("v3"),
                ),
                crate::view::View::Button(
                    crate::view::Button("4")
                        .action_id("tool")
                        .action_value("v4"),
                ),
                crate::view::View::Button(
                    crate::view::Button("5")
                        .action_id("tool")
                        .action_value("v5"),
                ),
                crate::view::View::Button(
                    crate::view::Button("6")
                        .action_id("tool")
                        .action_value("v6"),
                ),
                crate::view::View::Button(
                    crate::view::Button("7")
                        .action_id("tool")
                        .action_value("v7"),
                ),
                crate::view::Grow(
                    1,
                    crate::view::View::Wrap {
                        item_spacing: 4,
                        line_spacing: 4,
                        children: (0..12)
                            .map(|i| {
                                crate::view::View::Button(crate::view::Button(format!(
                                    "Workspace Tab {i:02}"
                                )))
                            })
                            .collect(),
                    },
                ),
                crate::view::View::Button(crate::view::Button("Export")),
                crate::view::View::Button(crate::view::Button("Share")),
            ])
        },
        crate::app::Viewport {
            width: 1200,
            height: 240,
        },
        1.0,
    )
    .expect("wrap harness builds");
    let first_btn_id = wrap_harness.tree().root.children[0].id;
    let first_btn_w = wrap_harness
        .layout_metrics(first_btn_id)
        .expect("btn metrics")
        .bounds[2];

    let solo_harness = crate::testing::UiTestHarness::from_view_factory(
        || {
            crate::view::View::Button(
                crate::view::Button("1")
                    .action_id("tool")
                    .action_value("v1"),
            )
        },
        crate::app::Viewport {
            width: 1200,
            height: 240,
        },
        1.0,
    )
    .expect("solo harness");
    let solo_w = solo_harness
        .layout_metrics(solo_harness.tree().root.id)
        .expect("solo metrics")
        .bounds[2];
    assert!(
        first_btn_w + 0.5 >= solo_w,
        "sibling button must not shrink when Wrap sits in Grow(1): got {first_btn_w} vs solo {solo_w}"
    );
}

#[test]
fn aot_emits_timeline_properties_and_horizontal_scroll_scrollbar() {
    let source = r#"
app AotTimelineHScroll {
  window { title: "T" size: 640, 320 min_size: 400, 200 }
  record Marker { time: Float; label: String; }
  bind playhead: Float = 1.5;
  bind ls: Float = 1.0;
  bind le: Float = 4.0;
  bind ss: Float = 2.0;
  bind se: Float = 6.0;
  bind markers: List<Marker> = [{ time: 2.0, label: "Drop" }];
  action seek;
  action move_marker;
  view {
    VStack(spacing: 8) {
      HorizontalScrollView(300, scrollbar: never) {
        Text("wide")
      }
      TimelineView(
        playhead,
        duration: 16.0,
        ruler_height: 32,
        header_indent: 80,
        bpm: 120,
        time_signature: [3, 4],
        markers: markers,
        loop_start: ls,
        loop_end: le,
        selection_start: ss,
        selection_end: se,
        action: seek,
        on_marker_move: move_marker
      )
    }
  }
}
"#;
    let runtime = compile("aot_timeline_hscroll.ame", source).expect("DSL compiles");
    let out_dir = std::env::temp_dir().join(format!("ame_aot_tl_hs_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    crate::lang::aot::emit_rust_app_skeleton(&runtime, &out_dir).expect("AOT emits");
    let main_rs = std::fs::read_to_string(out_dir.join("src/main.rs")).unwrap();
    let _ = std::fs::remove_dir_all(&out_dir);

    for expected in [
        ".scrollbar(ame_ui::view::ScrollbarVisibility::Never)",
        ".ruler_height(32)",
        ".header_indent(80)",
        ".time_signature(120.0, 3, 4)",
        "ame_ui::view::TimelineMarker::new(",
        ".loop_region(1.0, 4.0)",
        ".selection(2.0, 6.0)",
        r#".interaction_action(ame_ui::view::TimelineInteraction::MarkerMove, "move_marker")"#,
    ] {
        assert!(
            main_rs.contains(expected),
            "missing {expected} in:
{main_rs}"
        );
    }
}

#[test]
fn aot_emits_control_modifiers_exhaustively() {
    let source = r##"
app AotControlsFull {
  window { title: "T" size: 640, 320 min_size: 400, 200 }
  bind txt: String = "secret"
  bind num: Float = 0.5
  bind sel: String = "a"
  action go;
  action change_txt;
  action change_num;
  action change_sel;
  view {
    VStack(spacing: 8) {
      Button("Save", action: go, tone: primary, size: small, icon: "check").tooltip("Save now")
      TextField(txt, "pass", secure: true, debounce_ms: 150, action: change_txt)
      Slider(num, min: 0.0, max: 1.0, thumb_color: "#FF0000", track_thickness: 8.0, action: change_num)
      Select(sel, searchable: true, action: change_sel) { Option("a", "Alpha") }
    }
  }
}
"##;
    let runtime = compile("aot_controls_full.ame", source).expect("DSL compiles");
    let out_dir = std::env::temp_dir().join(format!("ame_aot_ctrls_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    crate::lang::aot::emit_rust_app_skeleton(&runtime, &out_dir).expect("AOT emits");
    let main_rs = std::fs::read_to_string(out_dir.join("src/main.rs")).unwrap();
    let _ = std::fs::remove_dir_all(&out_dir);

    for expected in [
        ".primary()",
        ".small()",
        r#".icon("check")"#,
        r#".tooltip("Save now")"#,
        ".password(true)",
        ".allow_reveal(true)",
        ".with_debounce_ms(150)",
        r##".thumb_color("#FF0000")"##,
        ".track_thickness(8.0)",
        ".searchable(true)",
    ] {
        assert!(
            main_rs.contains(expected),
            "missing {expected} in:
{main_rs}"
        );
    }
}

#[test]
fn aot_emits_card_animation_and_virtual_list_fields_exhaustively() {
    let source = r##"
app AotContainersFull {
  window { title: "T" size: 640, 320 min_size: 400, 200 }
  bind op: Float = 0.8
  view {
    VStack(spacing: 8) {
      Card(padding: 12, background: "#112233", hover_color: "#223344") {
        Text("card").opacity(op).frame(width: 120, height: 40)
      }
    }
  }
}
"##;
    let runtime = compile("aot_containers_full.ame", source).expect("DSL compiles");
    let out_dir = std::env::temp_dir().join(format!("ame_aot_cont_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    crate::lang::aot::emit_rust_app_skeleton(&runtime, &out_dir).expect("AOT emits");
    let main_rs = std::fs::read_to_string(out_dir.join("src/main.rs")).unwrap();
    let _ = std::fs::remove_dir_all(&out_dir);

    for expected in [
        r##"hover_color: Some("#223344".to_owned())"##,
        "opacity: 0.8",
        "width: Some(120), height: Some(40)",
    ] {
        assert!(
            main_rs.contains(expected),
            "missing {expected} in:\n{main_rs}"
        );
    }
}

#[test]
fn aot_emitter_preserves_virtual_list_and_diff_fields() {
    use crate::view::{
        AdaptiveGridSpec, AnimationSpec, DiffMode, DiffRow, DiffView, Easing, ShadowEffects,
        SoftShadowSpec, View,
    };
    let tree = View::VStack(vec![
        View::CardStyled {
            children: vec![View::Text("hi".to_owned())],
            padding: Some(8),
            spacing: Some(4),
            hover_color: Some("#111111".to_owned()),
            hover_border_color: Some("#222222".to_owned()),
            hover_duration_ms: Some(180),
            hover_easing: Some(Easing::EaseOut),
            hover_elevation: Some(4.0),
            hover_strength: Some(0.5),
            hover_scale: Some(1.02),
            background_color: None,
            border_color: None,
            radius: Some(8.0),
            corner_radii: None,
            border: Some(true),
            border_width: Some(1.5),
            corner_smoothing: Some(0.6),
            shadows: Some(ShadowEffects {
                inner: None,
                soft: Some(SoftShadowSpec::new([0.0, 4.0], 8.0, 64, 16.0, 32)),
            }),
        },
        View::Opacity {
            opacity: 0.5,
            animation: Some(AnimationSpec::new(200, Easing::EaseInOut)),
            child: Box::new(View::Frame {
                width: Some(100),
                height: Some(50),
                animation: Some(AnimationSpec::new(150, Easing::Linear)),
                child: Box::new(View::Spacer),
            }),
        },
        View::virtual_list_grid_windowed(
            240,
            40,
            2,
            100,
            10,
            "vlist_src",
            AdaptiveGridSpec {
                min_item_width: 80,
                max_item_width: Some(160),
                max_columns: 4,
                spacing: 8,
            },
            Vec::<(crate::view::StableKey, View)>::new(),
        ),
        View::horizontal_virtual_list_windowed(
            320,
            80,
            60,
            2,
            50,
            5,
            "hlist_src",
            Vec::<(crate::view::StableKey, View)>::new(),
        ),
        View::Diff(
            DiffView::new(vec![DiffRow::Equal {
                old_number: 1,
                new_number: 1,
                text: "same".to_owned(),
            }])
            .mode(DiffMode::Unified),
        ),
    ])
    .build()
    .expect("builds")
    .tree;
    let rust_code = crate::lang::aot::emit_static_view_tree_for_test(&tree).expect("emits");
    for expected in [
        r##"hover_border_color: Some("#222222".to_owned())"##,
        "hover_duration_ms: Some(180)",
        "hover_easing: Some(ame_ui::view::Easing::EaseOut)",
        "hover_scale: Some(1.02)",
        "border_width: Some(1.5)",
        "SoftShadowSpec",
        "duration_ms: 200",
        "duration_ms: 150",
        "total_count: 100, start_index: 10",
        r#"source_id: Some("vlist_src".to_owned())"#,
        "AdaptiveGridSpec",
        "total_count: 50, start_index: 5",
        r#"source_id: Some("hlist_src".to_owned())"#,
        "DiffMode::Unified",
    ] {
        assert!(
            rust_code.contains(expected),
            "missing {expected} in:\n{rust_code}"
        );
    }
}

#[test]
fn initialize_lazy_windows_for_headless_does_not_freeze_non_lazy_virtual_list() {
    let source = r#"
app VirtualListHeadlessRepro {
  window { title: "Virtual list repro" size: 640, 480 min_size: 320, 240 }
  record Row { id: String; name: String; kind: String; }
  bind rows: List<Row> = [];
  action open_row;
  view {
    VStack(spacing: 8) {
      VirtualList(rows, row, key: id, height: 240, row_height: 64, overscan: 4, variable_height: true) {
        HStack(spacing: 8) {
          Button("{row.name}", action: open_row)
          Caption("{row.kind}")
        }
      }
    }
  }
}
"#;
    let mut runtime = compile("vlist_headless_repro.ame", source).expect("valid app");
    runtime.initialize_lazy_windows_for_headless();
    assert!(
        runtime.virtual_list_size("rows").is_none(),
        "non-lazy VirtualList binding must not have virtual_list_size seeded"
    );

    let mut row = std::collections::BTreeMap::new();
    row.insert("id".to_owned(), Value::String("folder-1".to_owned()));
    row.insert("name".to_owned(), Value::String("Footage".to_owned()));
    row.insert("kind".to_owned(), Value::String("Folder".to_owned()));
    runtime
        .set_binding("rows", Value::List(vec![Value::Record(row)]))
        .expect("set_binding succeeds");

    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    assert!(
        harness.find_button("Footage").is_some(),
        "row button from set_binding must appear in VirtualList"
    );
}
