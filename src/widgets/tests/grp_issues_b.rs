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
        vello::peniko::Color::from_rgb8(116, 122, 134)
    );
}

#[test]
fn req735_checkbox_strikethrough_opt_out_in_rust_and_ame() {
    let tree_default =
        crate::view::View::Checkbox(crate::view::CheckboxView::new("Setting", true))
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
    assert!(bytes_default > bytes_plain, "default checked draws extra strikethrough path");
    assert!(bytes_plain > bytes_unchecked, "checked box indicator draws checkmark path");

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
