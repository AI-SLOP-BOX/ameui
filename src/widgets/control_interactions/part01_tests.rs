use super::*;

/// PIN (REQ-435 / wiring): a real pointer drag over a slider drives
/// gesture_scrub's ScrubState with a 1:1 distance->progress map and runs
/// its `decide` policy on release. The undo step is recorded only when the
/// shared policy returns Commit.
#[test]
fn slider_drag_flows_through_gesture_scrub() {
    let tree = crate::view::View::Slider(crate::view::SliderView::new(20.0, 0.0, 100.0))
        .frame(Some(200), Some(24))
        .build()
        .expect("slider builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 300,
        height: 120,
    };
    let theme = Theme::light();
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("slider draws");

    let bounds = renderer
        .slider_bounds
        .first()
        .cloned()
        .expect("slider bounds");
    let usable = (f64::from(bounds.width) - 16.0).max(1.0);
    let center_y = f64::from(bounds.y + bounds.height * 0.5);
    let start_x = f64::from(bounds.x) + 8.0 + usable * 0.5;

    let (id, _) = renderer
        .begin_slider_drag(start_x, center_y)
        .expect("pointer-down engages slider");
    assert!(
        renderer.slider_scrub.is_active(),
        "begin_slider_drag arms the real scrub state"
    );
    assert_eq!(renderer.slider_scrub.config().travel, usable);
    assert_eq!(renderer.slider_scrub.config().commit_threshold, 0.0);

    // A real pointer move to 75% of the track: 1:1, no easing.
    let target_x = f64::from(bounds.x) + 8.0 + usable * 0.75;
    let (_, value) = renderer
        .update_slider_drag(target_x, center_y)
        .expect("pointer move changes the value");
    assert!(
        (renderer.slider_scrub.progress() - 0.75).abs() < 1e-9,
        "scrub progress tracks the pointer: {}",
        renderer.slider_scrub.progress()
    );
    assert!(
        (value - 75.0).abs() < 1e-3,
        "slider value follows the same progress: {value}"
    );

    let (released_id, released_value) = renderer
        .end_slider_drag()
        .expect("release reports the final value");
    assert_eq!(released_id, id);
    assert_eq!(released_value, value);

    // The decision applied by the handler is gesture_scrub::decide on the
    // retained release snapshot; a 0.0 threshold always commits.
    let snapshot = &renderer.slider_scrub;
    let decision = crate::gesture_scrub::decide(
        snapshot.progress(),
        snapshot.velocity(),
        snapshot.config(),
    );
    assert_eq!(decision, crate::gesture_scrub::ScrubDecision::Commit);
    assert!(!snapshot.is_active(), "release ends the scrub");
    let session = renderer
        .slider_undo_session(id)
        .expect("drag opened an undo session");
    assert_eq!(
        session.history().undo_len(),
        1,
        "decide(Commit) records one undo step"
    );
}
