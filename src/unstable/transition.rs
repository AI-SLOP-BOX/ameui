//! REQ-429 — multi-phase enter/hold/exit transitions & staggered appearance.
//!
//! An [`AnimatedVisibility`]-style reveal is not a single fade: it is an
//! ordered sequence of up to three phases — [`Phase::Enter`] (e.g. `scale +
//! slide + fade`), [`Phase::Hold`] (the fully revealed resting state), and
//! [`Phase::Exit`] (e.g. `fade + blur`) — each with its own configured
//! duration. A [`Stagger`] container then offsets every sibling's start so a
//! group of cards appears one after another instead of all at once.
//!
//! This module is the pure, deterministic core of that behavior:
//!
//! - [`Transition`] owns the three phase durations and one easing curve.
//!   [`Transition::windows`] exposes the ordered half-open time windows, and
//!   [`Transition::sample`] reports the active phase plus its eased progress at
//!   any elapsed time.
//! - [`Stagger`] maps a child `index` to a saturating start time and can sample
//!   a shared transition at that child's offset (so, at one instant, earlier
//!   children are further along than later ones).
//!
//! There is no clock access, no widget state and no renderer dependency: all
//! timings are explicit `u64` milliseconds supplied by the caller (matching the
//! `.ame` `duration_ms:` / `delay_ms:` fields). The `.ame` `Transition(...)`
//! / `Stagger(...)` DSL nodes and the paint binding that turns progress into
//! opacity/offset/scale are still pending; the pure math below is consumed by
//! the unit tests today.
//!
//! [`AnimatedVisibility`]: https://example.invalid (concept only; no runtime
//! type is referenced here)

/// The ordered phases of one transition.
///
/// A transition always runs these in the order shown by [`Phase::ORDER`];
/// callers cannot reorder them. Any phase may have a zero duration, in which
/// case it is simply skipped by [`Transition::sample`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Reveal phase: opacity/scale/offset ramp toward the resting state.
    Enter,
    /// Resting phase: the item is fully revealed and stationary.
    Hold,
    /// Dismiss phase: opacity/scale/blur ramp away from the resting state.
    Exit,
}

impl Phase {
    /// Canonical execution order for phases. Pinned so a regression that
    /// reorders the timeline is caught immediately.
    pub const ORDER: [Phase; 3] = [Phase::Enter, Phase::Hold, Phase::Exit];

    /// Stable lowercase name, useful for diagnostics/paint dispatch.
    pub const fn as_str(self) -> &'static str {
        match self {
            Phase::Enter => "enter",
            Phase::Hold => "hold",
            Phase::Exit => "exit",
        }
    }
}

/// Easing curve applied to a phase's local progress.
///
/// Every curve maps `0.0 -> 0.0` and `1.0 -> 1.0` and is monotonic
/// non-decreasing on `[0, 1]`, so a consumer can safely use `progress` for
/// enter ramps and `1.0 - progress` for exit ramps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Identity: `t`.
    Linear,
    /// Quadratic ease-in: `t²` (slow start).
    In,
    /// Quadratic ease-out: `1 - (1 - t)²` (slow finish).
    Out,
    /// Symmetric smoothstep: `t²(3 - 2t)`.
    InOut,
}

impl Ease {
    /// Reshapes `t` through this curve. Inputs are clamped to `[0, 1]` and a
    /// non-finite `t` fails closed to `0.0`, keeping the result finite.
    pub fn apply(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => {
                crate::easing_curves::sample_easing(crate::easing_curves::EaseKind::Linear, t)
            }
            Ease::In => {
                crate::easing_curves::sample_easing(crate::easing_curves::EaseKind::QuadIn, t)
            }
            Ease::Out => {
                crate::easing_curves::sample_easing(crate::easing_curves::EaseKind::QuadOut, t)
            }
            Ease::InOut => t * t * (3.0 - 2.0 * t),
        }
    }

    /// Evaluates an extended [`crate::easing_curves::EaseKind`] curve at `t`.
    pub fn apply_curve(kind: crate::easing_curves::EaseKind, t: f32) -> f32 {
        crate::easing_curves::sample_easing(kind, t)
    }
}

/// A sample of a [`Transition`] at one elapsed time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseSample {
    /// Which phase is currently running.
    pub phase: Phase,
    /// Raw linear progress within the phase, in `[0, 1)`.
    pub linear: f32,
    /// Progress after the transition's easing curve, in `[0, 1]`.
    pub progress: f32,
}

/// A multi-phase enter/hold/exit timeline.
///
/// Phase durations are stored in milliseconds and are always interpreted in
/// canonical order: enter first, then hold, then exit. All cumulative sums use
/// saturating arithmetic so an extreme duration cannot wrap the timeline back
/// to an earlier instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    enter_ms: u64,
    hold_ms: u64,
    exit_ms: u64,
    ease: Ease,
}

impl Transition {
    /// Builds a transition with the given phase durations and linear easing.
    pub const fn new(enter_ms: u64, hold_ms: u64, exit_ms: u64) -> Self {
        Self {
            enter_ms,
            hold_ms,
            exit_ms,
            ease: Ease::Linear,
        }
    }

    /// Overrides the easing curve applied to each phase's local progress.
    pub fn with_ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// The phases in canonical execution order.
    pub fn phases() -> [Phase; 3] {
        Phase::ORDER
    }

    /// The configured duration of each phase, in canonical order.
    pub fn phase_durations(&self) -> [(Phase, u64); 3] {
        [
            (Phase::Enter, self.enter_ms),
            (Phase::Hold, self.hold_ms),
            (Phase::Exit, self.exit_ms),
        ]
    }

    /// Total timeline length: `enter_ms + hold_ms + exit_ms`, saturating.
    pub fn duration_ms(&self) -> u64 {
        self.enter_ms
            .saturating_add(self.hold_ms)
            .saturating_add(self.exit_ms)
    }

    /// Ordered half-open windows `[start_ms, end_ms)` for each phase.
    ///
    /// The `n`th window starts exactly where the previous one ended, which is
    /// what "phases run in order with their configured durations" means. A
    /// zero-duration phase yields an empty window (`start == end`).
    pub fn windows(&self) -> [(Phase, u64, u64); 3] {
        let enter_end = self.enter_ms;
        let hold_end = enter_end.saturating_add(self.hold_ms);
        let exit_end = hold_end.saturating_add(self.exit_ms);
        [
            (Phase::Enter, 0, enter_end),
            (Phase::Hold, enter_end, hold_end),
            (Phase::Exit, hold_end, exit_end),
        ]
    }

    /// Samples the transition at `elapsed_ms`.
    ///
    /// Returns `None` once `elapsed_ms` reaches the total duration (the
    /// transition is finished). Otherwise the active phase is the unique
    /// window containing `elapsed_ms`, and progress is that phase's local
    /// linear fraction reshaped by the easing curve.
    pub fn sample(&self, elapsed_ms: u64) -> Option<PhaseSample> {
        if elapsed_ms >= self.duration_ms() {
            return None;
        }
        for (phase, start, end) in self.windows() {
            if elapsed_ms >= start && elapsed_ms < end {
                let span = end - start; // `end > start` here, so no divide by zero
                let offset = elapsed_ms - start;
                let linear = (offset as f64 / span as f64) as f32;
                let linear = linear.clamp(0.0, 1.0);
                return Some(PhaseSample {
                    phase,
                    linear,
                    progress: self.ease.apply(linear),
                });
            }
        }
        // Unreachable for well-formed windows (the last window ends at the
        // total duration), but fail closed rather than panic if it ever is.
        None
    }

    /// Samples the transition at `elapsed_ms` using an extended [`crate::easing_curves::EaseKind`].
    pub fn sample_with_curve(
        &self,
        kind: crate::easing_curves::EaseKind,
        elapsed_ms: u64,
    ) -> Option<PhaseSample> {
        let mut sample = self.sample(elapsed_ms)?;
        sample.progress = Ease::apply_curve(kind, sample.linear);
        Some(sample)
    }
}

/// A stagger schedule that offsets each sibling's transition start.
///
/// Child `index` starts at `base_ms + index * interval_ms`, computed with
/// saturating arithmetic so the schedule is monotonic (never wraps back to a
/// small timestamp) even at extreme values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stagger {
    interval_ms: u64,
    base_ms: u64,
}

impl Stagger {
    /// Builds a schedule with `interval_ms` between siblings, starting at 0.
    pub const fn new(interval_ms: u64) -> Self {
        Self {
            interval_ms,
            base_ms: 0,
        }
    }

    /// Builds a schedule with an explicit base offset for the first child.
    pub const fn with_base(interval_ms: u64, base_ms: u64) -> Self {
        Self {
            interval_ms,
            base_ms,
        }
    }

    /// Start time of child `index` (zero-based), saturating.
    pub fn start_ms(&self, index: usize) -> u64 {
        let offset = (index as u64).saturating_mul(self.interval_ms);
        self.base_ms.saturating_add(offset)
    }

    /// Start times for `count` children, in index order.
    pub fn starts(&self, count: usize) -> Vec<u64> {
        (0..count).map(|index| self.start_ms(index)).collect()
    }

    /// Samples `transition` for child `index` at a shared `elapsed_ms`, after
    /// subtracting that child's delayed start. A child whose start is still in
    /// the future observes the transition at time 0 (its initial frame).
    pub fn sample(
        &self,
        transition: &Transition,
        index: usize,
        elapsed_ms: u64,
    ) -> Option<PhaseSample> {
        let local = elapsed_ms.saturating_sub(self.start_ms(index));
        transition.sample(local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-429 / completion): phases run in canonical order with exactly
    /// their configured durations. The windows chain end-to-start and boundary
    /// samples land in the expected phase; reaching the total time ends the
    /// transition.
    #[test]
    fn phases_run_in_order_with_configured_durations() {
        let t = Transition::new(200, 100, 400);

        assert_eq!(
            Transition::phases(),
            [Phase::Enter, Phase::Hold, Phase::Exit]
        );
        assert_eq!(
            t.phase_durations(),
            [(Phase::Enter, 200), (Phase::Hold, 100), (Phase::Exit, 400)]
        );
        assert_eq!(
            t.windows(),
            [
                (Phase::Enter, 0, 200),
                (Phase::Hold, 200, 300),
                (Phase::Exit, 300, 700)
            ],
            "each phase starts where the previous one ended"
        );
        assert_eq!(t.duration_ms(), 700);

        // Half-open boundaries: left edge belongs to the new phase.
        let phase_at = |ms| t.sample(ms).map(|s| s.phase);
        assert_eq!(phase_at(0), Some(Phase::Enter));
        assert_eq!(phase_at(199), Some(Phase::Enter));
        assert_eq!(phase_at(200), Some(Phase::Hold));
        assert_eq!(phase_at(299), Some(Phase::Hold));
        assert_eq!(phase_at(300), Some(Phase::Exit));
        assert_eq!(phase_at(699), Some(Phase::Exit));
        assert_eq!(phase_at(700), None, "finished at the total duration");
        assert_eq!(phase_at(1_000), None);
    }

    /// PIN (REQ-429): each phase's local progress goes 0 -> 1 over its own
    /// duration (not over the whole timeline), and the easing curve reshapes
    /// that local progress.
    #[test]
    fn phase_progress_is_local_and_eased() {
        let t = Transition::new(200, 100, 400);
        // Enter midpoint (100 of 200).
        let enter = t.sample(100).unwrap();
        assert_eq!(enter.phase, Phase::Enter);
        assert_eq!(enter.linear, 0.5);
        assert_eq!(enter.progress, 0.5, "linear easing is the identity");
        // Hold midpoint (50 of 100): its own timer, independent of enter.
        let hold = t.sample(250).unwrap();
        assert_eq!(hold.phase, Phase::Hold);
        assert_eq!(hold.linear, 0.5);
        // Exit midpoint (200 of 400, starting at 300).
        let exit = t.sample(500).unwrap();
        assert_eq!(exit.phase, Phase::Exit);
        assert_eq!(exit.linear, 0.5);

        // Ease-in squares the local fraction: 0.5 -> 0.25.
        let eased = t.with_ease(Ease::In).sample(100).unwrap();
        assert_eq!(eased.linear, 0.5);
        assert_eq!(eased.progress, 0.25);
        assert_eq!(eased.progress, Ease::In.apply(0.5));
    }

    /// PIN (REQ-429 / completion): staggered children start at increasing
    /// offsets — each start is strictly later than the previous one and the
    /// gap is exactly `interval_ms`. A zero interval reveals all at `base_ms`.
    #[test]
    fn stagger_children_start_at_increasing_offsets() {
        let s = Stagger::with_base(28, 40);
        let starts = s.starts(4);
        assert_eq!(starts, vec![40, 68, 96, 124]);
        assert!(
            starts.windows(2).all(|w| w[0] < w[1]),
            "starts must strictly increase: {starts:?}"
        );
        assert!(
            starts.windows(2).all(|w| w[1] - w[0] == 28),
            "gap must equal interval_ms: {starts:?}"
        );
        assert_eq!(s.start_ms(0), 40, "first child starts at the base offset");

        let simultaneous = Stagger::with_base(0, 40);
        assert_eq!(simultaneous.starts(3), vec![40, 40, 40]);
    }

    /// PIN (REQ-429): at one shared instant, earlier children are further
    /// along their transition than later ones — their progress phases are
    /// offset by `delay_ms`, which is the observable effect the completion
    /// condition asks to pin.
    #[test]
    fn staggered_children_are_at_advancing_phases() {
        let t = Transition::new(200, 0, 0); // reveal-only timeline
        let s = Stagger::new(50); // 50 ms between siblings

        let progresses: Vec<f32> = (0..4)
            .map(|i| s.sample(&t, i, 125).unwrap().progress)
            .collect();
        assert_eq!(progresses, vec![0.625, 0.375, 0.125, 0.0]);
        assert!(
            progresses.windows(2).all(|w| w[0] > w[1]),
            "earlier children must be further along: {progresses:?}"
        );

        // Once every child has finished, no child reports an active phase.
        assert!(s.sample(&t, 0, 400).is_none());
        assert!(s.sample(&t, 3, 400).is_none());
    }

    /// PIN (REQ-429): both the stagger schedule and the phase windows stay
    /// monotone and finite under saturating arithmetic at extreme inputs.
    #[test]
    fn saturating_arithmetic_keeps_timelines_monotonic() {
        let extreme = Stagger::new(u64::MAX);
        let starts = extreme.starts(4);
        assert_eq!(starts[0], 0);
        assert_eq!(starts[1], u64::MAX);
        assert!(
            starts.windows(2).all(|w| w[0] <= w[1]),
            "schedule must never wrap: {starts:?}"
        );

        let t = Transition::new(u64::MAX, u64::MAX, u64::MAX);
        assert_eq!(t.duration_ms(), u64::MAX);
        let windows = t.windows();
        assert!(
            windows
                .windows(2)
                .all(|w| w[0].2 == w[1].1 && w[0].2 <= w[1].2),
            "windows must chain without wrapping: {windows:?}"
        );
    }

    /// PIN (REQ-429): every easing curve hits both endpoints exactly and is
    /// monotonic non-decreasing; non-finite inputs fail closed.
    #[test]
    fn easing_endpoints_monotonic_and_finite_safe() {
        for ease in [Ease::Linear, Ease::In, Ease::Out, Ease::InOut] {
            assert_eq!(ease.apply(0.0), 0.0);
            assert_eq!(ease.apply(1.0), 1.0);
            let mut previous = 0.0_f32;
            for step in 1..100 {
                let value = ease.apply(step as f32 / 100.0);
                assert!(value >= previous, "{ease:?} decreased at step {step}");
                assert!(value > 0.0 && value < 1.0, "{ease:?} left (0, 1)");
                previous = value;
            }
        }
        assert_eq!(Ease::In.apply(-3.0), 0.0);
        assert_eq!(Ease::Out.apply(4.0), 1.0);
        assert_eq!(Ease::InOut.apply(f32::NAN), 0.0);
        assert_eq!(Ease::Linear.apply(f32::INFINITY), 0.0);
    }

    #[test]
    fn sample_with_curve_uses_extended_easing_curves() {
        let t = Transition::new(200, 0, 0);
        let s = t
            .sample_with_curve(crate::easing_curves::EaseKind::BackOut, 100)
            .unwrap();
        assert_eq!(s.phase, Phase::Enter);
        assert!(s.progress > 0.5);
    }
}
