use super::super::*;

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
fn animated_frame_dimensions_retarget_continuously_and_honor_reduced_motion() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    assert_eq!(
        renderer.sample_frame(&identity, [Some(100.0), None], Some(animation.clone())),
        [Some(100.0), None]
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(20)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
        [Some(100.0), None]
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(120)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
        [Some(150.0), None]
    );
    assert!(renderer.has_active_animations());

    renderer.set_reduced_motion(true);
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
        [Some(200.0), None]
    );
    assert!(!renderer.has_active_animations());
}

#[test]
fn animated_frame_wobbles_layout_bounds_continuously_and_honors_reduced_motion() {
    let start = Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 800,
        height: 600,
    };
    let build = |width: u32| {
        View::Frame {
            width: Some(width),
            height: Some(100),
            animation: Some(crate::view::AnimationSpec::new(
                200,
                crate::view::Easing::Linear,
            )),
            child: Box::new(View::Text("Inspector".to_owned())),
        }
        .build()
        .expect("tree builds")
        .tree
    };

    renderer.set_animation_time_override(Some(start));
    let initial_tree = build(100);
    renderer
        .draw(
            &mut Scene::new(),
            &initial_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(10)));
    let target_tree = build(200);
    renderer
        .draw(
            &mut Scene::new(),
            &target_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("retargeted frame draws");
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(110)));
    renderer
        .draw(
            &mut Scene::new(),
            &target_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("intermediate frame draws");

    let width = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&target_tree.root.id])
        .expect("frame bounds are available")
        .size
        .width;
    assert!((width - 150.0).abs() < 0.5, "animated width was {width}");

    // Reduced motion jumps straight to the declared size on the next draw.
    renderer.set_reduced_motion(true);
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(120)));
    let reduced_tree = build(300);
    renderer
        .draw(
            &mut Scene::new(),
            &reduced_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reduced-motion frame draws");
    let width = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&reduced_tree.root.id])
        .expect("frame bounds are available")
        .size
        .width;
    assert!(
        (width - 300.0).abs() < 0.5,
        "reduced motion width was {width}"
    );
}
