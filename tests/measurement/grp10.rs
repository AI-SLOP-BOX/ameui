use super::*;

use std::time::Duration;

/// PIN (REQ-451): a real `UiTestHarness` ScrollView dragged past its top edge
/// must resist the pull (bounded by the 60px viewport), then ease the visual
/// displacement back to *exactly* zero by the restore deadline. The spring-
/// only path leaves a visible residual at that deadline, so this pins the
/// wired restore curve rather than the pure helper alone.
#[test]
fn req451_overscroll_resists_and_restores_to_zero() {
    let mut harness = UiTestHarness::new(
        ClippedApp,
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    assert_eq!(
        harness.primary_scroll_y_state(),
        Some((0.0, 0.0)),
        "a fresh ScrollView sits at the top with no displacement"
    );

    let displaced = harness
        .overscroll_primary_scroll_y(-400.0)
        .expect("overscroll dispatches")
        .expect("a vertical scroll view exists");
    assert!(
        displaced < 0.0,
        "pulling past the top must go negative: {displaced}"
    );
    assert!(
        displaced.abs() < 400.0,
        "the pointer delta must be resisted, not followed 1:1: {displaced}"
    );
    assert!(
        displaced.abs() > 24.0,
        "rubber-band curve must pull meaningfully for a 400px raw drag: {displaced}"
    );
    assert!(
        displaced.abs() < 60.0,
        "visual overscroll must stay bounded by the 60px viewport: {displaced}"
    );
    assert_eq!(
        harness.primary_scroll_y_state(),
        Some((0.0, displaced)),
        "the logical offset stays clamped while the visual displacement absorbs the pull"
    );

    assert!(
        harness
            .release_primary_scroll_overscroll()
            .expect("release dispatches"),
        "an active overscroll drag must be released"
    );

    harness
        .advance_scroll_physics(Duration::from_millis(120))
        .expect("physics advances");
    let (offset, mid) = harness.primary_scroll_y_state().expect("scroll state");
    assert_eq!(offset, 0.0, "restore never changes the logical offset");
    assert!(
        mid < 0.0 && mid.abs() < displaced.abs(),
        "restore must be strictly between the start and zero: {mid} vs {displaced}"
    );

    harness
        .advance_scroll_physics(Duration::from_millis(120))
        .expect("physics advances");
    assert_eq!(
        harness.primary_scroll_y_state(),
        Some((0.0, 0.0)),
        "at the 240ms deadline the visual displacement is exactly zero"
    );
}

/// PIN (REQ-451): when snapping is configured, releasing an overscroll lands
/// the settled logical offset on the nearest configured child boundary.
#[test]
fn req451_overscroll_release_snaps_to_nearest_boundary() {
    let mut harness = UiTestHarness::new(
        ClippedApp,
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    let requested = harness
        .set_primary_scroll_y(38.0)
        .expect("offset request dispatches")
        .expect("a vertical scroll view exists");
    assert!(requested.2 >= 40.0, "fixture must allow a 40px snap point");

    let target = harness
        .configure_primary_scroll_snap(&[0.0, 40.0, 80.0], 10.0)
        .expect("snap config dispatches");
    assert_eq!(target, Some(40.0), "38px is nearest the 40px boundary");

    harness
        .overscroll_primary_scroll_y(-400.0)
        .expect("overscroll dispatches");
    harness
        .release_primary_scroll_overscroll()
        .expect("release dispatches");
    harness
        .advance_scroll_physics(Duration::from_millis(260))
        .expect("physics advances");

    assert_eq!(
        harness.primary_scroll_y_state(),
        Some((40.0, 0.0)),
        "settled offset snaps to the nearest boundary with zero displacement"
    );
}
