//! Micro-interaction math: press scale + pointer glow (REQ-430).
//!
//! Two one-line modifiers are planned for buttons and cards:
//! `.press_scale(0.97)` sinks a control slightly while pressed and springs it
//! back on release, while `.pointer_glow(color:, radius:, intensity:)` paints
//! a soft radial light that follows the pointer (Fluent Reveal / macOS style).
//! This module holds only the deterministic, finite-safe numeric primitives
//! those effects need:
//!
//! - [`press_scale`] maps a normalized press `progress` onto a scale factor
//!   between `1.0` (idle) and a configured `min_scale` (fully pressed).
//! - [`pointer_glow_alpha`] turns a pointer-to-pixel distance into an alpha in
//!   `0.0..=max_alpha` with a linear radial falloff that reaches zero at the
//!   glow radius.
//!
//! Both helpers are pure transforms: no widget state, no pointer tracking, no
//! rendering. The `.ame` modifiers, press/move event plumbing, tween binding,
//! and paint path that feeds these outputs into the renderer are all pending,
//! so nothing in the widget renderer consults them yet — only the unit tests
//! below do.
#![allow(dead_code)] // modifier / event / paint wiring pending; tests consume this today

/// Scale factor for a press interaction at `progress`.
///
/// Semantics:
/// - `progress == 0.0` (idle) yields exactly `1.0` (unscaled).
/// - `progress == 1.0` (fully pressed) yields exactly `min_scale`.
/// - `progress` is clamped to `0.0..=1.0`, so an out-of-range value saturates
///   at the matching endpoint instead of overshooting (no elastic bounce here
///   — the spring return lives in the tween layer).
/// - Interpolation is linear and monotonic in `progress`: with the usual
///   `min_scale < 1.0` the result decreases from `1.0` toward `min_scale`.
///   A `min_scale > 1.0` grows the control instead, still monotonically.
/// - Any non-finite input fails closed to `1.0` (the unpressed rest state), so
///   a bad press progress can never leave a control visually stuck down.
/// - The interpolation is computed in `f64` so extreme `f32` inputs cannot
///   overflow and poison the result with `NaN`.
///
/// This is a pure function: no state, no rendering, no view-tree mutation.
pub(crate) fn press_scale(progress: f32, min_scale: f32) -> f32 {
    if !progress.is_finite() || !min_scale.is_finite() {
        return 1.0;
    }

    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0 {
        return 1.0;
    }
    if p >= 1.0 {
        return min_scale;
    }

    let lo = f64::from(min_scale).min(1.0);
    let hi = f64::from(min_scale).max(1.0);
    let scale = 1.0 + f64::from(p) * (f64::from(min_scale) - 1.0);
    scale.clamp(lo, hi) as f32
}

/// Alpha of a radial pointer glow at `distance` from the pointer.
///
/// Uses a linear falloff: the glow is brightest at the pointer (`distance ==
/// 0.0`) and fades to nothing at the rim (`distance >= radius`).
///
/// Semantics:
/// - At the center (`distance == 0.0`) the result is `max_alpha`.
/// - At the edge and beyond (`distance >= radius`) the result is `0.0`.
/// - A negative `distance` has no physical meaning and is treated as the
///   center (clamped to `0.0`), yielding `max_alpha`.
/// - The result is clamped to `0.0..=max_alpha`; a negative `max_alpha` is
///   clamped to `0.0` (no glow).
/// - A non-finite input, or a `radius <= 0.0` (no falloff band), fails closed
///   to `0.0` so an invalid geometry can never light up a widget.
/// - Computation happens in `f64` to avoid `f32` overflow at extreme values.
///
/// This is a pure function, mirroring [`press_scale`].
pub(crate) fn pointer_glow_alpha(distance: f32, radius: f32, max_alpha: f32) -> f32 {
    if !distance.is_finite() || !radius.is_finite() || !max_alpha.is_finite() || radius <= 0.0 {
        return 0.0;
    }

    let d = f64::from(distance.max(0.0));
    let r = f64::from(radius);
    let a = f64::from(max_alpha.max(0.0));
    if d >= r {
        return 0.0;
    }

    let alpha = a * (1.0 - d / r);
    alpha.clamp(0.0, a) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-430): the two press endpoints are exact — idle is unscaled and
    /// fully pressed is the configured `min_scale` (the `.press_scale(0.97)`
    /// example from the request).
    #[test]
    fn press_scale_endpoints() {
        assert_eq!(press_scale(0.0, 0.97), 1.0);
        assert_eq!(press_scale(1.0, 0.97), 0.97);
        assert_eq!(press_scale(0.0, 0.5), 1.0);
        assert_eq!(press_scale(1.0, 0.5), 0.5);
    }

    /// PIN (REQ-430): press progress saturates outside `0.0..=1.0` and the
    /// midpoint interpolates linearly between the endpoints.
    #[test]
    fn press_scale_clamps_progress() {
        assert_eq!(press_scale(-2.0, 0.97), 1.0);
        assert_eq!(press_scale(5.0, 0.97), 0.97);
        let mid = press_scale(0.5, 0.8);
        assert!(
            (mid - 0.9).abs() < 1e-6,
            "midpoint of 1.0 -> 0.8 should be 0.9, got {mid}"
        );
    }

    /// PIN (REQ-430): for the usual `min_scale < 1.0`, pressing monotonically
    /// shrinks the control — no frame of the press can grow back.
    #[test]
    fn press_scale_is_monotonic() {
        let mut previous = 1.0_f32;
        for step in 1..=20 {
            let progress = step as f32 / 20.0;
            let scale = press_scale(progress, 0.9);
            assert!(
                scale <= previous,
                "scale must be non-increasing at p={progress}: {scale} > {previous}"
            );
            previous = scale;
        }
    }

    /// PIN (REQ-430): non-finite press progress or scale fails closed to the
    /// unpressed rest value `1.0`.
    #[test]
    fn press_scale_finite_safety() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(press_scale(bad, 0.97), 1.0);
            assert_eq!(press_scale(0.5, bad), 1.0);
        }
    }

    /// PIN (REQ-430): the glow is brightest at the pointer, halves at half the
    /// radius, and is fully gone at the rim and beyond.
    #[test]
    fn pointer_glow_center_edge_out_of_range() {
        assert_eq!(pointer_glow_alpha(0.0, 10.0, 0.6), 0.6);
        let half = pointer_glow_alpha(5.0, 10.0, 0.6);
        assert!(
            (half - 0.3).abs() < 1e-6,
            "half-radius alpha should be half the maximum, got {half}"
        );
        assert_eq!(pointer_glow_alpha(10.0, 10.0, 0.6), 0.0);
        assert_eq!(pointer_glow_alpha(25.0, 10.0, 0.6), 0.0);
    }

    /// PIN (REQ-430): alpha is clamped into `0.0..=max_alpha`; negative
    /// distances count as the center, and negative intensity means no glow.
    #[test]
    fn pointer_glow_clamps_alpha() {
        assert_eq!(pointer_glow_alpha(-3.0, 10.0, 0.4), 0.4);
        assert_eq!(pointer_glow_alpha(1.0, 10.0, -0.4), 0.0);
        assert_eq!(pointer_glow_alpha(0.0, 10.0, 3.0), 3.0);
    }

    /// PIN (REQ-430): non-finite geometry/intensity and a non-positive radius
    /// fail closed to zero alpha — no glow can leak from invalid input.
    #[test]
    fn pointer_glow_finite_safety() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(pointer_glow_alpha(bad, 10.0, 0.5), 0.0);
            assert_eq!(pointer_glow_alpha(1.0, bad, 0.5), 0.0);
            assert_eq!(pointer_glow_alpha(1.0, 10.0, bad), 0.0);
        }
        assert_eq!(pointer_glow_alpha(1.0, 0.0, 0.5), 0.0);
        assert_eq!(pointer_glow_alpha(1.0, -4.0, 0.5), 0.0);
    }
}
