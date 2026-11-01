use super::*;

#[test]
fn layout_limits_bound_a_child_frame() {
    let tree = View::Frame {
        width: Some(320),
        height: Some(120),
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
fn relative_frame_uses_immediate_parent_content_box() {
    let tree = View::Frame {
        width: Some(300),
        height: Some(200),
        child: Box::new(View::Text("Inspector".to_owned()).relative_frame(Some(0.5), Some(0.5))),
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 800.0, 600.0).expect("layout computes");
    let parent = layout.layout(root).expect("parent bounds are available");
    let relative_id = tree.root.children[0].id;
    let relative = layout
        .layout(renderer.layout_nodes[&relative_id])
        .expect("relative child bounds are available");
    assert_eq!(parent.size.width, 300.0);
    assert_eq!(parent.size.height, 200.0);
    assert_eq!(relative.size.width, 150.0);
    assert_eq!(relative.size.height, 100.0);
}

#[test]
fn relative_frame_tracks_parent_resize_without_window_width_bindings() {
    let child_width_at = |parent_width: u32| {
        let tree = View::Frame {
            width: Some(parent_width),
            height: Some(400),
            child: Box::new(
                View::Text("Half-width child".to_owned()).relative_frame(Some(0.5), None),
            ),
        }
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let mut layout = std::mem::take(&mut renderer.layout_tree);
        let root = renderer
            .create_layout_node(&mut layout, &tree.root)
            .expect("layout tree builds");
        layout
            .compute(root, 1400.0, 900.0)
            .expect("layout computes");
        layout
            .layout(renderer.layout_nodes[&tree.root.children[0].id])
            .expect("child bounds exist")
            .size
            .width
    };
    let narrow_child = child_width_at(600);
    let wide_child = child_width_at(1000);
    assert!((narrow_child - 300.0).abs() < 0.1);
    assert!((wide_child - 500.0).abs() < 0.1);
}

#[test]
fn bounded_relative_width_clamps_against_the_immediate_parent() {
    let child_width_at = |parent_width: u32| {
        let tree = View::Frame {
            width: Some(parent_width),
            height: Some(120),
            child: Box::new(
                View::Text("Bounded pane".to_owned()).bounded_relative_width(0.25, 180, 240),
            ),
        }
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let mut layout = std::mem::take(&mut renderer.layout_tree);
        let root = renderer
            .create_layout_node(&mut layout, &tree.root)
            .expect("layout tree builds");
        layout
            .compute(root, 1400.0, 900.0)
            .expect("layout computes");
        layout
            .layout(renderer.layout_nodes[&tree.root.children[0].id])
            .expect("bounded child bounds exist")
            .size
            .width
    };

    assert_eq!(child_width_at(600), 180.0);
    assert_eq!(child_width_at(800), 200.0);
    assert_eq!(child_width_at(1200), 240.0);
}

#[test]
fn bounded_relative_min_width_survives_horizontal_parent() {
    let tree = View::HStack(vec![View::Spacer.bounded_relative_width(0.0, 180, 240)])
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout
        .compute(root, 1400.0, 900.0)
        .expect("layout computes");
    let child_width = layout
        .layout(renderer.layout_nodes[&tree.root.children[0].id])
        .expect("bounded child bounds exist")
        .size
        .width;

    assert_eq!(child_width, 180.0);
}

#[test]
fn bounded_relative_height_clamps_against_the_immediate_parent() {
    let child_height_at = |parent_height: u32| {
        let tree = View::Frame {
            width: Some(200),
            height: Some(parent_height),
            child: Box::new(
                View::Text("Bounded pane".to_owned()).bounded_relative_frame_constraints(
                    None,
                    Some(0.25),
                    None,
                    None,
                    Some(180),
                    Some(240),
                ),
            ),
        }
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let mut layout = std::mem::take(&mut renderer.layout_tree);
        let root = renderer
            .create_layout_node(&mut layout, &tree.root)
            .expect("layout tree builds");
        layout
            .compute(root, 1400.0, 900.0)
            .expect("layout computes");
        layout
            .layout(renderer.layout_nodes[&tree.root.children[0].id])
            .expect("bounded child bounds exist")
            .size
            .height
    };

    assert_eq!(child_height_at(600), 180.0);
    assert_eq!(child_height_at(800), 200.0);
    assert_eq!(child_height_at(1200), 240.0);
}

#[test]
fn positioned_explicit_dimensions_define_panel_bounds() {
    let tree = View::ZStack(vec![
        View::Frame {
            width: Some(500),
            height: Some(400),
            child: Box::new(View::Spacer),
        },
        View::Positioned {
            top: Some(24),
            right: None,
            bottom: None,
            left: Some(32),
            width: Some(220),
            height: Some(300),
            animation: None,
            child: Box::new(View::Spacer),
        },
    ])
    .build()
    .expect("positioned panel tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 400.0).expect("layout computes");
    let panel = layout
        .layout(renderer.layout_nodes[&tree.root.children[1].id])
        .expect("positioned panel layout is available");
    assert_eq!(panel.location.x, 32.0);
    assert_eq!(panel.location.y, 24.0);
    assert_eq!(panel.size.width, 220.0);
    assert_eq!(panel.size.height, 300.0);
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
