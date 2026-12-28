//! REQ-436: Dynamic-Island-style anchored popover morph — pure rect math.
//!
//! An anchored popover starts as the small rectangle of the control that
//! opened it (the *anchor*) and grows into its final, larger rectangle (the
//! *expanded* box). The two rectangles often share an edge or corner, but this
//! slice does not care: it treats both as plain `[x, y, w, h]` tuples and morphs
//! one into the other by interpolating all four components with a single
//! progress value.
//!
//! The intended composition is:
//!
//! ```text
//! let p = popover_phase(elapsed_ms, duration_ms, opening);
//! let rect = interpolate_rect(anchor, expanded, p);
//! ```
//!
//! [`popover_phase`] produces a `0..=1` eased progress — `0` means "collapsed
//! onto the anchor", `1` means "fully expanded" — and [`interpolate_rect`]
//! maps it to the rectangle the popover occupies on this frame. Opening walks
//! `anchor -> expanded`; closing runs the same geometric path backwards
//! (`expanded -> anchor`), which is what gives the "sucked back into the
//! trigger" look.
//!
//! This is the math-only slice. The view/DSL nodes, the per-popover timing
//! record, and the paint binding that consumes these values are all pending,
//! so nothing in the renderer consults these helpers yet — only the unit
//! tests below do.
#![allow(dead_code)] // view / paint wiring pending; tests consume this today

/// Linear progress through a morph's time window, in `[0, 1]`.
///
/// `0` at `elapsed_ms == 0`, rising linearly to `1` at `elapsed_ms ==
/// duration_ms`, and pinned to `1` afterwards. A zero duration is
/// instantaneous (always `1`). The ratio is computed in `f64` and clamped
/// before narrowing to `f32`, and no `elapsed_ms + duration_ms` sum is ever
/// formed, so large `u64` timestamps cannot wrap or round outside the range.
fn linear_progress(elapsed_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 || elapsed_ms >= duration_ms {
        return 1.0;
    }
    let t = elapsed_ms as f64 / duration_ms as f64;
    (t as f32).clamp(0.0, 1.0)
}

/// Smoothstep easing: `t²(3 - 2t)`, monotonically increasing on `[0, 1]` with
/// exactly `0 -> 0` and `1 -> 1`. Input is assumed already clamped; it is
/// symmetric (`ease(1 - t) == 1 - ease(t)`), so opening and closing mirror.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Eased progress `0..=1` of an anchored-popover morph at `elapsed_ms`.
///
/// The raw timeline position is `linear_progress(elapsed_ms, duration_ms)`.
/// When `opening` is `true` the eased value uses that position directly — the
/// morph runs `anchor -> expanded` as time advances. When `opening` is `false`
/// the position is mirrored to `1 - t` before easing, so the morph runs
/// `expanded -> anchor`: a fresh close starts fully expanded (`1.0`), passes
/// through the same eased midpoint, and collapses to the anchor (`0.0`) at the
/// deadline. Because smoothstep is symmetric, closing at time `t` equals
/// opening at time `duration_ms - t`.
///
/// The result is always finite and in `[0, 1]`; `duration_ms == 0` makes the
/// transition instantaneous (opening → `1.0`, closing → `0.0`). Pure function:
/// no state, no clock access, no mutation of inputs.
pub(crate) fn popover_phase(elapsed_ms: u64, duration_ms: u64, opening: bool) -> f32 {
    let linear = linear_progress(elapsed_ms, duration_ms);
    ease(if opening { linear } else { 1.0 - linear })
}

/// Morph `anchor -> expanded` by interpolating every component of the
/// `[x, y, w, h]` rectangle with `t` (clamped to `[0, 1]`).
///
/// `t <= 0` returns `anchor` exactly and `t >= 1` returns `expanded` exactly,
/// so the two endpoints are stable regardless of floating-point rounding;
/// interior values use the weighted form `a * (1 - t) + b * t` rather than
/// `a + (b - a) * t` to avoid overflow from a large opposite-sign difference.
///
/// Finite-safe: a non-finite `t` fails closed to `0.0` (the anchor frame), and
/// any non-finite rectangle component fails closed to `0.0` for that component,
/// so the returned rectangle is always finite. Pure function: no state, no
/// mutation of inputs.
pub(crate) fn interpolate_rect(anchor: [f32; 4], expanded: [f32; 4], t: f32) -> [f32; 4] {
    let sanitize = |rect: [f32; 4]| {
        rect.map(|value| if value.is_finite() { value } else { 0.0 })
    };
    if !t.is_finite() || t <= 0.0 {
        return sanitize(anchor);
    }
    if t >= 1.0 {
        return sanitize(expanded);
    }
    let mut out = [0.0; 4];
    for i in 0..4 {
        let a = anchor[i];
        let b = expanded[i];
        out[i] = if a.is_finite() && b.is_finite() {
            a * (1.0 - t) + b * t
        } else {
            0.0
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares with a small tolerance, used only for eased/interior values.
    fn assert_close(got: f32, want: f32, label: &str) {
        assert!(
            (got - want).abs() <= 1.0e-6,
            "{label}: got {got}, want {want}"
        );
    }

    /// PIN (REQ-436): `t = 0` is exactly the anchor and `t = 1` is exactly the
    /// expanded rectangle, component by component.
    #[test]
    fn interpolate_rect_endpoints_are_exact() {
        let anchor = [10.0, 20.0, 120.0, 40.0];
        let expanded = [-30.0, 80.0, 360.0, 200.0];

        assert_eq!(interpolate_rect(anchor, expanded, 0.0), anchor);
        assert_eq!(interpolate_rect(anchor, expanded, 1.0), expanded);
        // Out-of-range and non-finite progress clamp/fail closed to the same
        // endpoints rather than extrapolating past them.
        assert_eq!(interpolate_rect(anchor, expanded, -1.0), anchor);
        assert_eq!(interpolate_rect(anchor, expanded, 2.0), expanded);
        assert_eq!(interpolate_rect(anchor, expanded, f32::NAN), anchor);
        assert_eq!(interpolate_rect(anchor, expanded, f32::INFINITY), anchor);
        assert_eq!(
            interpolate_rect(anchor, expanded, f32::NEG_INFINITY),
            anchor
        );
    }

    /// PIN (REQ-436): at `t = 0.5` every component is the midpoint between the
    /// anchor and expanded rectangles — the morph is a component-wise lerp.
    #[test]
    fn interpolate_rect_midpoint_is_componentwise_average() {
        let anchor = [0.0, 0.0, 100.0, 40.0];
        let expanded = [200.0, 100.0, 300.0, 120.0];

        let mid = interpolate_rect(anchor, expanded, 0.5);
        assert_eq!(mid, [100.0, 50.0, 200.0, 80.0]);
        for i in 0..4 {
            assert_close(mid[i], anchor[i] + (expanded[i] - anchor[i]) * 0.5, "mid");
        }
    }

    /// PIN (REQ-436): non-finite rectangle components fail closed to `0.0`
    /// instead of poisoning the whole result with NaN/infinity.
    #[test]
    fn interpolate_rect_non_finite_components_fail_closed() {
        let anchor = [0.0, f32::NAN, 100.0, 40.0];
        let expanded = [200.0, 100.0, f32::INFINITY, 120.0];

        let mid = interpolate_rect(anchor, expanded, 0.5);
        assert!(
            mid.iter().all(|v| v.is_finite()),
            "non-finite result: {mid:?}"
        );
        assert_eq!(mid[1], 0.0);
        assert_eq!(mid[2], 0.0);
    }

    /// PIN (REQ-436): an opening morph eases from `0` (anchor) to `1`
    /// (expanded), hitting the eased midpoint at half the duration.
    #[test]
    fn popover_phase_opening_ramps_up() {
        assert_eq!(popover_phase(0, 240, true), 0.0);
        assert_close(popover_phase(120, 240, true), 0.5, "opening midpoint");
        assert_eq!(popover_phase(240, 240, true), 1.0);
        assert_eq!(popover_phase(1_000, 240, true), 1.0);

        // Monotonically increasing across the window.
        let mut previous = 0.0_f32;
        for ms in 1..=240 {
            let value = popover_phase(ms, 240, true);
            assert!(value >= previous, "opening must not decrease at {ms}ms");
            previous = value;
        }
    }

    /// PIN (REQ-436): closing reverses the opening phase — it starts fully
    /// expanded (`1.0`), eases down through the same midpoint, and ends
    /// collapsed onto the anchor (`0.0`). Smoothstep's symmetry makes the
    /// closing value at `t` equal the opening value at `duration - t`.
    #[test]
    fn popover_phase_closing_reverses_opening() {
        assert_eq!(popover_phase(0, 240, false), 1.0);
        assert_close(popover_phase(120, 240, false), 0.5, "closing midpoint");
        assert_eq!(popover_phase(240, 240, false), 0.0);

        let duration = 240;
        for ms in [0, 30, 60, 120, 180, 210, 239, 240] {
            let opening = popover_phase(ms, duration, true);
            let closing = popover_phase(ms, duration, false);
            assert_close(closing, 1.0 - opening, "closing is 1 - opening");
            assert_close(
                closing,
                popover_phase(duration - ms, duration, true),
                "closing mirrors opening in time",
            );
        }

        // Monotonically decreasing across the window.
        let mut previous = 1.0_f32;
        for ms in 1..=240 {
            let value = popover_phase(ms, 240, false);
            assert!(value <= previous, "closing must not increase at {ms}ms");
            previous = value;
        }
    }

    /// PIN (REQ-436): a zero-duration transition is instantaneous — opening
    /// lands fully expanded and closing fully collapsed.
    #[test]
    fn popover_phase_zero_duration_is_instant() {
        assert_eq!(popover_phase(0, 0, true), 1.0);
        assert_eq!(popover_phase(u64::MAX, 0, true), 1.0);
        assert_eq!(popover_phase(0, 0, false), 0.0);
        assert_eq!(popover_phase(u64::MAX, 0, false), 0.0);
    }

    /// PIN (REQ-436): the completion condition. At a mid-open frame the popover
    /// rectangle sits between the anchor and expanded boxes; a mid-close frame
    /// retraces the same midpoint, and the endpoints are the two source rects.
    #[test]
    fn mid_frame_bounds_are_interpolated_between_anchor_and_expanded() {
        let anchor = [10.0, 20.0, 120.0, 40.0];
        let expanded = [210.0, 120.0, 320.0, 160.0];
        let duration = 240;

        let frame =
            |ms, opening| interpolate_rect(anchor, expanded, popover_phase(ms, duration, opening));

        assert_eq!(frame(0, true), anchor, "opening starts on the anchor");
        assert_eq!(frame(duration, true), expanded, "opening ends expanded");
        assert_eq!(frame(0, false), expanded, "closing starts expanded");
        assert_eq!(frame(duration, false), anchor, "closing ends on the anchor");

        let expected_mid = [110.0, 70.0, 220.0, 100.0];
        assert_eq!(frame(duration / 2, true), expected_mid, "mid-open bounds");
        assert_eq!(frame(duration / 2, false), expected_mid, "mid-close bounds");

        // A quarter-open frame is strictly between anchor and expanded.
        let quarter = frame(duration / 4, true);
        for i in 0..4 {
            assert!(
                quarter[i] > anchor[i] && quarter[i] < expanded[i],
                "quarter {i}: {quarter:?}"
            );
        }
    }
}
