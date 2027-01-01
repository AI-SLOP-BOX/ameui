//! REQ-557 — pure layout-direction bridge (RTL edges, magnetic snap, scrollbar).
//!
//! This module composes two existing pure slices so a host can apply them to a
//! row's *painted* geometry in one coordinate space:
//!
//! - [`crate::rtl_layout`] supplies [`TextDirection`] and the logical→physical
//!   edge mapping ([`resolve_edge`]);
//! - [`crate::widgets::magnetic_snap`] supplies the finite-safe, earliest-index-
//!   wins snap policy ([`snap_coord`]);
//! - [`crate::oklch::ScrollbarStyle`] remains the theme-aware scrollbar *style*
//!   (fade/opacity/radius); this module only decides which physical edge of a
//!   row that themed bar hugs.
//!
//! [`DirectionalLayout`] binds a direction to a measured [`Rect`] and exposes
//! physical edge coordinates, start/end alignment and hit-test-side resolution
//! in the same pixel space as the bounds. [`snap_in_direction`] pulls a dragged
//! [`Point`] onto an other element's edge in that same space, using direction
//! only to break the tie between an element's two inline edges (logical start
//! wins: left in LTR, right in RTL).
//!
//! This is the pure slice only: no `View`, paint pass, hit-test dispatch or
//! `.ame` wiring happens here. The pins below are the contract a real
//! View/render integration must preserve.

use crate::rtl_layout::{LogicalEdge, PhysicalEdge, TextDirection, resolve_edge};
use crate::widgets::magnetic_snap::snap_coord;

/// Default snap radius in logical pixels, matching a design-tool magnetic snap.
pub const DEFAULT_SNAP_THRESHOLD: f32 = 8.0;

/// An axis-aligned rectangle in screen space (top-left origin). Uses the same
/// `[x, y, width, height]` convention and the same `f32` pixel coordinates as
/// the magnetic-snap geometry, so snapped points land in the painted space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn left(self) -> f32 {
        self.x
    }

    pub const fn top(self) -> f32 {
        self.y
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(self) -> f32 {
        self.y + self.height * 0.5
    }

    /// `true` only when every component is finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }

    /// Converts this rectangle to [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::from_origin_size(
            (f64::from(self.x), f64::from(self.y)),
            (f64::from(self.width), f64::from(self.height)),
        )
    }

    /// Builds a [`Rect`] from a [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(
            rect.x0 as f32,
            rect.y0 as f32,
            rect.width() as f32,
            rect.height() as f32,
        )
    }
}

impl From<Rect> for vello::kurbo::Rect {
    fn from(rect: Rect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for Rect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// A point in the same pixel coordinate space as [`Rect`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Converts this point to [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Builds a [`Point`] from a [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x as f32, point.y as f32)
    }
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

/// Logical inline alignment for a child placed inside a [`DirectionalLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicalAlignment {
    /// Leading edge: left in LTR, right in RTL.
    Start,
    /// Trailing edge: right in LTR, left in RTL.
    End,
    /// Centered; direction-neutral.
    Center,
}

/// A direction bound to a measured row's painted bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirectionalLayout {
    pub direction: TextDirection,
    pub bounds: Rect,
}

impl DirectionalLayout {
    pub const fn new(direction: TextDirection, bounds: Rect) -> Self {
        Self { direction, bounds }
    }

    /// The physical edge the row's logical start lands on (right in RTL).
    pub fn logical_start_edge(self) -> PhysicalEdge {
        resolve_edge(LogicalEdge::Start, self.direction)
    }

    /// The physical edge the row's logical end lands on (left in RTL).
    pub fn logical_end_edge(self) -> PhysicalEdge {
        resolve_edge(LogicalEdge::End, self.direction)
    }

    /// Pixel coordinate of a physical edge of the painted bounds.
    pub fn edge_coordinate(self, edge: PhysicalEdge) -> f32 {
        match edge {
            PhysicalEdge::Left => self.bounds.left(),
            PhysicalEdge::Right => self.bounds.right(),
            PhysicalEdge::Top => self.bounds.top(),
            PhysicalEdge::Bottom => self.bounds.bottom(),
        }
    }

    /// Coordinate of the logical start *inside the painted bounds*: the right
    /// edge in RTL, the left edge in LTR.
    pub fn logical_start_coordinate(self) -> f32 {
        self.edge_coordinate(self.logical_start_edge())
    }

    /// Coordinate of the logical end inside the painted bounds: the left edge
    /// in RTL, the right edge in LTR.
    pub fn logical_end_coordinate(self) -> f32 {
        self.edge_coordinate(self.logical_end_edge())
    }

    /// X offset at which a `child_width`-wide child is placed for `align`.
    /// Start alignment therefore anchors to the right in RTL, left in LTR.
    pub fn align_x(self, align: LogicalAlignment, child_width: f32) -> f32 {
        let child_width = if child_width.is_finite() {
            child_width.max(0.0)
        } else {
            0.0
        };
        let inner = (self.bounds.width - child_width).max(0.0);
        match align {
            LogicalAlignment::Start => match self.logical_start_edge() {
                PhysicalEdge::Right => self.bounds.right() - child_width,
                _ => self.bounds.left(),
            },
            LogicalAlignment::End => match self.logical_end_edge() {
                PhysicalEdge::Right => self.bounds.right() - child_width,
                _ => self.bounds.left(),
            },
            LogicalAlignment::Center => self.bounds.left() + inner * 0.5,
        }
    }

    /// Which logical inline edge of the row an `x` coordinate belongs to
    /// (for a directional hit-test result). The right half is "start" in RTL.
    pub fn hit_logical_edge_x(self, x: f32) -> LogicalEdge {
        let is_leading_half = if self.direction.is_rtl() {
            x >= self.bounds.center_x()
        } else {
            x < self.bounds.center_x()
        };
        if is_leading_half {
            LogicalEdge::Start
        } else {
            LogicalEdge::End
        }
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.bounds.left()
            && point.x <= self.bounds.right()
            && point.y >= self.bounds.top()
            && point.y <= self.bounds.bottom()
    }

    /// Physical edge the themed vertical scrollbar hugs: right in LTR, left in
    /// RTL. The style/opacity itself stays in [`crate::oklch::ScrollbarStyle`].
    pub fn scrollbar_edge(self) -> PhysicalEdge {
        scrollbar_edge(self.direction)
    }

    /// Pixel coordinate of the scrollbar's outer edge on the painted bounds.
    pub fn scrollbar_edge_x(self) -> f32 {
        self.edge_coordinate(self.scrollbar_edge())
    }
}

/// Physical edge a vertical, theme-styled scrollbar sits on for `direction`.
/// LTR keeps it at the trailing (right) edge; RTL moves it to the leading
/// (left) edge so it stays on the same logical side of the content.
pub const fn scrollbar_edge(direction: TextDirection) -> PhysicalEdge {
    if direction.is_rtl() {
        PhysicalEdge::Left
    } else {
        PhysicalEdge::Right
    }
}

/// Result of [`snap_in_direction`]: the adjusted point plus which axes moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapResult {
    pub point: Point,
    pub snapped_x: bool,
    pub snapped_y: bool,
}

impl SnapResult {
    pub fn snapped(self) -> bool {
        self.snapped_x || self.snapped_y
    }
}

/// Snap a dragged `point` onto the nearest edge of `targets` at the default
/// [`DEFAULT_SNAP_THRESHOLD`]. See [`snap_in_direction_with_threshold`].
pub fn snap_in_direction(point: Point, targets: &[Rect], direction: TextDirection) -> SnapResult {
    snap_in_direction_with_threshold(point, targets, direction, DEFAULT_SNAP_THRESHOLD)
}

/// Pull each axis of `point` to the nearest qualifying edge coordinate of the
/// target rectangles, reusing magnetic-snap semantics: proximity test is
/// inclusive, equidistant candidates go to the earliest entry, and non-finite
/// points / targets / invalid thresholds fail closed.
///
/// The returned point is in the **same pixel coordinate space** as the target
/// bounds — snapping a dragged point to an element's edge yields that edge's
/// exact coordinate, never a mirrored or rebased value. `direction` only
/// decides the order of an element's two inline (x) edges in the candidate
/// list; because ties resolve to the earliest candidate, a point exactly
/// between the two edges picks the logical start (left in LTR, right in RTL).
pub fn snap_in_direction_with_threshold(
    point: Point,
    targets: &[Rect],
    direction: TextDirection,
    threshold: f32,
) -> SnapResult {
    if !point.is_finite() || !threshold.is_finite() || threshold < 0.0 {
        return SnapResult {
            point,
            snapped_x: false,
            snapped_y: false,
        };
    }

    let mut x_candidates: Vec<f32> = Vec::with_capacity(targets.len() * 2);
    let mut y_candidates: Vec<f32> = Vec::with_capacity(targets.len() * 2);
    for &rect in targets {
        if !rect.is_finite() {
            continue;
        }
        let (leading_x, trailing_x) = match resolve_edge(LogicalEdge::Start, direction) {
            PhysicalEdge::Right => (rect.right(), rect.left()),
            _ => (rect.left(), rect.right()),
        };
        x_candidates.push(leading_x);
        x_candidates.push(trailing_x);
        y_candidates.push(rect.top());
        y_candidates.push(rect.bottom());
    }

    let (x, snapped_x) = match snap_coord(point.x, &x_candidates, threshold) {
        Some((coord, _)) => (coord, true),
        None => (point.x, false),
    };
    let (y, snapped_y) = match snap_coord(point.y, &y_candidates, threshold) {
        Some((coord, _)) => (coord, true),
        None => (point.y, false),
    };

    SnapResult {
        point: Point::new(x, y),
        snapped_x,
        snapped_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-557): in RTL a row's logical start resolves to the **right**
    /// edge of its painted bounds, and alignment/hit-test agree with that side.
    #[test]
    fn rtl_logical_start_is_the_right_edge_of_painted_bounds() {
        let bounds = Rect::new(10.0, 20.0, 200.0, 40.0); // left 10, right 210
        let rtl = DirectionalLayout::new(TextDirection::Rtl, bounds);

        assert_eq!(rtl.logical_start_edge(), PhysicalEdge::Right);
        assert_eq!(rtl.logical_end_edge(), PhysicalEdge::Left);
        assert_eq!(
            rtl.logical_start_coordinate(),
            bounds.right(),
            "RTL start = right edge"
        );
        assert_eq!(
            rtl.logical_end_coordinate(),
            bounds.left(),
            "RTL end = left edge"
        );

        // A start-aligned 50px child sits flush against the right edge in RTL.
        assert_eq!(rtl.align_x(LogicalAlignment::Start, 50.0), 160.0);
        // The right half of the row is the logical start for hit-testing.
        assert_eq!(rtl.hit_logical_edge_x(200.0), LogicalEdge::Start);
        assert_eq!(rtl.hit_logical_edge_x(20.0), LogicalEdge::End);
    }

    /// Discriminating counterpart: LTR must keep the natural left-start mapping
    /// (guards against an unconditional RTL flip).
    #[test]
    fn ltr_logical_start_is_the_left_edge_of_painted_bounds() {
        let bounds = Rect::new(10.0, 20.0, 200.0, 40.0);
        let ltr = DirectionalLayout::new(TextDirection::Ltr, bounds);

        assert_eq!(ltr.logical_start_edge(), PhysicalEdge::Left);
        assert_eq!(ltr.logical_end_edge(), PhysicalEdge::Right);
        assert_eq!(ltr.logical_start_coordinate(), bounds.left());
        assert_eq!(ltr.logical_end_coordinate(), bounds.right());
        assert_eq!(ltr.align_x(LogicalAlignment::Start, 50.0), 10.0);
        assert_eq!(ltr.hit_logical_edge_x(20.0), LogicalEdge::Start);
    }

    /// PIN (REQ-557): snapping adjusts a dragged point onto another element's
    /// edge in the *same coordinate space* (the target's exact pixel coordinate).
    #[test]
    fn snap_lands_on_an_elements_edge_in_the_same_coordinate_space() {
        let target = Rect::new(100.0, 50.0, 40.0, 20.0); // left 100, top 50
        let dragged = Point::new(101.0, 51.5);

        let snapped = snap_in_direction(dragged, &[target], TextDirection::Ltr);
        assert!(snapped.snapped());
        assert!(snapped.snapped_x && snapped.snapped_y);
        assert_eq!(
            snapped.point.x,
            target.left(),
            "x snapped to painted left edge"
        );
        assert_eq!(
            snapped.point.y,
            target.top(),
            "y snapped to painted top edge"
        );

        // A second element to the right: snapping into its edge uses its own
        // coordinate, not a value rebased through a different space.
        let second = Rect::new(300.0, 50.0, 40.0, 20.0);
        let near_second = snap_in_direction(
            Point::new(299.0, 51.0),
            &[target, second],
            TextDirection::Ltr,
        );
        assert_eq!(near_second.point.x, second.left());
    }

    /// PIN (REQ-557): direction agrees between layout edges and snapping — an
    /// equidistant dragged point picks the logical-start edge (right in RTL).
    #[test]
    fn snap_tie_breaks_to_the_logical_start_edge_of_the_direction() {
        let narrow = Rect::new(100.0, 50.0, 10.0, 10.0); // left 100, right 110
        let mid = Point::new(105.0, 55.0); // 5px from both inline edges

        let ltr = snap_in_direction(mid, &[narrow], TextDirection::Ltr);
        let rtl = snap_in_direction(mid, &[narrow], TextDirection::Rtl);

        assert_eq!(ltr.point.x, narrow.left(), "LTR start = left edge");
        assert_eq!(rtl.point.x, narrow.right(), "RTL start = right edge");
        assert_ne!(
            ltr.point.x, rtl.point.x,
            "direction must change the snap target"
        );
    }

    /// Magnetic-snap semantics survive the bridge: outside-threshold and
    /// non-finite inputs leave the point untouched.
    #[test]
    fn snap_fails_closed_outside_threshold_and_on_non_finite_input() {
        let target = Rect::new(100.0, 50.0, 40.0, 20.0);
        let far = Point::new(500.0, 500.0);
        let snapped = snap_in_direction(far, &[target], TextDirection::Ltr);
        assert_eq!(snapped.point, far);
        assert!(!snapped.snapped());

        let nan = Point::new(f32::NAN, 51.0);
        let snapped = snap_in_direction(nan, &[target], TextDirection::Rtl);
        assert!(snapped.point.x.is_nan());
        assert!(!snapped.snapped_x);
    }

    /// PIN (REQ-557): the theme-styled scrollbar follows direction to the
    /// opposite physical edge, and the layout exposes the same edge.
    #[test]
    fn scrollbar_edge_follows_direction() {
        assert_eq!(scrollbar_edge(TextDirection::Ltr), PhysicalEdge::Right);
        assert_eq!(scrollbar_edge(TextDirection::Rtl), PhysicalEdge::Left);

        let bounds = Rect::new(10.0, 20.0, 200.0, 40.0);
        let ltr = DirectionalLayout::new(TextDirection::Ltr, bounds);
        let rtl = DirectionalLayout::new(TextDirection::Rtl, bounds);
        assert_eq!(ltr.scrollbar_edge_x(), bounds.right());
        assert_eq!(rtl.scrollbar_edge_x(), bounds.left());
    }
}
