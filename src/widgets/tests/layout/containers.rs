use super::*;

#[test]
fn for_each_uses_the_axis_of_its_parent_stack() {
    let item = |label: &str| View::Frame {
        width: Some(80),
        height: Some(36),
        child: Box::new(View::Text(label.to_owned())),
    };
    let tree = View::HorizontalScrollView {
        width: 220,
        id: None,
        children: vec![View::HStack(vec![View::If {
            condition: true,
            then_view: Box::new(View::ForEach(vec![
                (
                    crate::view::StableKey::String("first".into()),
                    item("First"),
                ),
                (
                    crate::view::StableKey::String("second".into()),
                    item("Second"),
                ),
            ])),
            else_view: None,
        }])],
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 240.0, 80.0).expect("layout computes");

    let rows = &tree.root.children[0].children[0].children[0].children;
    let first = layout
        .layout(renderer.layout_nodes[&rows[0].id])
        .expect("first row has bounds");
    let second = layout
        .layout(renderer.layout_nodes[&rows[1].id])
        .expect("second row has bounds");
    assert!(
        second.location.x > first.location.x,
        "ForEach in an HStack must lay out items horizontally: {first:?}, {second:?}"
    );
}

#[test]
fn aspect_ratio_layout_tracks_the_available_width() {
    let tree = View::Text("Video preview".to_owned())
        .aspect_ratio(16.0 / 9.0)
        .build()
        .expect("aspect ratio view builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 960,
                height: 640,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("aspect ratio view draws");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.id])
        .expect("aspect ratio view has measured bounds");
    assert!(bounds.size.width > 0.0);
    assert!((bounds.size.width - 912.0).abs() < 1.0);
    assert!(
        (bounds.size.width / bounds.size.height - 16.0 / 9.0).abs() < 0.001,
        "expected 16:9 bounds, got {}×{}",
        bounds.size.width,
        bounds.size.height
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("resized aspect ratio view draws");
    let narrow_bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.id])
        .expect("resized aspect ratio view has measured bounds");
    assert!((narrow_bounds.size.width - 592.0).abs() < 1.0);
    assert!((narrow_bounds.size.width / narrow_bounds.size.height - 16.0 / 9.0).abs() < 0.001);
}

#[test]
fn root_column_grow_uses_the_remaining_window_height() {
    let tree = View::VStack(vec![
        View::Text("Header".to_owned()),
        View::Text("Flexible body".to_owned()).grow(1),
    ])
    .build()
    .expect("root column builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 800,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("root column draws");

    let root = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.id])
        .expect("root column has bounds");
    let flexible = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[1].id])
        .expect("flexible child has bounds");
    assert!((root.size.height - 572.0).abs() < 1.0);
    assert!(
        flexible.size.height > 500.0,
        "grow child should receive the window's remaining height, got {}",
        flexible.size.height
    );
}

#[test]
fn aspect_ratio_grid_items_fill_their_responsive_columns() {
    let item = || View::Text("Preview".to_owned()).aspect_ratio(16.0 / 9.0);
    let tree = View::adaptive_grid(180, 3, 16, vec![item(), item()])
        .build()
        .expect("adaptive previews build")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 960,
                height: 640,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("adaptive previews draw");
    for child in &tree.root.children {
        let bounds = renderer
            .layout_tree
            .layout(renderer.layout_nodes[&child.id])
            .expect("aspect-ratio grid item has measured bounds");
        assert!(
            (bounds.size.width / bounds.size.height - 16.0 / 9.0).abs() < 0.001,
            "expected 16:9 grid item, got {}×{}",
            bounds.size.width,
            bounds.size.height
        );
        assert!(
            bounds.size.width > 400.0,
            "grid item should fill its adaptive column, got {}px",
            bounds.size.width
        );
    }
}
