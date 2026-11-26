//! Pure, headless-testable geometry for declarative docking layouts (REQ-545).
//!
//! The docking state model stores topology, not pixels. These helpers turn a
//! topology split into rectangles without touching a window, so `amec measure`
//! and `UiTestHarness` can pin the same math the live layout uses.

use crate::view::StackAxis;
use crate::workspace::{Rect, Viewport};

use super::{MAX_SPLIT_RATIO, MIN_SPLIT_RATIO};

/// Repairs a serialized/edited split ratio before it is used for geometry.
/// Non-finite values fall back to an even split instead of producing NaN rects.
pub fn clamp_dock_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
    } else {
        0.5
    }
}

/// Splits `rect` into its first and second panes along `axis`.
///
/// `Horizontal` puts the first pane on the left, `Vertical` puts it on top;
/// the second pane takes the remaining right/bottom edge. The two returned
/// rectangles always tile `rect` exactly (no gap, no overlap) and contain no
/// NaN even when the caller passes a corrupt ratio.
pub fn split_rect(rect: Rect, axis: StackAxis, ratio: f32) -> (Rect, Rect) {
    let ratio = clamp_dock_ratio(ratio);
    match axis {
        StackAxis::Horizontal => {
            let left = rect.width * ratio;
            (
                Rect::new(rect.x, rect.y, left, rect.height),
                Rect::new(rect.x + left, rect.y, rect.width - left, rect.height),
            )
        }
        StackAxis::Vertical => {
            let top = rect.height * ratio;
            (
                Rect::new(rect.x, rect.y, rect.width, top),
                Rect::new(rect.x, rect.y + top, rect.width, rect.height - top),
            )
        }
    }
}

/// As [`split_rect`], but clamps both halves into `viewport` through the shared
/// `workspace::clamp_rect` policy. This is the exact path the live docking
/// layout uses to resolve panel rectangles.
pub fn split_rect_in_viewport(
    rect: Rect,
    axis: StackAxis,
    ratio: f32,
    viewport: Viewport,
) -> (Rect, Rect) {
    let (first, second) = split_rect(rect, axis, ratio);
    (
        crate::workspace::clamp_rect(first, viewport),
        crate::workspace::clamp_rect(second, viewport),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn horizontal_split_tiles_the_parent_exactly() {
        let rect = Rect::new(10.0, 20.0, 600.0, 400.0);
        let (first, second) = split_rect(rect, StackAxis::Horizontal, 0.7);
        approx(first.x, 10.0);
        approx(first.width, 420.0);
        approx(second.x, 430.0);
        approx(second.width, 180.0);
        assert_eq!(first.height, rect.height);
        assert_eq!(second.height, rect.height);
        approx(first.right(), second.x);
        approx(second.right(), rect.right());
    }

    #[test]
    fn vertical_split_puts_first_pane_on_top() {
        let rect = Rect::new(0.0, 0.0, 200.0, 500.0);
        let (first, second) = split_rect(rect, StackAxis::Vertical, 0.25);
        approx(first.y, 0.0);
        approx(first.height, 125.0);
        approx(second.y, 125.0);
        approx(second.height, 375.0);
        approx(first.bottom(), second.y);
        approx(second.bottom(), rect.bottom());
    }

    #[test]
    fn corrupt_ratio_is_repaired_instead_of_producing_nan_rects() {
        for ratio in [f32::NAN, f32::INFINITY, -3.0, 12.0] {
            let (first, second) = split_rect(
                Rect::new(0.0, 0.0, 100.0, 100.0),
                StackAxis::Horizontal,
                ratio,
            );
            assert!(first.width.is_finite() && second.width.is_finite());
            assert!(first.width > 0.0 && second.width > 0.0);
            approx(first.width + second.width, 100.0);
        }
    }

    #[test]
    fn nested_splits_match_the_live_layout_panel_rects() {
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            width: 720.0,
            height: 420.0,
        };
        let root = Rect::new(0.0, 0.0, 720.0, 420.0);
        let (left, right) = split_rect_in_viewport(
            root,
            StackAxis::Horizontal,
            0.6,
            viewport,
        );
        let (top, bottom) = split_rect_in_viewport(right, StackAxis::Vertical, 0.4, viewport);
        approx(left.width, 432.0);
        approx(top.height, 168.0);
        approx(bottom.y, 168.0);
        approx(bottom.height, 252.0);
    }
}
