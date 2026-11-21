//! Smooth-caret interpolation primitive (REQ-456).
//!
//! A text field's caret logically jumps from one grapheme boundary to the
//! next, but the painted bar should glide there instead of teleporting.
//! [`CaretMotion`] holds just enough state to turn a `(from_x, to_x)` retarget
//! into a deterministic, eased x for any frame timestamp. It is deliberately
//! renderer-agnostic: no view tree, no paints, no wall clock.
//!
//! This is the pure interpolation slice only. The `TextField` / `TextArea`
//! paint binding in `input_controls`, the live selection-highlight
//! interpolation, and any `.ame` modifier exposing the duration are all
//! pending, so nothing in the renderer consults this type yet; only the unit
//! tests below do.
#![allow(dead_code)] // renderer / input_controls paint wiring pending; tests consume this today

/// Time-parameterized easing of a single caret x coordinate.
///
/// The struct is a tiny interpolation device: it remembers the segment it is
/// currently traversing (`from_x` -> `to_x` over `duration_ms` starting at
/// `started_ms`) and answers [`CaretMotion::sample`] with the eased x for that
/// frame. Calling [`CaretMotion::retarget`] while a segment is still in flight
/// restarts it from the *currently sampled* x, so two quick keystrokes never
/// make the bar snap backward to a stale origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CaretMotion {
    /// Effective start x of the active segment.
    from_x: f32,
    /// Destination x (also the value returned once the segment ends).
    to_x: f32,
    /// Timestamp at which the active segment began, in milliseconds.
    started_ms: u64,
    /// Segment length, in milliseconds. Zero means "already at target".
    duration_ms: u64,
}

impl CaretMotion {
    /// A settled motion parked at `x = 0.0`.
    pub(crate) const fn new() -> Self {
        Self {
            from_x: 0.0,
            to_x: 0.0,
            started_ms: 0,
            duration_ms: 0,
        }
    }

    /// The logical caret destination of the active segment.
    ///
    /// Use [`CaretMotion::sample`] for the painted bar; this reports where the
    /// caret is going to come to rest, which is what selection anchors key off.
    pub(crate) const fn position(&self) -> f32 {
        self.to_x
    }

    /// Whether the painted x has reached `position()` at `now_ms`.
    ///
    /// True for a degenerate segment (`from == to`, zero duration) or once the
    /// deadline has been reached. The subtraction saturates so a clock earlier
    /// than `started_ms` reads as "just started" rather than wrapping around.
    pub(crate) fn is_settled(&self, now_ms: u64) -> bool {
        self.duration_ms == 0
            || self.from_x == self.to_x
            || now_ms.saturating_sub(self.started_ms) >= self.duration_ms
    }

    /// Begin (or retarget) the eased glide from `from_x` to `to_x`.
    ///
    /// * On a fresh or already-settled motion the segment starts at `from_x`.
    /// * On a motion still in flight at `now_ms`, the segment instead starts
    ///   at `self.sample(now_ms)` — the exact x the previous frame painted.
    ///   The caller's `from_x` is deliberately ignored in that case: passing
    ///   the old logical origin would make a fast typist's caret jump back.
    ///
    /// Non-finite coordinates fail closed to `0.0` independently, so one bad
    /// endpoint cannot poison an otherwise valid retarget.
    pub(crate) fn retarget(&mut self, from_x: f32, to_x: f32, now_ms: u64, duration_ms: u64) {
        let from_x = finite_or_zero(from_x);
        let to_x = finite_or_zero(to_x);
        let start_x = if self.is_settled(now_ms) {
            from_x
        } else {
            // Mid-flight: continue from where the bar actually is, not from
            // the stale origin the caller still happens to hold.
            self.sample(now_ms)
        };
        self.from_x = start_x;
        self.to_x = to_x;
        self.started_ms = now_ms;
        self.duration_ms = duration_ms;
    }

    /// Eased caret x at `now_ms`.
    ///
    /// Progress is `clamp((now_ms - started_ms) / duration_ms, 0, 1)` and the
    /// easing is deterministic smoothstep `t * t * (3 - 2 * t)`. The math runs
    /// in `f64` so large finite endpoints cannot overflow before the result is
    /// narrowed back to `f32`. At or past the deadline the target is returned
    /// exactly, and no call ever produces NaN.
    pub(crate) fn sample(&self, now_ms: u64) -> f32 {
        if self.is_settled(now_ms) {
            return self.to_x;
        }
        let elapsed = now_ms.saturating_sub(self.started_ms);
        let t = (elapsed as f64 / self.duration_ms as f64).clamp(0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        let from = f64::from(self.from_x);
        let to = f64::from(self.to_x);
        (from + (to - from) * eased) as f32
    }
}

impl Default for CaretMotion {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps any non-finite coordinate to `0.0` before it can enter the motion.
fn finite_or_zero(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-456): at the midpoint frame the painted caret x lies halfway
    /// between the old and the new position. Smoothstep is symmetric around
    /// `t = 0.5`, so the midpoint sample is exactly their average.
    #[test]
    fn midpoint_frame_is_between_old_and_new() {
        let mut motion = CaretMotion::new();
        motion.retarget(20.0, 120.0, 1_000, 100);
        let mid = motion.sample(1_050);
        assert!(
            (mid - 70.0).abs() < 1e-3,
            "expected midpoint 70.0, got {mid}"
        );
        assert!(mid > 20.0 && mid < 120.0, "midpoint must be in between");
    }

    /// PIN (REQ-456): at and beyond the deadline the painted x equals the
    /// target exactly, `position()` reports that target, and `is_settled`
    /// agrees. Further clock advances must not drift past the destination.
    #[test]
    fn after_duration_equals_target() {
        let mut motion = CaretMotion::new();
        motion.retarget(20.0, 120.0, 1_000, 100);
        assert_eq!(motion.sample(1_100), 120.0);
        assert_eq!(motion.sample(9_999), 120.0);
        assert!(motion.is_settled(1_100));
        assert_eq!(motion.position(), 120.0);
    }

    /// PIN (REQ-456): retargeting mid-flight restarts from the x the previous
    /// frame actually painted, not from the stale `from_x` the caller passed.
    /// A fast typist must not see the bar snap back to an old keystroke.
    #[test]
    fn mid_flight_retarget_starts_from_current_sample() {
        let mut motion = CaretMotion::new();
        motion.retarget(0.0, 100.0, 0, 100);
        let current = motion.sample(25);
        // t = 0.25 -> smoothstep = 0.15625 -> x = 15.625
        assert!(
            (current - 15.625).abs() < 1e-3,
            "unexpected current x {current}"
        );

        // Deliberately hand over a stale origin (0.0). Continuity must come
        // from the sampled x instead.
        motion.retarget(0.0, 200.0, 25, 100);
        assert!(
            (motion.sample(25) - current).abs() < 1e-6,
            "retarget must start from the sampled position {current}"
        );
        let later = motion.sample(75);
        assert!(
            later > current && later < 200.0,
            "expected glide from {current} toward 200.0, got {later}"
        );
        assert_eq!(motion.sample(125), 200.0);
    }

    /// PIN (REQ-456): non-finite endpoints fail closed independently and a
    /// zero-length segment is settled immediately at its target.
    #[test]
    fn non_finite_and_degenerate_inputs() {
        let mut motion = CaretMotion::new();
        motion.retarget(f32::NAN, 50.0, 0, 10);
        assert_eq!(motion.sample(0), 0.0);
        assert_eq!(motion.sample(10), 50.0);

        let mut motion = CaretMotion::new();
        motion.retarget(0.0, f32::INFINITY, 0, 10);
        assert_eq!(motion.sample(0), 0.0);
        assert_eq!(motion.sample(10), 0.0);

        let mut motion = CaretMotion::new();
        motion.retarget(10.0, 90.0, 500, 0);
        assert_eq!(motion.sample(500), 90.0);
        assert!(motion.is_settled(500));
    }

    /// PIN (REQ-456): a clock earlier than the segment start clamps to the
    /// origin, and `u64::MAX` saturates to the target without overflowing.
    #[test]
    fn backwards_clock_and_saturating_deadline() {
        let mut motion = CaretMotion::new();
        motion.retarget(10.0, 90.0, 500, 100);
        assert_eq!(motion.sample(0), 10.0);
        assert_eq!(motion.sample(u64::MAX), 90.0);
    }
}
