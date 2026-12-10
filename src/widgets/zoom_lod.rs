//! Zoom-linked declarative LOD visibility predicate (REQ-463).
//!
//! An infinite canvas or node graph zooms out until fine text and input
//! controls stop being legible. `ZoomLOD(min_scale:, max_scale:)` gates a
//! node's detailed child branch on the current zoom scale: inside the band
//! the full subtree is painted and hit-tested, outside it only a cheap
//! placeholder (a colored frame / simplified node) remains.
//!
//! The pure predicate lives here; the DSL-facing `View`/`ViewKind` wrapper,
//! paint branch selection, and hit-test filtering are wired through
//! `WidgetRenderer` (see `zoom_lod_scale` and `zoom_lod_hidden_details`).

#![allow(dead_code)] // some Option-bound helpers are only used by tests today

/// DSL default lower bound, shared with the parser so the documented
/// `ZoomLod(...)` defaults and the renderer predicate cannot drift apart.
pub(crate) const DEFAULT_MIN_SCALE: f32 = 0.5;
/// DSL default upper bound, shared with the parser.
pub(crate) const DEFAULT_MAX_SCALE: f32 = 2.0;

/// Shared inclusive-band test. Both endpoints are inclusive; every non-finite
/// scale fails closed so an invalid zoom can never reveal detail.
fn in_band(scale: f32, min_scale: Option<f32>, max_scale: Option<f32>) -> bool {
    if !scale.is_finite() {
        return false;
    }
    min_scale.is_none_or(|min| scale >= min) && max_scale.is_none_or(|max| scale <= max)
}

/// Whether a `ZoomLOD` container's detailed branch is visible at `scale`.
///
/// This is the canonical predicate used by both the paint walk and the
/// hit-test path. Bounds are inclusive (`min <= scale <= max`); a non-finite
/// scale fails closed. Pure: no state, no rendering, no tree mutation.
pub(crate) fn lod_allows(min_scale: f32, max_scale: f32, scale: f32) -> bool {
    in_band(scale, Some(min_scale), Some(max_scale))
}

/// Optional-bound form retained for hosts that leave one side unbounded.
/// `None` means unbounded on that side; with both bounds absent every finite
/// scale is allowed.
pub(crate) fn zoom_lod_visible(scale: f32, min_scale: Option<f32>, max_scale: Option<f32>) -> bool {
    in_band(scale, min_scale, max_scale)
}

impl crate::widgets::WidgetRenderer {
    /// Sets the declarative zoom scale used by every `ZoomLOD` branch in the
    /// current tree. Hosts driving an infinite canvas call this whenever their
    /// zoom changes; changing it invalidates both layout and the paint cache so
    /// the visible branch is re-selected on the next draw.
    pub fn set_zoom_lod_scale(&mut self, scale: f32) {
        if self.zoom_lod_scale.to_bits() != scale.to_bits() {
            self.zoom_lod_scale = scale;
            // Branch visibility affects which child is laid out (display) and
            // which hit targets are registered, so neither cache may be reused.
            self.layout_tree_valid = false;
            self.invalidate_paint_cache();
        }
    }

    /// Current declarative zoom scale.
    pub fn zoom_lod_scale(&self) -> f32 {
        self.zoom_lod_scale
    }

    /// Records the branch selected for one `ZoomLOD` node during paint so the
    /// hit-test path can consult the same decision.
    pub(crate) fn record_zoom_lod_branch(
        &mut self,
        identity: &crate::view::NodePath,
        show_detail: bool,
    ) {
        if show_detail {
            self.zoom_lod_hidden_details.retain(|path| path != identity);
        } else if !self.zoom_lod_hidden_details.contains(identity) {
            self.zoom_lod_hidden_details.push(identity.clone());
        }
    }

    /// Whether `identity` lives under a `ZoomLOD` detail branch that the last
    /// paint hid. Consulted by the renderer's hit-test entry points.
    pub(crate) fn zoom_lod_detail_hidden(&self, identity: &crate::view::NodePath) -> bool {
        self.zoom_lod_hidden_details
            .iter()
            .any(|hidden| hidden == identity || hidden.is_ancestor_of(identity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-463): `lod_allows` endpoints are inclusive, the band is
    /// contiguous, and out-of-band scales (including strictly below `min`)
    /// hide the detail branch. This is the core request contract.
    #[test]
    fn lod_allows_inclusive_band_and_out_of_range() {
        assert!(lod_allows(0.5, 2.0, 0.5), "min is inclusive");
        assert!(lod_allows(0.5, 2.0, 2.0), "max is inclusive");
        assert!(lod_allows(0.5, 2.0, 1.25), "inside the band is visible");
        assert!(
            !lod_allows(0.5, 2.0, 0.49),
            "scale < min_scale must hide detail"
        );
        assert!(
            !lod_allows(0.5, 2.0, 2.01),
            "scale > max_scale hides detail"
        );
    }

    /// PIN (REQ-463): the DSL's default band hides detail below `min_scale`,
    /// shows it inside the band, and hides it above `max_scale`. This is the
    /// exact policy a declarative `ZoomLod` node lowers into.
    #[test]
    fn lod_allows_dsl_default_band_below_inside_above() {
        let (min, max) = (DEFAULT_MIN_SCALE, DEFAULT_MAX_SCALE);
        assert!(
            !lod_allows(min, max, min - 0.01),
            "below the band hides detail"
        );
        assert!(lod_allows(min, max, 1.0), "inside the band shows detail");
        assert!(lod_allows(min, max, min), "min endpoint is inclusive");
        assert!(lod_allows(min, max, max), "max endpoint is inclusive");
        assert!(
            !lod_allows(min, max, max + 0.01),
            "above the band hides detail"
        );
    }

    /// PIN (REQ-463): invalid zoom scales never reveal detail.
    #[test]
    fn lod_allows_non_finite_fails_closed() {
        for scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!lod_allows(0.5, 2.0, scale));
        }
    }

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
