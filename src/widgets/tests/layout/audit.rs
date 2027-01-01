use super::*;

fn draw_tree(renderer: &mut WidgetRenderer, tree: &crate::view::ViewTree, width: u32, height: u32) {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            tree,
            crate::app::Viewport { width, height },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tree draws");
}

#[test]
fn virtual_grid_rows_use_the_declared_row_height() {
    let items: Vec<(StableKey, View)> = (0..10)
        .map(|i| (StableKey::from(i as u64), View::Text(format!("Item {i}"))))
        .collect();
    let vlist = View::VirtualList {
        height: 300,
        row_height: 40,
        overscan: 0,
        total_count: 10,
        start_index: 0,
        source_id: None,
        grid: Some(crate::view::AdaptiveGridSpec {
            min_item_width: 160,
            max_item_width: None,
            max_columns: 8,
            spacing: 12,
        }),
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let item5_id = vlist.tree.root.children[5].id;
    let mut renderer = WidgetRenderer::new();
    draw_tree(&mut renderer, &vlist.tree, 1000, 400);
    let item5 = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&item5_id])
        .expect("item layout");
    assert!(
        (item5.location.y - 52.0).abs() < 1.0,
        "the second grid row must start at row_height + spacing (52), got {}",
        item5.location.y
    );
}

#[test]
fn virtual_grid_re_resolution_keeps_items_in_the_computed_layout() {
    let items: Vec<(StableKey, View)> = (0..100)
        .map(|i| (StableKey::from(i as u64), View::Text(format!("Item {i}"))))
        .collect();
    let vlist = View::VirtualList {
        height: 300,
        row_height: 40,
        overscan: 0,
        total_count: 100,
        start_index: 0,
        source_id: None,
        grid: Some(crate::view::AdaptiveGridSpec {
            min_item_width: 160,
            max_item_width: None,
            max_columns: 8,
            spacing: 12,
        }),
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let tree = vlist.tree;
    let item0_id = tree.root.children[0].id;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 1000,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide grid draw");
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 240,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("narrow grid draw");
    let item0 = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&item0_id])
        .expect("item layout");
    assert!(
        item0.size.width > 0.0 && item0.size.height > 0.0,
        "re-resolved grid item must be attached to the computed layout tree, got {:?}",
        item0
    );
}

#[test]
fn responsive_height_follows_a_selected_branch_that_collapses_to_zero_on_resize() {
    let tree = View::VStack(vec![
        View::Responsive {
            breakpoint: 400,
            regular_breakpoint: None,
            compact: Some(Box::new(View::VStack(vec![]))),
            regular: None,
            wide: Box::new(View::Text("wide".to_owned()).frame(Some(100), Some(100))),
        },
        View::Text("Below".to_owned()),
    ])
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let below_id = tree.root.children[1].id;
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 600,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide draw succeeds");
    let wide_y = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&below_id])
        .unwrap()
        .location
        .y;
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("compact draw succeeds");
    let compact_y = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&below_id])
        .unwrap()
        .location
        .y;
    assert!(
        compact_y < wide_y - 50.0,
        "collapsing the selected branch must release the old fixed height (wide y={wide_y}, compact y={compact_y})"
    );
}

#[test]
fn markdown_min_height_does_not_stick_to_the_previous_wrap_width() {
    let tree = View::VStack(vec![View::Markdown(vec![crate::view::TextSpan {
        text: "word ".repeat(15),
        style: crate::view::TextSpanStyle::Plain,
        role: None,
        target: None,
        letter_spacing: None,
        letter_spacing_milli: None,
        font_family: None,
        font_scale_per_mille: None,
        font_feature: None,
        color: None,
    }])])
    .build()
    .unwrap()
    .tree;
    let markdown_id = tree.root.children[0].id;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("narrow markdown draws");
    let narrow_height = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&markdown_id])
        .unwrap()
        .size
        .height;
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 900,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide markdown draws");
    let wide_height = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&markdown_id])
        .unwrap()
        .size
        .height;
    assert!(
        wide_height < narrow_height * 0.75,
        "markdown should reflow shorter at the wider width (narrow={narrow_height}, wide={wide_height})"
    );
}

#[test]
fn resizing_invalidates_variable_virtual_list_height_cache() {
    let make_tree = |list_height: u32| {
        let items: Vec<(StableKey, View)> = (0..20)
            .map(|i| {
                (
                    StableKey::from(i as u64),
                    View::Text(format!("{} item {i}", "wrap ".repeat(40))),
                )
            })
            .collect();
        View::VirtualList {
            height: list_height,
            row_height: 20,
            overscan: 0,
            total_count: 20,
            start_index: 0,
            source_id: None,
            grid: None,
            variable_height: true,
            scrollbar: crate::view::ScrollbarVisibility::Auto,
            children: items,
        }
        .build()
        .unwrap()
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let narrow = make_tree(2000);
    let identity = narrow.tree.root.identity.clone();
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &narrow.tree,
            crate::app::Viewport {
                width: 200,
                height: 2000,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("narrow draw succeeds");
    let tall = renderer
        .virtual_row_heights
        .get(&(identity.clone(), 10))
        .copied()
        .expect("row 10 was mounted at the narrow width");
    assert!(tall > 40.0, "expected wrapped row to be tall, got {tall}");

    let wide = make_tree(100);
    renderer
        .draw_with_layout_reuse(
            &mut Scene::new(),
            &wide.tree,
            crate::app::Viewport {
                width: 900,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide draw succeeds");
    let after = renderer.virtual_row_heights.get(&(identity, 10)).copied();
    assert!(
        after.is_none_or(|height| height < tall * 0.5),
        "row 10 kept its narrow-width height after resize (before={tall}, after={after:?})"
    );
}

#[test]
fn virtual_list_skips_unmounted_responsive_children_when_finalizing_layout() {
    let items: Vec<(StableKey, View)> = (0..30)
        .map(|i| {
            let child = if i == 25 {
                View::Responsive {
                    breakpoint: 400,
                    regular_breakpoint: None,
                    compact: Some(Box::new(View::Text("compact".to_owned()))),
                    regular: None,
                    wide: Box::new(View::Text("wide".to_owned())),
                }
            } else {
                View::Text(format!("Item {i}"))
            };
            (StableKey::from(i as u64), child)
        })
        .collect();
    let vlist = View::VirtualList {
        height: 80,
        row_height: 20,
        overscan: 0,
        total_count: 30,
        start_index: 0,
        source_id: None,
        grid: None,
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let mut renderer = WidgetRenderer::new();
    draw_tree(&mut renderer, &vlist.tree, 600, 300);
}

#[test]
fn virtual_grid_window_tracks_a_width_change_while_scrolled() {
    let items: Vec<(StableKey, View)> = (0..400)
        .map(|i| (StableKey::from(i as u64), View::Text(format!("Item {i}"))))
        .collect();
    let vlist = View::VirtualList {
        height: 200,
        row_height: 40,
        overscan: 0,
        total_count: 400,
        start_index: 0,
        source_id: None,
        grid: Some(crate::view::AdaptiveGridSpec {
            min_item_width: 100,
            max_item_width: None,
            max_columns: 8,
            spacing: 0,
        }),
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let draw = |renderer: &mut WidgetRenderer,
                states: &mut crate::state::ViewStateStore,
                width: u32| {
        renderer
            .draw(
                &mut Scene::new(),
                &vlist.tree,
                crate::app::Viewport {
                    width,
                    height: 300,
                },
                states,
                &Theme::light(),
                1.0,
            )
            .expect("draws");
    };
    draw(&mut renderer, &mut states, 600);
    renderer.scroll_bounds[0].motion.set(ScrollMotion {
        offset: 120.0,
        velocity: 0.0,
        ..ScrollMotion::default()
    });
    draw(&mut renderer, &mut states, 400);
    let identity = vlist.tree.root.identity.clone();
    let range = renderer.virtual_ranges[&identity].clone();
    // A 400px viewport leaves a 352px content shell, which fits 3 columns of
    // 100px. At offset 120 (row 3) the window must start at item 9 and cover
    // rows 3..8 (items 9..24).
    assert_eq!(
        range,
        9..24,
        "3-column grid at offset 120 (row 3) must mount items 9..24, got range {range:?}"
    );
    let leading = renderer.virtual_leading_nodes[&identity];
    let leading_height = renderer.layout_tree.layout(leading).unwrap().size.height;
    assert!(
        (leading_height - 120.0).abs() < 0.5,
        "row 3 needs a 3-row leading spacer (y=120), got {leading_height}"
    );
    let first = &vlist.tree.root.children[range.start];
    let y = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&first.id])
        .unwrap()
        .location
        .y;
    assert!(
        y.abs() < 0.5,
        "the first mounted item (row 3) must be the grid's first cell, got y={y}"
    );
}
