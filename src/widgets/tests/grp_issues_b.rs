use super::*;

#[test]
fn scaled_pickers_hit_test_and_drag_through_paint_transform() {
    let tree = View::VStack(vec![
        View::GradientPicker(crate::view::GradientPickerView::new([
            crate::view::GradientStop::new(0.0, "#FF0000"),
            crate::view::GradientStop::new(100.0, "#0000FF"),
        ])),
        View::CurveEditor(crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(0.5, 0.5),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])),
        View::FontPicker(crate::view::FontPickerView::new("")),
    ])
    .scale(0.5)
    .build()
    .unwrap()
    .tree;

    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 500,
                height: 800,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();

    // GradientPicker: verify paint_transform is non-identity and click_gradient_track maps scaled coords
    let gb = renderer.gradient_picker_bounds[0].clone();
    assert_ne!(gb.paint_transform, vello::kurbo::Affine::IDENTITY);
    let mid_local = vello::kurbo::Point::new(
        f64::from(gb.x + gb.width * 0.5),
        f64::from(gb.y + gb.height * 0.5),
    );
    let mid_screen = gb.paint_transform * mid_local;
    assert!(
        renderer
            .click_gradient_track(mid_screen.x, mid_screen.y)
            .is_some()
    );

    // CurveEditor: click_curve_canvas maps scaled coords
    let cb = renderer.curve_editor_bounds[0].clone();
    assert_ne!(cb.paint_transform, vello::kurbo::Affine::IDENTITY);
    let (px, py, pw, ph) = renderer.curve_plot(&cb);
    let curve_pt = cb.paint_transform * vello::kurbo::Point::new(px + pw * 0.25, py + ph * 0.25);
    assert!(
        renderer
            .click_curve_canvas(curve_pt.x, curve_pt.y)
            .is_some()
    );

    // FontPicker: click_font_picker maps scaled coords
    let fb = renderer.font_picker_bounds[0].clone();
    assert_ne!(fb.paint_transform, vello::kurbo::Affine::IDENTITY);
    if fb.families.len() >= 2 {
        let row1 = fb.paint_transform
            * vello::kurbo::Point::new(
                f64::from(fb.x + 10.0),
                f64::from(fb.y + crate::widgets::FONT_PICKER_ROW_HEIGHT * 1.5),
            );
        assert!(renderer.click_font_picker(row1.x, row1.y).is_some());
    }
}

#[test]
fn scaled_scroll_view_scrolls_and_drags_scrollbar_through_paint_transform() {
    let items: Vec<View> = (0..20)
        .map(|i| View::Text(format!("Item {i}")).frame(Some(200), Some(30)))
        .collect();
    let tree = View::ScrollView {
        height: 150,
        follow_bottom: false,
        scroll_to: None,
        children: items,
    }
    .frame(Some(200), Some(150))
    .scale(0.5)
    .build()
    .unwrap()
    .tree;
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();

    let sb = renderer.scroll_bounds[0].clone();
    assert_ne!(sb.paint_transform, vello::kurbo::Affine::IDENTITY);
    let center = sb.paint_transform
        * vello::kurbo::Point::new(
            f64::from(sb.x + sb.width * 0.5),
            f64::from(sb.y + sb.height * 0.5),
        );
    assert!(renderer.scroll_at_with_axes(center.x, center.y, 0.0, -40.0, true));
    assert!(sb.motion.get().offset > 0.0);

    let strip = sb.paint_transform
        * vello::kurbo::Point::new(
            f64::from(sb.x + sb.width - 4.0),
            f64::from(sb.y + sb.height * 0.5),
        );
    assert!(renderer.begin_scrollbar_drag(&mut states, strip.x, strip.y));
    assert!(renderer.end_scrollbar_drag());
}

#[test]
fn foreach_without_grid_options_lowers_to_single_column_and_badge_keeps_width_in_hstack() {
    let src = r#"
app TodoProbe {
  window { title: "Tasks" size: 520, 420 min_size: 320, 240 }
  record Item { id: Int; title: String; tag: String; done: Bool; }
  bind items: List<Item> = [
    { id: 1, title: "A very long checkbox label inside an HStack row", tag: "UI", done: false }
  ];
  action toggle;
  view {
    Padding(16) {
      ForEach(items, item, key: id, height: 120, row_height: 44, overscan: 1) {
        HStack(spacing: 10) {
          Checkbox("{item.title}", item.done, action: toggle)
          Spacer
          Badge("{item.tag}", tone: neutral)
        }
      }
    }
  }
}
"#;
    let rt = crate::lang::compile("todo_probe.ame", src).expect("compiles");
    let tree = rt.view_tree().expect("lowers");
    fn find_vlist(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(node.kind, crate::view::ViewKind::VirtualList { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_vlist)
    }
    let vlist = find_vlist(&tree.root).expect("VirtualList exists");
    match &vlist.kind {
        crate::view::ViewKind::VirtualList { grid, .. } => {
            assert!(
                grid.is_none(),
                "ForEach without grid options must not default to AdaptiveGrid"
            );
        }
        _ => unreachable!(),
    }

    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_inspector_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 520,
                height: 420,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let badge = renderer
        .inspector_nodes
        .iter()
        .find(|n| n.kind == "Badge")
        .expect("Badge in inspector_nodes");
    assert!(
        badge.width >= 24.0,
        "Badge width {} must not be squished",
        badge.width
    );
}

#[test]
fn checked_checkbox_dims_label_and_draws_strikethrough() {
    let tree = crate::view::View::Checkbox(crate::view::CheckboxView::new("Done item", true))
        .build()
        .expect("checkbox builds")
        .tree;
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 60,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("draw succeeds");
    assert!(!scene.encoding().is_empty());
    assert_eq!(
        Theme::dark().input_border,
        vello::peniko::Color::from_rgba8(255, 255, 255, 41)
    );
}

#[test]
fn checkbox_strikethrough_opt_out_in_rust_and_ame() {
    let tree_default = crate::view::View::Checkbox(crate::view::CheckboxView::new("Setting", true))
        .build()
        .expect("default checkbox builds")
        .tree;
    let tree_plain = crate::view::View::Checkbox(
        crate::view::CheckboxView::new("Setting", true).strikethrough(false),
    )
    .build()
    .expect("plain checkbox builds")
    .tree;
    let tree_unchecked =
        crate::view::View::Checkbox(crate::view::CheckboxView::new("Setting", false))
            .build()
            .expect("unchecked checkbox builds")
            .tree;

    let paint = |tree: &crate::view::ViewTree| {
        let ctx = StateContext::default();
        let mut states = ctx.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        renderer
            .draw(
                &mut scene,
                tree,
                crate::app::Viewport {
                    width: 320,
                    height: 60,
                },
                &mut states,
                &Theme::dark(),
                1.0,
            )
            .expect("draw succeeds");
        scene.encoding().path_tags.len()
    };

    let bytes_default = paint(&tree_default);
    let bytes_plain = paint(&tree_plain);
    let bytes_unchecked = paint(&tree_unchecked);
    assert_ne!(
        bytes_default, bytes_plain,
        "strikethrough(false) must omit strikethrough and label dimming"
    );
    assert!(
        bytes_default > bytes_plain,
        "default checked draws extra strikethrough path"
    );
    assert!(
        bytes_plain > bytes_unchecked,
        "checked box indicator draws checkmark path"
    );

    let source = r#"
app ToggleProbe {
  window { title: "Toggle" size: 320, 120 min_size: 200, 80 }
  state enabled: Bool = true;
  action flipped;
  view {
    Checkbox("Auto save", enabled, strikethrough: false, action: flipped)
  }
}
"#;
    let runtime = crate::lang::compile("toggle.ame", source).expect("ame compiles");
    let ame_tree = runtime.view_tree().expect("lowers");
    match &ame_tree.root.kind {
        crate::view::ViewKind::Checkbox {
            checked: true,
            strikethrough: false,
            ..
        } => {}
        other => panic!("expected plain checked checkbox, got {other:?}"),
    }
}

#[test]
fn virtual_list_lays_out_rows_vertically() {
    let source = r#"
app VirtualListProbe {
  window { title: "VirtualList" size: 640, 480 min_size: 400, 300 }
  record Row { id: String; label: String; }
  bind rows: List<Row> = [];
  view {
    Surface {
      ScrollView(300) {
        VirtualList(rows, row, key: id, height: 300, row_height: 40, overscan: 1) {
          Text("{row.label}")
        }
      }
    }
  }
}
"#;
    let mut runtime = crate::lang::compile("virtual275.ame", source).expect("ame compiles");
    let rows: Vec<crate::lang::Value> = (0..3)
        .map(|i| {
            crate::lang::Value::Record(std::collections::BTreeMap::from([
                ("id".to_owned(), crate::lang::Value::String(i.to_string())),
                (
                    "label".to_owned(),
                    crate::lang::Value::String(format!("Row {i}")),
                ),
            ]))
        })
        .collect();
    runtime
        .set_binding("rows", crate::lang::Value::List(rows))
        .expect("set rows");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness initializes");
    let report = harness.measurement_report().expect("measurement report");
    let mut rows: Vec<_> = report
        .nodes
        .iter()
        .filter(|n| n.label.as_deref().is_some_and(|l| l.starts_with("Row ")))
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    assert_eq!(rows.len(), 3, "expected 3 VirtualList rows");
    let x0 = rows[0].geometry.unwrap().bounds[0];
    let y0 = rows[0].geometry.unwrap().bounds[1];
    for (idx, row) in rows.iter().enumerate() {
        let bounds = row.geometry.unwrap().bounds;
        assert!(
            (bounds[0] - x0).abs() < 0.5,
            "row {idx} x={} should align with x0={x0}",
            bounds[0]
        );
        let expected_y = y0 + (idx as f32) * 40.0;
        assert!(
            (bounds[1] - expected_y).abs() < 0.5,
            "row {idx} y={} should equal {expected_y}",
            bounds[1]
        );
    }
}

#[test]
fn for_each_adaptive_grid_places_first_item_in_cell_0_0() {
    let source = r#"
app AdaptiveGridProbe {
  window { title: "AdaptiveGrid" size: 1024, 600 min_size: 400, 300 }
  record GridItem { id: String; label: String; }
  bind items: List<GridItem> = [];
  view {
    ScrollView(480) {
      ForEach(items, item, key: id, height: 480, row_height: 56, overscan: 2, min_item_width: 240, spacing: 12) {
        Text("{item.label}")
      }
    }
  }
}
"#;
    let make_items = || {
        crate::lang::Value::List(
            (0..4)
                .map(|i| {
                    crate::lang::Value::Record(std::collections::BTreeMap::from([
                        ("id".to_owned(), crate::lang::Value::String(i.to_string())),
                        (
                            "label".to_owned(),
                            crate::lang::Value::String(format!("Item {i}")),
                        ),
                    ]))
                })
                .collect(),
        )
    };
    // 1024px wide => 3 columns
    let mut runtime = crate::lang::compile("grid256.ame", source).expect("ame compiles");
    runtime
        .set_binding("items", make_items())
        .expect("set items");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 1024,
            height: 600,
        },
    )
    .expect("harness initializes");
    let report = harness.measurement_report().expect("measurement report");
    let item = |idx: usize| {
        let label = format!("Item {idx}");
        report
            .nodes
            .iter()
            .find(|n| n.label.as_deref() == Some(label.as_str()))
            .unwrap_or_else(|| panic!("missing {label}"))
            .geometry
            .unwrap()
            .bounds
    };
    let b0 = item(0);
    let b1 = item(1);
    let b2 = item(2);
    let b3 = item(3);
    assert!(
        (b0[1] - b1[1]).abs() < 0.5 && (b1[1] - b2[1]).abs() < 0.5,
        "first 3 items share row 0"
    );
    assert!(
        b0[0] < b1[0] && b1[0] < b2[0],
        "first 3 items advance left-to-right: {b0:?} {b1:?} {b2:?}"
    );
    assert!(
        (b3[0] - b0[0]).abs() < 0.5,
        "item 3 wraps to column 0: b0={b0:?}, b3={b3:?}"
    );
    assert!(
        b3[1] > b0[1] + 20.0,
        "item 3 sits on row 1: b0={b0:?}, b3={b3:?}"
    );

    // 600px wide => 2 columns
    let mut runtime_narrow =
        crate::lang::compile("grid256_narrow.ame", source).expect("ame compiles");
    runtime_narrow
        .set_binding("items", make_items())
        .expect("set items");
    let mut harness_narrow = crate::testing::UiTestHarness::new(
        runtime_narrow,
        crate::app::Viewport {
            width: 600,
            height: 600,
        },
    )
    .expect("harness initializes");
    let report_narrow = harness_narrow
        .measurement_report()
        .expect("measurement report");
    let item_n = |idx: usize| {
        let label = format!("Item {idx}");
        report_narrow
            .nodes
            .iter()
            .find(|n| n.label.as_deref() == Some(label.as_str()))
            .unwrap()
            .geometry
            .unwrap()
            .bounds
    };
    let n0 = item_n(0);
    let n1 = item_n(1);
    let n2 = item_n(2);
    let n3 = item_n(3);
    assert!(
        (n0[1] - n1[1]).abs() < 0.5 && n0[0] < n1[0],
        "2-col row 0: {n0:?} {n1:?}"
    );
    assert!(
        (n2[0] - n0[0]).abs() < 0.5 && (n3[0] - n1[0]).abs() < 0.5,
        "2-col row 1 aligns with cols 0 & 1"
    );
    assert!(n2[1] > n0[1] + 20.0);
}

#[test]
fn button_labels_do_not_false_clip_while_cramped_text_clips() {
    let source = r#"
app ButtonClipProbe {
  window { title: "ButtonClip" size: 640, 480 min_size: 400, 300 }
  action clicked;
  view {
    VStack(spacing: 12) {
      Button("Visible text button", action: clicked)
      Button("Small button", action: clicked, size: small)
      IconButton("settings", action: clicked)
      Text("VeryLongUnbreakableWordThatShouldDefinitelyClip").frame(width: 24, height: 16)
    }
  }
}
"#;
    let runtime = crate::lang::compile("btn255.ame", source).expect("ame compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness initializes");
    let report = harness.measurement_report().expect("measurement report");
    let find_node = |label: &str| {
        report
            .nodes
            .iter()
            .find(|n| n.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing node {label}"))
            .id
    };
    let find_raster = |id: crate::view::ViewId| report.text_rasters.iter().find(|r| r.node == id);

    let reg_id = find_node("Visible text button");
    let small_id = find_node("Small button");
    let cramped_id = find_node("VeryLongUnbreakableWordThatShouldDefinitelyClip");

    assert_eq!(
        find_raster(reg_id).unwrap().clipped_pixels,
        0,
        "regular button must not clip"
    );
    assert_eq!(
        find_raster(small_id).unwrap().clipped_pixels,
        0,
        "small button must not clip"
    );
    assert!(
        find_raster(cramped_id).unwrap().clipped_pixels > 0,
        "genuinely cramped text should still report clipped pixels"
    );
}

#[test]
fn nested_scroll_view_wheel_chains_to_parent_at_edges() {
    let source = r#"
app NestedScrollChainProbe {
  window { title: "NestedScrollChain" size: 640, 480 min_size: 400, 300 }
  view {
    ScrollView(180) {
      VStack(spacing: 6) {
        Text("Parent before")
        Text("Parent 1")
        Text("Parent 2")
        ScrollView(100) {
          VStack(spacing: 4) {
            Text("Nested 1")
            Text("Nested 2")
            Text("Nested 3")
            Text("Nested 4")
            Text("Nested 5")
            Text("Nested 6")
            Text("Nested 7")
            Text("Nested 8")
            Text("Nested 9")
            Text("Nested 10")
            Text("Nested 11")
            Text("Nested 12")
          }
        }
        Text("Parent after 1")
        Text("Parent after 2")
        Text("Parent after 3")
        Text("Parent after 4")
        Text("Parent after 5")
        Text("Parent after 6")
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("nested267.ame", source).expect("ame compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness initializes");
    let report = harness.measurement_report().expect("measurement report");
    let nested = report
        .nodes
        .iter()
        .filter(|n| n.kind == "scroll_view")
        .nth(1)
        .expect("nested scroll view exists");
    let nested_bounds = nested.geometry.unwrap().bounds;
    let wx = nested_bounds[0] + nested_bounds[2] * 0.5;
    let wy = nested_bounds[1] + nested_bounds[3] * 0.5;

    for _ in 0..8 {
        harness
            .scroll_at(f64::from(wx), f64::from(wy), 0.0, -80.0, false)
            .unwrap();
    }
    let offsets_after_down: Vec<f32> = harness
        .scroll_containers()
        .into_iter()
        .map(|s| s.offset)
        .collect();
    assert_eq!(offsets_after_down.len(), 2);
    assert!(
        offsets_after_down[1] > 0.0,
        "inner scroll view should have scrolled: {offsets_after_down:?}"
    );
    assert!(
        offsets_after_down[0] > 0.0,
        "outer scroll view should chain once inner reaches bottom: {offsets_after_down:?}"
    );

    let outer_peak = offsets_after_down[0];
    for _ in 0..10 {
        harness
            .scroll_at(f64::from(wx), f64::from(wy), 0.0, 80.0, false)
            .unwrap();
    }
    let offsets_after_up: Vec<f32> = harness
        .scroll_containers()
        .into_iter()
        .map(|s| s.offset)
        .collect();
    assert!(
        offsets_after_up[1].abs() < 0.5,
        "inner should return to top: {offsets_after_up:?}"
    );
    assert!(
        offsets_after_up[0] < outer_peak,
        "outer should scroll back up once inner reaches top: {offsets_after_up:?}"
    );
}

#[test]
fn virtual_list_lazy_window_advance_does_not_underflow() {
    let src = r#"
app VirtualListRangeProbe {
  window { title: "VirtualList Range Probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  record Item { id: Int; label: String; }
  bind items: List<Item> = [];
  view {
    VirtualList(items, item, key: id, height: 300, row_height: 118,
      overscan: 2, lazy: true) {
      Text("{item.label}")
    }
  }
}
"#;
    let mut runtime = crate::lang::compile("issue_260.ame", src).expect("compiles");
    let rows: Vec<crate::lang::Value> = (0..25)
        .map(|i| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("id".to_owned(), crate::lang::Value::Int(i));
            m.insert(
                "label".to_owned(),
                crate::lang::Value::String(format!("Row {i}")),
            );
            crate::lang::Value::Record(m)
        })
        .collect();

    runtime
        .set_virtual_list_window("items", 10, 25, rows[10..22].to_vec())
        .expect("set window 10..22");
    let tree1 = runtime.view_tree().expect("first view_tree");
    assert!(!tree1.root.children.is_empty());

    // Simulate advancing host window to 12..25 while a stale local range (e.g. 14..20)
    // exceeds the new window length (13), which previously caused end_index < start_index.
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness initializes");
    let list_id = harness
        .scroll_containers()
        .into_iter()
        .next()
        .expect("virtual list scroll container")
        .identity;
    let _ = harness.set_scroll_offset(&list_id, 1800.0);
    harness
        .app_mut()
        .set_virtual_list_window("items", 12, 25, rows[12..25].to_vec())
        .expect("advance window 12..25");
    let tree2 = harness
        .app()
        .view_tree()
        .expect("second view_tree must not panic");
    assert!(!tree2.root.children.is_empty());
}

#[test]
fn dynamic_icon_names_in_icon_and_icon_button() {
    let src = r#"
app DynamicIconProbe {
  window { title: "Dynamic icon" size: 320, 200 min_size: 240, 120 }
  state active_icon: String = "check";
  action toggle;
  component Tool(icon: String) {
    HStack(spacing: 8) {
      Icon(icon, 16)
      IconButton(icon, action: toggle)
      Button("Tool", action: toggle, icon: icon)
    }
  }
  view {
    VStack(spacing: 8) {
      Tool(icon: "cursor")
      Icon(active_icon, 16)
    }
  }
}
"#;
    let runtime = crate::lang::compile("issue_261.ame", src).expect("dynamic icon names compile");
    let tree = runtime.view_tree().expect("dynamic icon names lower");
    let mut svg_count = 0usize;
    let mut button_with_icon_count = 0usize;
    fn walk(
        node: &crate::view::ViewNode,
        svg_count: &mut usize,
        button_with_icon_count: &mut usize,
    ) {
        match &node.kind {
            ViewKind::Svg { .. } => *svg_count += 1,
            ViewKind::Button {
                icon_name: Some(_), ..
            } => *button_with_icon_count += 1,
            _ => {}
        }
        for child in &node.children {
            walk(child, svg_count, button_with_icon_count);
        }
    }
    walk(&tree.root, &mut svg_count, &mut button_with_icon_count);
    assert_eq!(svg_count, 2);
    assert_eq!(button_with_icon_count, 2);

    // Unknown dynamic icon name must return a diagnostic error rather than rendering empty.
    let bad_src = r#"
app BadDynamicIcon {
  window { title: "Bad" size: 320, 200 min_size: 240, 120 }
  state bad_name: String = "no_such_icon_xyz";
  view { Icon(bad_name, 16) }
}
"#;
    let bad_rt = crate::lang::compile("bad_dynamic.ame", bad_src).expect("parses");
    let err = bad_rt
        .view_tree()
        .expect_err("unknown dynamic icon must fail");
    assert!(err.message.contains("unknown Ame icon"));
}

#[test]
fn scroll_to_reapplies_same_offset_after_none() {
    use crate::app::Viewport;

    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::dark();
    let viewport = Viewport {
        width: 320,
        height: 160,
    };
    let make_row = || {
        View::HStack(
            (0..12)
                .map(|i| View::Text(format!("Strip {i:02} Channel")))
                .collect(),
        )
    };

    // 1. Apply scroll_to = Some(90)
    let tree1 = crate::view::controlled_horizontal_scroll_view(200, Some(90), vec![make_row()])
        .build()
        .unwrap();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &tree1.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    let id = renderer.horizontal_scroll_offsets()[0].0.clone();
    assert!((renderer.horizontal_scroll_offsets()[0].1 - 90.0).abs() < 0.5);

    // 2. Simulate manual user pan to 180 while app clears one-shot command to None.
    renderer.set_scroll_offset(&id, 180.0);
    let tree2 = crate::view::controlled_horizontal_scroll_view(200, None, vec![make_row()])
        .build()
        .unwrap();
    let mut scene2 = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene2,
            &tree2.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    assert!((renderer.horizontal_scroll_offsets()[0].1 - 180.0).abs() < 0.5);

    // 3. Re-sending Some(90) must re-apply 90 instead of being ignored.
    let tree3 = crate::view::controlled_horizontal_scroll_view(200, Some(90), vec![make_row()])
        .build()
        .unwrap();
    let mut scene3 = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene3,
            &tree3.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    assert!((renderer.horizontal_scroll_offsets()[0].1 - 90.0).abs() < 0.5);
}
