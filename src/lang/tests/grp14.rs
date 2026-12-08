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
            ViewKind::ContextMenu { items } if items.iter().any(|item| item.label == "新規作成") => {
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
    assert!(found_palette, "CommandPalette label & placeholder interpolated");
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
                crate::view::View::Button(crate::view::Button("1").action_id("tool").action_value("v1")),
                crate::view::View::Button(crate::view::Button("2").action_id("tool").action_value("v2")),
                crate::view::View::Button(crate::view::Button("3").action_id("tool").action_value("v3")),
                crate::view::View::Button(crate::view::Button("4").action_id("tool").action_value("v4")),
                crate::view::View::Button(crate::view::Button("5").action_id("tool").action_value("v5")),
                crate::view::View::Button(crate::view::Button("6").action_id("tool").action_value("v6")),
                crate::view::View::Button(crate::view::Button("7").action_id("tool").action_value("v7")),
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
        || crate::view::View::Button(crate::view::Button("1").action_id("tool").action_value("v1")),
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
    let out_dir =
        std::env::temp_dir().join(format!("ame_aot_tl_hs_{}", std::process::id()));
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
        assert!(main_rs.contains(expected), "missing {expected} in:
{main_rs}");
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
    let out_dir =
        std::env::temp_dir().join(format!("ame_aot_ctrls_{}", std::process::id()));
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
        assert!(main_rs.contains(expected), "missing {expected} in:
{main_rs}");
    }
}
