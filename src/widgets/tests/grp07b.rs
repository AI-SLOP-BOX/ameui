use super::*;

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
