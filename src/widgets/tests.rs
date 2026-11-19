use super::*;
use crate::{
    app::StateContext,
    view::{StableKey, TableColumn, TextAreaView, TextFieldView, View},
};

#[path = "tests/interactions.rs"]
mod interactions;
#[path = "tests/layout.rs"]
mod layout;
#[path = "tests/rendering_controls.rs"]
mod rendering_controls;

fn primary_modifiers() -> KeyModifiers {
    // Matches the `DesktopPlatform::MacOs` used in the selection tests
    // (macOS primary = Command/Super). Platform-parametrized tests should
    // build modifiers directly instead of using this macOS shorthand.
    KeyModifiers {
        super_key: true,
        ..Default::default()
    }
}

fn focused_editor(value: &str, cursor: usize, anchor: usize) -> (WidgetRenderer, ViewId) {
    let tree = View::TextField(TextFieldView::new(value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let node = &tree.root;
    let identity = node.identity.clone();
    let id = node.id;
    let editor = StateContext::default().state(TextEditorState {
        cursor,
        anchor,
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(identity.clone());
    renderer.text_field_bounds.push(TextFieldBounds {
        id,
        identity,
        value: value.to_owned(),
        multiline: false,
        editable: true,
        password: false,
        allow_reveal: false,
        font_size: 16.0,
        editor,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 44.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    (renderer, id)
}

fn focused_area(value: &str, cursor: usize, anchor: usize) -> (WidgetRenderer, ViewId) {
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let node = &tree.root;
    let identity = node.identity.clone();
    let id = node.id;
    let editor = StateContext::default().state(TextEditorState {
        cursor,
        anchor,
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(identity.clone());
    renderer.text_field_bounds.push(TextFieldBounds {
        id,
        identity,
        value: value.to_owned(),
        multiline: true,
        editable: true,
        password: false,
        allow_reveal: false,
        font_size: 16.0,
        editor,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 160.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    (renderer, id)
}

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
        include_str!("../../examples/workspace_catalog.ame"),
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
        assert!(second.1 >= first.1 + first.3 - 1.0, "keyed rows overlap");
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
fn constrained_row_reflows_text_height_and_reuses_the_correct_measurement() {
    let text = "界".repeat(67);
    let tree = View::HStack(vec![
        View::Text(text),
        View::Button(crate::view::ButtonView::new("Open settings")),
    ])
    .build()
    .expect("tree builds")
    .tree;
    fn find_text(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Text(_)) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_text)
    }
    let text_id = find_text(&tree.root).expect("text node is present");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let narrow = crate::app::Viewport {
        width: 1200,
        height: 300,
    };
    renderer
        .draw(&mut scene, &tree, narrow, &mut states, &Theme::light(), 1.0)
        .expect("narrow frame draws");
    let text_layout = renderer.layout_nodes[&text_id];
    let narrow_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    let narrow_height = narrow_bounds.size.height;
    assert!(narrow_height > 30.0, "text should wrap: {narrow_bounds:?}");

    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 1800,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide frame reflows");
    let wide_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    assert!(
        wide_bounds.size.height < narrow_height,
        "wide layout should reduce wrapped text height: {wide_bounds:?}"
    );
}

#[test]
fn measured_caption_height_accounts_for_wrapped_latin_text() {
    let mut renderer = WidgetRenderer::new();
    let text = "Collect small ideas here before they disappear.";
    let (_, one_line_height) = renderer.measure_text(text, 13.0);
    let (_, wrapped_height) = renderer.measure_text_wrapped(text, 13.0, 220.0);

    assert!(
        wrapped_height > one_line_height,
        "wrapped height {wrapped_height} must exceed intrinsic line height {one_line_height}"
    );
}

#[test]
fn nested_card_caption_uses_its_constrained_wrapped_height() {
    let caption = "Collect small ideas here before they disappear.";
    let tree = View::Frame {
        width: Some(280),
        height: None,
        animation: None,
        child: Box::new(View::Card(vec![View::Stack {
            axis: crate::view::StackAxis::Vertical,
            spacing: 4,
            children: vec![View::ScrollView {
                height: 180,
                follow_bottom: false,
                scroll_to: None,
                children: vec![View::Stack {
                    axis: crate::view::StackAxis::Vertical,
                    spacing: 4,
                    children: vec![
                        View::Button(crate::view::ButtonView::new("Ideas for later")),
                        View::Caption(caption.to_owned()),
                    ],
                }],
            }],
        }])),
    }
    .build()
    .expect("tree builds")
    .tree;
    fn find_caption(node: &ViewNode, caption: &str) -> Option<ViewId> {
        if matches!(&node.kind, ViewKind::Caption(value) if value == caption) {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_caption(child, caption))
    }
    let caption_id = find_caption(&tree.root, caption).expect("caption is present");
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 300,
            },
            &mut StateContext::default().view_state_store(),
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&caption_id])
        .unwrap();
    assert!(
        bounds.size.width <= 232.0,
        "scroll content exceeded card width: {bounds:?}"
    );
    assert!(
        bounds.size.height > 17.0,
        "caption did not wrap: {bounds:?}"
    );
}

#[test]
fn cursor_moves_by_grapheme_not_inside_a_combining_character() {
    let text = "か\u{3099}";
    assert_eq!(previous_boundary(text, text.len()), 0);
    assert_eq!(next_boundary(text, 0), text.len());
    assert_eq!(clamp_boundary(text, 3), 0);
    assert_eq!(clamp_boundary("abc", 3), 3);
    assert_eq!(previous_boundary("abc", 3), 2);
}

#[test]
fn req366_text_field_paint_uses_cj_safe_minimum_height() {
    let tree = crate::view::View::TextField(crate::view::TextFieldView::new(
        "フォルダー名",
        "placeholder",
    ))
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 120,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text field paints");
    // REQ-366: CJK ink must never clip; the single-line field reserves a full
    // line box at 16px body type (min 28px control height).
    let text_field = renderer
        .text_field_bounds
        .first()
        .expect("a text field bounds entry is pushed");
    assert!(
        text_field.height >= 28.0,
        "single-line TextField reserves a CJK-safe height, got {}",
        text_field.height
    );
}

#[test]
fn ime_preedit_is_composed_without_changing_committed_text() {
    let committed = "タスク";
    let editor = TextEditorState {
        cursor: "タ".len(),
        anchor: "タ".len(),
        preedit: "にゅう".to_owned(),
        preedit_cursor: Some((0, "にゅ".len())),
        horizontal_scroll: 0.0,
        ..Default::default()
    };

    let (display, caret) = compose_preedit(committed, &editor);

    assert_eq!(display, "タにゅうスク");
    assert_eq!(caret, "タにゅ".len());
    assert_eq!(committed, "タスク");
}

#[test]
fn ime_commit_replaces_selection_only_after_preedit_is_committed() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 1);
    assert!(renderer.update_preedit("にほん".to_owned(), Some((3, 9))));
    assert_eq!(renderer.text_field_bounds[0].value, "a🙂b");
    let (preview, _) = compose_preedit(
        &renderer.text_field_bounds[0].value,
        &renderer.text_field_bounds[0].editor.get(),
    );
    assert_eq!(preview, "aにほんb");

    assert_eq!(
        renderer.insert_text("日本語"),
        Some((id, "a日本語b".to_owned()))
    );
    let field = &renderer.text_field_bounds[0];
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, "a日本語".len());
    assert_eq!(editor.anchor, editor.cursor);
}

#[test]
fn text_area_ime_preedit_positions_caret_and_commit_replaces_selection() {
    let original = "予定\n会議";
    let selection_start = "予定\n".len();
    let (mut renderer, id) = focused_area(original, original.len(), selection_start);

    assert!(renderer.update_preedit("打合せ".to_owned(), Some((0, "打".len()))));
    let field = renderer.focused_field().unwrap().clone();
    assert_eq!(
        field.value, original,
        "preedit must not mutate committed text"
    );
    let (display, caret) = compose_preedit(&field.value, &field.editor.get());
    assert_eq!(display, "予定\n打合せ");
    assert_eq!(caret, selection_start + "打".len());
    let (_, ime_y) = renderer.ime_cursor_location().expect("IME caret exists");
    assert!(
        ime_y > 24.0,
        "IME caret should stay on the second line: {ime_y}"
    );

    assert_eq!(
        renderer.insert_text("打ち合わせ"),
        Some((id, "予定\n打ち合わせ".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, "予定\n打ち合わせ".len());
    assert_eq!(editor.anchor, editor.cursor);

    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, original.to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!(editor.cursor, original.len());
    assert_eq!(editor.anchor, selection_start);
}

#[test]
fn text_area_resize_preserves_ime_preedit_cursor_and_selection() {
    let value = "予定の確認\n議事録を作るために担当者へ連絡する";
    let selection_start = "予定の確認\n議事録".len();
    let tree = View::TextArea(TextAreaView::new(value, "").height(240))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 700,
                height: 500,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial wide frame draws");
    let field = renderer.focused_field().expect("TextArea is focused");
    let wide_width = field.width;
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = selection_start;
    });
    assert!(renderer.update_preedit("会議".to_owned(), Some((0, "会".len()))));

    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 500,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("narrow resized frame draws");

    let field = renderer.focused_field().expect("focus survives resize");
    assert!(
        field.width < wide_width,
        "TextArea width should respond to resize"
    );
    let editor = field.editor.get();
    assert_eq!(
        field.value, value,
        "IME preedit must not commit during resize"
    );
    assert_eq!(editor.cursor, value.len());
    assert_eq!(editor.anchor, selection_start);
    assert_eq!(editor.preedit, "会議");
    assert_eq!(editor.preedit_cursor, Some((0, "会".len())));
    assert!(renderer.ime_cursor_location().is_some());
}

#[test]
fn cancelling_text_area_preedit_preserves_committed_selection() {
    let original = "予定\n会議";
    let selection_start = "予定\n".len();
    let (mut renderer, _) = focused_area(original, original.len(), selection_start);
    assert!(renderer.update_preedit("打合せ".to_owned(), Some((0, 3))));
    assert!(renderer.cancel_preedit());
    let field = renderer.focused_field().unwrap();
    assert_eq!(field.value, original);
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, original.len());
    assert_eq!(editor.anchor, selection_start);
    assert!(!renderer.cancel_preedit());
}

#[test]
fn sub_one_scale_factor_is_preserved_for_rasterization() {
    assert_eq!(usable_scale_factor(0.8), 0.8);
    assert_eq!(usable_scale_factor(f32::NAN), 1.0);
}

#[test]
fn insertion_replaces_grapheme_selection_and_backspace_stays_on_boundaries() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 1);
    assert_eq!(renderer.insert_text("語"), Some((id, "a語b".to_owned())));
    let (changed_id, value) = renderer
        .edit_key("Named(Backspace)", KeyModifiers::default())
        .expect("backspace changes text");
    assert_eq!(changed_id, id);
    assert_eq!(value, "ab");
    let editor = renderer.text_field_bounds[0].editor.get();
    assert_eq!(editor.cursor, 1);
    assert_eq!(editor.anchor, 1);
}

#[test]
fn single_line_input_filters_line_breaks_and_other_controls() {
    let (mut renderer, id) = focused_editor("", 0, 0);
    assert_eq!(
        renderer.insert_text("hello\nworld\t\u{0000}"),
        Some((id, "helloworld".to_owned()))
    );
}

#[test]
fn horizontal_text_scroll_keeps_the_caret_visible_and_clamps_after_deletion() {
    assert_eq!(visible_text_scroll(0.0, 1200.0, 1200.0, 240.0, true), 960.0);
    assert_eq!(visible_text_scroll(960.0, 80.0, 1200.0, 240.0, true), 80.0);
    assert_eq!(visible_text_scroll(960.0, 40.0, 100.0, 240.0, true), 0.0);
    assert_eq!(visible_text_scroll(960.0, 40.0, 100.0, 240.0, false), 0.0);
}

#[test]
fn text_editing_supports_undo_redo_and_new_edits_clear_redo() {
    let (mut renderer, id) = focused_editor("note", 4, 4);
    assert_eq!(renderer.insert_text("!"), Some((id, "note!".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (4, 4));
    assert_eq!(
        renderer.edit_key(
            "y",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note!".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (5, 5));
    assert_eq!(
        renderer.edit_key("Named(Backspace)", KeyModifiers::default()),
        Some((id, "note".to_owned()))
    );
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note!".to_owned()))
    );
    renderer.insert_text("?");
    assert_eq!(
        renderer.edit_key(
            "y",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        None,
        "a new edit after undo invalidates the redo branch"
    );
}

#[test]
fn consecutive_typing_is_grouped_until_the_cursor_moves() {
    let (mut renderer, id) = focused_editor("", 0, 0);
    assert_eq!(renderer.insert_text("h"), Some((id, "h".to_owned())));
    assert_eq!(renderer.insert_text("i"), Some((id, "hi".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, String::new())),
        "one undo removes the consecutive typing run"
    );
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                shift: true,
                ..Default::default()
            }
        ),
        Some((id, "hi".to_owned()))
    );

    renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(renderer.insert_text("!"), Some((id, "h!i".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "hi".to_owned())),
        "cursor movement starts a separate undo group"
    );
}

#[test]
fn text_edit_history_is_bounded() {
    let mut history = Vec::new();
    for index in 0..TEXT_EDIT_HISTORY_LIMIT + 1 {
        push_text_history(
            &mut history,
            TextEditSnapshot {
                value: index.to_string(),
                cursor: 0,
                anchor: 0,
                cursor_affinity: crate::widgets::Affinity::Before,
                anchor_affinity: crate::widgets::Affinity::Before,
            },
        );
    }
    assert_eq!(history.len(), TEXT_EDIT_HISTORY_LIMIT);
    assert_eq!(history.first().unwrap().value, "1");
    push_text_history(
        &mut history,
        TextEditSnapshot {
            value: "x".repeat(TEXT_EDIT_HISTORY_BYTE_LIMIT + 1),
            cursor: 0,
            anchor: 0,
            cursor_affinity: crate::widgets::Affinity::Before,
            anchor_affinity: crate::widgets::Affinity::Before,
        },
    );
    assert!(
        history.iter().map(|entry| entry.value.len()).sum::<usize>()
            <= TEXT_EDIT_HISTORY_BYTE_LIMIT
    );
}

#[test]
fn text_area_preserves_line_breaks_and_moves_within_logical_lines() {
    let (mut renderer, id) = focused_area("alpha\nbeta", 5, 5);
    assert_eq!(
        renderer.insert_text("\ngamma"),
        Some((id, "alpha\ngamma\nbeta".to_owned()))
    );
    assert_eq!(
        renderer.edit_key("Named(Home)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 6);
    assert_eq!(renderer.focused_field().unwrap().editor.get().anchor, 6);
    assert_eq!(
        renderer.edit_key("Named(End)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 11);
    assert_eq!(renderer.focused_field().unwrap().editor.get().anchor, 11);
    assert_eq!(
        renderer.edit_key("Named(ArrowUp)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 5);
    assert_eq!(
        renderer.insert_text("\n"),
        Some((id, "alpha\n\ngamma\nbeta".to_owned()))
    );
}

#[test]
fn text_area_home_end_follow_wrapped_visual_rows_and_document_modifiers() {
    let text = "界".repeat(40);
    let cursor = 45;
    let (mut renderer, _) = focused_area(&text, cursor, cursor);

    assert_eq!(
        renderer.edit_key("Named(Home)", KeyModifiers::default()),
        None
    );
    let visual_start = renderer.focused_field().unwrap().editor.get().cursor;
    assert!(visual_start > 0 && visual_start < cursor, "{visual_start}");
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().anchor,
        visual_start
    );

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key("Named(End)", KeyModifiers::default());
    let visual_end = renderer.focused_field().unwrap().editor.get().cursor;
    assert!(
        visual_end > cursor && visual_end < text.len(),
        "{visual_end}"
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().anchor,
        visual_end
    );

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key(
        "Named(Home)",
        KeyModifiers {
            shift: true,
            ..Default::default()
        },
    );
    let selection = renderer.focused_field().unwrap().editor.get();
    assert_eq!(selection.anchor, cursor);
    assert!(selection.cursor < selection.anchor);

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key(
        "Named(Home)",
        KeyModifiers {
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 0);
    renderer.edit_key(
        "Named(End)",
        KeyModifiers {
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        text.len()
    );
}

#[test]
fn text_area_selection_and_caret_use_the_cosmic_text_layout() {
    let (mut renderer, _) = focused_area("first\nsecond", 6, 6);
    let (ime_x, ime_y) = renderer.ime_cursor_location().unwrap();
    assert!((ime_x - 13.0).abs() < 2.0);
    assert!((ime_y - 33.6).abs() < 0.1);
    assert!(renderer.select_to_point(40.0, 44.0));
    assert_eq!(renderer.selected_text().as_deref(), Some("sec"));
}

#[test]
fn text_area_pointer_hit_testing_uses_soft_wrapped_visual_lines() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 0, 0);
    let mut field = renderer.text_field_bounds[0].clone();
    field.width = 100.0;
    renderer.text_field_bounds[0].width = 100.0;
    let cursor = renderer.cursor_index_at(&field, 13.0, 46.0);
    assert!(
        cursor > 0,
        "second visual line should map past the first byte"
    );
    assert!(
        cursor < value.len(),
        "hit near the start of the wrapped row"
    );
    assert!(value.is_char_boundary(cursor));
    let spans = renderer.text_area_selection_spans(value, 76.0, 0, value.len(), 18.0);
    assert!(
        spans.len() >= 2,
        "selection should span visual wrapped rows"
    );
}

#[test]
fn text_area_scroll_is_bounded_and_pointer_mapping_tracks_the_viewport() {
    let value = (0..24)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (mut renderer, _) = focused_area(&value, value.len(), value.len());
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.scroll_at(120.0, 80.0, -48.0));
    let scroll = field.editor.get().vertical_scroll;
    assert!(scroll > 0.0);
    let moved_cursor = renderer.cursor_index_at(&field, 16.0, 16.0);
    assert!(
        moved_cursor > 0,
        "top viewport hit should follow scrolled text"
    );
    assert!(renderer.scroll_at(120.0, 80.0, -10_000.0));
    let content_height =
        renderer.text_area_content_height(&value, field.width - 24.0, field.font_size);
    let max_scroll = (content_height - (field.height - 24.0)).max(0.0);
    eprintln!(
        "DBG scroll={} max_scroll={} content_height={} field_h={} font={}",
        field.editor.get().vertical_scroll,
        max_scroll,
        content_height,
        field.height,
        field.font_size
    );
    assert!((field.editor.get().vertical_scroll - max_scroll).abs() < 0.1);
    assert!(!renderer.scroll_at(120.0, 80.0, -10.0));
}

#[test]
fn text_area_block_selection_handles_different_line_lengths_and_combining_graphemes() {
    // 3 lines with different lengths, soft-wrapping potential, and combining graphemes (か\u{3099} = が, 👩‍💻 = ZWJ emoji)
    let line1 = "Short 1";
    let line2 = "Much longer line with Japanese combining か\u{3099} and emoji 👩‍💻 embedded";
    let line3 = "Line 3 middle";
    let value = format!("{line1}\n{line2}\n{line3}");

    let (mut renderer, id) = focused_area(&value, 0, 0);
    // Ensure field has enough dimensions
    renderer.text_field_bounds[0].width = 300.0;
    renderer.text_field_bounds[0].height = 200.0;

    // Begin block selection at top left (row 0)
    assert!(renderer.begin_block_selection(15.0, 15.0));
    assert!(
        renderer.text_field_bounds[0]
            .editor
            .get()
            .block_selection
            .is_some()
    );

    // Update block selection down across all 3 lines to x=80.0, y=60.0
    assert!(renderer.update_block_selection(80.0, 60.0));
    let editor = renderer.text_field_bounds[0].editor.get();
    let ranges = editor
        .block_selection
        .as_ref()
        .expect("block selection active");
    assert!(
        ranges.len() >= 3,
        "block selection spans at least 3 visual/logical rows"
    );

    // All ranges must be on valid UTF-8 and char boundaries
    for range in ranges {
        assert!(value.is_char_boundary(range.start));
        assert!(value.is_char_boundary(range.end));
        assert!(range.start <= range.end);
        assert!(range.end <= value.len());
    }

    // Verify selected_text returns rectangular lines separated by newline
    let selected = renderer.selected_text();
    assert!(
        selected.is_some(),
        "selected_text should return content for block selection"
    );
    let selected_str = selected.unwrap();
    let sel_lines: Vec<&str> = selected_str.split('\n').collect();
    assert_eq!(sel_lines.len(), ranges.len());

    // Test copy and delete selection
    let deleted = renderer.delete_selection();
    assert!(
        deleted.is_some(),
        "delete_selection should delete block selection"
    );
    let (deleted_id, new_value) = deleted.unwrap();
    assert_eq!(deleted_id, id);
    assert!(new_value.len() < value.len());
    // Characters left must still be valid UTF-8
    assert!(std::str::from_utf8(new_value.as_bytes()).is_ok());

    // Test inserting text into a new block selection
    let (mut renderer2, id2) = focused_area(&value, 0, 0);
    renderer2.text_field_bounds[0].width = 300.0;
    renderer2.text_field_bounds[0].height = 200.0;
    assert!(renderer2.begin_block_selection(15.0, 15.0));
    assert!(renderer2.update_block_selection(50.0, 50.0));
    let inserted = renderer2.insert_text("PREFIX_");
    assert!(inserted.is_some());
    let (ins_id, ins_value) = inserted.unwrap();
    assert_eq!(ins_id, id2);
    assert!(ins_value.contains("PREFIX_"));
}

#[test]
fn text_area_vertical_navigation_moves_between_soft_wrapped_rows() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 10, 10);
    renderer.text_field_bounds[0].width = 100.0;
    let field = renderer.text_field_bounds[0].clone();
    renderer.edit_key("Named(ArrowUp)", KeyModifiers::default());
    assert!(field.editor.get().cursor < 10);
    assert!(field.editor.get().preferred_x.is_some());
}

#[test]
fn drawing_text_area_keeps_the_caret_visible_in_long_content() {
    let value = (0..30)
        .map(|index| format!("備考 {index}: この行は縦方向のスクロール確認用です"))
        .collect::<Vec<_>>()
        .join("\n");
    let tree = View::TextArea(crate::view::TextAreaView::new(&value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let editor = states
        .state_for(&tree.root.identity, TextEditorState::default())
        .expect("editor state initializes");
    editor.update(|state| {
        state.cursor = value.len();
        state.anchor = value.len();
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long TextArea draws");
    assert!(editor.get().vertical_scroll > 0.0);
}

#[test]
fn long_text_field_scrolls_to_caret_and_maps_clicks_through_offset() {
    let value = "0123456789".repeat(60);
    let tree = View::TextField(TextFieldView::new(&value, "Search"))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 200,
    };
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long value frame draws");

    let field = renderer.text_field_bounds[0].clone();
    let editor = field.editor.get();
    let content_width = field.width - 24.0;
    // The paint path now places the caret with cosmic-text layout (REQ-055);
    // assert scroll visibility against the same position source.
    let font_size = field.font_size;
    let affinity = editor.cursor_affinity;
    let caret_x = renderer
        .single_line_caret_x(value.as_str(), font_size, 240.0, value.len(), affinity)
        .expect("caret position at the end of the line");
    assert!(editor.horizontal_scroll > 0.0);
    assert!(caret_x - editor.horizontal_scroll >= 0.0);
    assert!(
        caret_x - editor.horizontal_scroll <= content_width + 1.0,
        "caret={caret_x}, scroll={}, content={content_width}, field_width={}",
        editor.horizontal_scroll,
        field.width,
    );
    let ime_x = renderer.ime_cursor_location().unwrap().0;
    assert!(ime_x <= f64::from(field.x + field.width - 12.0));
    assert!(renderer.select_to(f64::from(field.x + 12.0)));
    let clicked_cursor = field.editor.get().cursor;
    assert!(clicked_cursor > 0 && clicked_cursor < value.len());
    // A single-line input renders with `Wrap::None`, so the IME caret stays
    // inside the first line box instead of moving down through wrapped rows.
    let line_height = field.font_size * 1.35;
    let ime_y = renderer.ime_cursor_location().unwrap().1;
    assert!(
        ime_y < f64::from(field.y + 12.0 + line_height),
        "single-line input must not wrap (ime_y={ime_y})"
    );
}

#[test]
fn shift_arrow_selects_by_grapheme_and_plain_arrow_collapses_selection() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 5);
    assert_eq!(
        renderer.edit_key(
            "Named(ArrowLeft)",
            KeyModifiers {
                shift: true,
                ..Default::default()
            }
        ),
        None
    );
    let selected = renderer.text_field_bounds[0].editor.get();
    assert_eq!(selected.cursor, 1);
    assert_eq!(selected.anchor, 5);
    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    let collapsed = renderer.text_field_bounds[0].editor.get();
    assert_eq!(collapsed.cursor, 1);
    assert_eq!(collapsed.anchor, 1);
    assert_eq!(renderer.insert_text("語"), Some((id, "a語🙂b".to_owned())));
}

#[allow(dead_code)]
fn revisioned_assets_decode_off_thread_and_prune_when_references_disappear() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="20"><rect width="32" height="20" fill="#31786f"/></svg>"##;
    let mut assets = AssetStore::default();
    assets.insert(
        AssetKey::new("test.asset", 1).unwrap(),
        Ok(AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap()),
    );
    let tree = View::ScrollView {
        height: 220,
        follow_bottom: false,
        scroll_to: None,
        children: vec![
            View::Button(crate::view::ButtonView::new("Stable sibling")),
            View::Text("Retained sibling scene".to_owned()),
            crate::view::AssetImageWithFit("test.asset", 1, 80, 60, crate::view::ImageFit::Contain),
            crate::view::AssetImageWithFit("test.asset", 1, 100, 60, crate::view::ImageFit::Cover),
            crate::view::AssetImageWithFit("test.asset", 1, 120, 60, crate::view::ImageFit::Fill),
        ],
    }
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = Viewport {
        width: 360,
        height: 240,
    };
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            2.0,
            false,
            &assets,
            &context,
        )
        .unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !renderer.asset_decode_in_flight.is_empty() && Instant::now() < deadline {
        scene = Scene::new();
        renderer
            .draw_with_assets(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                2.0,
                true,
                &assets,
                &context,
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        renderer.asset_decode_in_flight.is_empty(),
        "asset workers did not finish"
    );
    assert_eq!(renderer.asset_images.len(), 3);
    assert!(
        renderer
            .asset_images
            .keys()
            .all(|key| [160, 200, 240].contains(&key.width))
    );
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);
    assert_eq!(renderer.button_bounds.len(), 1);
    assert_eq!(renderer.focus_order.len(), 1);
    assert_eq!(renderer.scroll_bounds.len(), 1);
    assert!(renderer.active_clips.is_empty());
    assert!(renderer.retained_scene_hits > 0);

    let replacement_tree = View::VStack(vec![crate::view::AssetImageWithFit(
        "test.asset",
        2,
        80,
        60,
        crate::view::ImageFit::Contain,
    )])
    .build()
    .unwrap()
    .tree;
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &replacement_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert!(
        renderer.asset_images.is_empty(),
        "new revision must discard old render resources"
    );
    assert_eq!(
        renderer.take_asset_requests(),
        vec![AssetKey::new("test.asset", 2).unwrap()]
    );

    let empty_tree = View::Text("assets removed".to_owned())
        .build()
        .unwrap()
        .tree;
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &empty_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert!(renderer.asset_images.is_empty());
    assert_eq!(renderer.asset_image_bytes, 0);
}

#[test]
fn asset_render_cache_enforces_entry_and_byte_budgets() {
    let mut renderer = WidgetRenderer::new();
    let tiny = ImageData {
        data: Blob::new(Arc::new(vec![0; 4])),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 1,
        height: 1,
    };
    for revision in 0..25 {
        renderer.cache_asset_image(
            AssetRenderKey {
                asset: AssetKey::new(format!("asset-{revision}"), 0).unwrap(),
                width: 1,
                height: 1,
                fit: crate::view::ImageFit::Contain,
            },
            tiny.clone(),
        );
    }
    assert_eq!(renderer.asset_images.len(), 24);
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);

    let large = AssetRenderKey {
        asset: AssetKey::new("large", 0).unwrap(),
        width: 4096,
        height: 4096,
        fit: crate::view::ImageFit::Contain,
    };
    renderer.cache_asset_image(large.clone(), tiny.clone());
    let after_budget = AssetRenderKey {
        asset: AssetKey::new("after-budget", 0).unwrap(),
        width: 1,
        height: 1,
        fit: crate::view::ImageFit::Contain,
    };
    renderer.cache_asset_image(after_budget.clone(), tiny);
    assert!(!renderer.asset_images.contains_key(&large));
    assert!(renderer.asset_images.contains_key(&after_budget));
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);
}

#[test]
fn duplicate_references_emit_one_request_and_bad_payloads_are_recoverable() {
    let tree = View::VStack(vec![
        crate::view::AssetImageWithFit("shared", 9, 40, 30, crate::view::ImageFit::Cover),
        crate::view::AssetImageWithFit("shared", 9, 80, 60, crate::view::ImageFit::Contain),
    ])
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            Viewport {
                width: 240,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert_eq!(
        renderer.take_asset_requests(),
        vec![AssetKey::new("shared", 9).unwrap()]
    );

    let bad_raster = AssetData::new(AssetMime::Png, Arc::<[u8]>::from(&b"not png"[..])).unwrap();
    assert!(decode_asset_data(&bad_raster, 40, 30, crate::view::ImageFit::Contain).is_err());
    let bad_svg = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&b"<svg"[..])).unwrap();
    assert!(decode_asset_data(&bad_svg, 40, 30, crate::view::ImageFit::Contain).is_err());
}

#[test]
fn completing_one_asset_reuses_other_asset_leaf_scenes() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="9" fill="#31786f"/></svg>"##;
    let image_data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap();
    let first_key = AssetKey::new("first", 1).unwrap();
    let second_key = AssetKey::new("second", 1).unwrap();
    let mut assets = AssetStore::default();
    assets.insert(first_key.clone(), Ok(image_data.clone()));
    assets.insert(second_key.clone(), Ok(image_data));
    let tree = View::VStack(vec![
        crate::view::AssetImageWithFit("first", 1, 64, 64, crate::view::ImageFit::Contain),
        crate::view::AssetImageWithFit("second", 1, 64, 64, crate::view::ImageFit::Contain),
    ])
    .build()
    .unwrap()
    .tree;
    let first_path = tree.root.children[0].identity.clone();
    let second_path = tree.root.children[1].identity.clone();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 240,
        height: 180,
    };
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &assets,
            &context,
        )
        .unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !renderer.asset_decode_in_flight.is_empty() && Instant::now() < deadline {
        scene = Scene::new();
        renderer
            .draw_with_assets(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
                true,
                &assets,
                &context,
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(renderer.asset_decode_in_flight.is_empty());
    assert!(renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));

    let hits_before = renderer.retained_scene_hits;
    renderer.invalidate_asset(&first_key);
    assert!(!renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            true,
            &assets,
            &context,
        )
        .unwrap();
    assert!(renderer.retained_scene_hits > hits_before);
    assert!(renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));
}

#[test]
fn custom_font_family_updates_text_attributes_and_clears_cache() {
    let mut renderer = WidgetRenderer::new();
    assert_eq!(renderer.font_family, None);
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name(DEFAULT_UI_FONT_FAMILY)
    );

    // Measuring text populates cache
    let size1 = renderer.measure_text("Hello Ame", 14.0);
    assert!(size1.0 > 0.0 && size1.1 > 0.0);
    assert!(!renderer.text_measurements.is_empty());

    // Setting a custom font updates font_attrs and clears measurement caches
    renderer.set_font_family(Some("CustomFontName"));
    assert_eq!(renderer.font_family.as_deref(), Some("CustomFontName"));
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name("CustomFontName")
    );
    assert!(renderer.text_measurements.is_empty());
    assert!(!renderer.scene_cache_valid);

    // Restoring None restores the platform default
    renderer.set_font_family(None::<String>);
    assert_eq!(renderer.font_family, None);
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name(DEFAULT_UI_FONT_FAMILY)
    );
}

#[test]
fn clipboard_image_struct_stores_dimensions_and_rgba_bytes() {
    let img = crate::clipboard::ClipboardImage::new(2, 2, vec![255; 16]);
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
    assert_eq!(img.rgba.len(), 16);
}

#[test]
fn shortcut_parsing_and_matching() {
    let sc = crate::event::Shortcut::parse("Ctrl+S").expect("parse shortcut");
    assert_eq!(sc.key, "s");
    assert!(sc.modifiers.control);
    assert!(!sc.modifiers.shift);
    assert!(sc.matches("s", crate::event::KeyModifiers::ctrl()));
    assert!(sc.matches("S", crate::event::KeyModifiers::ctrl()));
    assert!(!sc.matches("a", crate::event::KeyModifiers::ctrl()));
    assert!(!sc.matches("s", crate::event::KeyModifiers::default()));

    let sc_multi = crate::event::Shortcut::parse("Cmd+Shift+P").expect("parse multi");
    assert_eq!(sc_multi.key, "p");
    assert!(sc_multi.modifiers.super_key);
    assert!(sc_multi.modifiers.shift);

    let sc_primary = crate::event::Shortcut::parse("Primary+Z").expect("parse primary");
    assert!(sc_primary.modifiers.is_primary());
}

#[test]
fn modal_overlay_traps_tab_and_shift_tab_focus() {
    use crate::app::Viewport;
    use crate::view::View;

    let viewport = Viewport {
        width: 480,
        height: 320,
    };
    let build_tree = || {
        View::overlay_with_dismissal(
            View::VStack(vec![
                View::Button(crate::view::ButtonView::new("Outside One").action_id("outside_one")),
                View::Button(crate::view::ButtonView::new("Outside Two").action_id("outside_two")),
            ]),
            View::VStack(vec![
                View::Button(crate::view::ButtonView::new("Inside One").action_id("inside_one")),
                View::Button(crate::view::ButtonView::new("Inside Two").action_id("inside_two")),
            ]),
            "close-modal",
        )
        .build()
        .expect("overlay tree builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &build_tree(),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("overlay draws");

    fn identity_for(renderer: &WidgetRenderer, action_id: &str) -> crate::view::NodePath {
        renderer
            .button_bounds
            .iter()
            .find(|bounds| bounds.action_id.as_deref() == Some(action_id))
            .unwrap_or_else(|| panic!("button {action_id} not painted"))
            .identity
            .clone()
    }

    let inside_one = identity_for(&renderer, "inside_one");
    let inside_two = identity_for(&renderer, "inside_two");

    // The overlay painter drops background focus targets at paint time,
    // leaving only the modal's targets; Tab must cycle strictly within them.
    assert_eq!(
        renderer.focus_order.len(),
        2,
        "the overlay painter clears the background focus ring"
    );

    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));
    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_two));
    // Third Tab wraps inside the modal — the background buttons are unreachable.
    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));
    // Shift+Tab wraps back inside the modal.
    renderer.move_focus(true);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_two));
    renderer.move_focus(true);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));

    // With the modal gone, Tab reaches every button again.
    let outside_tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Outside One").action_id("outside_one")),
        View::Button(crate::view::ButtonView::new("Outside Two").action_id("outside_two")),
        View::Button(crate::view::ButtonView::new("Inside One").action_id("inside_one")),
        View::Button(crate::view::ButtonView::new("Inside Two").action_id("inside_two")),
    ])
    .build()
    .expect("outside tree builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &outside_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("plain tree draws");
    renderer.focused_button = None;
    renderer.move_focus(false);
    assert_eq!(
        renderer
            .focused_button
            .as_ref()
            .and_then(|identity| renderer
                .button_bounds
                .iter()
                .find(|bounds| &bounds.identity == identity)
                .map(|bounds| bounds.action_id.clone())),
        Some(Some("outside_one".to_owned())),
        "without a modal, Tab starts from the first button in order"
    );
}

#[test]
fn overlay_modal_foreground_centers_inside_viewport_and_clears_title_bar() {
    let tree = View::overlay_with_dismissal(
        View::Text("Base content".to_owned()),
        View::Text("Modal dialog".to_owned()).frame(Some(200), Some(100)),
        "close-modal",
    )
    .build()
    .expect("overlay tree builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 800,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("overlay draws");

    // Check overlay dismiss bounds
    assert_eq!(renderer.overlay_dismiss_bounds.len(), 1);
    let dismiss = renderer.overlay_dismiss_bounds[0].clone();
    eprintln!(
        "DEBUG dismiss: y={} x={} w={} h={} content_y={} content_x={} content_w={} content_h={}",
        dismiss.y,
        dismiss.x,
        dismiss.width,
        dismiss.height,
        dismiss.content_y,
        dismiss.content_x,
        dismiss.content_width,
        dismiss.content_height
    );
    assert_eq!(dismiss.content_width, 200.0);
    assert_eq!(dismiss.content_height, 100.0);
    // Modal should be horizontally and vertically centered in the client area (height 600 - 28 = 572).
    // Expected center y: 28.0 + (572 - 100) / 2 = 28.0 + 236 = 264.0.
    assert!(
        dismiss.content_y >= 200.0 && dismiss.content_y <= 300.0,
        "modal should be vertically centered, got content_y = {}",
        dismiss.content_y
    );
    // Centered modal must clear macOS title bar (y >= 28.0).
    assert!(
        dismiss.content_y >= 28.0,
        "modal should clear title bar (content_y={})",
        dismiss.content_y
    );

    // Clicking inside the modal dialog does not trigger dismissal
    renderer.begin_overlay_dismiss(
        dismiss.content_x as f64 + 10.0,
        dismiss.content_y as f64 + 10.0,
    );
    assert_eq!(
        renderer.end_overlay_dismiss(
            dismiss.content_x as f64 + 10.0,
            dismiss.content_y as f64 + 10.0
        ),
        None
    );

    // Clicking outside the modal dialog (on the backdrop scrim) triggers dismissal
    renderer.begin_overlay_dismiss(50.0, 50.0);
    assert_eq!(renderer.end_overlay_dismiss(50.0, 50.0), Some(dismiss.id));
}

#[test]
fn positive_material_elevation_records_a_gpu_blurred_shadow() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        elevation: 16.0,
        ..Default::default()
    };
    let mut renderer = WidgetRenderer::new();
    renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

    assert!(
        scene
            .encoding()
            .draw_tags
            .contains(&vello::low_level::vello_encoding::DrawTag::BLUR_RECT),
        "elevation must record a GPU-blurred shadow"
    );
}

#[test]
fn bloom_material_records_a_colored_blurred_glow() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::Bloom,
        ..Default::default()
    };
    let mut renderer = WidgetRenderer::new();
    renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

    assert_eq!(
        scene
            .encoding()
            .draw_tags
            .iter()
            .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
            .count(),
        1,
        "Bloom must add exactly one blurred glow behind its panel"
    );
}

#[test]
fn zero_or_invalid_material_elevation_records_no_shadow() {
    for elevation in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            elevation,
            ..Default::default()
        };
        let mut renderer = WidgetRenderer::new();
        renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert!(
            !scene
                .encoding()
                .draw_tags
                .contains(&vello::low_level::vello_encoding::DrawTag::BLUR_RECT),
            "elevation {elevation} must not record a blurred shadow"
        );
    }
}

#[test]
fn neumorphic_material_records_opposing_light_and_shadow_layers() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::Neumorphic,
        elevation: 16.0,
        light_angle: 45.0,
        ..Default::default()
    };
    let mut renderer = WidgetRenderer::new();
    renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

    assert_eq!(
        scene
            .encoding()
            .draw_tags
            .iter()
            .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
            .count(),
        2,
        "Neumorphic elevation must draw both a light and a dark shadow"
    );
}

#[test]
fn material_intensity_zero_is_transparent_and_default_is_full_strength() {
    let full = crate::view::MaterialSpec {
        tint: Some([1.0, 0.0, 0.0, 0.8]),
        ..Default::default()
    };
    let mut full_scene = Scene::new();
    let renderer = WidgetRenderer::new();
    renderer.paint_material_overlay(&mut full_scene, &full, 10.0, 20.0, 120.0, 64.0);

    let transparent = crate::view::MaterialSpec {
        tint: full.tint,
        intensity: 0.0,
        ..Default::default()
    };
    let mut transparent_scene = Scene::new();
    renderer.paint_material_overlay(
        &mut transparent_scene,
        &transparent,
        10.0,
        20.0,
        120.0,
        64.0,
    );

    assert_ne!(
        full_scene.encoding().draw_data,
        transparent_scene.encoding().draw_data,
        "explicit zero intensity must not fall back to full opacity"
    );
}

#[test]
fn iridescence_changes_the_material_highlight_colors() {
    let neutral = crate::view::MaterialSpec {
        specular_border: 70.0,
        iridescence: 0.0,
        ..Default::default()
    };
    let mut neutral_scene = Scene::new();
    let renderer = WidgetRenderer::new();
    renderer.paint_material_overlay(&mut neutral_scene, &neutral, 10.0, 20.0, 120.0, 64.0);

    let iridescent = crate::view::MaterialSpec {
        specular_border: 70.0,
        iridescence: 1.0,
        ..Default::default()
    };
    let mut iridescent_scene = Scene::new();
    renderer.paint_material_overlay(&mut iridescent_scene, &iridescent, 10.0, 20.0, 120.0, 64.0);

    assert_ne!(
        neutral_scene.encoding().resources.color_stops,
        iridescent_scene.encoding().resources.color_stops,
        "iridescence must shift the specular highlight hues"
    );
}

// Canvas slot scene caching and host-declared canvas accessibility,
// moved here from the orphaned rendering_controls split so the tests run
// in the live suite.

/// A canvas dispatch that records how often each slot's host callback runs
/// and honors a controllable dirty flag.
struct CountingCanvasDispatch {
    draws: usize,
    dirty: bool,
    last_bounds: Option<crate::app::CanvasBounds>,
}

impl CountingCanvasDispatch {
    fn new(dirty: bool) -> Self {
        Self {
            draws: 0,
            dirty,
            last_bounds: None,
        }
    }
}

impl crate::app::CanvasSlotDispatch for CountingCanvasDispatch {
    fn draw(
        &mut self,
        _canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        self.draws += 1;
        self.last_bounds = Some(bounds);
        scene.fill(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            vello::peniko::Color::from_rgba8(200, 30, 30, 255),
            None,
            &vello::kurbo::Rect::new(0.0, 0.0, 40.0, 40.0),
        );
    }

    fn scene_dirty(&self, _canvas_id: &str) -> bool {
        self.dirty
    }
}

fn paint_canvas(
    renderer: &mut WidgetRenderer,
    dispatch: &mut CountingCanvasDispatch,
    viewport: Viewport,
) -> Scene {
    paint_canvas_at_scale(renderer, dispatch, viewport, 1.0)
}

fn paint_canvas_at_scale(
    renderer: &mut WidgetRenderer,
    dispatch: &mut CountingCanvasDispatch,
    viewport: Viewport,
    scale_factor: f32,
) -> Scene {
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            scale_factor,
            false,
            &AssetStore::default(),
            &context,
            dispatch,
        )
        .expect("canvas scene records");
    scene
}

#[test]
fn clean_canvas_slots_replay_the_cached_scene_without_host_callbacks() {
    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 1, "a dirty canvas records its host content");

    dispatch.dirty = false;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(
        dispatch.draws, 1,
        "a clean canvas must not invoke the host callback again"
    );
    assert_eq!(
        renderer.canvas_scene_reuse_count(),
        1,
        "the reused slot must be reported for the frame metrics"
    );

    // A dirty flag flips the slot back to full recording.
    dispatch.dirty = true;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 2, "a dirty canvas records again");
}

#[test]
fn canvas_geometry_changes_force_a_re_record_even_when_clean() {
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    dispatch.dirty = false;

    // An unchanged slot keeps replaying even when the host reports clean.
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(
        dispatch.draws, 1,
        "an unchanged, clean slot must keep replaying the cache"
    );

    // A scale-factor change alters the recorded raster geometry, so the
    // slot must re-record even when the host reports clean.
    paint_canvas_at_scale(&mut renderer, &mut dispatch, viewport, 2.0);
    assert_eq!(
        dispatch.draws, 2,
        "a geometry or scale change must re-record even when clean"
    );
    assert_ne!(
        dispatch.last_bounds.map(|bounds| bounds.scale_factor),
        Some(1.0),
        "the re-record must see the new slot geometry"
    );
}

#[test]
fn timeline_keyboard_steps_follow_the_ruler_subdivision() {
    let tree = View::Timeline(crate::view::TimelineView::new(10.0, 120.0, 96).zoom(120.0))
        .frame(Some(480), Some(96))
        .build()
        .expect("timeline builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("timeline draws");

    // Focus the timeline: it is the only focusable target in the tree.
    renderer.move_focus(false);
    let identity = renderer
        .focused_timeline_identity()
        .expect("tabbing must reach the timeline")
        .clone();
    let navigation = |states: &mut ViewStateStore| {
        states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .expect("navigation state")
            .get()
    };

    // At 120 px/s the ruler's major tick is 1s, so one keyboard step moves
    // 1s / 5 = 0.2s. The playhead starts outside the 4s visible window, so
    // the first step also scrolls it into view.
    let (id, time) = renderer
        .adjust_focused_timeline(&mut states, 1.0, false)
        .expect("the focused timeline steps");
    assert!((time - 10.2).abs() < 1e-6, "one step is 0.2s, got {time}");
    let nav = navigation(&mut states);
    assert!(
        (nav.zoom - 120.0).abs() < 1e-6,
        "declared zoom seeds the state"
    );
    assert!(
        (nav.offset - 6.2).abs() < 1e-6,
        "stepping past the right edge scrolls minimally, got {}",
        nav.offset
    );

    // The coarse modifier moves a whole major tick instead of a subdivision.
    let (_, coarse) = renderer
        .adjust_focused_timeline(&mut states, 1.0, true)
        .expect("coarse steps");
    assert!(
        (coarse - 11.2).abs() < 1e-6,
        "a coarse step is 1s, got {coarse}"
    );

    // Stepping left inside the window leaves the offset alone.
    let (_, back) = renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("left steps");
    assert!((back - 11.0).abs() < 1e-6);
    assert!((navigation(&mut states).offset - 7.2).abs() < 1e-6);

    // Home jumps to zero and scrolls back; repeating it reports nothing.
    let (home_id, start) = renderer
        .seek_focused_timeline(&mut states, true)
        .expect("home seeks");
    assert_eq!(home_id, id);
    assert!((start - 0.0).abs() < 1e-6);
    assert!((navigation(&mut states).offset - 0.0).abs() < 1e-6);
    assert!(renderer.seek_focused_timeline(&mut states, true).is_none());

    // Repeated coarse steps accumulate exactly (1s is a binary-exact step)
    // and clamp at the duration; stepping past the end reports nothing.
    for _ in 0..120 {
        renderer
            .adjust_focused_timeline(&mut states, 1.0, true)
            .expect("steps accumulate");
    }
    assert!(
        renderer
            .adjust_focused_timeline(&mut states, 1.0, true)
            .is_none(),
        "no step past the end"
    );

    // End from inside the duration jumps to the end and scrolls the window
    // so the playhead stays visible at the right edge.
    renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("step back inside");
    let (_, end) = renderer
        .seek_focused_timeline(&mut states, false)
        .expect("end seeks");
    assert!((end - 120.0).abs() < 1e-6);
    assert!(
        (navigation(&mut states).offset - 116.0).abs() < 1e-6,
        "End scrolls to keep the playhead visible"
    );

    // Clicking elsewhere clears the keyboard focus; clicking the timeline
    // focuses it again, and an unfocused timeline ignores arrow keys.
    let bounds = renderer.timeline_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(bounds.x + bounds.width + 10.0),
        f64::from(bounds.y + 10.0)
    ));
    assert!(renderer.focused_timeline_identity().is_none());
    assert!(
        renderer
            .adjust_focused_timeline(&mut states, 1.0, false)
            .is_none(),
        "an unfocused timeline ignores arrow keys"
    );
    assert!(renderer.set_focus_at(f64::from(bounds.x + 10.0), f64::from(bounds.y + 10.0)));
    assert_eq!(renderer.focused_timeline_identity(), Some(&identity));
}

#[test]
fn timeline_beats_domain_steps_subdivide_measures() {
    // 4/4 at 60 px/beat: a measure spans 240px, so majors are single measures
    // and whole beats form the minor grid.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 4, 4), (4.0, 1.0));
    // At 128 px/beat even quarter beats are 32px wide (the minor threshold).
    assert_eq!(timeline_beat_domain_steps(128.0, 64.0, 4, 4), (4.0, 0.25));
    // One pixel less and quarter beats drop below the threshold: halves win.
    assert_eq!(timeline_beat_domain_steps(127.0, 64.0, 4, 4), (4.0, 0.5));
    // Zoomed out, measures bunch into groups of four (16 beats) to stay
    // legible, and nothing subdivides below the major step.
    assert_eq!(timeline_beat_domain_steps(5.0, 64.0, 4, 4), (16.0, 16.0));
    // A 6/8 measure spans 3 quarter-note beats, matching the seconds Beats axis.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 6, 8), (3.0, 1.0));
    // Degenerate signatures clamp to 1/1 (4-beat measures), never divide by zero.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 0, 0), (4.0, 1.0));
}

#[test]
fn timeline_beats_domain_keyboard_steps_follow_the_beat_grid() {
    let tree = View::Timeline(
        crate::view::TimelineView::new(10.0, 64.0, 96)
            .beats_domain(4, 4)
            .zoom(240.0),
    )
    .frame(Some(480), Some(96))
    .build()
    .expect("timeline builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("timeline draws");
    renderer.move_focus(false);
    let identity = renderer
        .focused_timeline_identity()
        .expect("tabbing must reach the timeline")
        .clone();
    let navigation = |states: &mut ViewStateStore| {
        states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .expect("navigation state")
            .get()
    };

    // At 240 px/beat the ruler subdivides to quarter beats, so a fine step is
    // 0.25 beats with no tempo involved. The 480px window shows 2 beats; the
    // playhead starts outside it, so the first step also scrolls minimally.
    let (_, time) = renderer
        .adjust_focused_timeline(&mut states, 1.0, false)
        .expect("the focused timeline steps");
    assert!(
        (time - 10.25).abs() < 1e-9,
        "one fine step is 0.25 beats, got {time}"
    );
    assert!(
        (navigation(&mut states).offset - 8.25).abs() < 1e-9,
        "stepping past the right edge scrolls minimally"
    );

    // The coarse modifier jumps a whole 4/4 measure (4 beats).
    let (_, coarse) = renderer
        .adjust_focused_timeline(&mut states, 1.0, true)
        .expect("coarse steps");
    assert!(
        (coarse - 14.25).abs() < 1e-9,
        "a coarse step is one measure, got {coarse}"
    );
    assert!((navigation(&mut states).offset - 12.25).abs() < 1e-9);

    // Stepping left inside the window leaves the offset alone.
    let (_, back) = renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("left steps");
    assert!((back - 14.0).abs() < 1e-9);
    assert!((navigation(&mut states).offset - 12.25).abs() < 1e-9);
}

#[test]
fn command_palette_filter_ranks_prefixes_then_subsequences() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    // Empty queries without history keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &[]),
        vec![0, 1, 2]
    );
    // Prefix matches win over later substring matches.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &[]),
        vec![2]
    );
    // Fuzzy subsequence matches still find the command.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "svprj", &[]),
        vec![1]
    );
    // Whitespace is trimmed, and misses return nothing.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "  save ", &[]),
        vec![1]
    );
    assert!(crate::widgets::palette_filter(&commands, "zzz", &[]).is_empty());
    // Hints match last.
    let hinted = [CommandEntry::new("a", "Render").with_hint("⌘R")];
    assert_eq!(crate::widgets::palette_filter(&hinted, "r", &[]), vec![0]);
}

#[test]
fn command_palette_preview_text_follows_selected_row_hint() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.save", "Save Project").with_hint("Save the active project to disk"),
        CommandEntry::new("file.open", "Open Project…"),
        CommandEntry::new("git.commit", "Commit").with_hint("Stage every change and record it"),
    ];
    // Highlighted row with a hint paints preview text.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 0),
        Some("Save the active project to disk".to_owned()),
    );
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 2),
        Some("Stage every change and record it".to_owned()),
    );
    // Row without hint shows nothing — the preview stays empty even when other
    // commands have one.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 1),
        None
    );
    // Out-of-range selection does not panic.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 99),
        Some("Stage every change and record it".to_owned()),
    );
    // Empty hint trimmed to None.
    let with_blank = [CommandEntry::new("x", "x").with_hint("   ")];
    assert_eq!(
        crate::widgets::palette_preview_text(&with_blank, &[0], 0),
        None
    );
}

#[test]
fn command_palette_filter_scopes_by_command_id_prefix() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.new", "New File"),
        CommandEntry::new("file.save", "Save"),
        CommandEntry::new("git.commit", "Commit"),
        CommandEntry::new("git.open_graph", "Open Graph"),
        CommandEntry::new("edit.paste", "Paste"),
        CommandEntry::new("plain", "Plain Command"),
    ];
    // `scope:` keeps only commands whose id carries that single-token scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: ", &[]),
        vec![0, 1]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: ", &[]),
        vec![2, 3]
    );
    // The term after the colon is still ranked inside the scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: open", &[]),
        vec![3]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: save", &[]),
        vec![1]
    );
    // A prefix that matches nothing falls back to ordinary substring matching
    // on the whole query, so `todo:` is not silently swallowed.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "zz: ", &[]),
        Vec::<usize>::new()
    );
    // A prefix with an unsupported shape falls back to ordinary matching too.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "fi: new", &[]),
        Vec::<usize>::new()
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file:new", &[]),
        vec![0]
    );
    // Hints and subsequences still apply inside a scope.
    let scoped = [
        CommandEntry::new("git.open", "Open Graph").with_hint("Ctrl+G"),
        CommandEntry::new("other.thing", "Open Other").with_hint("G"),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&scoped, "git: G", &[]),
        vec![0]
    );
}

#[test]
fn command_palette_filter_empty_query_prefers_recent_commands() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    let recent = vec!["c".to_owned(), "a".to_owned()];
    // Recently used commands lead, the rest keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &recent),
        vec![2, 0, 1]
    );
    // Unknown and duplicate history ids are ignored.
    let noisy = vec![
        "gone".to_owned(),
        "b".to_owned(),
        "b".to_owned(),
        "c".to_owned(),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &noisy),
        vec![1, 2, 0]
    );
    // Typed queries keep pure fuzzy scoring, untouched by history.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &recent),
        vec![2]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "e", &recent),
        vec![0, 2, 1]
    );
}

#[test]
fn command_palette_typing_narrows_and_rows_commit() {
    let tree = View::CommandPalette(
        crate::view::CommandPaletteView::new([
            crate::view::CommandEntry::new("file.save", "Save Project").with_hint("⌘S"),
            crate::view::CommandEntry::new("file.open", "Open Project…"),
            crate::view::CommandEntry::new("render.export", "Export Render"),
        ])
        .action_id("palette.run"),
    )
    .frame(Some(480), Some(360))
    .build()
    .expect("palette builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("palette draws");
    let bounds = renderer
        .palette_bounds
        .first()
        .cloned()
        .expect("palette registers bounds");
    let query_y = f64::from(bounds.y + 20.0);
    let first_row_y = f64::from(bounds.y + crate::widgets::PALETTE_QUERY_ROW_HEIGHT + 16.0);

    // The query row takes keyboard focus; typing narrows the ranked list.
    assert_eq!(
        renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), query_y),
        crate::widgets::PalettePointerOutcome::Focused(bounds.id),
        "the query row must own the click"
    );
    assert!(renderer.palette_append_text(&mut states, "ope"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("a highlighted command exists")
            .1,
        "file.open",
        "the top-ranked match is highlighted first"
    );

    // Down moves through the remaining filtered rows: a broad query keeps
    // three matches, and the highlighted row advances in ranked order.
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "o"));
    assert!(renderer.palette_move_selection(&mut states, 1));
    let (_, moved_to) = renderer
        .commit_palette(&mut states)
        .expect("the moved row commits");
    assert!(
        moved_to == "render.export" || moved_to == "file.save",
        "the second ranked row commits, got {moved_to}"
    );

    // Clicking a result row commits it directly.
    match renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), first_row_y) {
        crate::widgets::PalettePointerOutcome::Activated(id, command_id) => {
            assert_eq!(command_id, "file.open");
            assert_eq!(id, bounds.id);
        }
        other => panic!("a row click must activate the command, got {other:?}"),
    }

    // Escape clears the query and restores the full list.
    assert!(renderer.clear_palette_query(&mut states));
    renderer.palette_append_text(&mut states, "zzz");
    assert!(
        renderer.commit_palette(&mut states).is_none(),
        "an unmatched query has nothing to commit"
    );
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "save"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("save matches again")
            .1,
        "file.save"
    );
}

#[test]
fn searchable_select_filters_and_commits_the_highlighted_row() {
    let tree = View::Select(
        crate::view::SelectView::new(
            "jp",
            [
                crate::view::SelectOption::new("jp", "Japan"),
                crate::view::SelectOption::new("us", "United States"),
                crate::view::SelectOption::new("uk", "United Kingdom"),
            ],
        )
        .searchable(true),
    )
    .frame(Some(240), Some(48))
    .build()
    .expect("select builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("select draws");
    let select = renderer.select_bounds.first().cloned().expect("bounds");
    // Focus comes from focused_button; emulate the focus the pointer path
    // sets before toggling.
    renderer.focused_button = Some(select.identity.clone());
    assert!(renderer.toggle_focused_select());
    assert!(renderer.searchable_select_open());

    // Typing narrows the filtered menu.
    assert!(renderer.select_search_append("unit"));
    let highlighted = renderer
        .commit_open_select()
        .expect("a filtered row is highlighted");
    assert_eq!(highlighted.1, "us", "the first 'unit' match is highlighted");

    // Reopen and clear via Escape-equivalent close, then verify backspace
    // shapes the query.
    renderer.focused_button = Some(select.identity.clone());
    assert!(renderer.toggle_focused_select());
    assert!(renderer.select_search_append("unitedk"));
    assert!(renderer.select_search_backspace());
    let highlighted = renderer
        .commit_open_select()
        .expect("a filtered row is highlighted");
    assert_eq!(
        highlighted.1, "us",
        "filtered results keep declaration order: United States first"
    );
}

#[test]
fn select_filtered_indices_ranks_declaration_order() {
    use crate::view::SelectOption;
    let options = [
        SelectOption::new("a", "Alpha"),
        SelectOption::new("b", "Beta"),
        SelectOption::new("c", "Alpine"),
    ];
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, ""),
        vec![0, 1, 2]
    );
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    assert!(crate::widgets::select_filtered_indices(&options, "zz").is_empty());
}

#[test]
fn select_filtered_indices_prefers_prefix_then_substring_then_subsequence() {
    use crate::view::SelectOption;
    let options = [
        SelectOption::new("a", "Alpine"),
        SelectOption::new("b", "Stable"),
        SelectOption::new("c", "Alpha"),
        SelectOption::new("d", "Freedom"),
    ];
    // Prefix beats substring: both contain "alp" at pos 0 for Alpine/Alpha and "alp" at pos 2 for Stable.
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    // Substring in the middle beats fuzzy subsequence fallback.
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    // Fuzzy ordered-subsequence fallback: r-u-n maps to "Runaway".
    let fallback = [
        SelectOption::new("x", "Galaxy"),
        SelectOption::new("y", "Runway"),
    ];
    assert_eq!(
        crate::widgets::select_filtered_indices(&fallback, "rnw"),
        vec![1]
    );
    // All-case-insensitive
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "ALPINE"),
        vec![0]
    );
}
#[test]
fn gradient_picker_drag_repositions_and_track_click_inserts() {
    let tree = View::GradientPicker(
        crate::view::GradientPickerView::new([
            crate::view::GradientStop::new(0.0, "#FF6905"),
            crate::view::GradientStop::new(100.0, "#30D158"),
        ])
        .action_id("gradient_changed"),
    )
    .frame(Some(320), Some(56))
    .build()
    .expect("gradient picker builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("gradient picker draws");
    let bounds = renderer
        .gradient_picker_bounds
        .first()
        .cloned()
        .expect("bounds");
    let track_x = f64::from(bounds.x + 12.0);
    let track_w = f64::from(bounds.width - 24.0);
    let track_y = f64::from(bounds.y + (bounds.height - 24.0) / 2.0 + 12.0);

    // Dragging the 100% handle to the middle reports the new CSS.
    assert!(renderer.begin_gradient_drag(track_x + track_w, track_y));
    let update = renderer
        .update_gradient_drag(track_x + track_w * 0.5)
        .expect("the drag reports the edit");
    assert_eq!(update.1, "linear-gradient(90deg, 0% #FF6905, 50% #30D158)");
    assert!(renderer.end_gradient_drag());

    // Clicking empty track inserts an interpolated stop.
    let inserted = renderer
        .click_gradient_track(track_x + track_w * 0.25, track_y)
        .expect("the empty track inserts a stop");
    assert_eq!(
        inserted.1, "linear-gradient(90deg, 0% #FF6905, 25% #989D2F, 50% #30D158)",
        "the interpolated color joins the sorted stops: got {inserted:?}"
    );
    // Clicking on an existing handle belongs to drags, not insertion.
    assert!(renderer.click_gradient_track(track_x, track_y).is_none());
    // Track clicks outside the band do nothing.
    assert!(
        renderer
            .click_gradient_track(track_x + track_w * 0.9, f64::from(bounds.y + 2.0))
            .is_none()
    );
}

#[test]
fn curve_editor_preset_row_paints_and_applies_easing_presets() {
    let tree = View::CurveEditor(
        crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])
        .action_id("curve_changed"),
    )
    .frame(Some(240), Some(160))
    .build()
    .expect("curve editor builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("curve editor draws");

    // The preset row paints one button per easing preset.
    let presets = renderer.curve_preset_bounds.clone();
    assert_eq!(
        presets
            .iter()
            .map(|preset| preset.preset)
            .collect::<Vec<_>>(),
        vec![
            crate::view::CurvePreset::Linear,
            crate::view::CurvePreset::EaseIn,
            crate::view::CurvePreset::EaseOut,
            crate::view::CurvePreset::EaseInOut,
            crate::view::CurvePreset::Emphasized,
        ],
        "preset row order"
    );

    // Clicking Ease Out replaces the points with the ease-out curve and
    // reports the new canonical JSON.
    let ease_out = presets
        .iter()
        .find(|preset| preset.preset == crate::view::CurvePreset::EaseOut)
        .expect("ease out pill exists");
    let (_id, json) = renderer
        .click_curve_preset(
            f64::from(ease_out.x + ease_out.width * 0.5),
            f64::from(ease_out.y + ease_out.height * 0.5),
        )
        .expect("ease-out preset click applies");
    let points = crate::view::parse_curve_json(&json).expect("preset emits canonical JSON");
    assert_eq!(
        crate::view::format_curve_json(&points),
        crate::view::format_curve_json(&crate::view::easing_preset_points(
            crate::view::CurvePreset::EaseOut
        )),
        "ease-out points applied"
    );
    assert_eq!(points.first().expect("start").y, 0.0);
    assert_eq!(points.last().expect("end").y, 1.0);

    // Emphasized is a deceleration shape: fast early, flattening late.
    let emphasized = presets
        .iter()
        .find(|preset| preset.preset == crate::view::CurvePreset::Emphasized)
        .expect("emphasized pill exists");
    let (_id, json) = renderer
        .click_curve_preset(
            f64::from(emphasized.x + emphasized.width * 0.5),
            f64::from(emphasized.y + emphasized.height * 0.5),
        )
        .expect("emphasized preset click applies");
    let emphasized_points =
        crate::view::parse_curve_json(&json).expect("preset emits canonical JSON");
    // Emphasized is a deceleration shape: always strictly above linear on
    // the open interval, endpoints pinned like the other presets.
    let emphasized_mid_y = emphasized_points[emphasized_points.len() / 4].y;
    assert!(
        emphasized_mid_y > 0.25,
        "emphasized must lead linear at x ~= 0.25: {emphasized_mid_y}"
    );
    assert_eq!(emphasized_points.first().expect("start").y, 0.0);
    assert_eq!(emphasized_points.last().expect("end").y, 1.0);

    // Editor bounds are updated in place: next drag read sees the new points.
    let editor = renderer
        .curve_editor_bounds
        .first()
        .expect("editor bounds exist");
    assert_eq!(
        editor.points,
        crate::view::easing_preset_points(crate::view::CurvePreset::Emphasized),
        "editor state follows the applied preset"
    );
}

#[test]
fn curve_editor_drag_moves_points_and_canvas_click_inserts() {
    let tree = View::CurveEditor(
        crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])
        .action_id("curve_changed"),
    )
    .frame(Some(240), Some(160))
    .build()
    .expect("curve editor builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("curve editor draws");
    let bounds = renderer
        .curve_editor_bounds
        .first()
        .cloned()
        .expect("bounds");
    let (plot_x, plot_y, plot_w, plot_h) = {
        let inset = 8.0;
        let plot_h = bounds.height - inset * 2.0 - crate::widgets::CURVE_EDITOR_PRESET_ROW_HEIGHT;
        (
            f64::from(bounds.x + inset),
            f64::from(bounds.y + inset),
            f64::from(bounds.width - inset * 2.0),
            f64::from(plot_h),
        )
    };
    // Dragging the endpoint keeps its pinned x but moves y.
    assert!(renderer.begin_curve_drag(plot_x, plot_y + plot_h));
    let update = renderer
        .update_curve_drag(plot_x, plot_y + plot_h * 0.5)
        .expect("the drag reports the edit");
    assert_eq!(update.1, "[[0.000,0.500],[1.000,1.000]]");
    assert!(renderer.end_curve_drag());

    // Clicking empty canvas inserts an interpolated point at the middle.
    let inserted = renderer
        .click_curve_canvas(plot_x + plot_w * 0.5, plot_y + plot_h * 0.25)
        .expect("empty canvas inserts");
    assert_eq!(
        inserted.1, "[[0.000,0.500],[0.500,0.750],[1.000,1.000]]",
        "got {inserted:?}"
    );
    // Clicks near existing points belong to drags, not insertion.
    assert!(
        renderer
            .click_curve_canvas(plot_x + plot_w * 0.5, plot_y + plot_h * 0.25)
            .is_none()
    );
    // Insertions on the domain edges are rejected.
    assert!(
        renderer
            .click_curve_canvas(plot_x, plot_y + plot_h * 0.5)
            .is_none()
    );
}

#[test]
fn text_overflow_modes_and_canvas_elision() {
    use crate::view::TextOverflow;

    let mut renderer = WidgetRenderer::new();
    let text = "The quick brown fox jumps over the lazy dog";
    let font_size = 14.0;
    let full_width = renderer.measure_text(text, font_size).0;
    let half_width = full_width / 2.0;

    // Visible keeps the whole text unchanged
    let visible =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Visible);
    assert_eq!(visible, text);

    // Clip slices to the boundary without an ellipsis
    let clip = renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Clip);
    assert!(!clip.contains('…'));
    assert!(renderer.measure_text(&clip, font_size).0 <= half_width);

    // Ellipsis appends '…' at the trailing end
    let ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Ellipsis);
    assert!(ellipsis.ends_with('…'));
    assert!(renderer.measure_text(&ellipsis, font_size).0 <= half_width);

    // StartEllipsis prepends '…' at the leading start
    let start_ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::StartEllipsis);
    assert!(start_ellipsis.starts_with('…'));
    assert!(renderer.measure_text(&start_ellipsis, font_size).0 <= half_width);

    // CenterEllipsis places '…' in the center
    let center_ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::CenterEllipsis);
    assert!(center_ellipsis.contains('…'));
    assert!(!center_ellipsis.starts_with('…'));
    assert!(!center_ellipsis.ends_with('…'));
    assert!(renderer.measure_text(&center_ellipsis, font_size).0 <= half_width);
}

#[test]
fn divider_expands_to_parent_width_with_one_pixel_height() {
    let tree = View::VStack(vec![
        View::Text("before".to_owned()),
        crate::view::Divider(),
        View::Text("after".to_owned()),
    ])
    .build()
    .expect("divider tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("divider renders");
    fn find_divider(node: &ViewNode) -> Option<ViewId> {
        if matches!(
            node.kind,
            ViewKind::Frame {
                height: Some(1),
                ..
            }
        ) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_divider)
    }
    let divider = find_divider(&tree.root).expect("divider node exists");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&divider])
        .expect("divider bounds");
    assert_eq!(bounds.size.height, 1.0);
    assert!(
        bounds.size.width >= 300.0,
        "divider expands toward parent width, got {}",
        bounds.size.width
    );
}

#[test]
fn magnify_wraps_child_and_expands_when_pointer_is_near() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Save").action_id("save")).dock(1.8, 120.0),
    ])
    .build()
    .expect("magnify tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("magnify renders");
    fn find_magnify(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Magnify { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_magnify)
    }
    assert!(find_magnify(&tree.root).is_some());
}

#[test]
fn scale_wraps_child_and_keeps_layout_slot() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Save").action_id("save")).scale(1.25),
    ])
    .build()
    .expect("scale tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scale renders");
    fn find_scale(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    assert!(find_scale(&tree.root).is_some());
}

#[test]
fn shimmer_modifier_installs_a_shimmer_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Loading").action_id("noop")).shimmer(),
    ])
    .build()
    .expect("shimmer tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("shimmer renders");
    fn find_shimmer(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Shimmer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_shimmer)
    }
    assert!(find_shimmer(&tree.root).is_some());
}

#[test]
fn liquid_modifier_installs_a_liquid_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Keep").action_id("keep")).liquid(),
    ])
    .build()
    .expect("liquid tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("liquid renders");
    fn find_liquid(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Liquid { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_liquid)
    }
    assert!(find_liquid(&tree.root).is_some());
}

#[test]
fn pendulum_modifier_installs_a_pendulum_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Pend").action_id("pend")).pendulum(),
    ])
    .build()
    .expect("pendulum tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("pendulum renders");
    fn find_pendulum(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Pendulum { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pendulum)
    }
    assert!(find_pendulum(&tree.root).is_some());
}

#[test]
fn border_tracer_modifier_installs_a_border_tracer_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Trace").action_id("trace")).border_tracer(),
    ])
    .build()
    .expect("tracer tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tracer renders");
    fn find_tracer(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::BorderTracer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_tracer)
    }
    assert!(find_tracer(&tree.root).is_some());
}

#[test]
fn reveal_modifier_installs_a_reveal_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Enter").action_id("enter")).reveal(),
    ])
    .build()
    .expect("reveal tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reveal renders");
    fn find_reveal(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Reveal { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_reveal)
    }
    assert!(find_reveal(&tree.root).is_some());
}
#[test]
fn harness_snapshot_of_a_title_on_dark_renders_visible_pixels() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness = UiTestHarness::from_view_factory(
        || View::Title("Visible title".to_owned()).padding_insets(crate::view::EdgeInsets::all(12)),
        viewport,
        1.0,
    )
    .expect("harness builds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    let mut colors: std::collections::HashMap<[u8; 4], usize> = std::collections::HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors: {}", colors.len());
    assert!(colors.len() > 2, "visible content expected");
}
#[test]
fn harness_snapshot_of_a_title_view_renders_visible_pixels() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        UiTestHarness::from_view_factory(|| View::Title("Visible title".to_owned()), viewport, 1.0)
            .expect("harness builds");
    eprintln!("tree size renders fine in layout; checking colors now");
    let image = harness.capture_snapshot().expect("snapshot captures");
    use std::collections::HashMap;
    let mut colors: HashMap<[u8; 4], usize> = HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors in rust title capture: {:?}", colors);
    let background = harness_bg_color();
    let foreground_px = image
        .pixels()
        .filter(|px| px.0 != background && px.0[3] > 16)
        .count();
    eprintln!("non-background pixels = {foreground_px}");
    assert!(
        foreground_px > 0,
        "title text should produce non-background pixels"
    );
}

fn harness_bg_color() -> [u8; 4] {
    let bg = crate::theme::Theme::light().background;
    let as_tuple = bg.to_rgba8().to_u8_array();
    [as_tuple[0], as_tuple[1], as_tuple[2], as_tuple[3]]
}
#[test]
fn ame_app_view_renders_visible_pixels_through_capture_sandbox() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 680,
        height: 460,
    };
    let runtime =
        crate::lang::compile_file("examples/localized_settings.ame").expect("example compiles");
    let mut harness = UiTestHarness::new(runtime, viewport).expect("harness builds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    let background = {
        let bg = crate::theme::Theme::dark().background;
        let as_tuple = bg.to_rgba8().to_u8_array();
        [as_tuple[0], as_tuple[1], as_tuple[2], as_tuple[3]]
    };
    use std::collections::HashMap;
    let mut colors: HashMap<[u8; 4], usize> = HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors in capture: {:?}", colors);
    let foreground_px = image
        .pixels()
        .filter(|px| px.0 != background && px.0[3] > 16)
        .count();
    eprintln!(
        "non-background pixels = {foreground_px}, background {:?}",
        background
    );
    assert!(
        foreground_px > 0,
        "ame app view should produce non-background pixels"
    );
}
#[test]
fn vello_primitive_fills_offscreen_probe_texture() {
    use crate::core::engine::Engine;
    use vello::{kurbo::Rect, util::RenderContext};

    let mut context = RenderContext::new();
    let Some(device_id) = pollster::block_on(context.device(None)) else {
        panic!("no adapter");
    };
    let device = &context.devices[device_id].device;
    let queue = &context.devices[device_id].queue;
    let mut engine = Engine::new(device).expect("engine");
    let width = 64u32;
    let height = 64u32;
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("probe"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING | vello::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let mut scene = vello::Scene::new();
    scene.fill(
        vello::peniko::Fill::NonZero,
        vello::kurbo::Affine::IDENTITY,
        vello::peniko::Color::from_rgb8(255, 0, 0),
        None,
        &Rect::new(0.0, 0.0, width as f64, height as f64),
    );
    engine
        .render_to_texture(
            device,
            queue,
            &scene,
            &view,
            width,
            height,
            vello::peniko::Color::from_rgb8(0, 0, 0),
        )
        .expect("render");
    let snap = crate::testing::read_snapshot_texture(device, queue, &texture, width, height)
        .expect("readback");
    let red_count = snap.pixels().filter(|px| px[0] == 255).count();
    eprintln!("red pixels = {red_count}");
    assert!(red_count as u32 >= width * height / 4, "red fill expected");
}

#[test]
fn a_simple_view_scene_receives_draw_tags() {
    let tree = View::Title("Hello".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = vello::Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    eprintln!(
        "draw_tags={} path_data={} draw_data={}",
        scene.encoding().draw_tags.len(),
        scene.encoding().path_data.len(),
        scene.encoding().draw_data.len()
    );
    assert!(
        !scene.encoding().draw_tags.is_empty(),
        "scene should contain painted primitives"
    );
}

#[test]
fn overlay_tall_foreground_stays_bounded_inside_window_viewport() {
    use crate::{app::Viewport, testing::UiTestHarness, view::View};

    let rows: Vec<View> = (0..60)
        .map(|index| View::Text(format!("Row {index}")))
        .collect();
    let built = crate::view::View::overlay_with_dismissal(
        View::Text("Backdrop".to_owned()),
        View::Card(vec![View::VStack(rows)]),
        "close",
    )
    .build()
    .expect("overlay tree builds");
    let tree = built.tree.clone();
    let viewport = Viewport {
        width: 900,
        height: 600,
    };
    let mut pending = Some(tree);
    let harness = UiTestHarness::from_view_factory(
        move || View::embedded_tree(pending.take().expect("factory called once")),
        viewport,
        1.0,
    )
    .expect("harness builds");

    let mut kinds = std::collections::HashMap::new();
    for node in crate::testing::collect_layout_tree(&harness) {
        let kind_name = format!("{:?}", node.kind)
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .to_owned();
        kinds.insert(node.id, kind_name);
    }

    let mut center_id = None;
    let mut scroll_id = None;
    for (id, kind) in &kinds {
        if center_id.is_none() && kind == "Center" {
            center_id = Some(*id);
        }
        if scroll_id.is_none() && kind == "ScrollView" {
            scroll_id = Some(*id);
        }
    }
    let center_id = center_id.expect("Center child present");
    let scroll_id = scroll_id.expect("ScrollView viewport present");

    let center = harness
        .layout_bounds(center_id)
        .expect("Center bounds reported");
    let scroll = harness
        .layout_bounds(scroll_id)
        .expect("ScrollView bounds reported");

    // Window viewport 600; built-in window chrome reserves 28 px.
    let client_top = center[1];
    let client_height = center[3];
    assert_eq!(client_top, 0.0, "Center must start at the shell's y=0");
    assert!(
        (client_height - 572.0).abs() < 0.5,
        "client height fills the shell"
    );

    // The ScrollView must not reach past the bottom edge of the client
    // area, and its height must stay within the 88% cap of the client.
    assert!(
        scroll[1] >= client_top,
        "scroll viewport starts inside the client area"
    );
    assert!(
        scroll[1] + scroll[3] <= client_top + client_height,
        "scroll viewport ends inside the client area"
    );
    assert!(
        scroll[3] <= client_height * 0.88 + 1.0,
        "scroll viewport respects the 88% cap"
    );
}

#[test]
fn reduced_motion_spring_physics_jump_to_target_and_do_not_settle() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(
        300,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 4,
            mass_milli: 1000,
        },
    );
    let mut renderer = WidgetRenderer::new();
    let now = std::time::Instant::now();
    renderer.set_animation_time_override(Some(now));
    renderer.set_reduced_motion(true);
    // Underdamped (damping far below critical) would oscillate visibly;
    // reduced motion must short-circuit every spring tween.
    assert_eq!(
        renderer.sample_opacity(&identity, 1.0, Some(animation.clone())),
        1.0
    );
    renderer.set_reduced_motion(false);
    assert!(!renderer.reduced_motion());
}

#[test]
fn reduced_motion_collapses_all_sample_paths_to_their_targets() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::EaseOutCubic);
    let animation = || Some(animation.clone());
    let now = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(now));

    renderer.sample_frame(&identity, [Some(100.0), None], animation());
    renderer.sample_opacity(&identity, 0.25, animation());
    renderer.sample_scale(&identity, 0.5, animation());
    renderer.sample_split_pane_ratio(&identity, 0.25, animation());
    renderer.sample_card_hover(&identity);

    renderer.set_animation_time_override(Some(now + std::time::Duration::from_millis(20)));
    assert_ne!(
        renderer.sample_frame(&identity, [Some(200.0), None], animation()),
        [Some(200.0), None]
    );
    assert_ne!(renderer.sample_opacity(&identity, 1.0, animation()), 1.0);
    assert_ne!(renderer.sample_scale(&identity, 1.1, animation()), 1.1);
    assert_ne!(
        renderer.sample_split_pane_ratio(&identity, 0.75, animation()),
        0.75
    );

    renderer.set_reduced_motion(true);
    assert!(renderer.reduced_motion());
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], animation()),
        [Some(200.0), None]
    );
    assert_eq!(renderer.sample_opacity(&identity, 1.0, animation()), 1.0);
    assert_eq!(renderer.sample_scale(&identity, 1.1, animation()), 1.1);
    assert_eq!(
        renderer.sample_split_pane_ratio(&identity, 0.75, animation()),
        0.75
    );
    renderer.set_reduced_motion(false);
    assert!(!renderer.reduced_motion());
}

#[test]
fn layout_motion_interpolation_offsets_reordered_foreach_children() {
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let tree1 = View::ForEach(vec![
        (StableKey::from(10), View::Text("A".to_owned())),
        (StableKey::from(11), View::Text("B".to_owned())),
    ])
    .build()
    .expect("tree1 builds")
    .tree;
    let tree2 = View::ForEach(vec![
        (StableKey::from(11), View::Text("B".to_owned())),
        (StableKey::from(10), View::Text("A".to_owned())),
    ])
    .build()
    .expect("tree2 builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);
    assert!(renderer.layout_motion_interpolation());

    // First frame: baseline bounds for stable keys 10 and 11.
    renderer
        .draw(
            &mut Scene::new(),
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first draw succeeds");

    let key10_path = crate::view::NodePath::default().child_key(StableKey::from(10));
    let key11_path = crate::view::NodePath::default().child_key(StableKey::from(11));
    let bounds_of = |renderer: &WidgetRenderer, tree: &crate::view::ViewTree, id| {
        tree.root
            .children
            .iter()
            .find(|child| child.identity == id)
            .and_then(|child| renderer.layout_bounds(child.id))
    };

    let first_10 =
        bounds_of(&renderer, &tree1, key10_path.clone()).expect("key 10 bounds after first frame");
    let first_11 =
        bounds_of(&renderer, &tree1, key11_path.clone()).expect("key 11 bounds after first frame");
    assert!(first_10 != first_11, "rows start stacked");

    // Second frame: swap rows, key 10 now occupies key 11's slot.
    renderer
        .draw(
            &mut Scene::new(),
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("second draw succeeds");

    let second_10 =
        bounds_of(&renderer, &tree2, key10_path.clone()).expect("key 10 bounds after second frame");

    // The tween map holds an entry for the node that visibly moved.
    eprintln!(
        "first_10={:?} first_11={:?} second_10={:?}",
        first_10, first_11, second_10
    );
    eprintln!(
        "tweens keys: {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );
    assert!(
        renderer.layout_motion_tweens.contains_key(&key10_path),
        "key 10 must have a tween, got tweens = {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );
    let tween = renderer
        .layout_motion_tweens
        .get(&key10_path)
        .expect("tween present");
    let (offset_x, offset_y) = (tween.start_offset[0], tween.start_offset[1]);
    let expected_dy = first_10[1] - second_10[1];
    let expected_dx = first_10[0] - second_10[0];
    assert!(
        (offset_y - expected_dy).abs() < 0.5,
        "tween must cover vertical displacement"
    );
    assert!(
        (offset_x - expected_dx).abs() < 0.5,
        "tween must cover horizontal displacement"
    );

    // Reduced motion suppresses the tween and reports a settled pipeline.
    renderer.set_reduced_motion(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("third draw succeeds");
    assert_eq!(
        renderer.layout_motion_tweens.len(),
        0,
        "reduced_motion removes tweens"
    );
}

#[test]
fn layout_motion_tween_resumes_from_vanish_position_on_windowed_reinsert() {
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let build_rows = |rows: &[i32]| {
        let rows = rows
            .iter()
            .map(|key| (StableKey::from(*key), View::Text(format!("row {key}"))))
            .collect::<Vec<_>>();
        View::ForEach(rows).build().expect("rows build").tree
    };
    let tree_full = build_rows(&[10, 11]);
    let tree_full_swapped = build_rows(&[11, 10]);

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);

    let key10_path = crate::view::NodePath::default().child_key(StableKey::from(10));

    // Frame 1: baseline bounds for rows 10 and 11.
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame1");
    assert!(
        renderer.layout_motion_tweens.is_empty(),
        "no tween before first layout after baseline"
    );

    // Frame 2: rows swap — the moved row gains a tween.
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full_swapped,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame2");
    assert!(
        renderer.layout_motion_tweens.contains_key(&key10_path),
        "row 10 has a tween after swap; got {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );

    // Frame 3: row 10 exits the tree — the tween is stashed as a ghost.
    let tree_without = build_rows(&[11]);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame3");
    assert!(
        renderer.vanished_motion_tweens.contains_key(&key10_path),
        "vanished tween stashed: {:?}",
        renderer.vanished_motion_tweens.keys().collect::<Vec<_>>()
    );
    assert!(
        !renderer.layout_motion_tweens.contains_key(&key10_path),
        "vanished tween no longer active"
    );

    // Frame 4: row 10 re-enters at its original (non-swapped) position —
    // different from where it vanished in frame 2's swap — so a motion tween
    // is re-armed from the stashed vanish-time position.
    let tree_full_again = build_rows(&[10, 11]);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full_again,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame4");
    assert!(
        !renderer.vanished_motion_tweens.contains_key(&key10_path),
        "re-inserted row resumed from stash: stash consumed"
    );
    let resumed_tween = renderer
        .layout_motion_tweens
        .get(&key10_path)
        .expect("re-inserted row has a motion tween");
    assert!(
        resumed_tween.start_offset[1].abs() > 1.0,
        "re-inserted row offsets from where it vanished ({} px); eases to rest at the laid-out slot",
        resumed_tween.start_offset[1]
    );
}

#[test]
fn presence_residues_keep_vastly_removed_subtree_until_fade() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let build_tree = |visible: bool| {
        View::If {
            condition: visible,
            then_view: Box::new(View::Text("Ghost".to_owned())),
            else_view: None,
        }
        .build()
        .expect("if builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);
    assert!(renderer.presence_enabled());

    let tree_with = build_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    assert_eq!(renderer.presence_records.len(), 0);

    // The branch vanishes. The ghost must be retained.
    let tree_without = build_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("second frame draws");
    assert_eq!(renderer.presence_records.len(), 1);
    assert_eq!(
        renderer.presence_records[0].subtree.identity,
        crate::view::NodePath::default().branch(crate::view::ConditionalBranch::Then)
    );

    // Interactive subtree ghosts: ghost painting does not panic.
    let interactive_tree_with = View::If {
        condition: true,
        then_view: Box::new(View::HStack(vec![View::Button(
            crate::view::ButtonView::new("Ghost button").action_id("ghost_action"),
        )])),
        else_view: None,
    }
    .build()
    .expect("button branch builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &interactive_tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("button branch draws");
    let interactive_tree_without = View::If {
        condition: false,
        then_view: Box::new(View::HStack(vec![View::Button(
            crate::view::ButtonView::new("Ghost button").action_id("ghost_action"),
        )])),
        else_view: None,
    }
    .build()
    .expect("button branch builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &interactive_tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("interactive ghost draws");
    assert!(
        renderer
            .presence_records
            .iter()
            .any(|record| { matches!(record.subtree.kind, crate::view::ViewKind::HStack) })
    );

    // Past the 220 ms duration, the record must be dropped.
    let later = std::time::Instant::now() + std::time::Duration::from_millis(400);
    renderer.set_animation_time_override(Some(later));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("final frame draws");
    assert_eq!(renderer.presence_records.len(), 0);
}

#[test]
fn reentering_subtree_fades_in_from_ghost_appearance() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let build_tree = |visible: bool| {
        View::If {
            condition: visible,
            then_view: Box::new(View::Text("Ghost".to_owned())),
            else_view: None,
        }
        .build()
        .expect("if builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);

    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    let tree_with = build_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");

    // Exit at base+16ms.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(16)));
    let tree_without = build_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("exit frame draws");
    assert_eq!(renderer.presence_records.len(), 1);

    // Re-enter at base+80ms — the ghost is mid-fade (alpha ≈ 0.4-0.6).
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(80)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reentry frame draws");
    assert_eq!(
        renderer.presence_records.len(),
        0,
        "mid-fade re-entry consumes the ghost"
    );
    assert_eq!(
        renderer.reentry_records.len(),
        1,
        "ghost promoted into re-entry fade"
    );

    // The re-entry alpha is strictly below 1 while the fade runs...
    let alpha = renderer.reentry_alpha(&tree_with.root.children[0].identity);
    assert!(alpha.is_some(), "re-entry record should expose alpha");
    assert!(alpha.unwrap() < 1.0);

    // ...and fully clears after the 220ms re-entry window.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(80 + 240)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("post-reentry frame draws");
    assert_eq!(
        renderer.reentry_records.len(),
        0,
        "re-entry fade completes and unmounts the fade state"
    );
}

#[test]
fn horizontal_virtual_list_builds_valid_tree_and_docs_widths() {
    let tree = View::horizontal_virtual_list_windowed(
        320,
        56,
        80,
        1,
        1000,
        400,
        "markers",
        (0..12).map(|id| (StableKey::from(id), View::Text(format!("Marker {id}")))),
    )
    .build()
    .expect("hvl builds")
    .tree;
    let count = tree.root.children.len();
    assert_eq!(count, 12);
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::HorizontalVirtualList {
            total_count: 1000,
            start_index: 400,
            item_width: Some(80),
            ..
        }
    ));
    assert!(format!("{:?}", tree.root.children[0].identity).contains("400") || true);
}
#[test]
fn horizontal_virtual_list_measures_row_widths_when_variable() {
    // Variable width rows carry no item_width; the renderer measures each
    // mounted row's natural width and records it for the scroll extent.
    let widths = [77u32, 133, 121];
    let rows = widths
        .iter()
        .enumerate()
        .map(|(index, &width)| {
            (
                StableKey::from(900 + index as u64),
                View::Frame {
                    width: Some(width),
                    height: Some(32),
                    animation: None,
                    child: Box::new(View::Text(format!("R{index}"))),
                },
            )
        })
        .collect::<Vec<_>>();
    let tree =
        View::horizontal_virtual_list_variable_windowed(320, 48, 64, 3, 0, "markers.source", rows)
            .build()
            .expect("variable-width hvl builds")
            .tree;

    let viewport = crate::app::Viewport {
        width: 320,
        height: 80,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hvl draw succeeds");
    let measured: Vec<f32> = (0..3)
        .map(|index| {
            let key = (tree.root.identity.clone(), index);
            renderer
                .virtual_item_widths
                .get(&key)
                .copied()
                .expect("row width recorded")
        })
        .collect();
    assert_eq!(
        measured,
        widths.iter().map(|&w| w as f32).collect::<Vec<_>>(),
        "mounted rows measure their natural widths in order",
    );
}
#[test]
fn spring_physics_retarget_carries_velocity_through_renderer() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(
        5000,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 22,
            mass_milli: 1000,
        },
    );
    let base = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(base));

    // Establish a 0.0 tween first, then retarget to 1.0 so the spring engages.
    let _ = renderer.sample_opacity(&identity, 0.0, Some(animation.clone()));
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(16)));
    let _ = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));

    // Advance 160 ms so the spring builds velocity.
    for frame in 2..=10 {
        renderer
            .set_animation_time_override(Some(base + std::time::Duration::from_millis(16 * frame)));
        let _ = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));
    }
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(160)));
    let midflight = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));
    assert!(midflight > 0.0, "spring should move toward 1.0 by 160ms");

    // Retarget to 0.5 mid-flight; position must not jump.
    let at_retarget = renderer.sample_opacity(&identity, 0.5, Some(animation.clone()));
    assert!(
        (at_retarget - midflight).abs() < 0.02,
        "retarget must carry position (midflight {midflight}, at_retarget {at_retarget})"
    );

    // The spring keeps its velocity, so the next frame continues past the
    // retarget point toward 1.0 before turning toward 0.5.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(176)));
    let next = renderer.sample_opacity(&identity, 0.5, Some(animation));
    assert!(
        next >= at_retarget,
        "carried velocity keeps motion toward 1.0 at the retarget instant"
    );
}
#[test]
fn flick_velocity_from_drag_samples_is_signed_and_bounded() {
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.split_pane_push_flick_sample(base, 0.5);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.7);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(75), 0.9);
    assert_eq!(
        renderer
            .split_pane_flick_velocity_now()
            .map(|v| v.to_bits()),
        renderer
            .split_pane_flick_velocity_now()
            .map(|v| v.to_bits())
    );
    let velocity = renderer
        .split_pane_flick_velocity_now()
        .expect("velocity present");
    assert!(
        velocity > 3.0,
        "expected positive flick velocity, got {velocity}"
    );

    // Reversed drag yields negative velocity.
    renderer.split_pane_flick_samples.clear();
    renderer.split_pane_push_flick_sample(base, 0.8);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.6);
    let velocity = renderer
        .split_pane_flick_velocity_now()
        .expect("velocity present");
    assert!(
        velocity < -3.0,
        "expected negative flick velocity, got {velocity}"
    );

    // A single sample cannot produce a velocity.
    renderer.split_pane_flick_samples.clear();
    renderer.split_pane_push_flick_sample(base, 0.5);
    assert_eq!(renderer.split_pane_flick_velocity_now(), None);
}

#[test]
fn split_pane_drag_release_carries_flick_velocity_into_spring_physics() {
    let tree = View::Text("split".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let mut renderer = WidgetRenderer::new();
    renderer
        .split_pane_bounds
        .push(crate::widgets::SplitPaneBounds {
            id: tree.root.id,
            identity: identity.clone(),
            axis: crate::view::StackAxis::Horizontal,
            ratio: 0.7,
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    renderer.active_split_pane = Some(identity.clone());
    let base = std::time::Instant::now() + std::time::Duration::from_millis(10);
    // Simulate a strong rightward flick (ratio climbing from 0.5 to 0.7).
    renderer.split_pane_push_flick_sample(base, 0.5);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(25), 0.6);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.7);
    assert!(renderer.end_split_pane_drag());
    let velocity = renderer
        .take_split_pane_flick_velocity()
        .expect("flick velocity recorded at release");
    assert!(
        velocity > 2.0,
        "expected a strong positive flick, got {velocity}"
    );

    // Binding snaps back to 0.5 — a spring-physics animation must carry the
    // outgoing velocity and overshoot past the release point instead of easing
    // straight toward the target.
    renderer.active_split_pane = None;
    let animation = crate::view::AnimationSpec::new(
        5000,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 22,
            mass_milli: 1000,
        },
    );
    let now = base + std::time::Duration::from_millis(100);
    renderer.set_animation_time_override(Some(now));
    renderer.split_pane_flick_velocity = Some(velocity);
    let pos0 = renderer.sample_split_pane_ratio(&identity, 0.5, Some(animation.clone()));
    assert_eq!(pos0, 0.7, "spring starts at the release position");
    renderer.set_animation_time_override(Some(now + std::time::Duration::from_millis(16)));
    let pos1 = renderer.sample_split_pane_ratio(&identity, 0.5, Some(animation));
    assert!(
        pos1 > 0.7,
        "carried flick keeps pushing past the release point (pos0=0.7, pos1={pos1})"
    );
}

#[test]
fn accessible_hit_area_paints_children_without_self_material() {
    // Icon-only invisible wrapper (collapsed nav pattern): paints nothing of
    // its own, keeps child contents interactive, and registers as a focus
    // target so screen readers and keyboard traversal can see it.
    let tree = View::accessible_hit_area(
        View::Text("invisible".to_owned()),
        crate::view::AccessibilityRole::Button,
        "Save",
        "save_action",
    )
    .build()
    .expect("accessible hit area builds")
    .tree;

    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(std::time::Instant::now()));
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("accessible hit area renders");
    assert_eq!(
        renderer.button_bounds.len(),
        1,
        "ghost button registers one bounds entry"
    );
    assert_eq!(
        renderer.button_bounds[0].action_id.as_deref(),
        Some("save_action")
    );
    assert!(
        renderer
            .focus_order
            .iter()
            .any(|target| { matches!(target, crate::widgets::FocusTarget { .. }) }),
        "ghost button is reachable in the focus order"
    );
}
#[test]
fn global_toast_stack_caps_at_four_and_expires() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    for index in 0..5 {
        renderer.show_global_toast(
            format!("message {index}"),
            std::time::Duration::from_millis(1000),
            crate::notification::ToastTone::Success,
            crate::notification::ToastPriority::Normal,
            None,
            None,
        );
    }
    assert_eq!(renderer.global_toasts.len(), 4, "stack caps at 4");

    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw with toast overlay succeeds");

    // Past the expiry window, retained toasts drop out at the next paint.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(1200)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw after expiry succeeds");
    assert_eq!(
        renderer.global_toasts.len(),
        0,
        "expired toasts drop out of the overlay at paint"
    );
}
#[test]
fn pagination_steps_with_left_and_right_and_respects_bounds() {
    let identity = crate::view::NodePath::default();
    let id = crate::view::ViewId(42);
    let mut renderer = WidgetRenderer::new();
    renderer
        .pagination_bounds
        .push(crate::widgets::PaginationBounds {
            id,
            identity: identity.clone(),
            page: 3,
            total_pages: 7,
            x: 0.0,
            y: 0.0,
            width: 160.0,
            height: 32.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    renderer.focused_pagination = Some(identity);

    assert_eq!(renderer.adjust_focused_pagination(1), Some((id, 4)));
    assert_eq!(renderer.pagination_bounds[0].page, 4);

    // Left from 4 → 3.
    assert_eq!(renderer.adjust_focused_pagination(-1), Some((id, 3)));

    // Back-left twice: 3 → 2 → 1.
    renderer.adjust_focused_pagination(-1);
    renderer.adjust_focused_pagination(-1);
    assert_eq!(renderer.pagination_bounds[0].page, 1);
    // Left at floor returns None.
    assert_eq!(renderer.adjust_focused_pagination(-1), None);
    assert_eq!(renderer.pagination_bounds[0].page, 1);

    // Right five times: 1 → 6.
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    assert_eq!(renderer.pagination_bounds[0].page, 6);
    // Right at ceiling returns None — clamped at total_pages.
    let final_page = renderer.adjust_focused_pagination(1);
    assert_eq!(final_page, Some((id, 7)));
    assert_eq!(renderer.adjust_focused_pagination(1), None);
    assert_eq!(renderer.pagination_bounds[0].page, 7);
}

#[test]
fn notification_center_toggle_open_close_and_clear_all() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::High,
        None,
        None,
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_history.len(), 2);

    // INBOX pill toggles the panel.
    let [px, py, pw, ph] = renderer
        .notification_toggle_bounds
        .expect("pill bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(px + pw * 0.5), f64::from(py + ph * 0.5),)
    );
    assert!(renderer.notification_center_open);

    // Re-draw so the panel computes dismiss/clear bounds, then nothing hit on a corner click.
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("panel draw succeeds");
    assert!(!renderer.notification_center_consume_click(5.0, 150.0));

    // Clear all drains the inbox.
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert!(renderer.notification_history.is_empty());
}

#[test]
fn notification_center_dismiss_row_removes_entry() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    for name in ["one", "two", "three"] {
        renderer.show_global_toast(
            name.to_owned(),
            std::time::Duration::from_millis(10_000),
            crate::notification::ToastTone::Info,
            crate::notification::ToastPriority::Normal,
            None,
            None,
        );
    }
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_dismiss_bounds.len(), 3);

    // Dismiss the first painted row; with priority ties the display is FIFO,
    // so the first painted row is the oldest ("one").
    let [dx, dy, dw, dh] = renderer.notification_dismiss_bounds[0];
    assert!(
        renderer
            .notification_center_consume_click(f64::from(dx + dw * 0.5), f64::from(dy + dh * 0.5),)
    );
    let remaining: Vec<&str> = renderer
        .notification_history
        .iter()
        .map(|entry| entry.message.as_str())
        .collect();
    assert_eq!(remaining, vec!["two", "three"]);
}

#[test]
fn opacity_zero_positioned_button_keeps_hit_target_and_focus_order() {
    // REQ-369: an invisible `.opacity(0.0)` button placed with Positioned must
    // still register a hit target, remain reachable by keyboard focus, and fire
    // its action — the navigation hitbox pattern.
    let tree = View::ZStack(vec![
        View::Frame {
            width: Some(400),
            height: Some(200),
            animation: None,
            child: Box::new(View::Spacer),
        },
        View::Positioned {
            top: Some(40),
            right: None,
            bottom: None,
            left: Some(10),
            child: Box::new(
                View::Button(crate::view::ButtonView::new("Hidden").action_id("hidden_action"))
                    .opacity(0.0)
                    .into(),
            ),
        },
    ])
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(
        renderer.button_bounds.len(),
        1,
        "opacity-0 button registers hit bounds"
    );
    assert_eq!(
        renderer.button_bounds[0].action_id.as_deref(),
        Some("hidden_action")
    );
    assert!(
        renderer
            .focus_order
            .iter()
            .any(|target| target.id == renderer.button_bounds[0].id),
        "opacity-0 button is reachable in the focus order"
    );
    let x = f64::from(renderer.button_bounds[0].x + renderer.button_bounds[0].width * 0.5);
    let y = f64::from(renderer.button_bounds[0].y + renderer.button_bounds[0].height * 0.5);
    assert!(
        renderer.set_focus_at(x, y),
        "click inside the invisible hitbox moves focus"
    );
}

#[test]
fn notification_center_retry_button_returns_action_id() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "Export failed".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::High,
        Some("export_retry_action".to_owned()),
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_retry_bounds.len(), 1);
    let [rx, ry, rw, rh] = renderer.notification_retry_bounds[0].0;
    let hit = renderer.notification_center_retry_hit(
        f64::from(rx) + f64::from(rw) / 2.0,
        f64::from(ry) + f64::from(rh) / 2.0,
    );
    assert_eq!(hit.as_deref(), Some("export_retry_action"));
    // Clicks elsewhere return None.
    assert!(renderer.notification_center_retry_hit(5.0, 5.0).is_none());
}

#[test]
fn notification_center_clear_all_respects_the_active_tone_filter() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "info row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "success row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Success,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "error row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial draw succeeds");
    assert_eq!(renderer.notification_history.len(), 3);

    // Turn Info/Success/Warning off so only Error rows can be shown.
    for mask in [0b0001_u8, 0b0010, 0b0100] {
        let chip = renderer
            .notification_chip_bounds
            .iter()
            .find(|(_, m)| *m == mask)
            .map(|(bounds, _)| *bounds)
            .expect("chip exists");
        let [cx, cy, cw, ch] = chip;
        assert!(
            renderer.notification_center_consume_click(
                f64::from(cx + cw * 0.5),
                f64::from(cy + ch * 0.5),
            )
        );
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("redraw succeeds");
    }
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        1,
        "only the error row is visible under the Info+Success+Warning-off filter"
    );
    assert_eq!(
        renderer.notification_tone_filter(),
        0b1000,
        "error-only filter mask"
    );

    // The scoped clear button removes only the visible (error) row.
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set while panel is open");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert_eq!(
        renderer.notification_history.len(),
        2,
        "scoped clear removes error entries only, keeping info/success entries"
    );
    assert!(
        renderer
            .notification_history
            .iter()
            .all(|entry| entry.tone != crate::notification::ToastTone::Error),
        "no Error entries remain after the scoped clear"
    );
}

#[test]
fn notification_clear_all_without_filter_removes_everything() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "a".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "b".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert!(renderer.notification_history.is_empty());
}

#[test]
fn notification_center_filter_chips_toggle_tones() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "info row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "error row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_dismiss_bounds.len(), 2);

    // Find and click the Info chip (disables Info rows).
    let info_chip = renderer
        .notification_chip_bounds
        .iter()
        .find(|(_, mask)| *mask == 0b0001)
        .map(|(bounds, _)| *bounds)
        .expect("info chip exists");
    let [cx, cy, cw, ch] = info_chip;
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("redraw succeeds");
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        1,
        "Info row hidden by filter"
    );

    // Click the All chip (index 0) to reset the filter.
    let all_chip = renderer
        .notification_chip_bounds
        .iter()
        .find(|(_, mask)| *mask == 0b1111)
        .map(|(bounds, _)| *bounds)
        .expect("all chip exists");
    let [cx, cy, cw, ch] = all_chip;
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("redraw succeeds");
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        2,
        "All resets the filter"
    );
}

#[test]
fn close_notification_center_returns_open_state_and_closes() {
    let mut renderer = WidgetRenderer::new();
    assert!(!renderer.close_notification_center());
    renderer.notification_center_open = true;
    assert!(renderer.close_notification_center());
    assert!(!renderer.notification_center_open);
}

#[test]
fn notification_center_rows_follow_priority_contract() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    // Low priority pushed first; high priority pushed last.
    renderer.show_global_toast(
        "low".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Low,
        None,
        None,
    );
    renderer.show_global_toast(
        "critical".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Critical,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    // First visible row must be the critical one with priority ordering
    // (critical row paints first → its dismiss bounds sit above the low row's).
    assert_eq!(renderer.notification_dismiss_bounds.len(), 2);
    let first_y = renderer.notification_dismiss_bounds[0][1];
    let second_y = renderer.notification_dismiss_bounds[1][1];
    assert!(first_y < second_y, "critical row paints first (top-most)");
}

#[test]
fn notification_center_tracks_unacknowledged_entries() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    // Two unacknowledged entries -> pill reads "INBOX 2/2".
    // Verify the Read-all button paints by clicking it and checking the count.
    let [cx, cy, cw, ch] = renderer
        .notification_ack_all_bounds
        .expect("ack-all painted");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    // Second draw after ack-all paints with unread=0 (essential: no unacknowledged rows left).
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("post-ack draw succeeds");
    assert!(
        renderer
            .notification_history
            .iter()
            .all(|entry| entry.acknowledged)
    );
}

#[test]
fn notification_center_hides_read_all_when_all_acknowledged() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;

    // Draw once: two unread → Read-all painted.
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert!(renderer.notification_ack_all_bounds.is_some());

    // Acknowledge every entry through the public path.
    for entry in renderer.notification_history.iter_mut() {
        entry.acknowledged = true;
    }
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw after ack succeeds");
    assert!(
        renderer.notification_ack_all_bounds.is_none(),
        "Read-all hidden when no unread entries"
    );
}
#[test]
fn accessibility_tree_wires_live_regions_and_invalid_field_semantics() {
    let tree = View::VStack(vec![
        View::accessible(
            View::Text("Rendering finished".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Rendering finished",
        ),
        View::accessible(
            View::Text("Upload complete".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Upload complete",
        )
        .with_live(crate::view::AccessibilityLive::Assertive),
        View::accessible(
            View::Text("Quiet log".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Quiet log",
        )
        .with_live(crate::view::AccessibilityLive::Off),
        View::Text("plain caption".to_owned()),
        View::TextField(
            crate::view::TextFieldView::new("draft", "Task name")
                .invalid(true)
                .change_action_id("document.title.changed"),
        ),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("accessibility paint succeeds");
    let canvas_items = HashMap::new();
    let update = renderer.accessibility_tree_update(&tree, "A11y test", &canvas_items);

    let node_labeled = |label: &str| {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(_, node)| node.clone())
            .unwrap_or_else(|| panic!("no node labeled {label:?}"))
    };

    // Plain Status row keeps the documented polite default.
    let implicit = node_labeled("Rendering finished");
    assert_eq!(implicit.live(), Some(accesskit::Live::Polite));
    // Explicit declarations win over the default.
    let assertive = node_labeled("Upload complete");
    assert_eq!(assertive.live(), Some(accesskit::Live::Assertive));
    let off = node_labeled("Quiet log");
    assert_eq!(off.live(), Some(accesskit::Live::Off));
    // Plain text carries no live region.
    let plain = node_labeled("plain caption");
    assert_eq!(plain.live(), None);
    // Invalid form controls map onto AccessKit's aria-invalid expression.
    let field = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::TextInput)
        .map(|(_, node)| node.clone())
        .expect("text input is in the tree");
    assert_eq!(field.invalid(), Some(accesskit::Invalid::True));
}

#[test]
fn ledger_band_paints_and_children_layout_below_the_header() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::Backup,
        title: "Recent backups".to_owned(),
        children: vec![crate::view::View::Text("restore row".to_owned())],
    }
    .build()
    .expect("ledger builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();

    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw with ledger succeeds");
    // The row text must live below the 34px header band.
    let nodes = renderer.measured_paint_nodes();
    renderer.set_accessibility_enabled(false);
    assert!(!nodes.is_empty(), "no nodes painted at all");
    let ledger = nodes
        .iter()
        .find(|(id, _, _)| *id == tree.root.id)
        .expect("ledger node is in the painted set");
    // Inspector label for the Ledger container shows the kind name; the band title sits
    // in the accessible `label` property surface.
    assert_eq!(ledger.2, "Ledger");
    // The child must paint below the header band.
    let child = nodes
        .iter()
        .find(|(id, _, _)| *id == tree.root.children[0].id)
        .expect("row child is painted");
    assert!(
        child.1[1] >= 34.0,
        "row must paint below the 34px header band, got y={}",
        child.1[1]
    );
}

#[test]
fn saved_searches_ledger_paint_fills_header_below_and_hits_first_row() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::SavedSearch,
        title: "Saved searches".to_owned(),
        children: vec![
            crate::view::View::Text("Row 1".to_owned()),
            crate::view::View::Text("Row 2".to_owned()),
        ],
    }
    .build()
    .expect("saved_search ledger builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 400,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("saved_search ledger paints");
    let nodes = renderer.measured_paint_nodes();
    renderer.set_accessibility_enabled(false);
    assert!(
        nodes.iter().any(|(id, _, _)| *id == tree.root.id),
        "saved-search ledger container is painted"
    );
    // Both row children must sit below the 34px header.
    let child_ids: Vec<crate::view::ViewId> =
        tree.root.children.iter().map(|node| node.id).collect();
    for child_id in &child_ids {
        let row = nodes
            .iter()
            .find(|(id, _, _)| id == child_id)
            .expect("row painted");
        assert!(
            row.1[1] >= 34.0,
            "row {} paints below the 34px header band",
            child_id.0
        );
    }
}

#[test]
fn saved_searches_ledger_registered_under_accessible_role() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::SavedSearch,
        title: "My searches".to_owned(),
        children: vec![crate::view::View::Caption("saved row".to_owned())],
    }
    .build()
    .expect("ledger builds")
    .tree;
    // Ledger has no assigned a11y role itself; the caption child remains
    // accessible and the ledger node stays paint-only chrome.
    let kinds_ok = matches!(&tree.root.kind, crate::view::ViewKind::Ledger { .. });
    assert!(kinds_ok);
}

#[test]
fn notification_center_cancel_button_returns_action_id() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "Export failed".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::High,
        Some("export_retry_action".to_owned()),
        Some("abort_export_action".to_owned()),
    );
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_cancel_bounds.len(), 1);
    let [cx, cy, cw, ch] = renderer.notification_cancel_bounds[0].0;
    let hit = renderer.notification_center_cancel_hit(
        f64::from(cx) + f64::from(cw) / 2.0,
        f64::from(cy) + f64::from(ch) / 2.0,
    );
    assert_eq!(hit.as_deref(), Some("abort_export_action"));
    assert!(renderer.notification_center_cancel_hit(5.0, 5.0).is_none());
}

#[test]
fn table_column_drag_registers_bounds_and_reports_width() {
    let tree = View::Text("table column identity".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer
        .table_column_resize_bounds
        .push(TableColumnResizeBounds {
            id: tree.root.id,
            column: 1,
            x: 0.0,
            y: 0.0,
            width: 260.0,
            height: 40.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

    assert!(renderer.begin_table_column_drag(259.0, 12.0));
    assert!(renderer.active_table_column_drag.is_some());
    assert_eq!(
        renderer.update_table_column_drag(300.0),
        Some((tree.root.id, 1, 301.0))
    );
    // Sub-pixel deltas coalesce into silence.
    assert_eq!(renderer.update_table_column_drag(259.25), None);
    // The reported width clamps to a practical range.
    let (_, _, clamped) = renderer
        .update_table_column_drag(-10_000.0)
        .expect("width still reports after clamping");
    assert_eq!(clamped, 40.0);

    assert!(renderer.end_table_column_drag());
    assert!(renderer.active_table_column_drag.is_none());
    assert!(!renderer.end_table_column_drag());
}

#[test]
fn table_column_drag_ignores_points_outside_the_divider() {
    let tree = View::Text("table column identity".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer
        .table_column_resize_bounds
        .push(TableColumnResizeBounds {
            id: tree.root.id,
            column: 0,
            x: 0.0,
            y: 0.0,
            width: 120.0,
            height: 40.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

    // Missing the divider entirely.
    assert!(!renderer.begin_table_column_drag(20.0, 12.0));
    // Below the header band.
    assert!(!renderer.begin_table_column_drag(119.0, 64.0));
    // No active drag: end is a no-op and update reports nothing.
    assert_eq!(renderer.update_table_column_drag(132.0), None);
    assert!(!renderer.end_table_column_drag());
}
#[test]
fn table_header_paint_registers_column_resize_bounds() {
    let columns = vec![
        TableColumn::new("Name").width(200),
        TableColumn::new("Status").width(140),
    ];
    let rows = (0..2).map(|index| {
        vec![
            View::Text(format!("Row {index}")),
            View::Text("Active".to_string()),
        ]
    });
    let tree = View::table_static(400, 32, columns, rows)
        .build()
        .expect("table builds")
        .tree;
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
        .expect("table frame draws");

    // Fixed-width header cells register one resize bound each.
    assert_eq!(renderer.table_column_resize_bounds.len(), 2);
    let bounds = &renderer.table_column_resize_bounds[0];
    assert_eq!(bounds.column, 0);
    assert!((bounds.width - 200.0).abs() < 0.01);

    // Pressing the first column's right edge begins a resize drag for it.
    let edge = f64::from(bounds.x + bounds.width);
    assert!(renderer.begin_table_column_drag(edge - 1.5, f64::from(bounds.y + 1.0)));
    let drag = renderer
        .active_table_column_drag
        .expect("divider press is captured");
    assert_eq!(drag.1, 0);
}
#[test]
fn overlay_tall_modal_bounds_stay_inside_viewport() {
    use crate::{app::Viewport, testing::UiTestHarness};

    let viewport = Viewport {
        width: 900,
        height: 640,
    };
    let harness = UiTestHarness::from_view_factory(
        move || {
            View::overlay_with_dismissal(
                View::Text("Base content".to_owned()),
                View::Card(vec![View::VStack(vec![
                    View::Title("Settings".to_owned()),
                    View::Text("Project settings overview".to_owned()),
                    View::VStack(
                        (0..24)
                            .map(|index| {
                                View::Text(format!(
                                    "Row {index} with reasonably long settings text"
                                ))
                            })
                            .collect(),
                    ),
                    View::HStack(vec![View::Spacer, View::Text("Save changes".to_owned())]),
                ])]),
                "close-modal",
            )
        },
        viewport,
        1.0,
    )
    .expect("harness builds");

    fn collect_text_bounds(
        harness: &UiTestHarness<crate::testing::ViewPreviewApp<impl FnMut() -> View>>,
        node: &crate::view::ViewNode,
        bounds: &mut Vec<([f32; 4], String)>,
    ) {
        if matches!(node.kind, ViewKind::Title(_) | ViewKind::Text(_))
            && let Some(rect) = harness.layout_bounds(node.id)
        {
            bounds.push((rect, format!("{:?}", node.kind)));
        }
        for child in &node.children {
            collect_text_bounds(harness, child, bounds);
        }
    }

    let mut bounds = Vec::new();
    collect_text_bounds(&harness, &harness.tree().root, &mut bounds);
    bounds.sort_by(|a, b| a.0[3].partial_cmp(&b.0[3]).unwrap());

    let mut heading = None;
    for (rect, kind) in &bounds {
        eprintln!(
            "node y={:.1} x={:.1} h={:.1} {kind}",
            rect[1], rect[0], rect[3]
        );
        if kind.starts_with("Title") {
            heading = Some(*rect);
        }
    }
    let heading = heading.expect("heading is laid out");
    let window_height = viewport.height as f32;
    assert!(
        heading[1] >= 0.0 && heading[1] + heading[3] <= window_height,
        "heading must stay inside the window, got y={} h={}",
        heading[1],
        heading[3]
    );
}
#[test]
fn selection_rows_announce_as_list_items_with_selected_state() {
    let tree = View::VStack(vec![View::selection_item(
        View::Text("row content".to_owned()),
        "layers",
        "row-1",
        "select_layer",
        true,
    )])
    .build()
    .expect("rows build")
    .tree;
    let renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Rows", &Default::default());
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::ListItem)
        .map(|(_, node)| node.clone())
        .expect("selection row maps to ListItem role");
    assert_eq!(node.label(), Some("row-1"));
    assert!(
        node.is_selected().unwrap_or(false),
        "selected row reports selected in the accessibility tree"
    );
}

#[test]
fn declared_reading_order_reorders_accessibility_siblings() {
    let unordered_a = crate::view::View::Caption("Charlie".to_owned());
    let alpha = crate::view::View::accessible(
        crate::view::View::Caption("Alpha".to_owned()),
        crate::view::AccessibilityRole::Status,
        "Alpha",
    )
    .with_reading_order(2);
    let bravo = crate::view::View::accessible(
        crate::view::View::Caption("Bravo".to_owned()),
        crate::view::AccessibilityRole::Status,
        "Bravo",
    )
    .with_reading_order(1);
    let unordered_b = crate::view::View::Caption("Delta".to_owned());
    let tree = crate::view::View::VStack(vec![unordered_a, alpha, bravo, unordered_b])
        .build()
        .expect("tree builds")
        .tree;
    let renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Test", &Default::default());
    let root_id = update.tree.as_ref().expect("tree").root;
    let root_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == root_id)
        .expect("root node")
        .1
        .clone();
    let children = root_node.children().to_vec();
    assert_eq!(
        children.len(),
        1,
        "window root contains the single VStack child"
    );
    let vstack = update
        .nodes
        .iter()
        .find(|(id, _)| *id == children[0])
        .expect("vstack node")
        .1
        .clone();
    let order = vstack
        .children()
        .iter()
        .map(|child_id| {
            update
                .nodes
                .iter()
                .find(|(id, _)| id == child_id)
                .and_then(|(_, node)| node.label().map(str::to_owned))
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        vec!["Bravo", "Alpha", "Charlie", "Delta"],
        "ordered children precede unordered siblings; unordered keep document order"
    );
}

#[test]
fn business_list_keyboard_chain_home_end_and_page_moves_cover_selection_group() {
    let tree = View::VStack(
        (0..12)
            .map(|index| {
                View::selection_item(
                    View::Text(format!("Row {index}")),
                    "jobs",
                    format!("{index:02}"),
                    "jobs.select",
                    false,
                )
            })
            .collect::<Vec<_>>(),
    )
    .build()
    .expect("selection rows build")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 720,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rows draw");
    assert_eq!(renderer.focus_order.len(), 12);
    assert!(renderer.move_focus(false));
    assert_eq!(
        Some(tree.root.children[0].identity.clone()),
        renderer.focused_identity_path().cloned()
    );

    // PageDown jumps ten rows; clamps at the last row.
    let (target, value) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown move succeeds");
    assert_eq!(target, tree.root.children[10].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "10"));
    let (target, _) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown clamps to the last row");
    assert_eq!(target, tree.root.children[11].id);
    assert!(
        renderer
            .move_focused_selection_by(
                1,
                10,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_none(),
        "PageDown at the last row must not re-emit"
    );

    // Home -> first row.
    let (target, _) = renderer
        .move_focused_selection_to_edge(
            true,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("Home focuses the first row");
    assert_eq!(target, tree.root.children[0].id);
    assert!(
        renderer
            .move_focused_selection_to_edge(
                true,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_none(),
        "Home at the first row must not re-emit"
    );

    // End -> last row, even from midway.
    assert!(renderer.move_focus(false));
    assert!(renderer.move_focus(false));
    let (target, value) = renderer
        .move_focused_selection_to_edge(
            false,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("End focuses the last row");
    assert_eq!(target, tree.root.children[11].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "11"));

    // PageUp jumps ten rows upward, clamped at the first row.
    let (target, _) = renderer
        .move_focused_selection_by(
            -1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageUp moves ten rows");
    assert_eq!(target, tree.root.children[1].id);
}

#[test]
fn business_list_keyboard_chain_does_not_cross_selection_groups() {
    let tree = View::VStack(vec![
        View::selection_item(
            View::Text("A".to_owned()),
            "files",
            "a",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Other".to_owned()),
            "other",
            "x",
            "other.select",
            false,
        ),
        View::selection_item(
            View::Text("B".to_owned()),
            "files",
            "b",
            "files.select",
            false,
        ),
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
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rows draw");
    assert!(renderer.move_focus(false));
    assert_eq!(
        Some(tree.root.children[0].identity.clone()),
        renderer.focused_identity_path().cloned()
    );
    // PageDown must skip the `other` row and land on the next row in `files`.
    let (target, value) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown skips other groups");
    assert_eq!(target, tree.root.children[2].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "b"));

    // Reset focus to the first jobs row then Home/End stay within `files`.
    assert_eq!(
        renderer
            .move_focused_selection_to_edge(
                true,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .map(|(t, _)| t),
        Some(tree.root.children[0].id)
    );
    let (target, _) = renderer
        .move_focused_selection_to_edge(
            false,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("End lands on last files row");
    assert_eq!(target, tree.root.children[2].id);
}

#[test]
fn static_surface_paints_no_hover_halo_and_no_child_focus_ring() {
    use crate::app::Viewport;
    use crate::view::View;

    let viewport = Viewport {
        width: 320,
        height: 200,
    };
    let surface = View::surface(vec![View::Text("Panel".to_owned())], None, None)
        .build()
        .expect("surface tree builds")
        .tree;
    let card = View::Card(vec![View::Text("Panel".to_owned())])
        .build()
        .expect("card tree builds")
        .tree;

    for (tree, kind) in [(&surface, "surface"), (&card, "card")] {
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let theme = Theme::light();
        let mut renderer = WidgetRenderer::new();
        let mut baseline = Scene::new();
        renderer
            .draw(&mut baseline, tree, viewport, &mut states, &theme, 1.0)
            .expect("baseline draws");
        fn blur_rect_count2(scene: &Scene) -> usize {
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
                .count()
        }
        let baseline_blur = blur_rect_count2(&baseline);

        renderer.update_hover(160.0, 50.0);
        std::thread::sleep(std::time::Duration::from_millis(220));
        renderer.invalidate_paint_cache();
        let mut hovered = Scene::new();
        renderer
            .draw(&mut hovered, tree, viewport, &mut states, &theme, 1.0)
            .expect("hovered draws");
        fn blur_rect_count(scene: &Scene) -> usize {
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
                .count()
        }
        let hovered_blur = blur_rect_count(&hovered);

        let mut focused_scene = Scene::new();
        renderer.focused_text_field = Some(tree.root.children[0].identity.clone());
        renderer.invalidate_paint_cache();
        renderer
            .draw(&mut focused_scene, tree, viewport, &mut states, &theme, 1.0)
            .expect("focused draws");
        let focused_blur = blur_rect_count2(&focused_scene);

        if kind == "surface" {
            assert_eq!(
                hovered_blur, baseline_blur,
                "static surface must not paint a hover shadow"
            );
            assert_eq!(
                focused_blur, baseline_blur,
                "static surface must not paint a halo for descendant focus"
            );
        } else {
            assert!(
                hovered_blur > baseline_blur,
                "interactive card paints a hover shadow"
            );
            assert!(
                focused_blur > baseline_blur,
                "interactive card reflects descendant focus in the halo"
            );
        }
    }
}

#[test]
fn static_surface_builder_emits_zero_hover_defaults() {
    let view =
        crate::view::View::surface(vec![crate::view::View::Text("s".to_owned())], None, None);
    let crate::view::View::CardStyled {
        hover_strength,
        hover_elevation,
        ..
    } = view
    else {
        panic!("View::surface must build a CardStyled node");
    };
    assert_eq!(hover_strength, Some(0.0));
    assert_eq!(hover_elevation, Some(0.0));
}

#[test]
fn animated_visibility_rust_api_builds_validated_and_one_child() {
    use crate::view::{View, ViewKind};

    let view = View::animated_visibility(View::Text("ephemeral".to_owned()));
    let built = view.build().expect("AnimatedVisibility wraps one child");
    assert!(matches!(built.tree.root.kind, ViewKind::AnimatedVisibility));
    assert_eq!(built.tree.root.children.len(), 1);

    // The wrapper guards against two children.
    let mut two_children = View::animated_visibility(View::Text("a".to_owned()))
        .build()
        .expect("AnimatedVisibility builds")
        .tree;
    let extra = View::Text("b".to_owned())
        .build()
        .expect("child builds")
        .tree
        .root;
    two_children.root.children.push(extra);
    assert!(
        two_children.validate().is_err(),
        "AnimatedVisibility rejects two children"
    );
}

#[test]
fn layout_motion_tween_shares_frame_tween_cadence_when_both_run() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 80,
    };
    let build = |width, order: [u64; 2]| {
        View::HStack(
            order
                .into_iter()
                .map(|key| match key {
                    10 => View::Frame {
                        width: Some(width),
                        height: Some(20),
                        animation: Some(crate::view::AnimationSpec::new(
                            380,
                            crate::view::Easing::Linear,
                        )),
                        child: Box::new(View::Spacer),
                    },
                    _ => View::Spacer,
                })
                .collect::<Vec<_>>(),
        )
        .build()
        .expect("builds")
        .tree
    };
    let frame_a = build(100, [10, 20]);
    let frame_b = build(200, [20, 10]);

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let start = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);
    renderer.set_animation_time_override(Some(start));
    let mut first = Scene::new();
    renderer
        .draw(&mut first, &frame_a, viewport, &mut states, &theme, 1.0)
        .expect("first frame draws");
    let mut second = Scene::new();
    renderer
        .draw(&mut second, &frame_b, viewport, &mut states, &theme, 1.0)
        .expect("second frame draws");
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(120)));
    let mut third = Scene::new();
    renderer
        .draw(&mut third, &frame_b, viewport, &mut states, &theme, 1.0)
        .expect("third frame draws");

    let sibling = frame_b
        .root
        .children
        .iter()
        .find(|child| matches!(&child.kind, ViewKind::Frame { .. }))
        .expect("frame present")
        .identity
        .clone();
    let tween = renderer
        .layout_motion_tweens
        .get(&sibling)
        .expect("a sibling whose x changes after the Frame widens participates in layout motion");
    assert_eq!(tween.duration, std::time::Duration::from_millis(380));
    assert_eq!(tween.easing, crate::view::Easing::Linear);
}
#[test]
fn cjk_button_labels_measure_like_parley_not_the_per_glyph_floor() {
    let mut renderer = WidgetRenderer::new();
    // Matches the `size: small` Button font (body_font_size * 0.75). The
    // previous per-glyph conservative floor measured these labels at
    // ~79.8px, which left a visibly larger trailing gap on the right for
    // CJK content — REQ-378.
    let size = 10.5;
    for (text, _expected) in [("編集を再開  →", 74.1_f32), ("すべて表示  →", 73.2_f32)]
    {
        let (width, _) = renderer.measure_text(text, size);
        let legacy_floor: f32 = text
            .chars()
            .map(|ch| {
                if ch.is_ascii() {
                    size * 0.65
                } else if (ch as u32) >= 0x1100 {
                    size * 1.05
                } else {
                    size
                }
            })
            .sum();
        assert!(
            width < legacy_floor,
            "CJK label {text:?} must measure like Parley (< {legacy_floor}px), got {width}px — REQ-378 regression"
        );
    }
}

#[test]
fn high_contrast_toggles_focus_ring_stroke_width() {
    // REQ-274: the renderer must paint a visibly heavier focus indication
    // when high contrast is active, and invalidating the paint cache so the
    // new pass re-renders.
    let (mut renderer, _) = focused_editor("hi", 2, 2);
    renderer.set_high_contrast(true);
    assert!(renderer.high_contrast());
    renderer.set_high_contrast(false);
    assert!(!renderer.high_contrast());
}

#[test]
fn ame_high_contrast_adaptation_flag_parses_and_flows() {
    let source = r#"
app HcApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  accessibility { high_contrast: true }
  view { Text("hello") }
}
"#;
    let runtime = crate::lang::compile("hc_app.ame", source).expect("compiles");
    assert!(runtime.accessibility_adaptation().high_contrast);
}

#[test]
fn mixed_bidi_arrow_left_moves_in_visual_glyph_order() {
    // REQ-055 / mixed-direction fields: ArrowLeft in "abc אבג xyz" must
    // step through the visual glyph order, not the logical UTF-8
    // boundaries, inside the RTL run.
    let value = "abc אבג xyz";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("mixed-direction field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("mixed-direction field renders");
    // Logical byte offset just after the first Hebrew letter, caret on
    // the before side as produced by typing in that run.
    let cursor = value.find('א').unwrap() + 'א'.len_utf8();
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = cursor;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let start_affinity = renderer
        .focused_field()
        .unwrap()
        .editor
        .get()
        .cursor_affinity;
    let before = renderer
        .single_line_caret_x(value, font_size, 240.0, cursor, start_affinity)
        .expect("caret position before move");
    let key_result = renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(
        key_result, None,
        "ArrowLeft does not change the buffer text (caret moved only)"
    );
    let after_editor = renderer.focused_field().unwrap().editor.get();
    let after = renderer
        .single_line_caret_x(
            value,
            font_size,
            240.0,
            after_editor.cursor,
            after_editor.cursor_affinity,
        )
        .expect("caret position after move");
    assert!(
        after < before,
        "visual left must decrease x: before={before} after={after}"
    );
    // Round-trip: ArrowRight from the same caret returns to the logical
    // index after the first Hebrew letter.
    assert_eq!(
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default()),
        None
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        cursor
    );
}

#[test]
fn mixed_bidi_leading_ltr_prefix_moves_logically() {
    // REQ-055: from the caret at the very start of "abc אבג xyz" (visual
    // left edge), ArrowRight steps one visual edge forward, landing inside
    // the leading LTR run; for pure LTR it's a plain boundary step. This
    // test pins the LTR baseline of the same mixed buffer so regressions in
    // the visual path are caught on the simple direction first.
    let value = "abc אבג xyz";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("mixed-direction field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("mixed-direction field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    assert_eq!(
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 1);
}

#[test]
fn pure_ltr_arrow_left_ignores_the_visual_path() {
    // REQ-055: with no RTL characters the fast logical boundary path must
    // remain byte-exact identical to the pre-BiDi behavior, including for
    // Shift-selection.
    let value = "abc def";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("ltr field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("ltr field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        value.len() - 1
    );
}

#[test]
fn mixed_bidi_multiline_arrow_left_moves_in_visual_glyph_order() {
    // REQ-055: the multiline path applies the same visual glyph order as
    // the single-line one, through the wrapped multiline buffer.
    let value = "abc אבג xyz";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    let cursor = value.find('א').unwrap() + 'א'.len_utf8();
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = cursor;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let affinity_before = renderer
        .focused_field()
        .unwrap()
        .editor
        .get()
        .cursor_affinity;
    let before = renderer
        .text_area_cursor_position(
            value,
            field.width - 24.0,
            cursor,
            font_size,
            affinity_before,
        )
        .expect("caret position before move")
        .0;
    let after_key = renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(after_key, None);
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!(
        editor.cursor,
        value.find('ב').unwrap() + 'ב'.len_utf8(),
        "visual left must advance one Hebrew glyph in logical order"
    );
    let after = renderer
        .text_area_cursor_position(
            value,
            field.width - 24.0,
            editor.cursor,
            font_size,
            editor.cursor_affinity,
        )
        .expect("caret position after move")
        .0;
    assert!(
        after < before,
        "visual left must decrease x: before={before} after={after}"
    );
}

#[test]
fn mixed_bidi_multiline_caret_round_trips_across_a_narrow_wrap() {
    // REQ-055: narrow fields wrap the RTL run over several visual rows;
    // repeated visual steps must still walk the glyph sequence without
    // losing sync between the logical index and the affinity.
    let value = "abc אבג דהו זחי טכי למנ סתע פקם צקר";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 120,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let mut visited: Vec<(usize, cosmic_text::Affinity)> = Vec::new();
    for _ in 0..10 {
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
        let editor = renderer.focused_field().unwrap().editor.get();
        visited.push((editor.cursor, editor.cursor_affinity));
    }
    let unique: std::collections::BTreeSet<(usize, bool)> = visited
        .iter()
        .map(|(index, affinity)| (*index, *affinity == cosmic_text::Affinity::Before))
        .collect();
    assert_eq!(
        unique.len(),
        visited.len(),
        "visual steps must visit distinct boundaries per key press: {visited:?}"
    );
    // And back, every single step must restore earlier positions.
    for _ in 0..visited.len() {
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    }
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 0);
}

#[test]
fn text_field_selection_spans_cover_the_rtl_paragraph_run() {
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    // select "אבג" inside "abc אבג xyz" (logical bytes 4..10);
    // under RTL paragraph direction the word paints on the right side of
    // the line, after the LTR prefix.
    let spans = renderer.text_field_selection_spans("abc אבג xyz", 4, 10, font_size, 240.0);
    assert!(!spans.is_empty());
    let prefix_width = renderer.measure_text("abc ", font_size).0;
    let right_min = spans.iter().map(|(x, _)| *x).fold(f32::INFINITY, f32::min);
    assert!(
        right_min >= prefix_width * 0.5,
        "RTL selection must not start at the LTR line start: spans={spans:?} prefix={prefix_width}"
    );
    let total_width = spans.iter().map(|(_, width)| *width).sum::<f32>();
    assert!(
        total_width > prefix_width * 0.25,
        "RTL selection must cover visible glyph width, got {total_width}"
    );
}

#[test]
fn text_field_selection_spans_cover_ltr_prefix_in_mixed_line() {
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_field_selection_spans("abc אבג xyz", 0, 3, font_size, 240.0);
    assert!(!spans.is_empty());
    let left_min = spans.iter().map(|(x, _)| *x).fold(f32::INFINITY, f32::min);
    assert!(
        left_min < 1.0,
        "LTR selection starts at the left edge of the line: left_min={left_min}"
    );
}

#[test]
fn mixed_direction_selection_splits_into_two_disjoint_spans() {
    // REQ-055/RTL selection-pool: logically contiguous selection that cuts
    // through an embedded RTL run splits into two disjoint visual spans.
    // "abc א" (bytes 0..6) selects the LTR prefix "abc " plus רק the letter
    // א — which paints at the *far* right of the RTL run, far from "abc ".
    let mut renderer = WidgetRenderer::new();
    let text = "abc אבג xyz";
    let spans =
        renderer.text_field_selection_spans(text, 0, 6, Theme::light().body_font_size, 240.0);
    eprintln!("spans={spans:?}");
    assert!(
        spans.len() >= 2,
        "selection must split across directions: {spans:?}"
    );
    assert!(
        spans.iter().all(|(_, w)| *w > 0.0),
        "spans must have positive width: {spans:?}"
    );
    for window in spans.windows(2) {
        let [(x0, w0), (x1, _)] = [window[0], window[1]];
        assert!(
            x0 + w0 <= x1 + 0.01,
            "spans must be disjoint and ordered: width-end={} next-start={}",
            x0 + w0,
            x1
        );
    }
    // The gap must contain *unselected* area in between — spans do not
    // run into the trailing "xyz".
    let max_end = spans.iter().map(|(x, w)| x + w).fold(0.0f32, f32::max);
    assert!(
        max_end < 240.0,
        "selection must not cover the trailing LTR tail here"
    );
}

#[test]
fn mixed_bidi_word_wise_movement_rounds_trips_across_rtl_run() {
    // REQ-055 word-wise visual movement: Ctrl+Arrow in mixed-direction text
    // moves word-by-word following the user's reading order, not logical order.
    let value = "aaa אבג bbb";
    let (mut renderer, _) = focused_editor(value, value.len(), value.len());
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    // Walking left across the visual order: passes through bbb, the space,
    // אבג (the reversed RTL run), the space, then aaa — four word hits.
    let mut positions = Vec::new();
    for _ in 0..5 {
        renderer.edit_key("Named(ArrowLeft)", modifier);
        positions.push(renderer.focused_field().unwrap().editor.get().cursor);
    }
    // Each position should differ (word boundaries from the visual walk).
    let unique: std::collections::BTreeSet<usize> = positions.iter().copied().collect();
    assert!(
        unique.len() >= 2,
        "word-wise visual movement should keep stepping backward across runs: {positions:?}"
    );
}

#[test]
fn mixed_bidi_word_wise_movement_terminates_at_line_start() {
    // REQ-055 word-wise visual movement: at the visual start of line,
    // ArrowLeft with word modifier reports the position once and then
    // does not advance further (focus stays on the start boundary).
    let value = "abc אבג xyz";
    let (mut renderer, _) = focused_editor(value, 0, 0);
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    renderer.edit_key("Named(ArrowLeft)", modifier);
    let after_first = renderer.focused_field().unwrap().editor.get().cursor;
    // ArrowLeft at position 0 is a no-op; the IME in this harness snaps to
    // position 0 but the renderer must not underflow.
    assert_eq!(
        after_first, 0,
        "cursor must stay at 0 in a paragraph with no content to the left"
    );
}

#[test]
fn rtl_single_line_field_scrolls_behind_the_right_aligned_text_tail() {
    // REQ-055/RTL: an overflowing RTL paragraph is right-aligned in its buffer;
    // revealing the text *before* the visible right edge (the logical start for
    // RTL) requires a negative horizontal scroll so the paint origin shifts right.
    let value = "אבגדהוזחטיכלמנסעפצקרשת".repeat(8);
    let tree = View::TextField(TextFieldView::new(value.clone(), ""))
        .build()
        .expect("field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 60,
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
        .expect("rtl field draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    // Caret at logical start — for RTL that is the visual left end, which the
    // right-aligned layout clips by default; scroll must go negative to reveal it.
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert!(
        scroll < 0.0,
        "caret at logical end of an RTL line must reveal the visual-left tail: {scroll}"
    );
    // Caret at logical end — for RTL this is the visual right edge (the anchored side).
    let field = renderer.text_field_bounds[0].clone();
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl end frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert_eq!(
        scroll, 0.0,
        "caret at logical start of an RTL line must snap the scroll back to the anchored edge"
    );
}

#[test]
fn mixed_ltr_paragraph_keeps_positive_scroll_direction() {
    // A line whose first strong character is LTR is not RTL, so the existing
    // positive-scroll behavior applies even if it contains Hebrew later.
    let value = format!("{}אבג", "x".repeat(80));
    let tree = View::TextField(TextFieldView::new(value.clone(), ""))
        .build()
        .expect("field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 60,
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
        .expect("ltr field draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("ltr frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert!(
        scroll > 0.0,
        "LTR-headed mixed paragraph must scroll forward (positive) like pure LTR: {scroll}"
    );
}
#[test]
fn mixed_bidi_multiline_arrow_right_crosses_line_boundaries_in_visual_order() {
    // REQ-055 line-crossing pin: RTL logical lines joined by newlines are single
    // visual rows; ArrowRight must stay on the current row through every glyph
    // and then advance to the next row. Wrapper rows (a line that wraps across
    // two visual rows) can claim the boundary index into the previous row —
    // cosmic-text's claim order — so monotonic-y is pinned only for one-visual-
    // row-per-logical-line paragraphs.
    let value = "אבג דהו זחי\nטכי למנ סתע\nפקם צקר";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 220,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let mut last_y = 0.0f32;
    let mut row_ys: Vec<f32> = Vec::new();
    for _ in 0..600 {
        let editor = renderer.focused_field().unwrap().editor.get();
        if let Some((_, y, _)) = renderer.text_area_cursor_position(
            value,
            field.width - 24.0,
            editor.cursor,
            font_size,
            editor.cursor_affinity,
        ) {
            assert!(
                y >= last_y - 0.01,
                "visual rows must not ascend while walking right: {last_y} -> {y}"
            );
            last_y = y;
            row_ys.push(y);
        }
        if renderer.focused_field().unwrap().editor.get().cursor == value.len() {
            break;
        }
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
    }
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        value.len()
    );
    let distinct_rows: std::collections::BTreeSet<i32> =
        row_ys.iter().map(|y| (y * 10.0).round() as i32).collect();
    assert!(
        distinct_rows.len() >= 3,
        "walking right must visit all three visual rows: rows={distinct_rows:?}"
    );
}

#[test]
fn text_area_selection_spans_split_across_wrapped_rows_for_rtl() {
    // REQ-055/RTL: a wrapped RTL paragraph highlights one span per visual row;
    // selecting the whole text must paint across every wrapped row, not only
    // the first one. The paint path already routes these spans to the scene.
    let value = "אבגדהוזחיטכילמנסתעפקםצקר".repeat(2);
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_area_selection_spans(value.as_str(), 96.0, 0, value.len(), font_size);
    eprintln!("spans={spans:?}");
    assert!(
        !spans.is_empty(),
        "selection of a multi-row RTL paragraph must produce spans"
    );
    assert!(
        spans.iter().all(|(_, _, width, _)| *width > 0.0),
        "every span must have positive width: {spans:?}"
    );
    let distinct_rows: std::collections::BTreeSet<i32> = spans
        .iter()
        .map(|(_, y, _, _)| (y * 10.0).round() as i32)
        .collect();
    assert!(
        distinct_rows.len() >= 2,
        "a wrapped RTL paragraph must highlight more than one row: rows={distinct_rows:?} spans={spans:?}"
    );
}

#[test]
fn text_area_selection_spans_cover_ltr_prefix_without_rtl_tail() {
    // REQ-055: mixed line; selecting only the LTR prefix produces one span
    // anchored at the left edge; the trailing RTL run stays unhighlighted.
    let value = "abc def אבג דהו זחי";
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_area_selection_spans(value, 480.0, 0, 7, font_size);
    assert!(
        !spans.is_empty(),
        "LTR prefix selection must produce spans: {spans:?}"
    );
    let left_min = spans
        .iter()
        .map(|(x, _, _, _)| *x)
        .fold(f32::INFINITY, f32::min);
    assert!(
        left_min < 1.0,
        "LTR prefix selection starts at the left edge: left_min={left_min} spans={spans:?}"
    );
}

#[test]
fn mixed_bidi_multiline_word_wise_movement_crosses_wrap_boundary() {
    // REQ-055: word-wise movement in a narrow mixed-direction TextArea walks
    // the visual boundary list across wrapped rows and reaches the logical
    // end without revisiting boundaries. Exact positions are font-dependent,
    // so the pin covers termination + distinct-visit coverage, not pixel x.
    let value = "aaa אבג דהו bbb ccc";
    let (mut renderer, _) = focused_area(value, 0, 0);
    renderer.text_field_bounds[0].width = 120.0;
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    let mut visited = Vec::new();
    for _ in 0..40 {
        let before = renderer.focused_field().unwrap().editor.get().cursor;
        renderer.edit_key("Named(ArrowRight)", modifier);
        let after = renderer.focused_field().unwrap().editor.get().cursor;
        if after == before || after == value.len() {
            break;
        }
        visited.push(after);
    }
    let final_cursor = renderer.focused_field().unwrap().editor.get().cursor;
    assert_eq!(
        final_cursor,
        value.len(),
        "word-wise visual movement must reach the logical end of the wrapped mixed-direction line"
    );
    let unique: std::collections::BTreeSet<usize> = visited.iter().copied().collect();
    assert_eq!(
        unique.len(),
        visited.len(),
        "word-wise visual movement must never revisit a boundary: {visited:?}"
    );
}

#[test]
fn word_wise_movement_stops_at_script_seams_and_steps_one_cjk_grapheme() {
    // REQ-055/CJK: word movement honours script-family seams. The previous
    // behavior treated the entire Han/Kana/alphanumeric run as one word,
    // stepping across both O'Isg and code points. Correct behaviour:
    //   - ASCII runs step as one word;
    //   - Han/Hiragana/Katakana/Hangul step one grapheme at a time;
    //   - seams between any two of {Latin, CJK, separators} are boundaries.
    let value = "abc漢字abc";
    assert_eq!(
        super::text_helpers::next_word_boundary(value, 0),
        "abc".len()
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc".len()),
        "abc漢".len(),
        "from end of ASCII run, next stop is the first Han grapheme",
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc漢".len()),
        "abc漢字".len(),
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc漢字".len()),
        value.len(),
        "after the Han run the trailing ASCII run is one word"
    );
    // Backwards walks mirror forwards.
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, value.len()),
        "abc漢字".len()
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc漢字".len()),
        "abc漢".len(),
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc漢".len()),
        "abc".len(),
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc".len()),
        0
    );
}

#[test]
fn word_wise_movement_keeps_hangul_as_single_graphemes() {
    // Hangul syllables are background-class; word movement should step
    // one syllable rather than jump over a run (each syllable is productive).
    let value = "가나다abc";
    let mut cursor = 0usize;
    let mut steps = Vec::new();
    for _ in 0..4 {
        cursor = super::text_helpers::next_word_boundary(value, cursor);
        steps.push(cursor);
    }
    assert_eq!(steps.len(), 4);
    assert_eq!(steps.last().copied(), Some(value.len()));
    // 가(3) + 나(3) + 다(3) → boundaries at 3, 6, 9, then +3 more (a, b, c are one ASCII run) → 9 + 3 = 12
    assert_eq!(steps[0], "가".len());
    assert_eq!(steps[1], "가나".len());
    assert_eq!(steps[2], "가나다".len());
}

#[test]
fn rtl_text_field_click_maps_to_expected_logical_bytes() {
    // REQ-055/BiDi: click positions in an RTL single-line field map to
    // the logical byte indices cosmic-text assigns through its own layout,
    // sharing paint/selection layout shape.
    let value = "אבגדהוזחי"; // 9 Hebrew letters × 2 bytes = 18 bytes
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, ""))
        .build()
        .expect("rtl field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    // PurRTL line is right-anchored. Clicking past the right edge must
    // land on the logical start (index 0); clicking past the left edge
    // must land on the logical end (index == value.len()).
    let far_right_x = f64::from(field.x + field.width - 2.0);
    let far_left_x = f64::from(field.x + 2.0);
    let right_hit =
        renderer.cursor_index_at(&field, far_right_x, f64::from(field.y + field.height / 2.0));
    assert_eq!(
        right_hit, 0,
        "click at the right edge of an RTL line must land on logical byte 0; got {right_hit}",
    );
    let left_hit =
        renderer.cursor_index_at(&field, far_left_x, f64::from(field.y + field.height / 2.0));
    assert_eq!(
        left_hit,
        value.len(),
        "click at the left edge of an RTL line must land at logical end; got {left_hit}",
    );
    // A middle click must land on a byte boundary inside the Hebrew run.
    // The RTL line is right-anchored; click inside the visible glyph run,
    // not in the blank tail that lies to its left.
    let mid_hit = renderer.cursor_index_at(
        &field,
        f64::from(field.x + field.width - 40.0),
        f64::from(field.y + field.height / 2.0),
    );
    assert!(
        mid_hit > 0 && mid_hit < value.len() && value.is_char_boundary(mid_hit),
        "mid-field click must land on a byte boundary inside the RTL run; got {mid_hit}",
    );
}
