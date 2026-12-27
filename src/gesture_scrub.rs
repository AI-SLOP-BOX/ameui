//! REQ-435: interactive gesture scrubbing with a 1:1 distance -> progress map.
//!
//! A drawer / sheet / page-back gesture follows the pointer *exactly* while it
//! is being dragged: there is no easing, no acceleration curve, no snapping
//! until release. The host projects the pointer onto the gesture's drag axis
//! and feeds the resulting scalar position into [`ScrubState`]:
//!
//! - [`ScrubState::begin`] records the start position (and an optional time).
//! - [`ScrubState::update`] maps `position - start` linearly onto `0.0..=1.0`
//!   via [`progress_for_distance`] and returns the current progress. Half the
//!   full-travel distance therefore yields exactly `0.5` progress.
//! - [`ScrubState::release`] decides between [`ScrubDecision::Commit`] and
//!   [`ScrubDecision::SnapBack`]. A fast flick (|velocity| at or above
//!   `velocity_threshold`) overrides the positional threshold: the flick's
//!   direction decides. Without a decisive flick, progress at or above
//!   `commit_threshold` commits and anything below snaps back.
//!
//! The release decision is also available as the pure [`decide`] helper, so a
//! host that computes velocity elsewhere can reuse the exact same policy.
//!
//! This is a self-contained, `std`-only algorithm slice: no widget, event, DSL
//! or spring integration is performed here (see the report's residual section).
//! Every input is sanitized so non-finite values never propagate into progress,
//! velocity or the returned decision.

/// Full-travel distance (in drag-axis units, typically px) that maps to
/// progress `1.0`. Used by [`ScrubConfig::with_defaults`].
pub const DEFAULT_TRAVEL: f64 = 240.0;
/// Positional release threshold: progress `>= 0.5` commits by default.
pub const DEFAULT_COMMIT_THRESHOLD: f64 = 0.5;
/// Flick threshold in units/second. A flick this fast overrides the positional
/// threshold. The default is high enough that an ordinary slow drag is decided
/// purely by position.
pub const DEFAULT_VELOCITY_THRESHOLD: f64 = 800.0;

/// Fallback travel when a caller supplies a non-positive / non-finite value.
const INVALID_TRAVEL_FALLBACK: f64 = 1.0;

/// Tunables for one scrub gesture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrubConfig {
    /// Distance along the drag axis that corresponds to full progress (1.0).
    /// Values `<= 0` or non-finite fall back to [`INVALID_TRAVEL_FALLBACK`]
    /// inside [`progress_for_distance`] so division is always well-defined.
    pub travel: f64,
    /// Progress at/above which release commits when no decisive flick exists.
    /// Clamped to `0.0..=1.0` when used; non-finite falls back to
    /// [`DEFAULT_COMMIT_THRESHOLD`].
    pub commit_threshold: f64,
    /// |velocity| at/above which the flick direction decides the release.
    /// Negative / non-finite values disable the velocity override.
    pub velocity_threshold: f64,
}

impl ScrubConfig {
    /// Creates a configuration from explicit tunables. Values are kept as-is
    /// here; sanitization happens at the point of use so callers can inspect
    /// what they passed in.
    pub fn new(travel: f64, commit_threshold: f64, velocity_threshold: f64) -> Self {
        Self {
            travel,
            commit_threshold,
            velocity_threshold,
        }
    }

    /// Configuration with the default travel and thresholds.
    pub fn with_defaults() -> Self {
        Self {
            travel: DEFAULT_TRAVEL,
            commit_threshold: DEFAULT_COMMIT_THRESHOLD,
            velocity_threshold: DEFAULT_VELOCITY_THRESHOLD,
        }
    }

    /// A configuration that decides release purely by position (velocity
    /// override disabled). Useful for tests and position-only hosts.
    pub fn position_only(travel: f64, commit_threshold: f64) -> Self {
        Self::new(travel, commit_threshold, 0.0)
    }
}

impl Default for ScrubConfig {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// What a released scrub gesture resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrubDecision {
    /// Continue to the target state (e.g. finish opening the drawer).
    Commit,
    /// Return to the starting state (e.g. close the drawer again).
    SnapBack,
}

impl ScrubDecision {
    /// `true` when the gesture commits.
    pub fn commits(self) -> bool {
        matches!(self, ScrubDecision::Commit)
    }
}

/// The immutable result of a release: the decision plus the progress snapshot
/// at the instant of release (handy for seeding a follow-up spring animation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReleaseOutcome {
    pub decision: ScrubDecision,
    /// Final progress in `0.0..=1.0`, always finite.
    pub progress: f64,
}

impl ReleaseOutcome {
    /// Convenience alias for `self.decision.commits()`.
    pub fn is_commit(self) -> bool {
        self.decision.commits()
    }
}

/// Whether a scrub is currently tracking a pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Active {
        start: f64,
        last_position: f64,
        last_time: f64,
        time_valid: bool,
    },
}

/// Pure state of one interactive scrub gesture.
///
/// The state is `Copy` so it can be stored inline in a widget or test harness.
/// Progress and velocity are retained after [`ScrubState::release`] as a
/// snapshot of the release instant; the next [`ScrubState::begin`] resets them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrubState {
    config: ScrubConfig,
    phase: Phase,
    progress: f64,
    velocity: f64,
}

impl Default for ScrubState {
    fn default() -> Self {
        Self::new(ScrubConfig::default())
    }
}

impl ScrubState {
    /// Creates an idle scrub state with the given tunables.
    pub fn new(config: ScrubConfig) -> Self {
        Self {
            config,
            phase: Phase::Idle,
            progress: 0.0,
            velocity: 0.0,
        }
    }

    /// Creates an idle scrub state with default tunables.
    pub fn with_defaults() -> Self {
        Self::new(ScrubConfig::with_defaults())
    }

    /// Active tunables.
    pub fn config(&self) -> ScrubConfig {
        self.config
    }

    /// Current progress in `0.0..=1.0` (0 while idle / after [`Self::cancel`]).
    pub fn progress(&self) -> f64 {
        self.progress
    }

    /// Latest signed velocity along the drag axis (units/second). Positive
    /// means movement toward the committed state.
    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    /// Whether a pointer is currently being tracked.
    pub fn is_active(&self) -> bool {
        matches!(self.phase, Phase::Active { .. })
    }

    /// Starts a scrub at `position` with an initial sample time in seconds.
    ///
    /// Non-finite `position` / `time` are replaced with `0.0`; the time is then
    /// marked invalid so the first timed `update` does not derive a velocity
    /// from a bogus delta.
    pub fn begin(&mut self, position: f64, time: f64) {
        let start = finite_or(position, 0.0);
        let time_valid = time.is_finite();
        let time = finite_or(time, 0.0);
        self.phase = Phase::Active {
            start,
            last_position: start,
            last_time: time,
            time_valid,
        };
        // A fresh gesture always starts at zero progress / zero velocity.
        self.progress = 0.0;
        self.velocity = 0.0;
    }

    /// Starts a scrub without timing information. Velocity stays zero until a
    /// timed [`Self::update`] supplies two ordered samples.
    pub fn begin_at(&mut self, position: f64) {
        self.begin(position, f64::NAN);
    }

    /// Feeds a new pointer position (and sample time in seconds) and returns
    /// the new progress.
    ///
    /// The distance `position - start` is mapped linearly onto `0.0..=1.0` by
    /// [`progress_for_distance`] — there is deliberately no easing here.
    /// Velocity is derived from `(position - last) / (time - last_time)` when
    /// the time is finite and strictly increasing; otherwise the previous
    /// velocity is preserved. Non-finite positions are ignored entirely.
    /// Calling this while idle is a no-op returning the current progress.
    pub fn update(&mut self, position: f64, time: f64) -> f64 {
        let Phase::Active {
            start,
            last_position,
            last_time,
            time_valid,
        } = self.phase
        else {
            return self.progress;
        };
        if !position.is_finite() {
            return self.progress;
        }

        let time_finite = time.is_finite();
        let time = finite_or(time, 0.0);
        let mut velocity = self.velocity;
        if time_finite && time_valid && time > last_time {
            let raw = (position - last_position) / (time - last_time);
            if raw.is_finite() {
                velocity = raw;
            }
        }
        // `last_position` must always advance to `position`, even for a bad
        // time sample, or the next finite dt would span two pointer segments.
        self.phase = Phase::Active {
            start,
            last_position: position,
            last_time: time,
            time_valid: time_finite,
        };
        self.velocity = velocity;
        self.progress = progress_for_distance(position - start, self.config.travel);
        self.progress
    }

    /// Ends the gesture and returns the commit / snap-back decision together
    /// with the release progress snapshot. The state returns to idle, but the
    /// progress and velocity snapshots remain readable until the next
    /// [`Self::begin`] (or [`Self::cancel`]).
    pub fn release(&mut self) -> ReleaseOutcome {
        let outcome = ReleaseOutcome {
            decision: decide(self.progress, self.velocity, self.config),
            progress: self.progress,
        };
        self.phase = Phase::Idle;
        outcome
    }

    /// Ends the gesture using an explicitly supplied velocity (units/second)
    /// instead of the internally tracked one, then behaves like
    /// [`Self::release`]. Non-finite velocities become `0.0`.
    pub fn release_with_velocity(&mut self, velocity: f64) -> ReleaseOutcome {
        self.velocity = finite_or(velocity, 0.0);
        self.release()
    }

    /// Returns the current `(progress, velocity)` snapshot as a [`MotionState1D`]
    /// handoff token.
    pub fn state(&self) -> crate::motion::MotionState1D {
        crate::motion::MotionState1D::new(self.progress, self.velocity).sanitized()
    }

    /// Seeds the scrub snapshot from an external [`MotionState1D`] handoff token.
    /// The gesture phase remains idle until [`Self::begin`] is called.
    pub fn resume_from(&mut self, state: crate::motion::MotionState1D) {
        let clean = state.sanitized();
        self.phase = Phase::Idle;
        self.progress = clean.position.clamp(0.0, 1.0);
        self.velocity = clean.velocity;
    }

    /// Ends the gesture like [`Self::release`] and returns both the release
    /// outcome and the [`MotionState1D`] handoff token.
    pub fn release_motion(&mut self) -> (ReleaseOutcome, crate::motion::MotionState1D) {
        let outcome = self.release();
        (outcome, self.state())
    }

    /// Aborts the gesture without producing a decision, resetting progress and
    /// velocity to zero (e.g. when the pointer is cancelled by the system).
    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
        self.progress = 0.0;
        self.velocity = 0.0;
    }
}

impl From<&ScrubState> for crate::motion::MotionState1D {
    fn from(scrub: &ScrubState) -> Self {
        scrub.state()
    }
}

impl From<ScrubState> for crate::motion::MotionState1D {
    fn from(scrub: ScrubState) -> Self {
        scrub.state()
    }
}

/// Maps a signed drag distance onto progress with a strict 1:1 linear scale.
///
/// `progress = clamp(distance / travel, 0.0, 1.0)`. There is no easing and no
/// threshold here: half of `travel` maps to exactly `0.5`. Negative distances
/// clamp to `0.0`, overshoot clamps to `1.0`, and non-finite inputs are
/// sanitized before the division so the result is always finite and in range.
pub fn progress_for_distance(distance: f64, travel: f64) -> f64 {
    // A non-positive / non-finite travel cannot define a 1:1 scale; fall back
    // to a unit travel so the mapping stays well-defined and finite.
    let travel = if travel.is_finite() && travel > 0.0 {
        travel
    } else {
        INVALID_TRAVEL_FALLBACK
    };
    if distance.is_nan() {
        return 0.0;
    }
    let raw = distance / travel;
    if raw.is_nan() {
        0.0
    } else {
        raw.clamp(0.0, 1.0)
    }
}

/// Pure release policy: resolve a `(progress, velocity)` pair to a decision.
///
/// Precedence (documented so host wiring is unambiguous):
///
/// 1. If `velocity_threshold > 0` and `|velocity| >= velocity_threshold`, the
///    flick decides: positive (toward the target) => [`ScrubDecision::Commit`],
///    negative (back toward the start) => [`ScrubDecision::SnapBack`].
/// 2. Otherwise the positional threshold decides: `progress >=
///    commit_threshold` => commit, else snap back.
///
/// All inputs are sanitized first, so no NaN / infinity can influence the
/// branch. A non-finite progress becomes `0.0` (snap-back bias), a non-finite
/// velocity becomes `0.0`, and a non-finite commit threshold falls back to
/// [`DEFAULT_COMMIT_THRESHOLD`]; out-of-range values are clamped.
pub fn decide(progress: f64, velocity: f64, config: ScrubConfig) -> ScrubDecision {
    // A corrupt progress is treated as "no progress" (snap-back bias), not as
    // the threshold value — that would spuriously commit on NaN.
    let progress = sanitize_unit(progress);
    let velocity = finite_or(velocity, 0.0);
    let velocity_threshold = if config.velocity_threshold.is_finite() {
        config.velocity_threshold.max(0.0)
    } else {
        0.0
    };
    if velocity_threshold > 0.0 && velocity.abs() >= velocity_threshold {
        return if velocity > 0.0 {
            ScrubDecision::Commit
        } else {
            ScrubDecision::SnapBack
        };
    }
    let commit_threshold = if config.commit_threshold.is_finite() {
        config.commit_threshold.clamp(0.0, 1.0)
    } else {
        DEFAULT_COMMIT_THRESHOLD
    };
    if progress >= commit_threshold {
        ScrubDecision::Commit
    } else {
        ScrubDecision::SnapBack
    }
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

fn sanitize_unit(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        // Infinity clamps naturally to the correct bound via `clamp`.
        value.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-435): the distance -> progress map is strictly 1:1. Half the
    /// travel yields exactly 0.5; quarter/three-quarter map linearly too. An
    /// eased implementation (e.g. squaring the fraction) fails these pins.
    #[test]
    fn half_distance_yields_half_progress() {
        let travel = 240.0;
        assert_eq!(progress_for_distance(0.0, travel), 0.0);
        assert_eq!(progress_for_distance(60.0, travel), 0.25);
        assert_eq!(
            progress_for_distance(120.0, travel),
            0.5,
            "half the drag distance must map to exactly half progress"
        );
        assert_eq!(progress_for_distance(180.0, travel), 0.75);
        assert_eq!(progress_for_distance(240.0, travel), 1.0);

        // The same mapping is observable through the state machine.
        let mut scrub = ScrubState::new(ScrubConfig::position_only(travel, 0.5));
        scrub.begin_at(0.0);
        assert_eq!(scrub.update(120.0, 0.0), 0.5);
        assert_eq!(scrub.progress(), 0.5);
        assert_eq!(scrub.update(60.0, 0.1), 0.25);
        assert_eq!(scrub.progress(), 0.25, "scrubbing back tracks linearly too");
    }

    /// PIN (REQ-435): progress clamps to 0..=1 for overshoot and backward drags.
    #[test]
    fn progress_clamps_to_unit_range() {
        assert_eq!(progress_for_distance(-50.0, 100.0), 0.0);
        assert_eq!(progress_for_distance(150.0, 100.0), 1.0);
        assert_eq!(progress_for_distance(1e12, 100.0), 1.0);
    }

    /// PIN (REQ-435): release above the positional threshold commits, release
    /// below it snaps back. Velocity is zero here, so only the threshold speaks.
    #[test]
    fn release_above_threshold_commits_below_snaps_back() {
        let config = ScrubConfig::position_only(100.0, 0.5);

        let mut commit = ScrubState::new(config);
        commit.begin_at(0.0);
        assert_eq!(commit.update(50.0, 0.0), 0.5);
        let outcome = commit.release();
        assert_eq!(outcome.decision, ScrubDecision::Commit);
        assert_eq!(outcome.progress, 0.5);
        assert!(outcome.is_commit());
        assert!(!commit.is_active());

        let mut snap = ScrubState::new(config);
        snap.begin_at(0.0);
        assert_eq!(snap.update(49.0, 0.0), 0.49);
        let outcome = snap.release();
        assert_eq!(outcome.decision, ScrubDecision::SnapBack);
        assert!(!outcome.is_commit());
        assert_eq!(outcome.progress, 0.49);
    }

    /// PIN (REQ-435): a fast forward flick commits even when the dragged
    /// distance is far below the positional threshold. A position-only policy
    /// would snap back and fail this pin.
    #[test]
    fn fast_forward_flick_commits_below_position_threshold() {
        let config = ScrubConfig::new(100.0, 0.5, 500.0);
        let mut scrub = ScrubState::new(config);
        scrub.begin_at(0.0);
        assert_eq!(scrub.update(20.0, 0.0), 0.2);
        scrub.update(21.0, 0.001); // ~1000 units/s forward flick
        assert!(scrub.velocity() >= 500.0, "expected a decisive flick");

        let outcome = scrub.release();
        assert_eq!(outcome.decision, ScrubDecision::Commit);
        assert_eq!(outcome.progress, 0.21);
    }

    /// PIN (REQ-435): a fast backward flick snaps back even when progress is
    /// already above the positional threshold — velocity overrides position.
    #[test]
    fn backward_flick_snaps_back_above_position_threshold() {
        let config = ScrubConfig::new(100.0, 0.5, 500.0);
        let mut scrub = ScrubState::new(config);
        scrub.begin_at(0.0);
        scrub.update(90.0, 0.0);
        scrub.update(89.0, 0.001); // ~-1000 units/s backward flick
        assert!(scrub.velocity() <= -500.0);

        let outcome = scrub.release();
        assert_eq!(outcome.decision, ScrubDecision::SnapBack);
        assert_eq!(outcome.progress, 0.89);
    }

    /// PIN (REQ-435): velocity is derived from timed samples, not from the
    /// instantaneous distance. Two drags ending at the same progress resolve
    /// differently depending on how fast the last sample moved.
    #[test]
    fn velocity_from_sample_times_decides_release() {
        let config = ScrubConfig::new(100.0, 0.9, 500.0);

        let mut slow = ScrubState::new(config);
        slow.begin(0.0, 0.0);
        slow.update(5.0, 1.0); // 5 units/s
        assert_eq!(slow.progress(), 0.05);
        assert_eq!(slow.release().decision, ScrubDecision::SnapBack);

        let mut fast = ScrubState::new(config);
        fast.begin(0.0, 0.0);
        fast.update(5.0, 0.001); // 5000 units/s
        assert_eq!(fast.progress(), 0.05);
        assert_eq!(fast.release().decision, ScrubDecision::Commit);
    }

    /// PIN (REQ-435): a zero velocity threshold disables the flick override,
    /// leaving a purely positional decision.
    #[test]
    fn zero_velocity_threshold_disables_override() {
        let config = ScrubConfig::position_only(100.0, 0.5);
        assert_eq!(config.velocity_threshold, 0.0);
        assert_eq!(
            decide(0.2, 5000.0, config),
            ScrubDecision::SnapBack,
            "with no velocity override, 0.2 is below the 0.5 threshold"
        );
        assert_eq!(decide(0.7, -5000.0, config), ScrubDecision::Commit);
    }

    /// PIN (REQ-435): the pure `decide` policy is shared by the state machine
    /// and hosts, and sanitizes non-finite inputs deterministically.
    #[test]
    fn decide_is_finite_safe() {
        let config = ScrubConfig::new(f64::NAN, f64::NAN, f64::NAN);
        // NaN progress -> fallback threshold 0.5 -> snap back; NaN velocity ->
        // 0; NaN velocity threshold -> override disabled.
        assert_eq!(decide(f64::NAN, f64::NAN, config), ScrubDecision::SnapBack);
        assert_eq!(decide(f64::INFINITY, 0.0, config), ScrubDecision::Commit);

        let sane = ScrubConfig::position_only(100.0, 0.5);
        assert_eq!(decide(0.5, 0.0, sane), ScrubDecision::Commit);
        assert_eq!(decide(0.499, 0.0, sane), ScrubDecision::SnapBack);
        // Out-of-range thresholds are clamped into 0..=1, not trusted: a
        // threshold of 2.0 becomes 1.0 so a half-drag cannot commit.
        assert_eq!(
            decide(0.5, 0.0, ScrubConfig::position_only(100.0, 2.0)),
            ScrubDecision::SnapBack
        );
    }

    /// PIN (REQ-435): non-finite pointer samples never corrupt progress or
    /// velocity, and the release decision stays finite.
    #[test]
    fn non_finite_samples_do_not_corrupt_state() {
        let mut scrub = ScrubState::new(ScrubConfig::new(f64::NAN, f64::NAN, f64::NAN));
        scrub.begin(f64::NAN, f64::INFINITY);
        assert_eq!(scrub.progress(), 0.0);
        assert!(scrub.is_active());

        assert_eq!(scrub.update(f64::INFINITY, 0.1), 0.0);
        assert_eq!(scrub.update(f64::NAN, 0.2), 0.0);
        // A non-finite travel uses the documented unit fallback, so a 50px
        // drag clamps to full progress; the important invariant is finiteness.
        assert_eq!(scrub.update(50.0, f64::NAN), 1.0);
        assert!(scrub.progress().is_finite());
        assert!(scrub.velocity().is_finite());

        // A non-finite travel falls back to unit travel: 50 units -> clamp 1.
        // `update` uses the same fallback (see above).
        assert_eq!(progress_for_distance(50.0, f64::NAN), 1.0);
        assert_eq!(progress_for_distance(50.0, 0.0), 1.0);
        assert_eq!(progress_for_distance(50.0, -10.0), 1.0);
        assert_eq!(progress_for_distance(f64::NAN, 100.0), 0.0);
    }

    /// PIN (REQ-435): bad time samples (non-finite, backwards, or equal) never
    /// produce a bogus velocity; the last good velocity is preserved.
    #[test]
    fn invalid_time_samples_preserve_velocity() {
        let mut scrub = ScrubState::new(ScrubConfig::new(100.0, 0.5, 500.0));
        scrub.begin(0.0, 0.0);
        scrub.update(10.0, 0.01); // 1000 units/s
        let good = scrub.velocity();
        assert_eq!(good, 1000.0);

        scrub.update(20.0, 0.01); // equal time: no velocity update
        assert_eq!(scrub.velocity(), good);
        scrub.update(30.0, -1.0); // backwards time: no velocity update
        assert_eq!(scrub.velocity(), good);
        scrub.update(40.0, f64::NAN); // non-finite time: no velocity update
        assert_eq!(scrub.velocity(), good);
        // Position still tracked through bad-time samples.
        assert_eq!(scrub.progress(), 0.4);
    }

    /// PIN (REQ-435): `begin` resets a previous gesture's progress/velocity,
    /// `cancel` discards it entirely, and release-velocity override works.
    #[test]
    fn lifecycle_begin_cancel_and_release_override() {
        let config = ScrubConfig::new(100.0, 0.5, 500.0);
        let mut scrub = ScrubState::new(config);

        // No-ops while idle.
        assert_eq!(scrub.update(50.0, 0.0), 0.0);
        assert_eq!(scrub.release().decision, ScrubDecision::SnapBack);

        scrub.begin_at(0.0);
        scrub.update(80.0, 0.0);
        assert_eq!(scrub.progress(), 0.8);
        scrub.begin_at(10.0);
        assert_eq!(scrub.progress(), 0.0, "begin resets progress");
        assert_eq!(scrub.velocity(), 0.0, "begin resets velocity");

        scrub.update(30.0, 0.0); // progress 0.2, below threshold
        let outcome = scrub.release_with_velocity(900.0);
        assert_eq!(outcome.decision, ScrubDecision::Commit, "override velocity");
        assert_eq!(outcome.progress, 0.2);
        assert!(!scrub.is_active());
        // Snapshot survives release until a new begin/cancel.
        assert_eq!(scrub.progress(), 0.2);
        assert_eq!(scrub.velocity(), 900.0);

        scrub.begin_at(0.0);
        scrub.update(70.0, 0.0);
        scrub.cancel();
        assert!(!scrub.is_active());
        assert_eq!(scrub.progress(), 0.0);
        assert_eq!(scrub.velocity(), 0.0);
    }

    /// Regression for #1205: untimed `begin_at` must not invent a timestamp of
    /// 0.0; the first timed `update` only seeds the baseline clock.
    #[test]
    fn begin_at_does_not_invent_velocity_on_first_timed_update() {
        let mut s = ScrubState::with_defaults();
        s.begin_at(0.0);
        s.update(12.0, 0.01);
        assert_eq!(s.velocity(), 0.0);
        assert_eq!(s.release().decision, ScrubDecision::SnapBack);

        // Second ordered timed sample computes velocity normally.
        s.begin_at(0.0);
        s.update(12.0, 0.01);
        s.update(22.0, 0.02);
        assert!((s.velocity() - 1000.0).abs() < 1e-6);
    }
}
