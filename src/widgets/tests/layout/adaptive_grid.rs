use super::*;

#[test]
fn adaptive_virtual_grid_sizes_columns_and_requests_whole_visible_rows() {
    let rows = (0..20).map(|index| {
        (
            crate::view::StableKey::from(index as u64),
            View::Card(vec![View::Text(format!("Card {index}"))]),
        )
    });
    let tree = View::virtual_grid_windowed(
        crate::view::VirtualGridWindowSpec {
            list: crate::view::VirtualListWindowSpec {
                height: 200,
                row_height: 50,
                overscan: 1,
                total_count: 1000,
                start_index: 0,
                source_id: "cards".to_owned(),
                scroll_to: None,
            },
            grid: crate::view::AdaptiveGridSpec {
                min_item_width: 80,
                max_item_width: Some(120),
                max_columns: 8,
                spacing: 16,
            },
        },
        rows,
    )
    .build()
    .expect("windowed grid builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 900,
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
        .expect("adaptive virtual grid draws");

    let first_item = tree.root.children[0].id;
    let first_layout = renderer.layout_nodes[&first_item];
    let first_bounds = renderer
        .layout_tree
        .layout(first_layout)
        .expect("first card has measured bounds");
    assert!(
        (first_bounds.size.width - 92.0).abs() < 2.0,
        "expected an eight-column 900px grid item, got {}px",
        first_bounds.size.width
    );
    assert!(renderer.layout_nodes.len() < 30);

    let wide_viewport = crate::app::Viewport {
        width: 2000,
        height: 360,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            wide_viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("resized adaptive virtual grid draws");
    let wide_bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&first_item])
        .expect("resized card has measured bounds");
    assert!(
        (wide_bounds.size.width - 120.0).abs() < 1.0,
        "bounded wide card should stop at 120px, got {}px",
        wide_bounds.size.width
    );

    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 5000.0,
        velocity: 0.0,
        ..ScrollMotion::default()
    });
    assert_eq!(
        renderer
            .requested_virtual_list_ranges(&mut states)
            .unwrap()
            .get("cards"),
        Some(&(592..640))
    );
}

#[test]
fn horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height() {
    let mut runtime = crate::lang::compile(
        "workspace_catalog.ame",
        include_str!("../../../../examples/workspace_catalog.ame"),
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
