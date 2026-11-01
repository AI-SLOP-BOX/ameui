use super::super::*;

#[test]
fn renderer_aligns_different_font_sizes_to_the_shaped_text_baseline() {
    use crate::{app::Viewport, testing::UiTestHarness, view::CrossAlignment};

    let harness = UiTestHarness::from_view_factory(
        || {
            View::HStack(vec![
                View::Text("Body".to_owned())
                    .font_size(12)
                    .align(CrossAlignment::Baseline),
                View::Text("Heading".to_owned())
                    .font_size(32)
                    .align(CrossAlignment::Baseline),
            ])
        },
        Viewport {
            width: 400,
            height: 120,
        },
        1.0,
    )
    .expect("baseline row should lay out headlessly");

    fn find_sized_text(node: &ViewNode, text: &str) -> Option<(ViewId, u32)> {
        if let ViewKind::TextSized {
            text: candidate,
            size,
            ..
        } = &node.kind
            && candidate == text
        {
            return Some((node.id, *size));
        }
        node.children
            .iter()
            .find_map(|child| find_sized_text(child, text))
    }

    fn shaped_baseline(text: &str, size: u32) -> f32 {
        let mut font_system = FontSystem::new();
        let attrs = ui_font_attrs_with(None);
        let font_size = size as f32;
        let mut buffer = Buffer::new(
            &mut font_system,
            Metrics::new(font_size, font_size * TEXT_LINE_HEIGHT_FACTOR),
        );
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer
            .borrow_with(&mut font_system)
            .layout_runs()
            .next()
            .expect("text has a shaped line")
            .line_y
    }

    let small = find_sized_text(&harness.tree().root, "Body").unwrap();
    let large = find_sized_text(&harness.tree().root, "Heading").unwrap();
    let small_bounds = harness.layout_metrics(small.0).unwrap().bounds;
    let large_bounds = harness.layout_metrics(large.0).unwrap().bounds;
    let small_baseline = small_bounds[1] + shaped_baseline("Body", small.1);
    let large_baseline = large_bounds[1] + shaped_baseline("Heading", large.1);

    assert!(
        (small_baseline - large_baseline).abs() < 0.2,
        "shaped text baselines differ: small={small_baseline}, large={large_baseline}"
    );
}

#[test]
fn ignore_pointer_keeps_controls_visible_but_removes_their_hit_target() {
    use crate::{app::Viewport, testing::UiTestHarness, view::Button};

    let mut harness = UiTestHarness::from_view_factory(
        || View::Button(Button("Fading controls")).ignore_pointer(true),
        Viewport {
            width: 320,
            height: 200,
        },
        1.0,
    )
    .expect("ignored control should still lay out");
    let button = harness
        .find_button("Fading controls")
        .expect("ignored control remains in the view tree");

    let [x, y, width, height] = harness
        .layout_bounds(button)
        .expect("ignored control still has visible layout bounds");
    assert!(
        harness
            .click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))
            .unwrap()
            .is_none(),
        "ignored control must not receive pointer activation"
    );

    let mut active = UiTestHarness::from_view_factory(
        || View::Button(Button("Active controls")).ignore_pointer(false),
        Viewport {
            width: 320,
            height: 200,
        },
        1.0,
    )
    .expect("active control should lay out");
    let active_button = active.find_button("Active controls").unwrap();
    assert!(active.click_button(active_button).unwrap());
}

#[test]
fn action_card_uses_its_full_card_bounds_for_pointer_and_keyboard_activation() {
    let tree = View::action_card(
        "open_album",
        "Night Drive",
        vec![View::Text("Album title and details".to_owned())],
    )
    .build()
    .expect("action card builds")
    .tree;
    let id = tree.root.id;
    assert!(matches!(
        &tree.root.kind,
        crate::view::ViewKind::ActionCard { action_id, label }
            if action_id == "open_album" && label == "Night Drive"
    ));

    let mut renderer = WidgetRenderer::new();
    let mut states = StateContext::default().view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 140,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("action card draws");

    let bounds = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.id == id)
        .expect("action card is interactive")
        .clone();
    let x = f64::from(bounds.x + bounds.width - 8.0);
    let y = f64::from(bounds.y + bounds.height - 8.0);
    assert_eq!(renderer.begin_button_press(x, y), Some(id));
    assert_eq!(renderer.end_button_press(x, y), Some(id));
    assert!(renderer.set_focus_at(x, y));
    assert_eq!(renderer.focused_button_id(), Some(id));
    assert!(renderer.press_focused_button());
    assert!(renderer.release_focused_button());
}

#[test]
fn action_area_adds_interaction_without_painting_a_card_or_button_surface() {
    let row = || {
        View::HStack(vec![
            View::Text("Library icon".to_owned()),
            View::Text("Library".to_owned()),
        ])
    };
    let plain = row().build().expect("plain row builds").tree;
    let interactive = View::action_area("open_library", "Open library", row())
        .build()
        .expect("action area builds")
        .tree;
    assert!(matches!(
        &interactive.root.kind,
        crate::view::ViewKind::ActionArea { action_id, label, disabled: false }
            if action_id == "open_library" && label == "Open library"
    ));

    let viewport = crate::app::Viewport {
        width: 320,
        height: 80,
    };
    let mut renderer = WidgetRenderer::new();
    let mut states = StateContext::default().view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &plain,
            viewport,
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("plain row draws");
    let plain_bounds = renderer
        .layout_bounds(plain.root.id)
        .expect("plain row has bounds");
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &interactive,
            viewport,
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("action area draws");
    let unfocused_paths = scene.encoding().path_data.len();
    let action_bounds = renderer
        .layout_bounds(interactive.root.id)
        .expect("action area has bounds");
    assert_eq!(
        action_bounds, plain_bounds,
        "the semantic wrapper must keep the child's measured geometry"
    );
    assert!(
        renderer.card_bounds.is_empty(),
        "ActionArea must not paint a card surface"
    );
    assert!(
        renderer
            .button_bounds
            .iter()
            .any(|bounds| bounds.id == interactive.root.id)
    );
    let button = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.id == interactive.root.id)
        .unwrap()
        .clone();
    assert_eq!(
        renderer.begin_button_press(f64::from(button.x + 2.0), f64::from(button.y + 2.0)),
        Some(interactive.root.id)
    );
    assert_eq!(
        renderer.end_button_press(f64::from(button.x + 2.0), f64::from(button.y + 2.0)),
        Some(interactive.root.id)
    );
    assert!(renderer.set_focus_at(f64::from(button.x + 2.0), f64::from(button.y + 2.0)));
    assert_eq!(renderer.focused_button_id(), Some(interactive.root.id));
    renderer.invalidate_paint_cache();
    let mut focused_scene = Scene::new();
    renderer
        .draw(
            &mut focused_scene,
            &interactive,
            viewport,
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("focused action area redraws");
    assert!(
        focused_scene.encoding().path_data.len() > unfocused_paths,
        "ActionArea focus must be visible despite painting no button surface"
    );
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(
        &interactive.root,
        1.0,
        &std::collections::HashMap::new(),
        None,
        &mut nodes,
    );
    let accessible = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(interactive.root.id))
        .map(|(_, node)| node)
        .expect("ActionArea is included in the accessibility tree");
    assert_eq!(accessible.role(), accesskit::Role::Button);
    assert_eq!(accessible.label(), Some("Open library"));
    assert!(accessible.supports_action(accesskit::Action::Click));
}

#[test]
fn single_line_ime_geometry_uses_logical_line_height_at_hidpi_scale() {
    let (mut renderer, _) = focused_editor("日本語", "日本語".len(), "日本語".len());
    renderer.scale_factor = 2.0;
    renderer.theme.typography.input_size = 22;

    let (_, _, line_height) = renderer.ime_cursor_geometry().unwrap();
    let expected =
        f64::from(renderer.theme.typography.input_size) * f64::from(TEXT_LINE_HEIGHT_FACTOR);
    assert!((line_height - expected).abs() < 0.1);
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
fn leaving_window_snaps_hover_visuals_to_unhovered_state() {
    let tree = View::Button(crate::view::ButtonView::new("Hover me"))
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
                width: 240,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("button draws");
    let bounds = renderer.button_bounds[0].clone();
    let identity = bounds.identity.clone();
    assert!(renderer.update_hover(
        f64::from(bounds.x + bounds.width / 2.0),
        f64::from(bounds.y + bounds.height / 2.0),
    ));
    assert!(renderer.button_hover_tweens.contains_key(&identity));

    assert!(renderer.clear_hover());
    assert!(renderer.button_hover_tweens.is_empty());
    assert_eq!(renderer.sample_button_hover(&identity, false), 0.0);
    assert!(!renderer.has_active_animations());
}

#[test]
fn settled_offset_keeps_a_baseline_for_later_animated_changes() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let hidden = [0.0, 0.0, 0.0, 0.0, 0.0, 12.0];
    assert_eq!(
        renderer.sample_position(&identity, hidden, Some(animation)),
        hidden
    );

    // A static page may remain mounted long before its next visibility change.
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_secs(1)));
    assert_eq!(
        renderer.sample_position(&identity, hidden, Some(animation)),
        hidden
    );
    assert!(!renderer.has_active_animations());

    let visible = [0.0; 6];
    assert_eq!(
        renderer.sample_position(&identity, visible, Some(animation)),
        hidden
    );
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_secs(1) + std::time::Duration::from_millis(100),
    ));
    let halfway = renderer.sample_position(&identity, visible, Some(animation));
    assert!((halfway[5] - 6.0).abs() < 0.01);
}

#[test]
fn animated_padding_interpolates_each_edge_before_layout() {
    let now = Instant::now();
    let tween = crate::widgets::InsetsTween {
        target: [12.0, 32.0, 8.0, 24.0],
        from: [220.0, 220.0, 40.0, 220.0],
        started: now - std::time::Duration::from_millis(200),
        duration: std::time::Duration::from_millis(400),
        easing: crate::view::Easing::EaseOutCubic,
    };
    let sample = tween.sample(now);
    assert!((sample[0] - 38.0).abs() < 0.01);
    assert!((sample[1] - 55.5).abs() < 0.01);
    assert!((sample[2] - 12.0).abs() < 0.01);
    assert!((sample[3] - 48.5).abs() < 0.01);
}

#[test]
fn animated_position_interpolates_edges_and_explicit_size_together() {
    let now = Instant::now();
    let tween = crate::widgets::PositionTween {
        target: [0.0, 0.0, 0.0, 0.0, 280.0, 500.0],
        from: [0.0, 0.0, 0.0, -288.0, 360.0, 500.0],
        started: now - std::time::Duration::from_millis(120),
        duration: std::time::Duration::from_millis(240),
        easing: crate::view::Easing::EaseOutCubic,
    };
    let sample = tween.sample(now);
    assert!((sample[3] - -36.0).abs() < 0.1);
    assert!((sample[4] - 290.0).abs() < 0.1);
    assert_eq!(sample[5], 500.0);
}

#[test]
fn animated_frame_dimensions_retarget_continuously_and_honor_reduced_motion() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    assert_eq!(
        renderer.sample_frame(&identity, [Some(100.0), None], Some(animation)),
        [Some(100.0), None]
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(20)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation)),
        [Some(100.0), None]
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(120)));
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation)),
        [Some(150.0), None]
    );
    assert!(renderer.has_active_animations());

    renderer.set_reduced_motion(true);
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], Some(animation)),
        [Some(200.0), None]
    );
    assert!(!renderer.has_active_animations());
}

#[test]
fn animated_relative_frame_interpolates_the_parent_fraction_in_layout() {
    let start = Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::Linear);
    let tree_at = |fraction| {
        View::Frame {
            width: Some(300),
            height: Some(200),
            child: Box::new(View::animated_relative_frame(
                View::Text("Inspector".to_owned()),
                Some(fraction),
                None,
                animation.duration_ms,
                animation.easing,
            )),
        }
        .build()
        .expect("tree builds")
        .tree
    };
    let viewport = crate::app::Viewport {
        width: 800,
        height: 600,
    };

    renderer.set_animation_time_override(Some(start));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_at(0.25),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(10)));
    let target_tree = tree_at(0.75);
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
        .layout(renderer.layout_nodes[&target_tree.root.children[0].id])
        .expect("relative frame bounds are available")
        .size
        .width;
    assert!((width - 150.0).abs() < 0.1, "animated width was {width}");
}
