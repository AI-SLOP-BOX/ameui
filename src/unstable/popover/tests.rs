use super::*;

const EPS: f64 = 1.0e-9;

fn assert_close(got: f64, want: f64, label: &str) {
    assert!((got - want).abs() <= EPS, "{label}: got {got}, want {want}");
}

/// PIN (REQ-540): a popover anchored near the bottom edge **flips above**
/// the anchor and stays fully inside the viewport. A naive always-below
/// placement fails both the `side`/`flipped` assertions and containment.
#[test]
fn near_bottom_edge_flips_above_and_stays_inside_viewport() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let anchor = Rect::new(100.0, 560.0, 40.0, 30.0); // bottom = 590
    let size = Size::new(200.0, 120.0);

    let p = place_popover(anchor, size, viewport);

    assert_eq!(p.side, Side::Above, "bottom overflow must flip above");
    assert!(p.flipped, "flip flag must be set");
    assert_eq!(
        p.rect,
        Rect::new(100.0, 440.0, 200.0, 120.0),
        "popover must sit directly above the anchor"
    );
    assert!(p.fits_in(viewport), "flipped rect must be inside viewport");
    assert!(!p.clamped_x && !p.clamped_y, "flip needs no clamp here");
}

/// PIN (REQ-540): a popover that fits is placed below the anchor with the
/// preferred left alignment and no flip flags.
#[test]
fn placement_that_fits_stays_below_without_flip_or_clamp() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let anchor = Rect::new(120.0, 100.0, 40.0, 30.0);
    let size = Size::new(200.0, 120.0);

    let p = place_popover(anchor, size, viewport);

    assert_eq!(p.side, Side::Below);
    assert!(!p.flipped);
    assert!(p.is_exact());
    assert_eq!(p.rect, Rect::new(120.0, 130.0, 200.0, 120.0));
    assert!(p.fits_in(viewport));
}

/// PIN (REQ-540): a popover anchored near the right edge is clamped so its
/// right edge stays inside the viewport, and `clamped_x` reports it.
#[test]
fn near_right_edge_is_clamped_inside_viewport() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let anchor = Rect::new(780.0, 100.0, 40.0, 30.0);
    let size = Size::new(200.0, 120.0);

    let p = place_popover(anchor, size, viewport);

    assert!(p.clamped_x, "horizontal clamp must be reported");
    assert!(!p.clamped_y);
    assert_close(p.rect.x, 600.0, "clamped x");
    assert_close(p.rect.right(), 800.0, "clamped right edge");
    assert!(p.fits_in(viewport));
}

/// PIN (REQ-540): when neither side fits, the chosen placement is still
/// clamped to the viewport bounds (no bleeding past the bottom).
#[test]
fn neither_side_fits_is_clamped_to_viewport() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let anchor = Rect::new(400.0, 290.0, 0.0, 20.0); // bottom = 310
    let size = Size::new(200.0, 500.0); // taller than the room on either side

    let p = place_popover(anchor, size, viewport);

    assert!(p.clamped_y, "vertical clamp must be reported");
    assert!(p.fits_in(viewport), "rect must stay inside viewport");
    assert_close(p.rect.top(), 100.0, "clamped y");
    assert_close(p.rect.bottom(), 600.0, "clamped bottom");
}

#[test]
fn neither_side_fits_picks_side_with_more_space() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let anchor = Rect::new(100.0, 400.0, 40.0, 20.0); // room above=400, below=180
    let size = Size::new(200.0, 500.0);

    let p = place_popover(anchor, size, viewport);

    assert_eq!(p.side, Side::Above);
    assert!(p.flipped);
    assert!(p.clamped_y);
    assert!(p.fits_in(viewport));
}

/// Geometry helpers and non-finite inputs stay total and finite.
#[test]
fn placement_is_total_for_pathological_inputs() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    let p = place_popover(
        Rect::new(f64::NAN, f64::INFINITY, f64::NAN, -5.0),
        Size::new(f64::INFINITY, f64::NAN),
        viewport,
    );
    assert!(p.rect.is_finite(), "placement leaked non-finite: {p:?}");
    assert!(p.fits_in(viewport));

    // A popover larger than the viewport is pinned to the top-left corner.
    let big = place_popover(
        Rect::new(10.0, 10.0, 10.0, 10.0),
        Size::new(2000.0, 2000.0),
        viewport,
    );
    assert_eq!(big.rect, Rect::new(0.0, 0.0, 2000.0, 2000.0));
}

/// Rect containment (used by outside-click classification) includes edges.
#[test]
fn rect_containment_includes_edges() {
    let r = Rect::new(10.0, 20.0, 100.0, 50.0);
    assert!(r.contains(Point::new(10.0, 20.0)));
    assert!(r.contains(Point::new(110.0, 70.0)));
    assert!(r.contains(Point::new(60.0, 45.0)));
    assert!(!r.contains(Point::new(9.0, 45.0)));
    assert!(!r.contains(Point::new(111.0, 45.0)));
}

/// PIN (REQ-540 / dismissal): Escape dismisses an open session with the
/// `Escape` reason and records the dismissal. A closed session ignores it.
#[test]
fn escape_dismisses_and_records_reason() {
    let mut s = PopoverSession::new();
    assert!(s.open(FocusId(1)), "a new session must be openable");
    assert!(s.is_open());

    let restore = s.escape_key();
    assert_eq!(restore, Some(FocusId(1)));
    assert!(!s.is_open());
    assert_eq!(s.state, SessionState::Closed);
    assert_eq!(s.last_dismiss, Some(DismissReason::Escape));
    assert_eq!(s.dismiss_count, 1);

    // Redundant Escape on a closed session is a no-op.
    assert_eq!(s.escape_key(), None);
    assert_eq!(s.dismiss_count, 1);
}

/// PIN (REQ-540 / dismissal): outside-click dismisses with `Outside`, a
/// click on the trigger dismisses with `Trigger`, and a click inside the
/// popover keeps it open. Misclassifying the trigger as outside fails this.
#[test]
fn pointer_down_classifies_outside_trigger_and_inside() {
    let popover = Rect::new(100.0, 140.0, 200.0, 120.0);
    let trigger = Rect::new(100.0, 100.0, 40.0, 30.0);

    let mut s = PopoverSession::new();
    s.open(FocusId(7));

    // Inside the popover: stays open.
    assert_eq!(
        s.pointer_down(Point::new(150.0, 180.0), popover, trigger),
        PointerOutcome::KeptOpen
    );
    assert!(s.is_open());

    // On the trigger: toggle-close with the Trigger reason.
    assert_eq!(
        s.pointer_down(Point::new(110.0, 110.0), popover, trigger),
        PointerOutcome::Dismissed(DismissReason::Trigger)
    );
    assert!(!s.is_open());
    assert_eq!(s.last_dismiss, Some(DismissReason::Trigger));

    // Reopen, then a click elsewhere: Outside.
    s.open(FocusId(7));
    assert_eq!(
        s.pointer_down(Point::new(500.0, 400.0), popover, trigger),
        PointerOutcome::Dismissed(DismissReason::Outside)
    );
    assert!(!s.is_open());
    assert_eq!(s.last_dismiss, Some(DismissReason::Outside));
    assert_eq!(s.dismiss_count, 2);
}

/// PIN (REQ-540 / focus return): focus moves into the popover at open, yet
/// dismissal returns focus to the captured trigger — never to the in-
/// popover element. Reopening re-captures the current trigger.
#[test]
fn focus_returns_to_trigger_after_dismissal() {
    let mut s = PopoverSession::new();
    let trigger = FocusId(42);
    let item_in_popover = FocusId(99);

    s.open(trigger);
    assert_eq!(s.current_focus(), Some(trigger));
    assert_eq!(s.restore_target(), Some(trigger));

    // Focus travels into the popover; the restore target does not change.
    s.focus_within(item_in_popover);
    assert_eq!(s.current_focus(), Some(item_in_popover));
    assert_eq!(s.restore_target(), Some(trigger));

    // Any dismissal path returns the trigger, not the in-popover item.
    let restored = s.dismiss(DismissReason::Outside);
    assert_eq!(restored, Some(trigger), "must restore the captured trigger");
    assert_ne!(restored, Some(item_in_popover));
    assert_eq!(s.last_restored_focus, Some(trigger));
    assert_eq!(s.current_focus(), None, "no stale in-popover focus remains");
    assert_eq!(s.restore_target(), None, "no pending restore while closed");

    // Reopening with a different trigger captures the new one and clears
    // the previous dismissal state.
    s.open(FocusId(11));
    assert_eq!(s.restore_target(), Some(FocusId(11)));
    assert_eq!(s.last_dismiss, None);
    assert_eq!(s.open_count, 2);
}

/// Dismissal-reason and phase names are stable diagnostics.
#[test]
fn diagnostic_names_are_stable() {
    assert_eq!(DismissReason::Escape.as_str(), "escape");
    assert_eq!(DismissReason::Outside.as_str(), "outside");
    assert_eq!(DismissReason::Trigger.as_str(), "trigger");
    assert_eq!(Side::Below.as_str(), "below");
    assert_eq!(Side::Above.as_str(), "above");
    assert_eq!(SessionState::Open.as_str(), "open");
    assert_eq!(SessionState::Closed.as_str(), "closed");
    assert_eq!(DismissReason::Escape.to_string(), "escape");
    assert_eq!(Side::Above.to_string(), "above");
}

/// A redundant open while already open does not reset the captured focus
/// or counters (guards against double-open state corruption).
#[test]
fn redundant_open_is_a_no_op() {
    let mut s = PopoverSession::new();
    assert!(s.open(FocusId(3)));
    s.focus_within(FocusId(4));
    assert!(!s.open(FocusId(5)), "second open must be rejected");
    assert_eq!(s.open_count, 1);
    assert_eq!(s.restore_target(), Some(FocusId(3)));
    assert_eq!(s.current_focus(), Some(FocusId(4)));
}
