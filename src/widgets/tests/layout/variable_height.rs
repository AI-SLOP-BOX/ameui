use super::*;

#[test]
fn variable_height_virtual_list_uses_exact_row_offsets_and_scroll_extent() {
    let tree = View::virtual_list_windowed(
        50,
        24,
        0,
        4,
        0,
        "variable_rows",
        (0..4).map(|index| {
            (
                crate::view::StableKey::from(index as u64),
                View::Text(format!("Row {index}")),
            )
        }),
    )
    .with_virtual_row_heights(vec![15, 35, 10, 40])
    .build()
    .expect("variable-height virtual list builds")
    .tree;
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
        .expect("variable-height list draws");
    let first = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[0].id])
        .unwrap();
    let second = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[1].id])
        .unwrap();
    assert!((first.size.height - 15.0).abs() < 0.1);
    assert!((second.location.y - first.location.y - 15.0).abs() < 0.1);
    assert!((second.size.height - 35.0).abs() < 0.1);
    assert_eq!(renderer.scroll_bounds[0].max_offset, 50.0);

    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 50.0,
        velocity: 0.0,
        ..ScrollMotion::default()
    });
    assert_eq!(
        renderer
            .requested_virtual_list_ranges(&mut states)
            .unwrap()
            .get("variable_rows"),
        Some(&(2..4))
    );
}

#[test]
fn virtual_row_height_revision_reuses_metrics_until_revision_changes() {
    let build = |heights: Vec<u32>, revision| {
        View::virtual_list_static(
            50,
            24,
            0,
            (0..heights.len()).map(|index| View::Text(format!("Row {index}"))),
        )
        .with_virtual_row_heights(heights)
        .with_virtual_row_heights_revision(revision)
        .build()
        .expect("revisioned virtual list builds")
        .tree
    };
    let first = build(vec![15, 35, 10, 40], 1);
    let unchanged = build(vec![15, 35, 10, 40], 1);
    let changed = build(vec![25, 35, 10, 40], 2);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 320,
        height: 180,
    };

    for tree in [&first, &unchanged] {
        renderer
            .draw(
                &mut Scene::new(),
                tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("unchanged row heights draw");
        assert_eq!(
            renderer.active_virtual_list_metrics[&tree.root.identity].total_height(),
            100
        );
    }
    renderer
        .draw(
            &mut Scene::new(),
            &changed,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("changed row heights draw after revision update");
    assert_eq!(
        renderer.active_virtual_list_metrics[&changed.root.identity].total_height(),
        110
    );
}

#[test]
fn variable_height_virtual_list_preserves_viewport_anchor_after_rows_above_change() {
    fn list(heights: Vec<u32>) -> View {
        View::virtual_list_windowed(
            40,
            20,
            0,
            6,
            0,
            "anchored_rows",
            (0..6).map(|index| {
                (
                    crate::view::StableKey::from(index as u64),
                    View::Text(format!("Row {index}")),
                )
            }),
        )
        .with_virtual_row_heights(heights)
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 240,
        height: 120,
    };
    let initial = list(vec![20, 20, 20, 20, 20, 20])
        .build()
        .expect("initial list builds")
        .tree;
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

    let updated = list(vec![30, 30, 20, 20, 20, 20])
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
        "the first visible row should remain at the same viewport position"
    );
}

#[test]
fn variable_height_virtual_list_keeps_keyed_anchor_after_rows_are_inserted_above_it() {
    fn list(rows: Vec<(u64, u32)>) -> View {
        let heights: Vec<u32> = rows.iter().map(|(_, height)| *height).collect();
        View::virtual_list_windowed(
            40,
            20,
            0,
            rows.len(),
            0,
            "inserted_anchor_rows",
            rows.into_iter().map(|(key, _)| {
                (
                    crate::view::StableKey::from(key),
                    View::Text(format!("Row {key}")),
                )
            }),
        )
        .with_virtual_row_heights(heights)
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 240,
        height: 120,
    };
    let initial = list((0..6).map(|key| (key, 20)).collect())
        .build()
        .expect("initial list builds")
        .tree;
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

    let updated = list(
        std::iter::once((99, 20))
            .chain((0..6).map(|key| (key, 20)))
            .collect(),
    )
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
        "the same keyed row should remain at the same viewport position after a leading insertion"
    );
}

#[test]
fn variable_height_virtual_list_scroll_to_uses_the_selected_rows_prefix_offset() {
    let tree = View::virtual_list_windowed_to(
        crate::view::VirtualListWindowSpec {
            height: 50,
            row_height: 24,
            overscan: 0,
            total_count: 4,
            start_index: 0,
            source_id: "variable_scroll_to".to_owned(),
            scroll_to: Some(2),
        },
        (0..4).map(|index| {
            (
                crate::view::StableKey::from(index as u64),
                View::Text(format!("Row {index}")),
            )
        }),
    )
    .with_virtual_row_heights(vec![15, 35, 10, 40])
    .build()
    .expect("variable-height list builds")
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
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("variable-height list draws");
    assert_eq!(
        renderer
            .requested_virtual_list_ranges(&mut states)
            .unwrap()
            .get("variable_scroll_to"),
        Some(&(2..4))
    );
}
