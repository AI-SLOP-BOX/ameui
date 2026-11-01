use super::super::*;

#[test]
fn theme_motion_scale_adjusts_all_view_tween_durations() {
    let mut renderer = WidgetRenderer::new();
    renderer.theme = crate::theme::Theme::dark().with_motion_scale(1.75);

    assert_eq!(
        renderer.animation_duration(240),
        std::time::Duration::from_millis(420)
    );

    renderer.theme.motion_scale = f32::NAN;
    assert_eq!(
        renderer.animation_duration(240),
        std::time::Duration::from_millis(240)
    );
}

#[test]
fn theme_motion_scale_changes_real_layout_tween_progress() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(240, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.theme = crate::theme::Theme::dark().with_motion_scale(2.0);
    renderer.set_animation_time_override(Some(start));

    renderer.sample_frame(&identity, [Some(100.0), None], Some(animation));
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(10)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation)),
        [Some(100.0), None]
    );

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(250)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation)),
        [Some(150.0), None]
    );
}

#[test]
fn spinner_uses_fixed_geometry_and_keeps_frames_scheduled_only_while_present() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let viewport = crate::app::Viewport {
        width: 160,
        height: 120,
    };
    let spinner = View::Spinner(24).build().expect("spinner tree builds").tree;
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &spinner,
            viewport,
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("spinner draws");
    assert!(
        !scene.encoding().is_empty(),
        "spinner produces paint commands"
    );
    assert_eq!(
        renderer.layout_bounds(spinner.root.id),
        Some([0.0, 0.0, 24.0, 24.0])
    );
    assert!(renderer.has_active_animations());

    renderer.set_reduced_motion(true);
    assert!(!renderer.has_active_animations());
    renderer.set_reduced_motion(false);
    assert!(renderer.has_active_animations());

    let idle = View::Text("Ready".into())
        .build()
        .expect("idle tree builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &idle,
            viewport,
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("idle frame draws");
    assert!(!renderer.has_active_animations());
}

#[test]
fn hovered_cards_repaint_while_their_static_contents_remain_cached() {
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
    assert!(renderer.node_scene_cache.contains_key(&stable_branch));
    assert!(
        !renderer.node_scene_cache.contains_key(&card),
        "hover-dependent card chrome must be repainted"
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
        "the unchanged card contents should reuse their retained scene"
    );
    assert!(renderer.node_scene_cache.contains_key(&stable_branch));
}

#[test]
fn card_hover_highlight_animates_and_honors_reduced_motion() {
    let identity = crate::view::NodePath::default();
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));
    renderer.hovered_card = Some(identity.clone());
    renderer.retarget_card_hover(&identity, 1.0);

    assert_eq!(renderer.sample_card_hover(&identity), 0.0);
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(90)));
    assert!((renderer.sample_card_hover(&identity) - 0.875).abs() < 0.001);
    assert!(renderer.has_active_animations());
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(180)));
    assert_eq!(renderer.sample_card_hover(&identity), 1.0);
    assert!(!renderer.has_active_animations());

    renderer.hovered_card = None;
    renderer.retarget_card_hover(&identity, 0.0);
    renderer.set_reduced_motion(true);
    assert_eq!(renderer.sample_card_hover(&identity), 0.0);
    assert!(!renderer.has_active_animations());
}

#[test]
fn animation_curves_have_expected_endpoints_and_back_overshoot() {
    for easing in [
        crate::view::Easing::EaseInOutCubic,
        crate::view::Easing::EaseOutCubic,
        crate::view::Easing::EaseOutBack,
        crate::view::Easing::spring(0.72),
    ] {
        assert_eq!(crate::widgets::apply_easing(easing, 0.0), 0.0);
        assert!((crate::widgets::apply_easing(easing, 1.0) - 1.0).abs() < 0.0001);
    }
    assert_eq!(
        crate::widgets::apply_easing(crate::view::Easing::EaseInOutCubic, 0.25),
        0.0625
    );
    assert_eq!(
        crate::widgets::apply_easing(crate::view::Easing::EaseInOutCubic, 0.5),
        0.5
    );
    assert_eq!(
        crate::widgets::apply_easing(crate::view::Easing::EaseInOutCubic, 0.75),
        0.9375
    );
    assert!(crate::widgets::apply_easing(crate::view::Easing::EaseOutBack, 0.5) > 1.0);
    assert!(crate::widgets::apply_easing(crate::view::Easing::spring(0.72), 0.6) > 1.0);
    assert!(crate::widgets::apply_easing(crate::view::Easing::spring(1.0), 0.6) < 1.0);
    assert_eq!(
        crate::view::Easing::spring(f32::INFINITY),
        crate::view::Easing::spring(0.72)
    );
    assert!(crate::widgets::apply_easing(crate::view::Easing::EaseOutCubic, 0.5) > 0.5);
    assert_eq!(
        crate::widgets::apply_easing(crate::view::Easing::EaseOutCubic, 2.0),
        1.0
    );
}

#[test]
fn reduced_motion_immediately_uses_targets_for_all_layout_tweens() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::EaseOutCubic);
    let now = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(now));

    renderer.sample_padding(&identity, [0.0; 4], Some(animation));
    renderer.sample_position(&identity, [0.0; 6], Some(animation));
    renderer.sample_opacity(&identity, 0.0, Some(animation));
    renderer.sample_scale(&identity, 1.0, Some(animation));
    renderer.sample_split_pane_ratio(&identity, 0.25, Some(animation));

    renderer.set_animation_time_override(Some(now + std::time::Duration::from_millis(10)));
    assert_ne!(
        renderer.sample_padding(&identity, [100.0; 4], Some(animation)),
        [100.0; 4]
    );
    assert_ne!(
        renderer.sample_position(&identity, [100.0; 6], Some(animation)),
        [100.0; 6]
    );
    assert_ne!(
        renderer.sample_opacity(&identity, 1.0, Some(animation)),
        1.0
    );
    assert_ne!(renderer.sample_scale(&identity, 1.1, Some(animation)), 1.1);
    assert_ne!(
        renderer.sample_split_pane_ratio(&identity, 0.75, Some(animation)),
        0.75
    );

    renderer.set_reduced_motion(true);
    assert_eq!(
        renderer.sample_padding(&identity, [100.0; 4], Some(animation)),
        [100.0; 4]
    );
    assert_eq!(
        renderer.sample_position(&identity, [100.0; 6], Some(animation)),
        [100.0; 6]
    );
    assert_eq!(
        renderer.sample_opacity(&identity, 1.0, Some(animation)),
        1.0
    );
    assert_eq!(renderer.sample_scale(&identity, 1.1, Some(animation)), 1.1);
    assert_eq!(
        renderer.sample_split_pane_ratio(&identity, 0.75, Some(animation)),
        0.75
    );
    assert!(!renderer.has_active_animations());
}

#[test]
fn newly_mounted_offset_tween_starts_at_its_explicit_initial_position() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let target = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let initial = [0.0, 0.0, 0.0, 0.0, 760.0, 0.0];
    assert_eq!(
        renderer.sample_position_from(&identity, target, Some(initial), Some(animation)),
        initial
    );
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(100)));
    let halfway = renderer.sample_position_from(&identity, target, Some(initial), Some(animation));
    assert!((halfway[4] - 380.0).abs() < 0.01);

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(200)));
    assert_eq!(
        renderer.sample_position_from(&identity, target, Some(initial), Some(animation)),
        target
    );
    assert!(!renderer.has_active_animations());
}

#[test]
fn newly_mounted_opacity_tween_fades_from_its_explicit_initial_value() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    assert_eq!(
        renderer.sample_opacity_from(&identity, 1.0, Some(0.0), Some(animation)),
        0.0
    );
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(100)));
    assert!(
        (renderer.sample_opacity_from(&identity, 1.0, Some(0.0), Some(animation)) - 0.5).abs()
            < 0.01
    );

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(200)));
    assert_eq!(
        renderer.sample_opacity_from(&identity, 1.0, Some(0.0), Some(animation)),
        1.0
    );
    assert!(!renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_secs(1)));
    assert_eq!(
        renderer.sample_opacity_from(&identity, 0.0, Some(1.0), Some(animation)),
        1.0
    );
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_secs(1) + std::time::Duration::from_millis(100),
    ));
    assert!(
        (renderer.sample_opacity_from(&identity, 0.0, Some(1.0), Some(animation)) - 0.5).abs()
            < 0.01
    );
}

#[test]
fn completed_scale_tween_stops_redrawing_and_can_animate_again() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    assert_eq!(renderer.sample_scale(&identity, 1.0, Some(animation)), 1.0);
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(50)));
    assert_eq!(renderer.sample_scale(&identity, 1.2, Some(animation)), 1.0);
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(250)));
    assert_eq!(renderer.sample_scale(&identity, 1.2, Some(animation)), 1.2);
    assert!(!renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_secs(1)));
    assert_eq!(renderer.sample_scale(&identity, 1.0, Some(animation)), 1.2);
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_secs(1) + std::time::Duration::from_millis(100),
    ));
    assert!((renderer.sample_scale(&identity, 1.0, Some(animation)) - 1.1).abs() < 0.01);
}

#[test]
fn settled_layout_tweens_keep_baselines_for_later_changes() {
    let path = |slot| crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(slot)],
    };
    let frame_id = path(0);
    let padding_id = path(1);
    let split_id = path(2);
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let frame_start = [Some(100.0), Some(20.0)];
    let padding_start = [8.0; 4];
    let split_start = 0.3;
    assert_eq!(
        renderer.sample_frame(&frame_id, frame_start, Some(animation)),
        frame_start
    );
    assert_eq!(
        renderer.sample_padding(&padding_id, padding_start, Some(animation)),
        padding_start
    );
    assert_eq!(
        renderer.sample_split_pane_ratio(&split_id, split_start, Some(animation)),
        split_start
    );

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_secs(1)));
    assert_eq!(
        renderer.sample_frame(&frame_id, frame_start, Some(animation)),
        frame_start
    );
    assert_eq!(
        renderer.sample_padding(&padding_id, padding_start, Some(animation)),
        padding_start
    );
    assert_eq!(
        renderer.sample_split_pane_ratio(&split_id, split_start, Some(animation)),
        split_start
    );
    assert!(!renderer.has_active_animations());

    let frame_target = [Some(200.0), Some(40.0)];
    let padding_target = [0.0; 4];
    let split_target = 0.7;
    assert_eq!(
        renderer.sample_frame(&frame_id, frame_target, Some(animation)),
        frame_start
    );
    assert_eq!(
        renderer.sample_padding(&padding_id, padding_target, Some(animation)),
        padding_start
    );
    assert_eq!(
        renderer.sample_split_pane_ratio(&split_id, split_target, Some(animation)),
        split_start
    );
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_secs(1) + std::time::Duration::from_millis(100),
    ));
    assert_eq!(
        renderer.sample_frame(&frame_id, frame_target, Some(animation)),
        [Some(150.0), Some(30.0)]
    );
    assert_eq!(
        renderer.sample_padding(&padding_id, padding_target, Some(animation)),
        [4.0; 4]
    );
    assert!(
        (renderer.sample_split_pane_ratio(&split_id, split_target, Some(animation)) - 0.5).abs()
            < 0.01
    );
}

#[test]
fn removed_view_paths_release_their_animation_state() {
    let path = |slot| crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(slot)],
    };
    let active = path(0);
    let removed = path(1);
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let mut renderer = WidgetRenderer::new();
    renderer.active_layout_paths.insert(active.clone());

    renderer.sample_position(&active, [1.0; 6], Some(animation));
    renderer.sample_position(&removed, [2.0; 6], Some(animation));
    assert_eq!(renderer.positioned_tweens.len(), 2);

    renderer.retain_animation_state_for_active_paths();

    assert!(renderer.positioned_tweens.contains_key(&active));
    assert!(!renderer.positioned_tweens.contains_key(&removed));
}
