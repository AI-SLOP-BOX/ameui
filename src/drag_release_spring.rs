//! REQ-259: underdamped spring physics for the GPU visual stretch on drag
//! release.
//!
//! When a draggable / scrollable element is released with velocity, a hard stop
//! looks lifeless. Instead, the release velocity seeds a damped spring whose
//! equilibrium is the element's rest state: the body coasts past the rest
//! position (the visible "stretch"), overshoots, crosses back through rest and
//! finally settles on it. This module is the pure, `std`-only physics slice of
//! that contract.
//!
//! It deliberately mirrors the conventions of `crate::motion::spring` and
//! `crate::spring_retarget` (closed-form damped solution, defensive parameter
//! clamping, non-finite guards, rest thresholds and exact pinning on settle)
//! without editing or depending on either module. The three slices compose but
//! stay independent.
//!
//! Contract:
//! * [`DragReleaseSpring::release`] seeds the spring at rest with a finite,
//!   magnitude-clamped initial velocity taken from the release speed. It
//!   returns the state the motion starts from, so the seeded velocity is
//!   inspectable by hosts and tests.
//! * The default parameters are **underdamped** (`damping_ratio() < 1`), so a
//!   non-zero release produces an initial excursion *past* the target and a
//!   genuine overshoot to the opposite side before returning.
//! * [`DragReleaseSpring::advance`] integrates the closed-form solution by an
//!   arbitrary `dt >= 0` and pins exactly on `(target, 0)` once within the rest
//!   thresholds, so callers can stop ticking.
//! * Every input is sanitized: NaN / infinite velocities become `0.0`, absurd
//!   speeds are clamped, and non-finite physics parameters fall back to safe
//!   defaults. Non-finite state never propagates.
//!
//! Residual (honest): this is a headless model. No host pointer / scroll event
//! wiring, no Vello paint binding and no `.ame` DSL modifier are attached here;
//! hosts feed release velocities in and read position / velocity out.

use std::time::Duration;

/// Default spring constant (k), matching `motion::spring`.
const DEFAULT_STIFFNESS: f32 = 180.0;
/// Default damping coefficient (c). Chosen below `2*sqrt(k*m)` so the spring is
/// underdamped (ζ ≈ 0.47) and therefore overshoots before settling.
const DEFAULT_DAMPING: f32 = 14.0;
/// Default mass (m).
const DEFAULT_MASS: f32 = 1.0;
/// Fallback stiffness when a caller supplies a non-positive / non-finite value.
const STIFFNESS_FLOOR: f32 = 1e-6;
/// Fallback mass floor (mass must stay strictly positive).
const MASS_FLOOR: f32 = 1e-6;
/// Resting position tolerance: `|x - target| <= value` to settle.
const DEFAULT_REST_POSITION: f32 = 0.01;
/// Resting velocity tolerance: `|v| <= value` to settle.
const DEFAULT_REST_SPEED: f32 = 0.05;
/// Hard cap on the magnitude of an injected release velocity (units/second).
/// Keeps a bogus host-reported speed from producing a grotesque stretch.
const MAX_RELEASE_SPEED: f32 = 4000.0;

/// Continuous physical state of one spring-driven property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    /// Current position (x).
    pub position: f32,
    /// Current velocity (v = dx/dt), units of x per second.
    pub velocity: f32,
}

impl SpringState {
    pub const fn new(position: f32, velocity: f32) -> Self {
        Self { position, velocity }
    }
}

impl Default for SpringState {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}

/// A damped spring driven from a release velocity toward an equilibrium
/// `target`.
///
/// With the default parameters the spring is underdamped: a release seeds
/// velocity at the rest position, the body overshoots the target, crosses to
/// the opposite side, and settles back exactly on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragReleaseSpring {
    /// Continuous position/velocity; kept public so the seeded velocity is
    /// inspectable (hosts and tests read it directly).
    pub state: SpringState,
    /// Equilibrium the motion relaxes toward (the element's rest state).
    pub target: f32,
    /// Spring constant (clamped at use time).
    pub stiffness: f32,
    /// Damping coefficient (clamped at use time).
    pub damping: f32,
    /// Mass (clamped at use time).
    pub mass: f32,
    /// Resting position tolerance.
    pub rest_position: f32,
    /// Resting velocity tolerance.
    pub rest_speed: f32,
}

impl DragReleaseSpring {
    /// Creates a spring at rest on `target` with explicit physical parameters.
    ///
    /// Parameters are stored as given and sanitized at the point of use, so
    /// callers can inspect exactly what they supplied. Rest thresholds use the
    /// defaults (matching `motion::spring`) so headless pins are comparable.
    pub fn new(target: f32, stiffness: f32, damping: f32) -> Self {
        let target = if target.is_finite() { target } else { 0.0 };
        Self {
            state: SpringState::new(target, 0.0),
            target,
            stiffness,
            damping,
            mass: DEFAULT_MASS,
            rest_position: DEFAULT_REST_POSITION,
            rest_speed: DEFAULT_REST_SPEED,
        }
    }

    /// Creates a spring at rest on `target` with the default underdamped
    /// parameters (`180`, `14`, mass `1`).
    pub fn with_defaults(target: f32) -> Self {
        Self::new(target, DEFAULT_STIFFNESS, DEFAULT_DAMPING)
    }

    /// Current position.
    pub fn position(&self) -> f32 {
        self.state.position
    }

    /// Current velocity (units/s).
    pub fn velocity(&self) -> f32 {
        self.state.velocity
    }

    /// Updates the equilibrium target (ignoring non-finite values).
    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Immediately pins the spring at rest on its current target.
    pub fn snap_to_target(&mut self) {
        self.state = SpringState::new(self.target, 0.0);
    }

    /// Damping ratio ζ = c / (2·sqrt(m·k)), computed from clamped parameters.
    ///
    /// Below `1.0` the spring is underdamped and oscillates around the target.
    pub fn damping_ratio(&self) -> f32 {
        let m = self.mass_clamped();
        let k = self.stiffness_clamped();
        let c = self.damping_clamped();
        c / (2.0 * (m * k).sqrt())
    }

    /// Whether the current parameters place the spring in the underdamped
    /// regime (the precondition for overshoot / settle behavior).
    pub fn is_underdamped(&self) -> bool {
        self.damping_ratio() < 1.0 - 1e-4
    }

    /// Seeds the spring from a release velocity: position is reset to the rest
    /// `target` and velocity is set to the (finite-safe, magnitude-clamped)
    /// release speed.
    ///
    /// Returns the initial state so the exact seeded velocity is observable.
    /// A stationary / non-finite release seeds zero velocity and remains at
    /// rest; a fast release seeds the spring's initial velocity and the
    /// underdamped response produces the visible stretch then settles.
    pub fn release(&mut self, release_velocity: f32) -> SpringState {
        self.release_from(self.target, release_velocity)
    }

    /// Like [`Self::release`], but seeds from an explicit position (e.g. an
    /// element's current dragged offset) as well as the release velocity.
    /// Both inputs are sanitized; the velocity is magnitude-clamped.
    pub fn release_from(&mut self, position: f32, velocity: f32) -> SpringState {
        let position = if position.is_finite() {
            position
        } else {
            self.target
        };
        self.state = SpringState::new(position, sanitize_release_velocity(velocity));
        self.state
    }

    /// Current kinematics snapshot as a [`crate::motion::MotionState1D`].
    pub fn state(&self) -> crate::motion::MotionState1D {
        self.state.into()
    }

    /// Resumes the spring from a [`crate::motion::MotionState1D`] handoff token
    /// (for example emitted by `ScrubState::release_motion`).
    pub fn resume_from(&mut self, state: crate::motion::MotionState1D) -> SpringState {
        let clean = state.sanitized();
        self.release_from(
            clean
                .position
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
            clean
                .velocity
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
        )
    }

    /// Whether the spring is within rest thresholds of its target.
    pub fn is_settled(&self) -> bool {
        (self.state.position - self.target).abs() <= self.rest_position
            && self.state.velocity.abs() <= self.rest_speed
    }

    /// Advances the closed-form solution by `dt` and returns `true` once the
    /// spring has settled. Settled springs are pinned exactly on `(target, 0)`
    /// so callers can stop ticking. Non-finite inputs or outputs
    /// never propagate (the previous clean state is retained).
    pub fn advance(&mut self, dt: Duration) -> bool {
        let clean = SpringState::new(
            if self.state.position.is_finite() {
                self.state.position
            } else {
                self.target
            },
            if self.state.velocity.is_finite() {
                self.state.velocity
            } else {
                0.0
            },
        );
        let next = self.solution_at(clean, dt);
        if next.position.is_finite() && next.velocity.is_finite() {
            self.state = next;
        } else {
            self.state = clean;
        }
        if self.is_settled() {
            self.state = SpringState::new(self.target, 0.0);
            return true;
        }
        false
    }

    /// Closed-form solution of `m x'' + c x' + k (x - target) = 0` at `dt`.
    fn solution_at(&self, state: SpringState, dt: Duration) -> SpringState {
        let dt = dt.as_secs_f32().max(0.0);
        let m = self.mass_clamped();
        let k = self.stiffness_clamped();
        let c = self.damping_clamped();
        let omega_n = (k / m).sqrt();
        let zeta = c / (2.0 * (m * k).sqrt());
        let x0 = state.position - self.target;
        let v0 = state.velocity;

        let (x, v) = if zeta < 1.0 - 1e-4 {
            // Underdamped: decaying sinusoid. This is the regime the defaults
            // select and the one that produces the REQ-259 stretch/settle.
            let omega_d = omega_n * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega_n * dt).exp();
            let cos = (omega_d * dt).cos();
            let sin = (omega_d * dt).sin();
            let a = x0;
            let b = (v0 + zeta * omega_n * x0) / omega_d;
            let envelope = a * cos + b * sin;
            let d_envelope = -a * omega_d * sin + b * omega_d * cos;
            (
                self.target + decay * envelope,
                decay * (-zeta * omega_n * envelope + d_envelope),
            )
        } else if (zeta - 1.0).abs() <= 1e-4 {
            // Critically damped: `(a + b t) e^{-omega t}`.
            let a = x0;
            let b = v0 + omega_n * x0;
            let envelope = (-omega_n * dt).exp();
            (
                self.target + envelope * (a + b * dt),
                envelope * (b - omega_n * (a + b * dt)),
            )
        } else {
            // Overdamped: sum of two decaying exponentials. Kept for parameter
            // robustness; the defaults never take this branch.
            let disc = (c * c - 4.0 * m * k).max(0.0).sqrt();
            let r1 = -2.0 * k / (c + disc);
            let r2 = (-c - disc) / (2.0 * m);
            let rate_gap = r1 - r2;
            let e1 = (r1 * dt).exp();
            let decay = (-rate_gap * dt).exp();
            let blend = -(-rate_gap * dt).exp_m1() / rate_gap;
            let velocity_coeff = v0 - r1 * x0;
            let relative = e1 * (x0 + velocity_coeff * blend);
            (
                self.target + relative,
                r1 * relative + e1 * velocity_coeff * decay,
            )
        };
        SpringState::new(x, v)
    }

    fn stiffness_clamped(&self) -> f32 {
        finite_positive_or(self.stiffness, STIFFNESS_FLOOR, DEFAULT_STIFFNESS)
    }

    fn damping_clamped(&self) -> f32 {
        finite_non_negative_or(self.damping, DEFAULT_DAMPING)
    }

    fn mass_clamped(&self) -> f32 {
        finite_positive_or(self.mass, MASS_FLOOR, DEFAULT_MASS)
    }
}

fn finite_positive_or(value: f32, floor: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.max(floor)
    } else {
        fallback
    }
}

fn finite_non_negative_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        fallback
    }
}

fn sanitize_release_velocity(velocity: f32) -> f32 {
    if velocity.is_finite() {
        velocity.clamp(-MAX_RELEASE_SPEED, MAX_RELEASE_SPEED)
    } else {
        0.0
    }
}

impl From<SpringState> for crate::motion::MotionState1D {
    fn from(state: SpringState) -> Self {
        Self::new(f64::from(state.position), f64::from(state.velocity)).sanitized()
    }
}

impl From<crate::motion::MotionState1D> for SpringState {
    fn from(state: crate::motion::MotionState1D) -> Self {
        let clean = state.sanitized();
        Self::new(
            clean
                .position
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
            clean
                .velocity
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: Duration = Duration::from_millis(16);
    const RELEASE: f32 = 800.0;
    /// Margin used by the overshoot / opposite-side pins. The default spring
    /// peaks around +30 and dips to about -6 for `RELEASE`, so this is generous
    /// but still rejects a spring that never leaves the target.
    const MARGIN: f32 = 1.0;

    /// Runs `spring` until it settles (or `max_steps` elapse), recording how
    /// far it travelled on both sides of the target.
    #[derive(Debug, Clone, Copy)]
    struct Trace {
        settled: bool,
        max_position: f32,
        min_position: f32,
        final_position: f32,
        final_velocity: f32,
    }

    fn simulate(spring: &mut DragReleaseSpring, max_steps: usize) -> Trace {
        let mut trace = Trace {
            settled: false,
            max_position: spring.position(),
            min_position: spring.position(),
            final_position: spring.position(),
            final_velocity: spring.velocity(),
        };
        for _ in 0..max_steps {
            if spring.advance(DT) {
                trace.settled = true;
                break;
            }
            trace.max_position = trace.max_position.max(spring.position());
            trace.min_position = trace.min_position.min(spring.position());
        }
        trace.final_position = spring.position();
        trace.final_velocity = spring.velocity();
        trace
    }

    /// PIN (REQ-259): the default parameters are underdamped. This is the
    /// precondition for the overshoot/settle contract; a critically or
    /// over-damped default fails here.
    #[test]
    fn defaults_are_underdamped() {
        let spring = DragReleaseSpring::with_defaults(0.0);
        assert!(
            spring.damping_ratio() < 1.0,
            "default damping ratio must be < 1, got {}",
            spring.damping_ratio()
        );
        assert!(spring.is_underdamped());
    }

    /// PIN (REQ-259): a release seeds the spring's velocity from the release
    /// speed at the rest position. A hard-stop / zero-velocity implementation
    /// fails this immediately.
    #[test]
    fn release_velocity_seeds_initial_state() {
        let mut spring = DragReleaseSpring::with_defaults(40.0);
        let initial = spring.release(RELEASE);
        assert_eq!(initial.position, 40.0, "release starts at the rest target");
        assert_eq!(initial.velocity, RELEASE, "release seeds the velocity");
        assert_eq!(spring.position(), 40.0);
        assert_eq!(spring.velocity(), RELEASE);
    }

    /// PIN (REQ-259, completion condition part 1): release velocity produces an
    /// initial overshoot beyond the target. The sampled position must exceed
    /// the rest target at some point — the visible GPU stretch.
    #[test]
    fn release_velocity_produces_initial_overshoot() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);
        spring.release(RELEASE);
        let trace = simulate(&mut spring, 2_000);

        assert!(
            trace.max_position > spring.target + MARGIN,
            "expected an excursion past the target; max sample was {}",
            trace.max_position
        );
        assert!(
            trace.settled,
            "spring should have settled within the window"
        );
    }

    /// PIN (REQ-259, discriminating): the underdamped spring crosses back
    /// through the target to the opposite side before returning. A critically
    /// damped spring reaches the target from one side and never crosses it, so
    /// this pin distinguishes a true underdamped overshoot from a smooth decay.
    #[test]
    fn underdamped_overshoots_to_opposite_side() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);
        spring.release(RELEASE);
        let trace = simulate(&mut spring, 2_000);

        assert!(
            trace.min_position < spring.target - MARGIN,
            "underdamped spring must cross the target; min sample was {}",
            trace.min_position
        );

        // Control: a critically damped spring with the same stiffness, seeded
        // from the *same* release velocity at rest. Its step response is
        // `v0 * t * e^(-omega t)`, which stays non-negative and relaxes to the
        // target from one side — it never crosses. Isolating the damping
        // regime this way makes the cross-target pin above discriminating.
        let mut critical = DragReleaseSpring::new(0.0, 220.0, 2.0 * 220.0_f32.sqrt());
        assert!(
            !critical.is_underdamped(),
            "control must be critical/over damped"
        );
        critical.release(RELEASE);
        let critical_trace = simulate(&mut critical, 4_000);
        assert!(
            critical_trace.min_position >= -1e-3,
            "control critically-damped spring unexpectedly crossed the target ({})",
            critical_trace.min_position
        );
    }

    /// PIN (REQ-259, completion condition part 2): after overshooting, the
    /// spring settles back exactly on the target with zero velocity, and
    /// `is_settled()` reports it. Callers can stop ticking at that point.
    #[test]
    fn spring_settles_back_to_target() {
        let mut spring = DragReleaseSpring::with_defaults(25.0);
        spring.release(RELEASE);
        let trace = simulate(&mut spring, 2_000);

        assert!(trace.settled, "spring never settled");
        assert_eq!(
            trace.final_position, spring.target,
            "settled spring pins exactly on the target"
        );
        assert_eq!(trace.final_velocity, 0.0);
        assert!(spring.is_settled());
    }

    /// PIN (REQ-259): release direction is respected — a negative flick stretches
    /// and overshoots to the negative side, mirroring the positive case.
    #[test]
    fn negative_release_velocity_overshoots_opposite() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);
        let initial = spring.release(-RELEASE);
        assert!(
            initial.velocity < 0.0,
            "negative flick seeds negative velocity"
        );
        let trace = simulate(&mut spring, 2_000);

        assert!(trace.settled);
        assert!(
            trace.min_position < spring.target - MARGIN,
            "negative flick must overshoot downward; min was {}",
            trace.min_position
        );
        // The first sampled step must move downward, mirroring the positive
        // flick — this pins the response direction, not just the eventual dip
        // (an underdamped spring also rebounds to the positive side later).
        let mut probe = DragReleaseSpring::with_defaults(0.0);
        probe.release(-RELEASE);
        probe.advance(DT);
        assert!(probe.position() < 0.0, "first step should travel downward");
    }

    /// PIN (REQ-259): a stationary or non-finite release leaves the spring at
    /// rest with no spurious stretch and no need to animate.
    #[test]
    fn zero_release_velocity_does_not_stretch() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);
        let initial = spring.release(0.0);
        assert_eq!(initial.velocity, 0.0);
        assert!(spring.is_settled());
        // Advancing at rest settles immediately and stays pinned.
        assert!(spring.advance(DT));
        assert_eq!(spring.position(), spring.target);
    }

    /// PIN (REQ-259): finite-safe clamping. Non-finite and absurd release
    /// speeds never produce NaN/inf; they map to zero or the hard speed cap.
    #[test]
    fn release_velocity_is_finite_safe_and_clamped() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);

        assert_eq!(spring.release(f32::NAN).velocity, 0.0);
        assert_eq!(spring.release(f32::INFINITY).velocity, 0.0);
        assert_eq!(spring.release(f32::NEG_INFINITY).velocity, 0.0);
        assert_eq!(
            spring.release(MAX_RELEASE_SPEED * 2.0).velocity,
            MAX_RELEASE_SPEED,
            "absurd speeds clamp to the magnitude ceiling"
        );
        assert_eq!(
            spring.release(-MAX_RELEASE_SPEED * 2.0).velocity,
            -MAX_RELEASE_SPEED
        );
        assert_eq!(spring.release(123.0).velocity, 123.0);

        // A clamped release still integrates to a finite, settling result.
        spring.release(f32::INFINITY);
        let trace = simulate(&mut spring, 2_000);
        assert!(trace.final_position.is_finite());
        assert!(trace.final_velocity.is_finite());
    }

    /// PIN (REQ-259): non-finite state never propagates. A poisoned state is
    /// sanitized on the next advance and the spring still settles finitely.
    #[test]
    fn non_finite_state_does_not_propagate() {
        let mut spring = DragReleaseSpring::with_defaults(0.0);
        spring.state = SpringState::new(f32::NAN, f32::INFINITY);
        let _ = spring.advance(DT);
        assert!(spring.position().is_finite());
        assert!(spring.velocity().is_finite());

        let trace = simulate(&mut spring, 2_000);
        assert!(trace.settled);
        assert_eq!(trace.final_position, spring.target);
    }

    /// PIN (REQ-259): bad physics parameters fall back to safe, finite values
    /// and preserve the underdamped contract rather than producing NaN.
    #[test]
    fn bad_parameters_are_sanitized() {
        let spring = DragReleaseSpring::new(0.0, f32::NAN, f32::NAN);
        assert_eq!(spring.stiffness_clamped(), DEFAULT_STIFFNESS);
        assert_eq!(spring.damping_clamped(), DEFAULT_DAMPING);
        assert_eq!(spring.mass_clamped(), DEFAULT_MASS);
        assert!(spring.is_underdamped());

        let negative = DragReleaseSpring::new(0.0, -100.0, -5.0);
        assert_eq!(negative.stiffness_clamped(), STIFFNESS_FLOOR);
        assert_eq!(negative.damping_clamped(), 0.0);
        assert!(negative.damping_clamped().is_finite());

        let mut spring = spring;
        spring.release(RELEASE);
        let trace = simulate(&mut spring, 2_000);
        assert!(trace.final_position.is_finite());
        assert!(trace.final_velocity.is_finite());
        assert!(trace.settled);
    }

    /// PIN (REQ-259): `release_from` sanitizes an explicit seed position too —
    /// a NaN offset falls back to the rest target, never into the state.
    #[test]
    fn release_from_sanitizes_position() {
        let mut spring = DragReleaseSpring::with_defaults(50.0);
        let initial = spring.release_from(f32::NAN, RELEASE);
        assert_eq!(initial.position, 50.0);
        assert_eq!(initial.velocity, RELEASE);
        assert!(spring.position().is_finite());
    }

    /// PIN: `ScrubState::release_motion` -> `DragReleaseSpring::resume_from`
    /// hands off both position and velocity without dropping momentum.
    #[test]
    fn scrub_release_hands_off_motion_state_to_drag_release_spring() {
        let mut scrub = crate::gesture_scrub::ScrubState::with_defaults();
        scrub.begin(0.0, 0.0);
        scrub.update(60.0, 0.1);
        let (outcome, token) = scrub.release_motion();
        assert!((token.position - outcome.progress).abs() < 1e-12);
        assert!(token.velocity > 0.0);

        let target = match outcome.decision {
            crate::gesture_scrub::ScrubDecision::Commit => 1.0_f32,
            crate::gesture_scrub::ScrubDecision::SnapBack => 0.0_f32,
        };
        let mut spring = DragReleaseSpring::with_defaults(target);
        let seeded = spring.resume_from(token);
        assert!((seeded.position - outcome.progress as f32).abs() < 1e-6);
        assert!(seeded.velocity > 0.0);

        let round_trip: crate::motion::MotionState1D = spring.state();
        assert!((round_trip.position - f64::from(seeded.position)).abs() < 1e-6);
        assert!((round_trip.velocity - f64::from(seeded.velocity)).abs() < 1e-6);

        let trace = simulate(&mut spring, 2_000);
        assert!(trace.settled);
        assert_eq!(trace.final_position, target);
    }
}
