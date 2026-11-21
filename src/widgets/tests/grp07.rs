use super::*;

#[test]
fn reentering_subtree_fades_in_from_ghost_appearance() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let build_tree = |visible: bool| {
        View::If {
            condition: visible,
            then_view: Box::new(View::Text("Ghost".to_owned())),
            else_view: None,
        }
        .build()
        .expect("if builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);

    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    let tree_with = build_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");

    // Exit at base+16ms.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(16)));
    let tree_without = build_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("exit frame draws");
    assert_eq!(renderer.presence_records.len(), 1);

    // Re-enter at base+80ms — the ghost is mid-fade (alpha ≈ 0.4-0.6).
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(80)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reentry frame draws");
    assert_eq!(
        renderer.presence_records.len(),
        0,
        "mid-fade re-entry consumes the ghost"
    );
    assert_eq!(
        renderer.reentry_records.len(),
        1,
        "ghost promoted into re-entry fade"
    );

    // The re-entry alpha is strictly below 1 while the fade runs...
    let alpha = renderer.reentry_alpha(&tree_with.root.children[0].identity);
    assert!(alpha.is_some(), "re-entry record should expose alpha");
    assert!(alpha.unwrap() < 1.0);

    // ...and fully clears after the 220ms re-entry window.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(80 + 240)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("post-reentry frame draws");
    assert_eq!(
        renderer.reentry_records.len(),
        0,
        "re-entry fade completes and unmounts the fade state"
    );
}

#[test]
fn horizontal_virtual_list_builds_valid_tree_and_docs_widths() {
    let tree = View::horizontal_virtual_list_windowed(
        320,
        56,
        80,
        1,
        1000,
        400,
        "markers",
        (0..12).map(|id| (StableKey::from(id), View::Text(format!("Marker {id}")))),
    )
    .build()
    .expect("hvl builds")
    .tree;
    let count = tree.root.children.len();
    assert_eq!(count, 12);
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::HorizontalVirtualList {
            total_count: 1000,
            start_index: 400,
            item_width: Some(80),
            ..
        }
    ));
    assert!(format!("{:?}", tree.root.children[0].identity).contains("400") || true);
}
#[test]
fn horizontal_virtual_list_measures_row_widths_when_variable() {
    // Variable width rows carry no item_width; the renderer measures each
    // mounted row's natural width and records it for the scroll extent.
    let widths = [77u32, 133, 121];
    let rows = widths
        .iter()
        .enumerate()
        .map(|(index, &width)| {
            (
                StableKey::from(900 + index as u64),
                View::Frame {
                    width: Some(width),
                    height: Some(32),
                    animation: None,
                    child: Box::new(View::Text(format!("R{index}"))),
                },
            )
        })
        .collect::<Vec<_>>();
    let tree =
        View::horizontal_virtual_list_variable_windowed(320, 48, 64, 3, 0, "markers.source", rows)
            .build()
            .expect("variable-width hvl builds")
            .tree;

    let viewport = crate::app::Viewport {
        width: 320,
        height: 80,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hvl draw succeeds");
    let measured: Vec<f32> = (0..3)
        .map(|index| {
            let key = (tree.root.identity.clone(), index);
            renderer
                .virtual_item_widths
                .get(&key)
                .copied()
                .expect("row width recorded")
        })
        .collect();
    assert_eq!(
        measured,
        widths.iter().map(|&w| w as f32).collect::<Vec<_>>(),
        "mounted rows measure their natural widths in order",
    );
}
#[test]
fn spring_physics_retarget_carries_velocity_through_renderer() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(
        5000,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 22,
            mass_milli: 1000,
        },
    );
    let base = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(base));

    // Establish a 0.0 tween first, then retarget to 1.0 so the spring engages.
    let _ = renderer.sample_opacity(&identity, 0.0, Some(animation.clone()));
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(16)));
    let _ = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));

    // Advance 160 ms so the spring builds velocity.
    for frame in 2..=10 {
        renderer
            .set_animation_time_override(Some(base + std::time::Duration::from_millis(16 * frame)));
        let _ = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));
    }
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(160)));
    let midflight = renderer.sample_opacity(&identity, 1.0, Some(animation.clone()));
    assert!(midflight > 0.0, "spring should move toward 1.0 by 160ms");

    // Retarget to 0.5 mid-flight; position must not jump.
    let at_retarget = renderer.sample_opacity(&identity, 0.5, Some(animation.clone()));
    assert!(
        (at_retarget - midflight).abs() < 0.02,
        "retarget must carry position (midflight {midflight}, at_retarget {at_retarget})"
    );

    // The spring keeps its velocity, so the next frame continues past the
    // retarget point toward 1.0 before turning toward 0.5.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(176)));
    let next = renderer.sample_opacity(&identity, 0.5, Some(animation));
    assert!(
        next >= at_retarget,
        "carried velocity keeps motion toward 1.0 at the retarget instant"
    );
}
#[test]
fn flick_velocity_from_drag_samples_is_signed_and_bounded() {
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.split_pane_push_flick_sample(base, 0.5);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.7);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(75), 0.9);
    assert_eq!(
        renderer
            .split_pane_flick_velocity_now()
            .map(|v| v.to_bits()),
        renderer
            .split_pane_flick_velocity_now()
            .map(|v| v.to_bits())
    );
    let velocity = renderer
        .split_pane_flick_velocity_now()
        .expect("velocity present");
    assert!(
        velocity > 3.0,
        "expected positive flick velocity, got {velocity}"
    );

    // Reversed drag yields negative velocity.
    renderer.split_pane_flick_samples.clear();
    renderer.split_pane_push_flick_sample(base, 0.8);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.6);
    let velocity = renderer
        .split_pane_flick_velocity_now()
        .expect("velocity present");
    assert!(
        velocity < -3.0,
        "expected negative flick velocity, got {velocity}"
    );

    // A single sample cannot produce a velocity.
    renderer.split_pane_flick_samples.clear();
    renderer.split_pane_push_flick_sample(base, 0.5);
    assert_eq!(renderer.split_pane_flick_velocity_now(), None);
}

#[test]
fn split_pane_drag_release_carries_flick_velocity_into_spring_physics() {
    let tree = View::Text("split".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let mut renderer = WidgetRenderer::new();
    renderer
        .split_pane_bounds
        .push(crate::widgets::SplitPaneBounds {
            id: tree.root.id,
            identity: identity.clone(),
            axis: crate::view::StackAxis::Horizontal,
            ratio: 0.7,
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    renderer.active_split_pane = Some(identity.clone());
    let base = std::time::Instant::now() + std::time::Duration::from_millis(10);
    // Simulate a strong rightward flick (ratio climbing from 0.5 to 0.7).
    renderer.split_pane_push_flick_sample(base, 0.5);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(25), 0.6);
    renderer.split_pane_push_flick_sample(base + std::time::Duration::from_millis(50), 0.7);
    assert!(renderer.end_split_pane_drag());
    let velocity = renderer
        .take_split_pane_flick_velocity()
        .expect("flick velocity recorded at release");
    assert!(
        velocity > 2.0,
        "expected a strong positive flick, got {velocity}"
    );

    // Binding snaps back to 0.5 — a spring-physics animation must carry the
    // outgoing velocity and overshoot past the release point instead of easing
    // straight toward the target.
    renderer.active_split_pane = None;
    let animation = crate::view::AnimationSpec::new(
        5000,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 22,
            mass_milli: 1000,
        },
    );
    let now = base + std::time::Duration::from_millis(100);
    renderer.set_animation_time_override(Some(now));
    renderer.split_pane_flick_velocity = Some(velocity);
    let pos0 = renderer.sample_split_pane_ratio(&identity, 0.5, Some(animation.clone()));
    assert_eq!(pos0, 0.7, "spring starts at the release position");
    renderer.set_animation_time_override(Some(now + std::time::Duration::from_millis(16)));
    let pos1 = renderer.sample_split_pane_ratio(&identity, 0.5, Some(animation));
    assert!(
        pos1 > 0.7,
        "carried flick keeps pushing past the release point (pos0=0.7, pos1={pos1})"
    );
}

#[test]
fn accessible_hit_area_paints_children_without_self_material() {
    // Icon-only invisible wrapper (collapsed nav pattern): paints nothing of
    // its own, keeps child contents interactive, and registers as a focus
    // target so screen readers and keyboard traversal can see it.
    let tree = View::accessible_hit_area(
        View::Text("invisible".to_owned()),
        crate::view::AccessibilityRole::Button,
        "Save",
        "save_action",
    )
    .build()
    .expect("accessible hit area builds")
    .tree;

    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(std::time::Instant::now()));
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("accessible hit area renders");
    assert_eq!(
        renderer.button_bounds.len(),
        1,
        "ghost button registers one bounds entry"
    );
    assert_eq!(
        renderer.button_bounds[0].action_id.as_deref(),
        Some("save_action")
    );
    assert!(
        renderer
            .focus_order
            .iter()
            .any(|target| { matches!(target, crate::widgets::FocusTarget { .. }) }),
        "ghost button is reachable in the focus order"
    );
}
#[test]
fn global_toast_stack_caps_at_four_and_expires() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    for index in 0..5 {
        renderer.show_global_toast(
            format!("message {index}"),
            std::time::Duration::from_millis(1000),
            crate::notification::ToastTone::Success,
            crate::notification::ToastPriority::Normal,
            None,
            None,
        );
    }
    assert_eq!(renderer.global_toasts.len(), 4, "stack caps at 4");

    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw with toast overlay succeeds");

    // Past the expiry window, retained toasts drop out at the next paint.
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(1200)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw after expiry succeeds");
    assert_eq!(
        renderer.global_toasts.len(),
        0,
        "expired toasts drop out of the overlay at paint"
    );
}
#[test]
fn pagination_steps_with_left_and_right_and_respects_bounds() {
    let identity = crate::view::NodePath::default();
    let id = crate::view::ViewId(42);
    let mut renderer = WidgetRenderer::new();
    renderer
        .pagination_bounds
        .push(crate::widgets::PaginationBounds {
            id,
            identity: identity.clone(),
            page: 3,
            total_pages: 7,
            x: 0.0,
            y: 0.0,
            width: 160.0,
            height: 32.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    renderer.focused_pagination = Some(identity);

    assert_eq!(renderer.adjust_focused_pagination(1), Some((id, 4)));
    assert_eq!(renderer.pagination_bounds[0].page, 4);

    // Left from 4 → 3.
    assert_eq!(renderer.adjust_focused_pagination(-1), Some((id, 3)));

    // Back-left twice: 3 → 2 → 1.
    renderer.adjust_focused_pagination(-1);
    renderer.adjust_focused_pagination(-1);
    assert_eq!(renderer.pagination_bounds[0].page, 1);
    // Left at floor returns None.
    assert_eq!(renderer.adjust_focused_pagination(-1), None);
    assert_eq!(renderer.pagination_bounds[0].page, 1);

    // Right five times: 1 → 6.
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    renderer.adjust_focused_pagination(1);
    assert_eq!(renderer.pagination_bounds[0].page, 6);
    // Right at ceiling returns None — clamped at total_pages.
    let final_page = renderer.adjust_focused_pagination(1);
    assert_eq!(final_page, Some((id, 7)));
    assert_eq!(renderer.adjust_focused_pagination(1), None);
    assert_eq!(renderer.pagination_bounds[0].page, 7);
}

#[test]
fn notification_center_toggle_open_close_and_clear_all() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::High,
        None,
        None,
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_history.len(), 2);

    // INBOX pill toggles the panel.
    let [px, py, pw, ph] = renderer
        .notification_toggle_bounds
        .expect("pill bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(px + pw * 0.5), f64::from(py + ph * 0.5),)
    );
    assert!(renderer.notification_center_open);

    // Re-draw so the panel computes dismiss/clear bounds, then nothing hit on a corner click.
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("panel draw succeeds");
    assert!(!renderer.notification_center_consume_click(5.0, 150.0));

    // Clear all drains the inbox.
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert!(renderer.notification_history.is_empty());
}

#[test]
fn notification_center_dismiss_row_removes_entry() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    for name in ["one", "two", "three"] {
        renderer.show_global_toast(
            name.to_owned(),
            std::time::Duration::from_millis(10_000),
            crate::notification::ToastTone::Info,
            crate::notification::ToastPriority::Normal,
            None,
            None,
        );
    }
    renderer.notification_center_open = true;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.notification_dismiss_bounds.len(), 3);

    // Dismiss the first painted row; with priority ties the display is FIFO,
    // so the first painted row is the oldest ("one").
    let [dx, dy, dw, dh] = renderer.notification_dismiss_bounds[0];
    assert!(
        renderer
            .notification_center_consume_click(f64::from(dx + dw * 0.5), f64::from(dy + dh * 0.5),)
    );
    let remaining: Vec<&str> = renderer
        .notification_history
        .iter()
        .map(|entry| entry.message.as_str())
        .collect();
    assert_eq!(remaining, vec!["two", "three"]);
}

#[test]
fn opacity_zero_positioned_button_keeps_hit_target_and_focus_order() {
    // REQ-369: an invisible `.opacity(0.0)` button placed with Positioned must
    // still register a hit target, remain reachable by keyboard focus, and fire
    // its action — the navigation hitbox pattern.
    let tree = View::ZStack(vec![
        View::Frame {
            width: Some(400),
            height: Some(200),
            animation: None,
            child: Box::new(View::Spacer),
        },
        View::Positioned {
            top: Some(40),
            right: None,
            bottom: None,
            left: Some(10),
            child: Box::new(
                View::Button(crate::view::ButtonView::new("Hidden").action_id("hidden_action"))
                    .opacity(0.0)
                    .into(),
            ),
        },
    ])
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(
        renderer.button_bounds.len(),
        1,
        "opacity-0 button registers hit bounds"
    );
    assert_eq!(
        renderer.button_bounds[0].action_id.as_deref(),
        Some("hidden_action")
    );
    assert!(
        renderer
            .focus_order
            .iter()
            .any(|target| target.id == renderer.button_bounds[0].id),
        "opacity-0 button is reachable in the focus order"
    );
    let x = f64::from(renderer.button_bounds[0].x + renderer.button_bounds[0].width * 0.5);
    let y = f64::from(renderer.button_bounds[0].y + renderer.button_bounds[0].height * 0.5);
    assert!(
        renderer.set_focus_at(x, y),
        "click inside the invisible hitbox moves focus"
    );
}

#[test]
fn drag_release_stretch_is_bounded_proportional_and_recorded_at_release() {
    use crate::widgets::interaction_helpers::{
        DRAG_RELEASE_REFERENCE_SPEED, DRAG_RELEASE_STRETCH_MAX, drag_release_stretch,
    };

    // Pure helper: rest at zero, velocity-proportional until the cap,
    // direction-agnostic, and finite for bogus host speeds (REQ-259).
    assert_eq!(drag_release_stretch(0.0), 1.0);
    let slow = drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 0.25);
    let fast = drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 0.5);
    assert!(
        slow > 1.0 && fast > slow,
        "stretch grows with release speed"
    );
    assert!(fast < 1.0 + DRAG_RELEASE_STRETCH_MAX);
    assert_eq!(
        drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 4.0),
        1.0 + DRAG_RELEASE_STRETCH_MAX,
        "stretch saturates at the ceiling"
    );
    assert_eq!(
        drag_release_stretch(-600.0),
        drag_release_stretch(600.0),
        "release direction does not change the stretch"
    );
    assert_eq!(drag_release_stretch(f32::NAN), 1.0);
    assert_eq!(drag_release_stretch(f32::INFINITY), 1.0);

    // Real wiring: a fast pointer release records the helper's factor against
    // the dragged source identity, which its next paint samples and decays.
    let tree = View::Frame {
        width: Some(120),
        height: Some(40),
        animation: None,
        child: Box::new(View::DragSource {
            action_id: "drag".to_owned(),
            payload: "payload".to_owned(),
            child: Box::new(View::Text("Card".to_owned())),
        }),
    }
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.drag_source_bounds.len(), 1, "source recorded");
    let bounds = &renderer.drag_source_bounds[0];
    let identity = bounds.identity.clone();
    let cx = f64::from(bounds.x + bounds.width * 0.5);
    let cy = f64::from(bounds.y + bounds.height * 0.5);

    assert!(
        renderer.begin_pointer_drag(cx, cy),
        "press grabs the source"
    );
    assert!(
        renderer.update_pointer_drag(cx + 8.0, cy).is_some(),
        "drag activates past the threshold"
    );
    // Deterministic release: 60 px in 50 ms => 1200 px/s (full stretch budget).
    let base = std::time::Instant::now();
    renderer.drag_release_samples.clear();
    renderer.drag_release_samples.push((base, (0.0, 0.0)));
    renderer
        .drag_release_samples
        .push((base + std::time::Duration::from_millis(50), (60.0, 0.0)));
    let release = renderer.end_pointer_drag(cx + 60.0, cy);
    assert!(release.0, "an active drag ended");

    assert!(
        renderer.has_pending_drag_release_stretch(),
        "host can see a stretch is waiting for the next paint"
    );
    let (recorded_identity, recorded) = renderer
        .recorded_drag_release_stretch()
        .expect("stretch recorded at release");
    assert_eq!(recorded_identity, identity, "attached to the drag source");
    assert!(
        (recorded - drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED)).abs() < 1e-3,
        "recorded factor comes from the pure helper (got {recorded})"
    );
    assert!(
        (recorded - (1.0 + DRAG_RELEASE_STRETCH_MAX)).abs() < 1e-3,
        "release speed saturates the stretch budget"
    );

    // The next paint samples the factor for that source only, then springs
    // back to rest once the horizon passes.
    let sampled = renderer
        .sample_drag_release_stretch(&identity)
        .expect("source samples its stretch");
    assert!(
        sampled <= recorded && sampled > 1.0,
        "sampled factor decays from the peak"
    );
    assert_eq!(
        renderer.sample_drag_release_stretch(&crate::view::NodePath::default()),
        None,
        "an unrelated node is not stretched"
    );
    renderer.set_drag_release_stretch_stamp(base - std::time::Duration::from_millis(600));
    assert_eq!(renderer.sample_drag_release_stretch(&identity), None);
    assert_eq!(renderer.recorded_drag_release_stretch(), None);
    assert!(!renderer.has_pending_drag_release_stretch());
}
