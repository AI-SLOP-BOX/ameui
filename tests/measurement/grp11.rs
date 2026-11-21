use super::*;

use std::time::Duration;

use ame_ui::event::KeyModifiers;
use ame_ui::lang::AccessibilityAdaptation;
use ame_ui::view::TextFieldView;

struct CaretMotionApp;

impl App for CaretMotionApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::TextField(TextFieldView::new(
            "abcdefghij",
            "caret",
        ))])
        .frame(Some(240), Some(120))
    }
}

struct ReducedMotionCaretApp;

impl App for ReducedMotionCaretApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::TextField(TextFieldView::new(
            "abcdefghij",
            "caret",
        ))])
        .frame(Some(240), Some(120))
    }

    fn accessibility_adaptation(&self) -> AccessibilityAdaptation {
        AccessibilityAdaptation {
            reduced_motion: true,
            ..AccessibilityAdaptation::default()
        }
    }
}

/// PIN (REQ-456): a caret move updates the logical caret immediately, but the
/// *painted* bar must still be between the old and the new x on an intermediate
/// frame, then land exactly on the new x at the deadline. The pure `CaretMotion`
/// unit tests do not prove the renderer actually consults it, so this pin goes
/// through a real `UiTestHarness` and its painted-caret accessor.
#[test]
fn req456_drawn_caret_eases_between_old_and_new() {
    let mut harness = UiTestHarness::new(
        CaretMotionApp,
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .expect("harness builds");
    let field = harness.find_text_field("caret").expect("field exists");

    // Park the caret at byte 0 and let any initial glide settle.
    harness
        .press_text_key_in_field("caret", "Named(Home)", KeyModifiers::default())
        .expect("Home dispatches");
    harness
        .advance_time_by(Duration::from_millis(200))
        .expect("clock advances");
    let old = harness.painted_caret_x(field).expect("painted caret x");

    // Jump the caret to the end. Everything logical (selection, scroll) is
    // already at the destination when this frame is painted; only the bar
    // should still be at the old x.
    harness
        .press_text_key_in_field("caret", "Named(End)", KeyModifiers::default())
        .expect("End dispatches");
    let at_start = harness.painted_caret_x(field).expect("start caret x");

    harness
        .advance_time_by(Duration::from_millis(60))
        .expect("mid frame advances");
    let mid = harness.painted_caret_x(field).expect("mid caret x");

    harness
        .advance_time_by(Duration::from_millis(60))
        .expect("deadline frame advances");
    let new = harness.painted_caret_x(field).expect("final caret x");

    assert!(
        new > old + 1.0,
        "fixture must move the caret right: {old} -> {new}"
    );
    // Discriminating assertion: without renderer wiring the painted x jumps
    // straight to the target, so `mid == new` and this fails.
    assert!(
        mid > old && mid < new,
        "intermediate frame must be strictly between old and new: old={old}, mid={mid}, new={new}"
    );
    assert!(
        (at_start - old).abs() < 1e-3,
        "the first frame after the move still paints the old x: {at_start} vs {old}"
    );
    assert_eq!(
        harness.painted_caret_x(field),
        Some(new),
        "further clock advances must not drift past the destination"
    );
}

/// PIN (REQ-456): reduced motion opts out of the glide entirely — the bar is
/// already at the destination on the move frame.
#[test]
fn req456_reduced_motion_jumps_straight_to_target() {
    let mut harness = UiTestHarness::new(
        ReducedMotionCaretApp,
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .expect("harness builds");
    let field = harness.find_text_field("caret").expect("field exists");

    harness
        .press_text_key_in_field("caret", "Named(Home)", KeyModifiers::default())
        .expect("Home dispatches");
    harness
        .advance_time_by(Duration::from_millis(200))
        .expect("clock advances");
    let old = harness.painted_caret_x(field).expect("painted caret x");

    harness
        .press_text_key_in_field("caret", "Named(End)", KeyModifiers::default())
        .expect("End dispatches");
    let at_start = harness.painted_caret_x(field).expect("start caret x");
    harness
        .advance_time_by(Duration::from_millis(60))
        .expect("mid frame advances");
    let mid = harness.painted_caret_x(field).expect("mid caret x");

    assert!(at_start > old + 1.0, "no easing under reduced motion");
    assert_eq!(mid, at_start, "reduced motion must not interpolate");
}
