//! Multi-phase appearance / Stagger: pure timeline slice (REQ-429).
//!
//! A staggered appearance reveals a set of items one after another. Each item
//! gets a start time on an evenly spaced schedule, then runs its own short
//! appearance phase whose progress is sampled from a wall-clock elapsed time.
//! The sampled (linear) progress can finally be reshaped by a named easing
//! curve before a paint pass turns it into opacity / offset / scale.
//!
//! This module holds only the deterministic, finite-safe math primitives:
//!
//! - [`stagger_start`] gives the (saturating) start time of one item on the
//!   schedule.
//! - [`phase_progress`] samples one item's appearance phase as a linear `0..1`
//!   value: `0` before it starts, rising during the phase, `1` once it is over.
//! - [`eased_progress`] reshapes a linear progress value through one of the
//!   named easing curves.
//!
//! This is the math-only slice. The view/DSL nodes, the per-item records held
//! by the renderer, and the paint binding that consumes these values are all
//! pending, so nothing in the renderer consults these helpers yet — only the
//! unit tests below do.
#![allow(dead_code)] // view / paint wiring pending; tests consume this today

/// Start time of item `index` on a stagger schedule.
///
/// Item `i` (zero-based) begins at `base_ms + i * interval_ms`, so a run of
/// indices produces evenly spaced timestamps beginning at `base_ms` itself.
///
/// All arithmetic is saturating: neither the `i * interval_ms` product nor the
/// final addition can wrap a `u64` back to a small value, so the schedule stays
/// monotonic even at extreme inputs. Degenerate cases:
/// - `interval_ms == 0` → every item starts at `base_ms` (simultaneous reveal).
/// - `index == 0` → `base_ms`.
///
/// Pure function: no state, no clock access, no mutation of inputs.
pub(crate) fn stagger_start(index: usize, interval_ms: u64, base_ms: u64) -> u64 {
    let offset = (index as u64).saturating_mul(interval_ms);
    base_ms.saturating_add(offset)
}

/// Linear progress through one appearance phase.
///
/// Given the current `elapsed_ms`, the item's `start_ms` and the phase
/// `duration_ms`, returns:
///
/// - exactly `0.0` before the phase starts (`elapsed_ms < start_ms`),
/// - a value in `[0, 1)` that rises linearly with the time spent inside the
///   phase, i.e. `(elapsed_ms - start_ms) / duration_ms`, while it runs,
/// - exactly `1.0` once the phase ends (`elapsed_ms >= start_ms + duration_ms`).
///
/// The "before" check is done by comparing `elapsed_ms < start_ms` and the
/// in-phase remainder by a saturating subtraction, so the `start_ms +
/// duration_ms` sum is never formed and cannot overflow `u64`. A zero
/// `duration_ms` makes the phase instantaneous: `0.0` before `start_ms`, `1.0`
/// at and after it. The ratio is computed in `f64` and clamped to `[0, 1]`
/// before narrowing to `f32`, so large-but-valid timestamps cannot round
/// outside the range.
///
/// Pure function: no state, no clock access, no mutation of inputs.
pub(crate) fn phase_progress(elapsed_ms: u64, start_ms: u64, duration_ms: u64) -> f32 {
    if elapsed_ms < start_ms {
        return 0.0;
    }
    let into = elapsed_ms.saturating_sub(start_ms);
    if into >= duration_ms {
        // Also covers `duration_ms == 0`: an instantaneous phase is complete
        // the moment it is reached. Return the exact endpoint, not a rounded
        // ratio, so no residual can survive.
        return 1.0;
    }
    // `duration_ms > 0` here (we returned otherwise), so the division is safe.
    let t = into as f64 / duration_ms as f64;
    (t as f32).clamp(0.0, 1.0)
}

/// Reshape a linear progress value through a named easing curve.
///
/// Supported names (matched exactly):
/// - `"linear"` (and any unrecognized name) → identity, `t`.
/// - `"ease_in"` → quadratic ease-in, `t²`.
/// - `"ease_out"` → quadratic ease-out, `1 - (1 - t)²`.
/// - `"ease_in_out"` → smoothstep, `t²(3 - 2t)`.
///
/// Every curve maps `0.0 -> 0.0` and `1.0 -> 1.0` and is monotonic
/// non-decreasing on `[0, 1]`; interior inputs stay strictly inside `(0, 1)`.
/// Inputs outside `[0, 1]` are clamped first, so the endpoints are stable. A
/// non-finite `t` fails closed to `0.0`. An unknown easing name falls back to
/// the identity (linear) curve, which keeps the result finite and monotonic.
///
/// Pure function: no state, no rounding mode dependence, no mutation of inputs.
pub(crate) fn eased_progress(t: f32, easing: &str) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let t = t.clamp(0.0, 1.0);
    match easing {
        "ease_in" => t * t,
        "ease_out" => {
            let u = 1.0 - t;
            1.0 - u * u
        }
        "ease_in_out" => t * t * (3.0 - 2.0 * t),
        // "linear" and any unrecognized name resolve to the identity curve.
        _ => t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-429): stagger starts begin at `base_ms` and are evenly spaced
    /// by `interval_ms` for every item.
    #[test]
    fn stagger_starts_are_evenly_spaced() {
        assert_eq!(stagger_start(0, 80, 200), 200);
        assert_eq!(stagger_start(1, 80, 200), 280);
        assert_eq!(stagger_start(2, 80, 200), 360);

        let starts = (0..5)
            .map(|i| stagger_start(i, 25, 1_000))
            .collect::<Vec<_>>();
        assert_eq!(starts, vec![1_000, 1_025, 1_050, 1_075, 1_100]);
        assert!(
            starts.windows(2).all(|w| w[1] - w[0] == 25),
            "starts must be evenly spaced: {starts:?}"
        );

        // A zero interval reveals everything simultaneously at the base time.
        assert_eq!(stagger_start(7, 0, 40), 40);
    }

    /// PIN (REQ-429): saturating arithmetic keeps the schedule monotonic at
    /// extreme inputs — timestamps never wrap back to a small value.
    #[test]
    fn stagger_start_saturates_at_extremes() {
        assert_eq!(stagger_start(0, u64::MAX, 10), 10);
        assert_eq!(stagger_start(1, u64::MAX, 10), u64::MAX);
        assert_eq!(stagger_start(usize::MAX, u64::MAX, 10), u64::MAX);

        let starts = (0..4)
            .map(|i| stagger_start(i, u64::MAX, 10))
            .collect::<Vec<_>>();
        assert!(
            starts.windows(2).all(|w| w[0] <= w[1]),
            "schedule must stay monotonic: {starts:?}"
        );
    }

    /// PIN (REQ-429): phase progress is exactly 0 before the start, rises
    /// linearly during the phase, and is exactly 1 at and after the deadline.
    #[test]
    fn phase_progress_before_during_after() {
        // Before start -> exactly zero.
        assert_eq!(phase_progress(99, 100, 200), 0.0);
        assert_eq!(phase_progress(0, 100, 200), 0.0);

        // At the start -> zero; through the middle -> linear fraction.
        assert_eq!(phase_progress(100, 100, 200), 0.0);
        assert_eq!(phase_progress(150, 100, 200), 0.25);
        assert_eq!(phase_progress(200, 100, 200), 0.5);
        assert_eq!(phase_progress(250, 100, 200), 0.75);

        // At and after the deadline -> exactly one.
        assert_eq!(phase_progress(300, 100, 200), 1.0);
        assert_eq!(phase_progress(500, 100, 200), 1.0);

        // A zero-duration phase is instantaneous: 0 before, 1 at/after start.
        assert_eq!(phase_progress(9, 10, 0), 0.0);
        assert_eq!(phase_progress(10, 10, 0), 1.0);
    }

    /// PIN (REQ-429): phase progress stays finite and monotonic even when the
    /// `start_ms + duration_ms` window would overflow a `u64`.
    #[test]
    fn phase_progress_handles_large_timestamps() {
        let start = u64::MAX - 50;
        assert_eq!(phase_progress(start - 1, start, 100), 0.0);
        assert_eq!(phase_progress(start, start, 100), 0.0);
        let mid = phase_progress(start + 50, start, 100);
        assert!(mid > 0.0 && mid < 1.0, "mid-phase: {mid}");
        // The deadline (start + duration) exceeds u64::MAX here, so even the
        // largest representable timestamp is still mid-phase — no wraparound.
        assert_eq!(phase_progress(u64::MAX, start, 100), 0.5);
    }

    /// PIN (REQ-429): every easing curve hits both endpoints exactly and is
    /// monotonic non-decreasing across its domain; interior values stay inside
    /// `(0, 1)`.
    #[test]
    fn easing_endpoints_and_monotonic() {
        for name in ["linear", "ease_in", "ease_out", "ease_in_out"] {
            assert_eq!(eased_progress(0.0, name), 0.0, "{name} at 0");
            assert_eq!(eased_progress(1.0, name), 1.0, "{name} at 1");

            let mut previous = 0.0_f32;
            for step in 1..100 {
                let t = step as f32 / 100.0;
                let value = eased_progress(t, name);
                assert!(
                    value >= previous,
                    "{name} must be non-decreasing at t={t}: {value} < {previous}"
                );
                assert!(
                    value > 0.0 && value < 1.0,
                    "{name} interior must stay in (0, 1) at t={t}: {value}"
                );
                previous = value;
            }
            assert!(previous > 0.0 && previous < 1.0, "{name} approaches 1");
        }
    }

    /// PIN (REQ-429): the named curves have their expected shapes — ease-in
    /// lags the linear midpoint, ease-out leads it, and smoothstep matches it.
    #[test]
    fn easing_curve_shapes() {
        let mid = 0.5;
        let linear = eased_progress(mid, "linear");
        let ease_in = eased_progress(mid, "ease_in");
        let ease_out = eased_progress(mid, "ease_out");
        let smooth = eased_progress(mid, "ease_in_out");

        assert_eq!(linear, 0.5);
        assert_eq!(smooth, 0.5, "smoothstep is symmetric about the midpoint");
        assert!(ease_in < linear, "ease_in lags: {ease_in}");
        assert!(ease_out > linear, "ease_out leads: {ease_out}");
        // ease-in and ease-out are reflections of each other.
        assert!((ease_in + ease_out - 1.0).abs() < 1.0e-6);
    }

    /// PIN (REQ-429): easing is finite-safe and clamps out-of-range inputs;
    /// unknown names fall back to the identity curve.
    #[test]
    fn easing_finite_safe_and_fallback() {
        assert_eq!(eased_progress(-2.0, "linear"), 0.0);
        assert_eq!(eased_progress(2.0, "ease_in"), 1.0);
        assert_eq!(eased_progress(f32::NAN, "ease_in_out"), 0.0);
        assert_eq!(eased_progress(f32::INFINITY, "linear"), 0.0);
        assert_eq!(eased_progress(f32::NEG_INFINITY, "ease_out"), 0.0);
        assert_eq!(eased_progress(0.4, "not_an_easing"), 0.4);
    }
}
