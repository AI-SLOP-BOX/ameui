use super::*;

#[test]
fn scroll_range_includes_deep_descendant_overflow() {
    let tree = View::ScrollView {
        height: 100,
        follow_bottom: false,
        scroll_to: None,
        children: vec![View::Frame {
            width: None,
            height: Some(420),
            animation: None,
            child: Box::new(View::Text("deep content".to_owned())),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 500.0).expect("layout computes");
    let content_end = renderer
        .content_bottom(&layout, &tree.root.children[0], 0.0)
        .expect("descendant bounds are available");
    assert!(content_end >= 420.0, "content ended at {content_end}");
    assert!(content_end > 100.0, "scroll content must exceed viewport");
}

#[test]
fn unchanged_static_container_branches_reuse_their_recorded_scene() {
    let make_tree = |status: &str| {
        View::VStack(vec![
            View::Card(vec![View::VStack(vec![
                View::Title("Stable panel".to_owned()),
                View::Text("This whole static branch can be retained.".to_owned()),
            ])]),
            View::Text(status.to_owned()),
        ])
        .build()
        .expect("tree builds")
        .tree
    };
    let first = make_tree("ready");
    let card = first.root.children[0].identity.clone();
    // The Card itself is interactive chrome: hover/focus paint depends on
    // state outside the view tree, so it must repaint instead of replaying.
    // Its static inner branch still owns a retained scene.
    let stable_branch = first.root.children[0].children[0].identity.clone();
    let second = make_tree("updated");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 240,
    };

    renderer
        .draw(
            &mut scene,
            &first,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    assert!(
        renderer.node_scene_cache.contains_key(&stable_branch),
        "inner static branch must be retained"
    );
    assert!(
        !renderer.node_scene_cache.contains_key(&card),
        "hover-dependent card chrome must repaint instead of replaying"
    );

    let cache_hits_before = renderer.retained_scene_hits;
    scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &second,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("updated frame draws");

    assert!(
        renderer.retained_scene_hits > cache_hits_before,
        "the unchanged inner branch should reuse its retained scene"
    );
    assert!(renderer.node_scene_cache.contains_key(&stable_branch));
}

#[test]
fn root_scroll_view_uses_compact_window_height_for_its_scroll_range() {
    let tree = View::ScrollView {
        height: 720,
        follow_bottom: false,
        scroll_to: None,
        children: vec![View::Frame {
            width: None,
            height: Some(1000),
            animation: None,
            child: Box::new(View::Spacer),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 560,
                height: 420,
            },
            &mut states,
            &Theme::light(),
            2.0,
        )
        .expect("compact frame draws");
    let scroll = &renderer.scroll_bounds[0];
    assert_eq!(scroll.height, 392.0);
    assert!(
        scroll.max_offset >= 608.0,
        "scroll range: {}",
        scroll.max_offset
    );
}

#[test]
fn layout_limits_bound_a_child_frame() {
    let tree = View::Frame {
        width: Some(320),
        height: Some(120),
        animation: None,
        child: Box::new(View::Spacer),
    }
    .layout_limits(Some(96), Some(180), Some(48), Some(80))
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 500.0).expect("layout computes");
    let bounds = layout.layout(root).expect("root layout is available");
    assert_eq!(bounds.size.width, 180.0);
    assert_eq!(bounds.size.height, 80.0);
}

#[test]
fn grid_uses_equal_fractional_columns_and_auto_rows() {
    let tree = View::grid(
        2,
        12,
        [
            View::Card(vec![View::Text("First cell".to_owned())]),
            View::Card(vec![View::Text("Second cell".to_owned())]),
            View::Card(vec![View::Text("Third cell".to_owned())]),
        ],
    )
    .build()
    .expect("grid builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 500,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("grid renders");

    let grid_node = renderer.layout_nodes[&tree.root.id];
    let grid_layout = renderer.layout_tree.layout(grid_node).unwrap();
    let first = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[0].id])
        .unwrap();
    let second = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[1].id])
        .unwrap();
    let third = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[2].id])
        .unwrap();

    assert!((first.size.width - second.size.width).abs() < 1.0);
    assert!((second.location.x - first.location.x - first.size.width - 12.0).abs() < 1.0);
    assert!((third.location.y - first.location.y - first.size.height - 12.0).abs() < 1.0);
    assert!(grid_layout.size.width >= first.size.width + second.size.width + 12.0);
}

#[test]
fn virtual_list_lays_out_only_visible_keyed_rows_and_updates_window_on_scroll() {
    let rows = (0..100).map(|index| {
        (
            crate::view::StableKey::from(index as u64),
            View::Text(format!("Row {index}")),
        )
    });
    let tree = View::virtual_list(200, 40, 1, rows)
        .build()
        .expect("virtual list builds")
        .tree;
    let row_ids: Vec<_> = tree.root.children.iter().map(|row| row.id).collect();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 520,
        height: 360,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial virtual-list frame draws");
    let initially_laid_out: Vec<_> = row_ids
        .iter()
        .copied()
        .filter(|id| renderer.layout_nodes.contains_key(id))
        .collect();
    assert!(
        initially_laid_out.len() <= 8,
        "laid out {} rows",
        initially_laid_out.len()
    );
    assert!(initially_laid_out.contains(&row_ids[0]));

    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 800.0,
        velocity: 0.0,
        ..ScrollMotion::default()
    });
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scrolled virtual-list frame draws");
    assert!(!renderer.layout_nodes.contains_key(&row_ids[0]));
    assert!(renderer.layout_nodes.contains_key(&row_ids[20]));
    assert!(
        renderer.layout_nodes.len() < 20,
        "layout retains only active row nodes"
    );
}

#[test]
fn windowed_virtual_list_reports_global_scroll_range_to_its_frontend() {
    let build_tree = |start: usize, end: usize| {
        View::virtual_list_windowed(
            200,
            40,
            1,
            1000,
            start,
            "rows",
            (start..end).map(|index| {
                (
                    crate::view::StableKey::from(index as u64),
                    View::Text(format!("Row {index}")),
                )
            }),
        )
        .build()
        .expect("windowed virtual list builds")
        .tree
    };
    let mut tree = build_tree(0, 6);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 520,
        height: 360,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 800.0,
        velocity: 0.0,
        ..ScrollMotion::default()
    });
    let requested = renderer.requested_virtual_list_ranges(&mut states).unwrap();
    assert_eq!(requested.get("rows"), Some(&(19..26)));

    tree = build_tree(19, 26);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    assert!(
        renderer
            .layout_nodes
            .contains_key(&tree.root.children[1].id)
    );
    assert_eq!(renderer.scroll_bounds[0].max_offset, 39_800.0);
}

#[test]
fn horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height() {
    let mut runtime = crate::lang::compile(
        "workspace_catalog.ame",
        include_str!("../../../examples/workspace_catalog.ame"),
    )
    .expect("workspace example compiles");
    let rows = (1..=6)
        .map(|id| {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("id".to_owned(), crate::lang::Value::Int(id));
            fields.insert(
                "name".to_owned(),
                crate::lang::Value::String(format!("Item {id}")),
            );
            fields.insert(
                "group".to_owned(),
                crate::lang::Value::String("Design".to_owned()),
            );
            fields.insert(
                "summary".to_owned(),
                crate::lang::Value::String("A reusable preference description".to_owned()),
            );
            fields.insert("enabled".to_owned(), crate::lang::Value::Bool(true));
            fields.insert("selected".to_owned(), crate::lang::Value::Bool(id == 1));
            crate::lang::Value::Record(fields)
        })
        .collect();
    runtime
        .set_binding("items", crate::lang::Value::List(rows))
        .expect("catalog rows match the declared record type");
    let tree = runtime.view_tree().expect("workspace tree builds");

    fn absolute_bounds(
        renderer: &WidgetRenderer,
        node: &ViewNode,
        parent_origin: (f32, f32),
        target: ViewId,
    ) -> Option<(f32, f32, f32, f32)> {
        let layout_node = *renderer.layout_nodes.get(&node.id)?;
        let bounds = renderer.layout_tree.layout(layout_node).ok()?;
        let x = parent_origin.0 + bounds.location.x;
        let y = parent_origin.1 + bounds.location.y;
        if node.id == target {
            return Some((x, y, bounds.size.width, bounds.size.height));
        }
        node.children
            .iter()
            .find_map(|child| absolute_bounds(renderer, child, (x, y), target))
    }

    fn ancestor_widths(
        renderer: &WidgetRenderer,
        node: &ViewNode,
        target: ViewId,
    ) -> Option<Vec<f32>> {
        let layout_node = *renderer.layout_nodes.get(&node.id)?;
        let bounds = renderer.layout_tree.layout(layout_node).ok()?;
        if node.id == target {
            return Some(Vec::new());
        }
        for child in &node.children {
            if let Some(mut widths) = ancestor_widths(renderer, child, target) {
                widths.insert(0, bounds.size.width);
                return Some(widths);
            }
        }
        None
    }

    fn find_main_columns(node: &ViewNode) -> Option<&ViewNode> {
        if matches!(
            node.kind,
            ViewKind::Stack {
                axis: StackAxis::Horizontal,
                ..
            }
        ) && node.children.len() == 2
            && node.children.iter().all(|child| find_card(child).is_some())
        {
            return Some(node);
        }
        node.children.iter().find_map(find_main_columns)
    }
    fn find_card(node: &ViewNode) -> Option<&ViewNode> {
        if matches!(node.kind, ViewKind::Card) {
            return Some(node);
        }
        node.children.iter().find_map(find_card)
    }
    let main_columns = find_main_columns(&tree.root).expect("two-column workspace layout");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    for (width, height) in [(600, 440), (980, 680)] {
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport { width, height },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("workspace layout draws");
        let (x, _, row_width, _) =
            absolute_bounds(&renderer, &tree.root, (0.0, 0.0), main_columns.id)
                .expect("main columns are in the computed layout");
        let list_card = find_card(&main_columns.children[0]).expect("catalog card exists");
        let detail_card = find_card(&main_columns.children[1]).expect("detail card exists");
        let (_, _, list_width, list_height) =
            absolute_bounds(&renderer, &tree.root, (0.0, 0.0), list_card.id)
                .expect("catalog card is in the layout");
        let (detail_x, _, detail_width, _) =
            absolute_bounds(&renderer, &tree.root, (0.0, 0.0), detail_card.id)
                .expect("detail card is in the layout");
        let widths = ancestor_widths(&renderer, &tree.root, main_columns.id)
            .expect("column ancestors are available");
        assert!(
            x + row_width <= width as f32,
            "columns exceed {width}px: x={x} width={row_width}, list={list_width}, detail_x={detail_x}, detail={detail_width}, ancestor widths={widths:?}"
        );
        assert!(
            detail_x + detail_width <= width as f32,
            "detail exceeds {width}px"
        );
        assert!(list_width > 0.0 && list_height > 0.0);

        if width == 600 {
            let page_scroll = renderer
                .scroll_bounds
                .first()
                .expect("the page keeps a viewport-sized scroll region");
            assert!(page_scroll.height <= height as f32 - 28.0 + 1.0);
            assert!(
                page_scroll.max_offset > 0.0,
                "compact details remain reachable by scrolling"
            );
        }

        fn find_keyed_rows(node: &ViewNode) -> Option<&ViewNode> {
            if matches!(node.kind, ViewKind::ForEach | ViewKind::VirtualList { .. }) {
                return Some(node);
            }
            node.children.iter().find_map(find_keyed_rows)
        }
        let rows = find_keyed_rows(list_card).expect("catalog uses a keyed list");
        let first = absolute_bounds(&renderer, &tree.root, (0.0, 0.0), rows.children[0].id)
            .expect("first row has a layout");
        let second = absolute_bounds(&renderer, &tree.root, (0.0, 0.0), rows.children[1].id)
            .expect("second row has a layout");
        assert!(first.3 >= 48.0, "row height collapsed to {}px", first.3);
        assert!(
            second.0 >= first.0 + first.2 - 1.0 || second.1 >= first.1 + first.3 - 1.0,
            "keyed rows overlap: first={first:?} second={second:?}"
        );
    }
}

#[test]
fn cross_alignment_positions_a_control_at_the_parent_edge() {
    let tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Save")).align(crate::view::CrossAlignment::End),
    ])
    .frame(Some(500), Some(160))
    .build()
    .expect("tree builds")
    .tree;
    let aligned = &tree.root.children[0].children[0];
    let button = &aligned.children[0];
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 160.0).expect("layout computes");
    let aligned_layout = renderer.layout_nodes[&aligned.id];
    let aligned_bounds = layout
        .layout(aligned_layout)
        .expect("aligned layout exists");
    let button_layout = renderer.layout_nodes[&button.id];
    let button_bounds = layout.layout(button_layout).expect("button layout exists");
    assert!(aligned_bounds.location.x > 0.0);
    assert!(aligned_bounds.location.x + aligned_bounds.size.width <= 500.0);
    assert_eq!(button_bounds.location.x, 0.0);
}

#[test]
fn scroll_wheel_moves_content_and_hit_testing_tracks_the_new_position() {
    let tree = View::ScrollView {
        height: 100,
        follow_bottom: false,
        scroll_to: None,
        children: vec![
            View::Frame {
                width: None,
                height: Some(300),
                animation: None,
                child: Box::new(View::Spacer),
            },
            View::Button(crate::view::ButtonView::new("Bottom")),
        ],
    };
    let tree = tree.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let button = renderer.button_bounds[0].clone();
    let scroll = renderer.scroll_bounds[0].clone();
    let original_y = button.y;
    let center_x = button.x + button.width / 2.0;
    let original_center_y = button.y + button.height / 2.0;
    assert!(scroll.max_offset > 100.0);
    assert!(renderer.scroll_at(f64::from(center_x), f64::from(scroll.y + 20.0), -220.0));
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scrolled frame draws");
    let moved_id = renderer.button_bounds[0].id;
    let moved_y = renderer.button_bounds[0].y;
    let moved_h = renderer.button_bounds[0].height;
    assert!(moved_y < original_y - 100.0);
    let moved_center_y = f64::from(moved_y + moved_h / 2.0);
    assert_eq!(
        renderer.button_at(f64::from(center_x), moved_center_y),
        Some(moved_id)
    );
    assert_eq!(
        renderer.button_at(f64::from(center_x), f64::from(original_center_y)),
        None
    );
}

#[test]
fn pointer_focus_and_tab_order_match_rendered_controls() {
    let tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Save")),
        View::Button(crate::view::ButtonView::new("Unavailable").disabled(true)),
        View::Checkbox(crate::view::CheckboxView::new("Unavailable toggle", false).disabled(true)),
        View::Checkbox(crate::view::CheckboxView::new("Keep in sync", true)),
        View::TextField(TextFieldView::new("draft", "Title")),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 260,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let button = renderer.button_bounds[0].clone();
    let unavailable = renderer.button_bounds[1].clone();
    let unavailable_checkbox = renderer.button_bounds[2].clone();
    let checkbox = renderer.button_bounds[3].clone();
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    assert_eq!(renderer.focused_text_field_id(), Some(field.id));
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_button_id(), Some(button.id));
    assert!(renderer.press_focused_button());
    assert!(button.pressed.get());
    assert!(renderer.release_focused_button());
    assert!(!button.pressed.get());
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_button_id(), Some(checkbox.id));
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_text_field_id(), Some(field.id));
    let unavailable_x = f64::from(unavailable.x + unavailable.width / 2.0);
    let unavailable_y = f64::from(unavailable.y + unavailable.height / 2.0);
    let unavailable_checkbox_x =
        f64::from(unavailable_checkbox.x + unavailable_checkbox.width / 2.0);
    let unavailable_checkbox_y =
        f64::from(unavailable_checkbox.y + unavailable_checkbox.height / 2.0);
    assert_eq!(renderer.button_at(unavailable_x, unavailable_y), None);
    assert_eq!(
        renderer.button_at(unavailable_checkbox_x, unavailable_checkbox_y),
        None
    );
    assert_eq!(
        renderer.begin_button_press(unavailable_x, unavailable_y),
        None
    );
    assert_eq!(
        renderer.begin_button_press(unavailable_checkbox_x, unavailable_checkbox_y),
        None
    );
    let button_x = f64::from(button.x + button.width / 2.0);
    let button_y = f64::from(button.y + button.height / 2.0);
    assert_eq!(
        renderer.begin_button_press(button_x, button_y),
        Some(button.id)
    );
    assert_eq!(
        renderer.end_button_press(button_x, button_y),
        Some(button.id)
    );
    assert_eq!(
        renderer.button_at(
            f64::from(checkbox.x + checkbox.width / 2.0),
            f64::from(checkbox.y + checkbox.height / 2.0)
        ),
        Some(checkbox.id)
    );
    assert_eq!(
        renderer.button_at(
            f64::from(button.x + button.width / 2.0),
            f64::from(button.y + button.height / 2.0)
        ),
        Some(button.id)
    );
}

#[test]
fn static_modifier_opts_a_card_subtree_into_scene_reuse() {
    // REQ-386: an explicit `static { ... }` marker opts a Card (normally
    // excluded as interactive chrome) into retained-scene reuse. The whole
    // marked subtree replays from one cached scene on the next frame.
    let make_tree = |status: &str| {
        View::VStack(vec![
            View::static_subtree(View::Card(vec![View::VStack(vec![
                View::Title("Stable panel".to_owned()),
                View::Text("Retained through the static opt-in.".to_owned()),
            ])])),
            View::Text(status.to_owned()),
        ])
        .build()
        .expect("tree builds")
        .tree
    };
    let first = make_tree("ready");
    let static_wrapper = first.root.children[0].identity.clone();
    let second = make_tree("updated");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 240,
    };

    renderer
        .draw(
            &mut scene,
            &first,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    assert!(
        renderer.node_scene_cache.contains_key(&static_wrapper),
        "explicitly static subtree must be retained (REQ-386)"
    );
    let hits_before = renderer.retained_scene_hits;
    scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &second,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("updated frame draws");
    assert!(
        renderer.retained_scene_hits > hits_before,
        "static subtree scene must be replayed on the next frame"
    );
}

#[test]
fn widget_renderer_reconciles_retained_tree_and_resets_pipeline_guard() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let viewport = Viewport { width: 640, height: 480 };
    let tree1 = View::VStack(vec![
        View::Text("Static".into()),
        View::Button(crate::view::ButtonView::new("Count: 0")),
    ])
    .build()
    .expect("builds")
    .tree;
    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree1, viewport, &mut states, &Theme::light(), 1.0)
        .expect("frame 1 draws");
    assert_eq!(renderer.pipeline_guard().current_pass(), crate::retained_tree::FramePass::Idle);
    assert_eq!(renderer.last_reconcile_stats().mounted, 3);
    let root_id = renderer.retained_tree().root().expect("retained root");
    let text_id = renderer.retained_tree().get(root_id).unwrap().children[0];

    let tree2 = View::VStack(vec![
        View::Text("Static".into()),
        View::Button(crate::view::ButtonView::new("Count: 1")),
    ])
    .build()
    .expect("builds")
    .tree;
    scene = Scene::new();
    renderer
        .draw(&mut scene, &tree2, viewport, &mut states, &Theme::light(), 1.0)
        .expect("frame 2 draws");
    assert_eq!(renderer.pipeline_guard().current_pass(), crate::retained_tree::FramePass::Idle);
    assert_eq!(renderer.last_reconcile_stats().reused, 3);
    assert_eq!(renderer.last_reconcile_stats().updated_props, 1);
    assert_eq!(renderer.retained_tree().get(root_id).unwrap().children[0], text_id);
}


#[test]
fn repaint_boundary_caches_card_and_replays_when_sibling_changes() {
    let make_tree = |sibling: &str| {
        View::VStack(vec![
            View::Card(vec![View::Text("Static Card".into())]),
            View::Text(sibling.into()),
        ])
        .build()
        .expect("tree builds")
        .tree
    };
    let tree1 = make_tree("v1");
    let tree2 = make_tree("v2");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 240,
    };

    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree1, viewport, &mut states, &Theme::light(), 1.0)
        .expect("first frame draws");
    let stats1 = renderer.repaint_boundary_stats();
    assert!(stats1.boundary_misses >= 1);
    assert_eq!(stats1.boundary_hits, 0);

    scene = Scene::new();
    renderer
        .draw(&mut scene, &tree2, viewport, &mut states, &Theme::light(), 1.0)
        .expect("second frame draws");
    let stats2 = renderer.repaint_boundary_stats();
    assert!(
        stats2.boundary_hits >= 1,
        "unchanged Card boundary should replay its cached scene"
    );
}

#[test]
fn opacity_push_layer_isolates_child_boundary_when_alpha_changes() {
    let make_tree = |alpha: f32| {
        View::Opacity {
            opacity: alpha,
            animation: None,
            child: Box::new(View::Card(vec![View::Text("Isolated Child".into())])),
        }
        .build()
        .expect("tree builds")
        .tree
    };
    let tree1 = make_tree(0.8);
    let tree2 = make_tree(0.4);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 240,
    };

    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree1, viewport, &mut states, &Theme::light(), 1.0)
        .expect("first frame draws");
    assert!(renderer.repaint_boundary_stats().boundary_misses >= 1);

    scene = Scene::new();
    renderer
        .draw(&mut scene, &tree2, viewport, &mut states, &Theme::light(), 1.0)
        .expect("second frame draws");
    let stats2 = renderer.repaint_boundary_stats();
    assert!(
        stats2.opacity_isolated_replays >= 1,
        "Opacity alpha change must reuse child boundary scene without re-recording"
    );
    assert!(stats2.boundary_hits >= 1);
}

#[test]
fn render_pass_boundary_splits_liquid_glass_backdrop_and_foreground() {
    let tree = View::PaintEffect {
        spec: crate::view::PaintEffectSpec::LiquidGlass {
            color: "#1e293b".into(),
            gradient: None,
            radius: 16.0,
            blur_radius: 8,
            light_dir: None,
            swell: 0.0,
        },
        child: Box::new(View::Text("Glass Content".into())),
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 240,
    };

    let split = renderer
        .split_render_pass_scenes(&tree, viewport, &mut states, &Theme::dark(), 1.0)
        .expect("split render pass succeeds");
    assert_eq!(split.liquid_glass_bounds.len(), 1);
    assert_eq!(renderer.repaint_boundary_stats().render_pass_boundaries, 1);
}
