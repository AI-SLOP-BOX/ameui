use super::*;

fn draw_once(renderer: &mut WidgetRenderer, view: View) {
    let tree = view.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draws");
}

#[test]
fn auto_hide_first_tick_animates_instead_of_snapping() {
    let start = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));
    renderer.auto_hide_target = 1.0;
    renderer.advance_auto_hide_animation();
    assert_eq!(
        renderer.auto_hide_progress, 0.0,
        "first tick has no elapsed time and must not jump to the target"
    );

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(90)));
    renderer.advance_auto_hide_animation();
    assert!(
        (renderer.auto_hide_progress - 0.5).abs() < 0.01,
        "progress should ease over 180ms, got {}",
        renderer.auto_hide_progress
    );

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(260)));
    renderer.advance_auto_hide_animation();
    assert_eq!(renderer.auto_hide_progress, 1.0);
}

#[test]
fn auto_hide_snaps_under_reduced_motion() {
    let start = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_reduced_motion(true);
    renderer.set_animation_time_override(Some(start));
    renderer.auto_hide_target = 1.0;
    renderer.advance_auto_hide_animation();
    assert_eq!(renderer.auto_hide_progress, 1.0);
}

#[test]
fn ambient_motion_wrappers_keep_the_frame_loop_alive() {
    fn button() -> View {
        View::Button(crate::view::ButtonView::new("Motion"))
    }
    let views: Vec<(&str, View)> = vec![
        ("shimmer", button().shimmer()),
        ("liquid", button().liquid()),
        ("pendulum", button().pendulum()),
        ("border_tracer", button().border_tracer()),
        ("reveal", button().reveal()),
        ("haze", button().haze()),
        ("glow", button().glow()),
        ("float", button().float()),
        ("orbit", button().orbit()),
        ("radiate", button().radiate()),
        ("typewriter", button().typewriter()),
        ("motion_blur", button().motion_blur()),
        ("page_curl", button().page_curl()),
        ("chain", button().chain()),
        ("collide", button().collide()),
        ("flock", button().flock()),
        ("height_reveal", button().height_reveal()),
        ("minimize", button().minimize()),
        ("rolling_number", button().rolling_number(42)),
        ("chart_line", button().chart_line()),
        ("progress_morph", button().progress_morph()),
    ];
    for (name, view) in views {
        let mut renderer = WidgetRenderer::new();
        renderer.set_animation_time_override(Some(
            std::time::Instant::now()
                .checked_sub(std::time::Duration::from_secs(86_400 * 30))
                .expect("clock supports past override"),
        ));
        draw_once(&mut renderer, view);
        assert!(
            renderer.has_active_animations(),
            "{name} must request repaints while it animates"
        );
    }
}

#[test]
fn finished_frame_tween_does_not_backdate_layout_motion() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 80,
    };
    let build = |first_width: u32, second_height: u32| {
        View::HStack(vec![
            View::Frame {
                width: Some(first_width),
                height: Some(20),
                animation: Some(crate::view::AnimationSpec::new(
                    120,
                    crate::view::Easing::Linear,
                )),
                child: Box::new(View::Spacer),
            },
            View::Frame {
                width: Some(50),
                height: Some(second_height),
                animation: Some(crate::view::AnimationSpec::new(
                    120,
                    crate::view::Easing::Linear,
                )),
                child: Box::new(View::Spacer),
            },
        ])
        .build()
        .expect("builds")
        .tree
    };
    let tree_a = build(100, 20);
    let tree_b = build(200, 40);
    let tree_c = build(300, 40);

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let start = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);
    renderer.set_animation_time_override(Some(start));
    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree_a, viewport, &mut states, &theme, 1.0)
        .expect("first frame draws");

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(50)));
    scene = Scene::new();
    renderer
        .draw(&mut scene, &tree_b, viewport, &mut states, &theme, 1.0)
        .expect("second frame draws");

    // The second Frame's 120ms height tween has finished (50ms + 120ms < 300ms)
    // while its 300ms animation clock is still expired; the first Frame now
    // widens and pushes it sideways.
    let last = start + std::time::Duration::from_millis(300);
    renderer.set_animation_time_override(Some(last));
    scene = Scene::new();
    renderer
        .draw(&mut scene, &tree_c, viewport, &mut states, &theme, 1.0)
        .expect("third frame draws");

    let moved = tree_c
        .root
        .children
        .iter()
        .nth(1)
        .expect("second frame exists")
        .identity
        .clone();
    let tween = renderer
        .layout_motion_tweens
        .get(&moved)
        .expect("the displaced Frame should animate from its new position");
    assert_eq!(
        tween.started, last,
        "layout motion must not inherit the finished frame tween's stale start"
    );
}
