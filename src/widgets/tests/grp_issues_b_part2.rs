use super::*;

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
