//! REQ-540 — generic popover attached to an arbitrary trigger.
//!
//! This is the pure, `std`-only geometry + focus-restore core of a popover:
//!
//! * [`place_popover`] resolves a screen-space rectangle for a popover of a
//!   given [`Size`] anchored to any [`Rect`] trigger inside a [`Rect`] viewport.
//!   The preferred placement is *below* the anchor, left-aligned with it. If the
//!   popover would overflow the bottom edge it **flips above** the anchor; if it
//!   still cannot fit, it is **clamped** inside the viewport. Horizontal overflow
//!   is clamped on the same pass. Every input is sanitized to finite values so
//!   the result is always a finite rect inside the viewport bounds (subject to
//!   the popover being larger than the viewport).
//! * [`DismissReason`] is the closed set of dismissal causes: Escape, an
//!   outside click, or a click on the trigger itself.
//! * [`PopoverSession`] is the focus-restore model. Opening captures the
//!   trigger's focus id as the restore target; focus may then move into the
//!   popover. Any dismissal returns focus to the captured trigger, never to the
//!   (now-gone) element that was focused inside the popover.
//!
//! Nothing here reads a clock, dispatches events, touches `View`/layout state,
//! or paints. Real `View`/event/paint wiring and the open/close animation are
//! still pending; only the pure API and its pins are consumed today.
//!
//! Why the pins are discriminating:
//! * [`Placement::flipped`] and [`Placement::side`] expose the resolved side, so
//!   an implementation that always places *below* the anchor (never flips) fails
//!   the edge-flip pin.
//! * [`Placement::clamped_x`] / [`Placement::clamped_y`] record when a clamp was
//!   applied; a placement that lets the popover bleed past the viewport fails
//!   the viewport-containment pin.
//! * [`PopoverSession::dismiss`] returns the *captured trigger* focus. A naive
//!   implementation that restores the last-focused in-popover element fails the
//!   focus-return pin, as does one that treats a click on the trigger as an
//!   outside click (it is [`DismissReason::Trigger`], not `Outside`).

use std::fmt;

/// A point in screen space (top-left origin), in the same units as [`Rect`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// True when both coordinates are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// An axis-aligned rectangle in screen space (top-left origin), matching the
/// `x/y/width/height` a host already has from layout.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn left(self) -> f64 {
        self.x
    }

    pub const fn top(self) -> f64 {
        self.y
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn center_x(self) -> f64 {
        self.x + self.width * 0.5
    }

    pub fn center_y(self) -> f64 {
        self.y + self.height * 0.5
    }

    /// True when `point` lies inside the rect, edges included.
    pub fn contains(self, point: Point) -> bool {
        point.x >= self.left()
            && point.x <= self.right()
            && point.y >= self.top()
            && point.y <= self.bottom()
    }

    /// True when all four components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

/// The footprint of a popover (width/height only; placement supplies the origin).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// The side of the anchor a popover was finally placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Below the anchor (the preferred side).
    Below,
    /// Above the anchor (after an edge flip).
    Above,
}

impl Side {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Below => "below",
            Self::Above => "above",
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The resolved placement of a popover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Final screen-space rectangle to paint.
    pub rect: Rect,
    /// Which side of the anchor was chosen.
    pub side: Side,
    /// True when the preferred (below) side was flipped to above.
    pub flipped: bool,
    /// True when the horizontal origin had to be clamped into the viewport.
    pub clamped_x: bool,
    /// True when the vertical origin had to be clamped into the viewport.
    pub clamped_y: bool,
}

impl Placement {
    /// True when neither axis needed a clamp.
    pub const fn is_exact(self) -> bool {
        !self.clamped_x && !self.clamped_y
    }

    /// True when `rect` lies wholly inside `viewport` (edges included).
    pub fn fits_in(self, viewport: Rect) -> bool {
        self.rect.left() >= viewport.left()
            && self.rect.top() >= viewport.top()
            && self.rect.right() <= viewport.right()
            && self.rect.bottom() <= viewport.bottom()
    }
}

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn nonneg(v: f64) -> f64 {
    finite(v).max(0.0)
}

/// Total clamp: NaN becomes the lower bound, and an inverted range (`hi < lo`)
/// collapses to `lo` instead of panicking like `f64::clamp` would.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    let v = finite(v);
    if hi < lo { lo } else { v.clamp(lo, hi) }
}

/// Place a popover of `size` against `anchor` within `viewport`.
///
/// The preferred side is *below* the anchor with its left edge aligned to the
/// anchor's left edge. When the popover would overflow the viewport bottom, it
/// flips *above* the anchor; when neither side has room it picks the side with
/// more space. The chosen origin is then clamped on both axes so the popover
/// stays inside the viewport (a popover larger than the viewport is pinned to
/// the viewport's top-left corner). Non-finite inputs fail closed to `0`.
pub fn place_popover(anchor: Rect, size: Size, viewport: Rect) -> Placement {
    // Sanitize every input once; all subsequent math is finite.
    let vx = finite(viewport.x);
    let vy = finite(viewport.y);
    let vw = nonneg(viewport.width);
    let vh = nonneg(viewport.height);
    let ax = finite(anchor.x);
    let ay = finite(anchor.y);
    let ah = nonneg(anchor.height);
    let sw = nonneg(size.width);
    let sh = nonneg(size.height);

    let v_left = vx;
    let v_top = vy;
    let v_right = vx + vw;
    let v_bottom = vy + vh;

    // Horizontal: keep the popover's left edge inside the viewport.
    let preferred_x = ax;
    let max_x = v_right - sw;
    let x = clamp(preferred_x, v_left, max_x);
    let clamped_x = x != preferred_x;

    // Vertical: prefer below; flip above when below overflows.
    let below_y = ay + ah;
    let above_y = ay - sh;
    let below_fits = below_y + sh <= v_bottom;
    let above_fits = above_y >= v_top;

    let (side, raw_y) = if below_fits {
        (Side::Below, below_y)
    } else if above_fits {
        (Side::Above, above_y)
    } else if (v_bottom - below_y) >= (above_y - v_top) {
        // Neither side fits: use the one with more room, then clamp.
        (Side::Below, below_y)
    } else {
        (Side::Above, above_y)
    };

    let max_y = v_bottom - sh;
    let y = clamp(raw_y, v_top, max_y);
    let clamped_y = y != raw_y;

    Placement {
        rect: Rect::new(x, y, sw, sh),
        side,
        flipped: side == Side::Above,
        clamped_x,
        clamped_y,
    }
}

/// Why a popover was dismissed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DismissReason {
    /// The Escape key was pressed.
    Escape,
    /// A pointer-down landed outside both the popover and its trigger.
    Outside,
    /// The trigger itself was pressed (a toggle-close).
    Trigger,
}

impl DismissReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Escape => "escape",
            Self::Outside => "outside",
            Self::Trigger => "trigger",
        }
    }
}

impl fmt::Display for DismissReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Lifecycle state of a [`PopoverSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    Closed,
    Open,
}

impl SessionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
        }
    }
}

/// An opaque focus identity. Hosts map this onto their own focus/node ids; the
/// model only needs equality to verify that focus returns to the right target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FocusId(pub u64);

/// The outcome of a pointer-down handled by [`PopoverSession::pointer_down`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerOutcome {
    /// The click landed inside the popover; it stays open.
    KeptOpen,
    /// The click dismissed the popover; carries the reason.
    Dismissed(DismissReason),
}

/// Focus-restore + dismissal model for one popover session.
///
/// On [`Self::open`] the trigger's [`FocusId`] is captured as the restore
/// target. Focus may move into the popover via [`Self::focus_within`], but on
/// any dismissal it is returned to the captured trigger — the element inside
/// the popover is gone by then and must never be the restore target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopoverSession {
    pub state: SessionState,
    /// Focus captured at open time; `None` while closed.
    saved_focus: Option<FocusId>,
    /// Focus currently held inside the open popover.
    current_focus: Option<FocusId>,
    /// Focus id returned by the most recent dismissal (diagnostics).
    pub last_restored_focus: Option<FocusId>,
    /// Cause of the most recent dismissal.
    pub last_dismiss: Option<DismissReason>,
    pub open_count: u32,
    pub dismiss_count: u32,
}

impl Default for PopoverSession {
    fn default() -> Self {
        Self::new()
    }
}

impl PopoverSession {
    /// A closed session with no focus state recorded.
    pub fn new() -> Self {
        Self {
            state: SessionState::Closed,
            saved_focus: None,
            current_focus: None,
            last_restored_focus: None,
            last_dismiss: None,
            open_count: 0,
            dismiss_count: 0,
        }
    }

    pub fn is_open(self) -> bool {
        self.state == SessionState::Open
    }

    /// Open attached to `trigger`, capturing its focus as the restore target.
    /// Returns `false` (no-op) if the session is already open.
    pub fn open(&mut self, trigger: FocusId) -> bool {
        if self.is_open() {
            return false;
        }
        self.state = SessionState::Open;
        self.saved_focus = Some(trigger);
        self.current_focus = Some(trigger);
        self.last_dismiss = None;
        self.last_restored_focus = None;
        self.open_count = self.open_count.saturating_add(1);
        true
    }

    /// Record that focus moved to `id` inside the open popover. No-op when
    /// closed, so a stale focus event cannot poison the next session.
    pub fn focus_within(&mut self, id: FocusId) {
        if self.is_open() {
            self.current_focus = Some(id);
        }
    }

    /// Focus id to move back to when the popover closes, if open.
    pub fn restore_target(self) -> Option<FocusId> {
        if self.is_open() {
            self.saved_focus
        } else {
            None
        }
    }

    /// Focus currently held inside the popover, if any.
    pub fn current_focus(self) -> Option<FocusId> {
        self.current_focus
    }

    /// Dismiss with `reason`, returning the focus id to restore (the captured
    /// trigger). No-op returning `None` when already closed.
    pub fn dismiss(&mut self, reason: DismissReason) -> Option<FocusId> {
        if !self.is_open() {
            return None;
        }
        let restore = self.saved_focus;
        self.state = SessionState::Closed;
        self.saved_focus = None;
        self.current_focus = None;
        self.last_restored_focus = restore;
        self.last_dismiss = Some(reason);
        self.dismiss_count = self.dismiss_count.saturating_add(1);
        restore
    }

    /// Handle the Escape key: dismisses with [`DismissReason::Escape`] and
    /// returns the restore target. No-op when closed.
    pub fn escape_key(&mut self) -> Option<FocusId> {
        if self.is_open() {
            self.dismiss(DismissReason::Escape)
        } else {
            None
        }
    }

    /// Handle a pointer-down at `point`.
    ///
    /// * A point inside `popover` keeps it open ([`PointerOutcome::KeptOpen`]).
    /// * A point inside `trigger` dismisses with [`DismissReason::Trigger`].
    /// * Any other point dismisses with [`DismissReason::Outside`].
    ///
    /// Popover bounds are checked first, so an overlapping trigger does not
    /// misclassify a click that is really inside the popover. Non-finite points
    /// are treated as outside (they cannot be inside any finite rect).
    pub fn pointer_down(&mut self, point: Point, popover: Rect, trigger: Rect) -> PointerOutcome {
        if !self.is_open() {
            return PointerOutcome::KeptOpen;
        }
        if point.is_finite() && popover.contains(point) {
            return PointerOutcome::KeptOpen;
        }
        let reason = if point.is_finite() && trigger.contains(point) {
            DismissReason::Trigger
        } else {
            DismissReason::Outside
        };
        let _ = self.dismiss(reason);
        PointerOutcome::Dismissed(reason)
    }
}

#[cfg(test)]
mod tests {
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
}
