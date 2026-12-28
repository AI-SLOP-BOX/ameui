//! REQ-428 — scroll-driven animation progress and derived driven values.
//!
//! Scroll-driven animations need two pure numeric steps that run every frame
//! without a round trip to the widget/renderer layer:
//!
//! 1. [`ScrollProgress`] turns a `ScrollView` pixel `offset` into a normalized
//!    `0.0..=1.0` progress over a configured `[start, end]` offset range.
//! 2. [`DrivenValue`] maps that progress onto a concrete property (header
//!    shrink, blur radius, title opacity, parallax translation, ...) with an
//!    easing curve, clamping both the progress and the resulting value.
//!
//! [`ScrollProgress::drive`] composes the two in one call: given a raw scroll
//! offset it returns the eased, clamped derived value. Everything here is
//! deterministic, finite-safe `f64` math surfaced as `f32`; there is no view
//! tree, no event plumbing and no paint state.
//!
//! Residual (intentional): this is the pure algorithm slice only. The
//! `.scroll_driven(...)` modifier in `.ame`/`View`, the `ScrollView` offset
//! plumbing and the paint binding for transform / opacity / blur are all still
//! pending — no renderer call site consults this module yet, only the pins
//! below do. (An older free-function slice lives in
//! `widgets::scroll_progress`; this module is the reusable, struct-based
//! top-level slice with easing and a combined drive API.)

/// Easing curve applied to normalized progress before a value is driven.
///
/// Every curve maps `0.0 -> 0.0` and `1.0 -> 1.0`, stays within that range
/// (no overshoot) and is monotonic non-decreasing on `0.0..=1.0`. They differ
/// strictly in between, which lets the pins prove a real curve is in use
/// instead of a straight-line stub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrivenEasing {
    /// Straight-line interpolation (`t`) — the no-easing case.
    Linear,
    /// Quadratic ease-in (`t^2`) — slow start, fast finish.
    EaseIn,
    /// Quadratic ease-out (`1 - (1 - t)^2`) — fast start, soft settle.
    EaseOut,
    /// `3t^2 - 2t^3` — symmetric soft start and finish (the default).
    #[default]
    Smoothstep,
}

impl DrivenEasing {
    /// Sample the curve at normalized `t`, returning a finite value in `0..=1`.
    ///
    /// `t` is clamped to `0.0..=1.0`; a non-finite `t` fails closed to `0.0`
    /// (the unscrolled rest state), so a bad offset can never leave a driven
    /// property stuck at a non-rest value.
    pub fn sample(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        let y = match self {
            DrivenEasing::Linear => t,
            DrivenEasing::EaseIn => t * t,
            DrivenEasing::EaseOut => t * (2.0 - t),
            DrivenEasing::Smoothstep => t * t * (3.0 - 2.0 * t),
        };
        y.clamp(0.0, 1.0)
    }
}

/// Declarative mapping from normalized progress to a concrete scalar value.
///
/// `from` is the value at progress `0` (the rest state) and `to` the value at
/// progress `1`. A decreasing band (`from > to`, e.g. a header shrinking from
/// `64.0` to `24.0`) and an increasing band (`from < to`, e.g. blur growing
/// from `0.0` to `12.0`) are both supported and stay monotonic. Non-finite
/// endpoints are normalized to `0.0` at construction so a driven value is
/// always well-defined.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrivenValue {
    /// Value at progress `0` (the unscrolled rest state).
    pub from: f32,
    /// Value at progress `1` (the fully-scrolled state).
    pub to: f32,
    /// Easing curve applied to progress before interpolation.
    pub easing: DrivenEasing,
}

impl DrivenValue {
    /// Build a value with the default [`DrivenEasing::Smoothstep`] easing.
    pub fn new(from: f32, to: f32) -> Self {
        Self::with_easing(from, to, DrivenEasing::default())
    }

    /// Build a value with an explicit easing curve. Non-finite endpoints fail
    /// closed to `0.0`.
    pub fn with_easing(from: f32, to: f32, easing: DrivenEasing) -> Self {
        Self {
            from: if from.is_finite() { from } else { 0.0 },
            to: if to.is_finite() { to } else { 0.0 },
            easing,
        }
    }

    /// Eased, clamped progress in `0.0..=1.0` for a raw `progress`.
    pub fn eased_progress(&self, progress: f32) -> f32 {
        self.easing.sample(progress)
    }

    /// Derived value at raw normalized `progress`.
    ///
    /// Progress is eased and clamped to `0..=1`, then linearly interpolated
    /// `from -> to`. The result is clamped between the two endpoints so no
    /// easing or rounding can overshoot them. The math runs in `f64` so extreme
    /// `f32` inputs cannot overflow into `NaN`. A non-finite `progress` fails
    /// closed to `from` (the rest state).
    pub fn value_at(&self, progress: f32) -> f32 {
        let from = if self.from.is_finite() {
            self.from
        } else {
            0.0
        };
        let to = if self.to.is_finite() { self.to } else { from };
        if !progress.is_finite() {
            return from;
        }
        let eased = f64::from(self.eased_progress(progress));
        let from = f64::from(from);
        let to = f64::from(to);
        let value = from + eased * (to - from);
        value.clamp(from.min(to), from.max(to)) as f32
    }
}

/// A normalized scroll-progress range over a `ScrollView` offset axis.
///
/// `start` is the offset at which progress is `0.0` and `end` the offset at
/// which it is `1.0`. Reversed ranges (`end < start`) are supported: progress
/// still runs from `0.0` at `start` to `1.0` at `end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollProgress {
    /// Scroll offset corresponding to progress `0.0`.
    pub start: f32,
    /// Scroll offset corresponding to progress `1.0`.
    pub end: f32,
}

impl ScrollProgress {
    /// Build a progress range from its two endpoint offsets.
    pub fn new(start: f32, end: f32) -> Self {
        Self { start, end }
    }

    /// Whether the range is usable: both endpoints finite and distinct.
    ///
    /// A zero-length or non-finite range has no extent and always reports
    /// progress `0.0` from [`ScrollProgress::at`].
    pub fn is_valid(&self) -> bool {
        self.start.is_finite() && self.end.is_finite() && self.start != self.end
    }

    /// Normalized `0.0..=1.0` progress for a raw scroll `offset`.
    ///
    /// Offsets at or before `start` give `0.0`, at or after `end` give `1.0`;
    /// values in between interpolate linearly. A degenerate or non-finite
    /// range, or a non-finite `offset`, fails closed to `0.0`. Computation uses
    /// `f64` so large-but-finite `f32` endpoints cannot overflow and poison the
    /// result with `NaN`.
    pub fn at(&self, offset: f32) -> f32 {
        if !self.is_valid() || !offset.is_finite() {
            return 0.0;
        }
        let t = (f64::from(offset) - f64::from(self.start))
            / (f64::from(self.end) - f64::from(self.start));
        t.clamp(0.0, 1.0) as f32
    }

    /// Drive a [`DrivenValue`] directly from a raw scroll `offset`.
    ///
    /// This is the one-call form a scroll-driven property would use: offset ->
    /// normalized progress -> eased, clamped value. It composes [`Self::at`]
    /// with [`DrivenValue::value_at`].
    pub fn drive(&self, value: &DrivenValue, offset: f32) -> f32 {
        value.value_at(self.at(offset))
    }
}

impl Default for ScrollProgress {
    fn default() -> Self {
        Self::new(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    /// PIN (REQ-428): the offset axis is normalized linearly — midpoint maps to
    /// 0.5 — and reversed ranges still run 0 at `start` to 1 at `end`.
    #[test]
    fn pin_scroll_progress_normalizes() {
        let p = ScrollProgress::new(0.0, 10.0);
        assert_eq!(p.at(0.0), 0.0);
        assert_eq!(p.at(5.0), 0.5);
        assert_eq!(p.at(10.0), 1.0);
        let negative = ScrollProgress::new(-10.0, 0.0);
        assert_eq!(negative.at(-5.0), 0.5);
        let reversed = ScrollProgress::new(100.0, 0.0);
        assert_eq!(reversed.at(100.0), 0.0);
        assert_eq!(reversed.at(50.0), 0.5);
        assert_eq!(reversed.at(0.0), 1.0);
    }

    /// PIN (REQ-428): scroll offsets outside the range saturate to 0/1, so a
    /// header cannot shrink past its target or blur past its maximum.
    #[test]
    fn pin_scroll_progress_clamps_outside_range() {
        let p = ScrollProgress::new(20.0, 120.0);
        assert_eq!(p.at(-1000.0), 0.0);
        assert_eq!(p.at(19.999), 0.0);
        assert_eq!(p.at(20.0), 0.0);
        assert_eq!(p.at(120.0), 1.0);
        assert_eq!(p.at(120.001), 1.0);
        assert_eq!(p.at(1e9), 1.0);
        // Reverse-ranged clamping follows the same rule.
        let reversed = ScrollProgress::new(120.0, 20.0);
        assert_eq!(reversed.at(1e9), 0.0);
        assert_eq!(reversed.at(-1e9), 1.0);
    }

    /// PIN (REQ-428): degenerate/non-finite ranges and offsets fail closed to
    /// 0.0 and never produce NaN — a stub returning 0/0 would fail this.
    #[test]
    fn pin_scroll_progress_is_total_and_finite_safe() {
        let degenerate = ScrollProgress::new(5.0, 5.0);
        assert!(!degenerate.is_valid());
        assert_eq!(degenerate.at(5.0), 0.0);
        assert!(!degenerate.at(5.0).is_nan());
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let valid = ScrollProgress::new(0.0, 10.0);
            assert_eq!(valid.at(bad), 0.0);
            assert!(!ScrollProgress::new(bad, 10.0).is_valid());
            assert_eq!(ScrollProgress::new(bad, 10.0).at(5.0), 0.0);
            assert_eq!(ScrollProgress::new(0.0, bad).at(5.0), 0.0);
        }
        // Huge-but-finite endpoints stay finite after f64 interpolation.
        let huge = ScrollProgress::new(-f32::MAX, f32::MAX);
        assert!(huge.at(0.0).is_finite());
    }

    /// PIN (REQ-428): the easing curves are genuinely distinct at t=0.25,
    /// ordered EaseIn < Smoothstep < Linear < EaseOut. A linear-only stub
    /// cannot satisfy this pin.
    #[test]
    fn pin_easing_curves_are_distinct() {
        let t = 0.25;
        let ease_in = DrivenEasing::EaseIn.sample(t);
        let smooth = DrivenEasing::Smoothstep.sample(t);
        let linear = DrivenEasing::Linear.sample(t);
        let ease_out = DrivenEasing::EaseOut.sample(t);
        assert!(
            (ease_in - 0.0625).abs() < EPS,
            "ease-in t=0.25 -> {ease_in}"
        );
        assert!(
            (smooth - 0.15625).abs() < EPS,
            "smoothstep t=0.25 -> {smooth}"
        );
        assert!((linear - 0.25).abs() < EPS, "linear t=0.25 -> {linear}");
        assert!(
            (ease_out - 0.4375).abs() < EPS,
            "ease-out t=0.25 -> {ease_out}"
        );
        assert!(ease_in < smooth && smooth < linear && linear < ease_out);
        // All curves pin both endpoints exactly.
        for easing in [
            DrivenEasing::Linear,
            DrivenEasing::EaseIn,
            DrivenEasing::EaseOut,
            DrivenEasing::Smoothstep,
        ] {
            assert_eq!(easing.sample(0.0), 0.0);
            assert_eq!(easing.sample(1.0), 1.0);
        }
    }

    /// PIN (REQ-428): header shrink (a decreasing band) is monotonically
    /// non-increasing as scroll progress grows, and hits both endpoints
    /// exactly. A constant or non-monotonic implementation fails this.
    #[test]
    fn pin_shrink_is_monotonic() {
        let progress = ScrollProgress::new(0.0, 200.0);
        let shrink = DrivenValue::with_easing(64.0, 24.0, DrivenEasing::Smoothstep);
        assert_eq!(shrink.value_at(0.0), 64.0);
        assert_eq!(shrink.value_at(1.0), 24.0);
        let mut previous = 64.0_f32;
        for step in 0..=40 {
            let offset = step as f32 * 5.0; // 0..=200 -> progress 0..=1
            let value = progress.drive(&shrink, offset);
            assert!(
                value <= previous + EPS,
                "shrink must not grow back at offset {offset}: {value} > {previous}"
            );
            assert!((24.0 - EPS..=64.0 + EPS).contains(&value));
            previous = value;
        }
        assert_eq!(progress.drive(&shrink, 200.0), 24.0);
        // Easing choice changes the intermediate shrink but keeps monotonicity.
        let fast = progress.drive(
            &DrivenValue::with_easing(64.0, 24.0, DrivenEasing::EaseOut),
            50.0,
        );
        let slow = progress.drive(
            &DrivenValue::with_easing(64.0, 24.0, DrivenEasing::EaseIn),
            50.0,
        );
        assert!(fast < slow, "ease-out shrinks faster than ease-in");
    }

    /// PIN (REQ-428): blur intensity (an increasing band) is monotonically
    /// non-decreasing as scroll progress grows, with exact endpoints.
    #[test]
    fn pin_blur_is_monotonic() {
        let progress = ScrollProgress::new(0.0, 100.0);
        let blur = DrivenValue::new(0.0, 12.0);
        assert_eq!(blur.value_at(0.0), 0.0);
        assert_eq!(blur.value_at(1.0), 12.0);
        let mut previous = 0.0_f32;
        for step in 0..=50 {
            let offset = step as f32 * 2.0;
            let value = progress.drive(&blur, offset);
            assert!(
                value >= previous - EPS,
                "blur must not decrease at offset {offset}: {value} < {previous}"
            );
            assert!((-EPS..=12.0 + EPS).contains(&value));
            previous = value;
        }
        assert_eq!(progress.drive(&blur, 100.0), 12.0);
    }

    /// PIN (REQ-428): derived values clamp outside the scroll range. Offsets
    /// before `start` and after `end` saturate at the rest/target endpoints,
    /// and raw out-of-range progress cannot overshoot them either.
    #[test]
    fn pin_driven_values_clamp_outside_range() {
        let progress = ScrollProgress::new(0.0, 100.0);
        let shrink = DrivenValue::new(64.0, 24.0);
        let blur = DrivenValue::new(0.0, 12.0);
        assert_eq!(progress.drive(&shrink, -50.0), 64.0);
        assert_eq!(progress.drive(&shrink, 1000.0), 24.0);
        assert_eq!(progress.drive(&blur, -50.0), 0.0);
        assert_eq!(progress.drive(&blur, 1000.0), 12.0);
        // Raw progress passed straight to the value also clamps.
        assert_eq!(shrink.value_at(-3.0), 64.0);
        assert_eq!(shrink.value_at(7.0), 24.0);
        assert_eq!(blur.value_at(-3.0), 0.0);
        assert_eq!(blur.value_at(7.0), 12.0);
        // Extreme finite progress stays within the band (no extrapolation).
        for extreme in [-f32::MAX, f32::MAX] {
            let s = shrink.value_at(extreme);
            let b = blur.value_at(extreme);
            assert!(s.is_finite() && (24.0 - EPS..=64.0 + EPS).contains(&s));
            assert!(b.is_finite() && (-EPS..=12.0 + EPS).contains(&b));
        }
    }

    /// PIN (REQ-428): non-finite progress/endpoints fail closed to the rest
    /// value (`from`), never NaN or a stuck end state; construction sanitizes
    /// non-finite endpoints; easing never overshoots the endpoints.
    #[test]
    fn pin_driven_values_are_total_and_finite_safe() {
        let shrink = DrivenValue::new(64.0, 24.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(shrink.value_at(bad), 64.0);
            assert_eq!(
                DrivenValue::with_easing(bad, 24.0, DrivenEasing::Linear).value_at(0.5),
                12.0,
                "non-finite `from` normalizes to 0.0, so 0.5 -> 12.0"
            );
            assert_eq!(
                DrivenValue::with_easing(0.0, bad, DrivenEasing::Linear).value_at(0.5),
                0.0,
                "non-finite `to` normalizes to 0.0"
            );
        }
        for easing in [
            DrivenEasing::Linear,
            DrivenEasing::EaseIn,
            DrivenEasing::EaseOut,
            DrivenEasing::Smoothstep,
        ] {
            for step in 0..=100 {
                let value =
                    DrivenValue::with_easing(64.0, 24.0, easing).value_at(step as f32 / 100.0);
                assert!(value.is_finite() && (24.0 - EPS..=64.0 + EPS).contains(&value));
            }
        }
    }
}
