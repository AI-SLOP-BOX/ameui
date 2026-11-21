//! Zoom-linked declarative LOD visibility predicate (REQ-463).
//!
//! An infinite canvas or node graph zooms out until fine text and input
//! controls stop being legible. `ZoomLOD(min_scale:, max_scale:)` is meant to
//! gate a node's detailed child branch on the current zoom scale: inside the
//! band the full subtree is painted and hit-tested, outside it only a cheap
//! placeholder (a colored frame / simplified node) remains.
//!
//! This is the pure visibility-predicate slice only. The DSL node, view-tree
//! pruning, paint path, and proxy/hit-test wiring are all pending, so nothing
//! in the renderer consults this function yet; only the unit tests below do.
#![allow(dead_code)] // DSL/view-tree/proxy wiring pending; tests consume this today

/// Whether a `ZoomLOD` container's detailed branch is visible at `scale`.
///
/// Semantics:
/// - Both bounds are **inclusive**: the branch is visible when
///   `scale >= min_scale` and `scale <= max_scale`.
/// - A `None` bound is unbounded on that side. With both bounds absent every
///   finite scale is visible.
/// - A non-finite `scale` (NaN, `+∞`, `-∞`) is never visible. Comparing such a
///   scale against a bound has no meaningful answer, so the predicate fails
///   closed rather than letting an invalid zoom level reveal detail.
/// - Bounds use ordinary `f32` ordering. An infinite bound acts as a relaxed
///   one-sided constraint; a NaN bound compares false against every finite
///   scale and therefore hides the branch.
///
/// This is a pure function: no state, no rendering, no view-tree mutation.
pub(crate) fn zoom_lod_visible(scale: f32, min_scale: Option<f32>, max_scale: Option<f32>) -> bool {
    if !scale.is_finite() {
        return false;
    }
    min_scale.is_none_or(|min| scale >= min) && max_scale.is_none_or(|max| scale <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-463): scales strictly inside the band, plus both exact
    /// endpoints, are visible — the bounds are inclusive, not exclusive.
    #[test]
    fn in_range_and_endpoints_are_visible() {
        assert!(zoom_lod_visible(1.0, Some(0.5), Some(2.0)));
        assert!(
            zoom_lod_visible(0.5, Some(0.5), Some(2.0)),
            "min is inclusive"
        );
        assert!(
            zoom_lod_visible(2.0, Some(0.5), Some(2.0)),
            "max is inclusive"
        );
    }

    /// PIN (REQ-463): zooming out below `min_scale` or zooming in past
    /// `max_scale` hides the detailed branch. This is the core LOD contract
    /// from the request (`scale < min_scale` skips the detail branch).
    #[test]
    fn out_of_range_is_hidden() {
        assert!(!zoom_lod_visible(0.49, Some(0.5), Some(2.0)), "below min");
        assert!(!zoom_lod_visible(2.01, Some(0.5), Some(2.0)), "above max");
    }

    /// PIN (REQ-463): one-sided bounds leave the other side unconstrained,
    /// and with no bounds at all every finite scale is visible.
    #[test]
    fn one_sided_and_absent_bounds() {
        assert!(
            zoom_lod_visible(100.0, Some(0.5), None),
            "min-only has no ceiling"
        );
        assert!(
            !zoom_lod_visible(0.4, Some(0.5), None),
            "min-only still has a floor"
        );
        assert!(
            zoom_lod_visible(0.01, None, Some(2.0)),
            "max-only has no floor"
        );
        assert!(
            !zoom_lod_visible(3.0, None, Some(2.0)),
            "max-only still has a ceiling"
        );
        assert!(zoom_lod_visible(0.0, None, None));
        assert!(zoom_lod_visible(1e12, None, None));
    }

    /// PIN (REQ-463): NaN and both infinities fail closed — an invalid zoom
    /// scale must never reveal detail, with or without bounds.
    #[test]
    fn non_finite_scale_is_hidden() {
        for scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!zoom_lod_visible(scale, Some(0.5), Some(2.0)));
            assert!(!zoom_lod_visible(scale, None, None));
            assert!(!zoom_lod_visible(scale, Some(0.5), None));
            assert!(!zoom_lod_visible(scale, None, Some(2.0)));
        }
    }
}
