// Pure-math helper for REQ-440 concentric corner radii.
//
// This is the math slice only: given a parent container's corner radius and
// its inner padding, compute the radius a child should use so its corners stay
// concentric with the parent's (the equivalent of SwiftUI's
// `ContainerRelativeShape` / `.concentricRadius`). Wiring these values from a
// real view tree into layout/paint is still pending. Until a production
// consumer lands, the helper is exercised only by the unit tests in this
// module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // layout wiring pending; only tests consume this today

/// Radius a child corner should use to stay concentric with its parent.
///
/// Formula: `max(0, parent_radius - padding)`. The child is inset by the
/// parent's padding on every side, so its corner radius shrinks by exactly
/// that padding. A zero result means a sharp (unrounded) corner — e.g. a
/// parent radius of `16` with `8` of padding yields a child radius of `8`.
///
/// Degenerate inputs are treated as "no rounding" and collapse to `0.0`:
/// non-finite values (NaN, `±inf`) and negative radii/padding. This keeps the
/// helper total and prevents NaN/inf from leaking into corner geometry.
pub(crate) fn concentric_child_radius(parent_radius: f32, padding: f32) -> f32 {
    if !parent_radius.is_finite() || !padding.is_finite() || parent_radius < 0.0 || padding < 0.0 {
        return 0.0;
    }
    (parent_radius - padding).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-440): the child radius tracks `parent_radius - padding`, not
    /// their sum. With `radius: 16` and `padding: 8` the child must be `8`
    /// (the REQ completion condition). Neutering the formula to
    /// `parent_radius + padding` (→ 24) or ignoring padding (→ 16) breaks
    /// these exact values.
    #[test]
    fn concentric_child_radius_tracks_parent_minus_padding() {
        assert_eq!(concentric_child_radius(16.0, 8.0), 8.0);
        assert_eq!(concentric_child_radius(20.0, 5.0), 15.0);
        assert_eq!(concentric_child_radius(12.5, 2.5), 10.0);
        // Zero padding leaves the parent radius unchanged.
        assert_eq!(concentric_child_radius(9.0, 0.0), 9.0);
    }

    /// PIN (REQ-440): once padding reaches/exceeds the parent radius the child
    /// is a sharp corner (`0.0`), and degenerate inputs are clamped to `0.0`.
    /// A formula that ignores padding would keep returning the parent radius
    /// here; one that lets the difference go negative would emit a negative
    /// radius.
    #[test]
    fn concentric_child_radius_clamps_at_zero() {
        // padding == parent, padding > parent.
        assert_eq!(concentric_child_radius(8.0, 8.0), 0.0);
        assert_eq!(concentric_child_radius(5.0, 20.0), 0.0);
        // Negative parent radius / negative padding.
        assert_eq!(concentric_child_radius(-4.0, 1.0), 0.0);
        assert_eq!(concentric_child_radius(10.0, -3.0), 0.0);
        // Non-finite inputs: NaN and both infinities.
        assert_eq!(concentric_child_radius(f32::NAN, 8.0), 0.0);
        assert_eq!(concentric_child_radius(16.0, f32::NAN), 0.0);
        assert_eq!(concentric_child_radius(f32::INFINITY, 8.0), 0.0);
        assert_eq!(concentric_child_radius(f32::NEG_INFINITY, 8.0), 0.0);
        assert_eq!(concentric_child_radius(16.0, f32::INFINITY), 0.0);
    }
}
