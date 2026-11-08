use super::*;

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
fn fixed_height_virtual_list_keeps_keyed_anchor_after_rows_are_inserted_above_it() {
    fn list(keys: impl IntoIterator<Item = u64>) -> View {
        let keys = keys.into_iter().collect::<Vec<_>>();
        let total_count = keys.len();
        let children = keys.into_iter().map(|key| {
            (
                crate::view::StableKey::from(key),
                View::Text(format!("Row {key}")),
            )
        });
        View::virtual_list_windowed(40, 20, 0, total_count, 0, "fixed_anchor_rows", children)
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 240,
        height: 120,
    };
    let initial = list(0..6).build().expect("initial list builds").tree;
    renderer
        .draw(
            &mut Scene::new(),
            &initial,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial list draws");
    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 45.0,
        ..ScrollMotion::default()
    });
    renderer
        .requested_virtual_list_ranges(&mut states)
        .expect("initial visible range is available");

    let updated = list(std::iter::once(99).chain(0..6))
        .build()
        .expect("updated list builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &updated,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("updated list draws");

    assert_eq!(
        renderer.scroll_bounds[0].motion.get().offset,
        65.0,
        "fixed-height lists should preserve the same keyed visible row after insertion"
    );

    let reordered = list([99, 0, 2, 1, 3, 4, 5])
        .build()
        .expect("reordered list builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &reordered,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reordered list draws");
    assert_eq!(
        renderer.scroll_bounds[0].motion.get().offset,
        45.0,
        "the viewport should follow the same keyed row when rows reorder"
    );

    let removed = list([99, 0, 1, 3, 4, 5])
        .build()
        .expect("list without the anchor builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &removed,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("list without the anchor draws");
    assert_eq!(
        renderer.scroll_bounds[0].motion.get().offset,
        45.0,
        "when the visible key is deleted, its old index should be clamped into the new list"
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
fn virtual_list_scroll_to_reveals_a_requested_row() {
    let build_tree = |start: usize, end: usize| {
        View::virtual_list_windowed_to(
            crate::view::VirtualListWindowSpec {
                height: 100,
                row_height: 20,
                overscan: 1,
                total_count: 100,
                start_index: start,
                source_id: "rows".to_owned(),
                scroll_to: Some(50),
            },
            (start..end).map(|index| {
                (
                    crate::view::StableKey::from(index as u64),
                    View::Text(format!("Row {index}")),
                )
            }),
        )
        .build()
        .expect("windowed list builds")
        .tree
    };
    let mut tree = build_tree(0, 6);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 320,
        height: 180,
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
        .expect("initial list frame draws");
    assert_eq!(
        renderer
            .requested_virtual_list_ranges(&mut states)
            .unwrap()
            .get("rows"),
        Some(&(49..56))
    );

    tree = build_tree(49, 56);
    let row_50_id = tree.root.children[1].id;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("target row frame draws");
    assert!(renderer.layout_nodes.contains_key(&row_50_id));
}

#[test]
fn scroll_controller_ensures_an_unmounted_virtual_row_is_visible() {
    let tree = View::virtual_list_windowed_to(
        crate::view::VirtualListWindowSpec {
            height: 100,
            row_height: 20,
            overscan: 1,
            total_count: 100,
            start_index: 0,
            source_id: "rows".to_owned(),
            scroll_to: None,
        },
        (0..6).map(|index| {
            (
                crate::view::StableKey::from(index as u64),
                View::Text(format!("Row {index}")),
            )
        }),
    )
    .build()
    .expect("windowed list builds")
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
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial list window draws");
    assert_eq!(renderer.scroll_bounds[0].motion.get().offset, 0.0);
    let viewport_height = renderer.scroll_bounds[0].height;

    assert!(renderer.request_ensure_index_visible("rows", 50, 0));
    let motion = renderer.scroll_bounds[0].motion.clone();
    let expected_offset = 51.0 * 20.0 - viewport_height;
    assert_eq!(motion.get().offset, expected_offset);
    assert!(renderer.request_ensure_index_visible("rows", 50, 0));
    assert_eq!(
        motion.get().offset,
        expected_offset,
        "visible row stays in place"
    );
    assert!(!renderer.request_ensure_index_visible("rows", 100, 0));
}

