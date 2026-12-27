use super::*;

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
    let viewport = Viewport {
        width: 640,
        height: 480,
    };
    let tree1 = View::VStack(vec![
        View::Text("Static".into()),
        View::Button(crate::view::ButtonView::new("Count: 0")),
    ])
    .build()
    .expect("builds")
    .tree;
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame 1 draws");
    assert_eq!(
        renderer.pipeline_guard().current_pass(),
        crate::retained_tree::FramePass::Idle
    );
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
        .draw(
            &mut scene,
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame 2 draws");
    assert_eq!(
        renderer.pipeline_guard().current_pass(),
        crate::retained_tree::FramePass::Idle
    );
    assert_eq!(renderer.last_reconcile_stats().reused, 3);
    assert_eq!(renderer.last_reconcile_stats().updated_props, 1);
    assert_eq!(
        renderer.retained_tree().get(root_id).unwrap().children[0],
        text_id
    );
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
        .draw(
            &mut scene,
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    let stats1 = renderer.repaint_boundary_stats();
    assert!(stats1.boundary_misses >= 1);
    assert_eq!(stats1.boundary_hits, 0);

    scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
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
        .draw(
            &mut scene,
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    assert!(renderer.repaint_boundary_stats().boundary_misses >= 1);

    scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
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

#[test]
fn cancel_touch_scroll_releases_scroll_a_before_dragging_scroll_b() {
    let context = StateContext::default();
    let motion_a = context.state(ScrollMotion {
        offset: 0.0,
        velocity: 40.0,
        overscroll: 16.0,
        overscroll_held: true,
        ..ScrollMotion::default()
    });
    let motion_b = context.state(ScrollMotion::default());
    let mut renderer = WidgetRenderer::new();
    renderer.scroll_bounds.push(ScrollBounds {
        identity: crate::view::NodePath::default(),
        motion: motion_a.clone(),
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 200.0,
        max_offset: 500.0,
        horizontal: false,
        scrollbar: crate::ScrollbarVisibility::Auto,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.scroll_bounds.push(ScrollBounds {
        identity: crate::view::NodePath::default(),
        motion: motion_b.clone(),
        x: 0.0,
        y: 220.0,
        width: 300.0,
        height: 200.0,
        max_offset: 500.0,
        horizontal: false,
        scrollbar: crate::ScrollbarVisibility::Auto,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.active_touch_scroll_chain = Some(vec![renderer.scroll_bounds[0].identity.clone()]);

    assert!(renderer.cancel_touch_scroll());
    assert!(renderer.active_touch_scroll_chain.is_none());
    let after_a = motion_a.get();
    assert!(!after_a.overscroll_held);
    assert_eq!(after_a.velocity, 0.0);

    // Dragging scroll B must now target B without affecting A.
    let offset_a_before = motion_a.get().offset;
    assert!(renderer.touch_scroll_at_with_axes(100.0, 260.0, 0.0, -40.0));
    assert_eq!(motion_a.get().offset, offset_a_before);
    assert!(motion_b.get().offset > 0.0);
}
