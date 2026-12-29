//! REQ-426: velocity-preserving interruption for physical spring animations.
//!
//! A *running* spring carries two pieces of physical state: its current
//! `position` and its current `velocity`. The usual way to retarget an
//! animation — build a fresh spring at the current position with a new target
//! — silently throws the velocity away, so the body stops dead and then
//! accelerates toward the new goal. That is wrong for physical motion: an
//! interrupted spring should keep drifting at the speed it had at the moment
//! of interruption and curve toward the new equilibrium from there.
//!
//! This module is a small, self-contained (`std`-only) model of that contract.
//! It mirrors the conventions of `crate::motion::spring` (closed-form damped
//! solution, parameter clamping, non-finite guards, rest thresholds and exact
//! pinning on settle) without editing or depending on that module; the two
//! slices compose but stay independent. It performs no view or layout work.
//!
//! Contract:
//! * [`RetargetSpring::retarget`] installs a new `(target, stiffness, damping)`
//!   and returns the motion's initial state. Position **and** velocity are
//!   deliberately left untouched, so the returned velocity equals the
//!   pre-interrupt velocity exactly.
//! * [`RetargetSpring::advance`] integrates the closed-form damped solution by
//!   `dt` and pins exactly on `(target, 0)` once within the rest thresholds.
//! * Parameters are clamped defensively; non-finite state never propagates.

use std::time::Duration;

/// Default spring constant (k), matching `motion::spring`.
const DEFAULT_STIFFNESS: f32 = 180.0;
/// Default damping coefficient (c), matching `motion::spring`.
const DEFAULT_DAMPING: f32 = 22.0;
/// Floors used when a caller supplies a non-positive / non-finite parameter.
const STIFFNESS_FLOOR: f32 = 1e-6;
const MASS_FLOOR: f32 = 1e-6;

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

/// A running damped-spring animation with an equilibrium `target`.
///
/// The `state` field is the continuously integrated position/velocity. Keeping
/// it public makes the velocity-continuity guarantee inspectable by hosts and
/// by tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetargetSpring {
    /// Continuous position/velocity; travels through interruptions untouched.
    pub state: SpringState,
    /// Equilibrium target of the current motion.
    pub target: f32,
    /// Spring constant (clamped to a small positive floor when used).
    pub stiffness: f32,
    /// Damping coefficient (clamped to >= 0 when used).
    pub damping: f32,
    /// Mass; values <= 0 are clamped to a small positive floor (defaults to 1).
    pub mass: f32,
    /// Resting position tolerance: `|x - target| <= value` to settle.
    pub rest_position: f32,
    /// Resting velocity tolerance: `|v| <= value` to settle.
    pub rest_speed: f32,
}

impl RetargetSpring {
    /// Creates a running spring starting at rest (`velocity == 0`).
    ///
    /// Rest thresholds match `motion::spring` so headless pins are comparable.
    pub fn new(position: f32, target: f32, stiffness: f32, damping: f32) -> Self {
        let position = if position.is_finite() { position } else { 0.0 };
        let target = if target.is_finite() { target } else { position };
        Self {
            state: SpringState::new(position, 0.0),
            target,
            stiffness: sanitize_stiffness(stiffness, DEFAULT_STIFFNESS),
            damping: sanitize_damping(damping, DEFAULT_DAMPING),
            mass: 1.0,
            rest_position: 0.01,
            rest_speed: 0.05,
        }
    }

    /// Creates a running spring with default parameters (`180`, `22`).
    pub fn with_defaults(position: f32, target: f32) -> Self {
        Self::new(position, target, DEFAULT_STIFFNESS, DEFAULT_DAMPING)
    }

    /// Current position.
    pub fn position(&self) -> f32 {
        self.state.position
    }

    /// Current velocity (units/s).
    pub fn velocity(&self) -> f32 {
        self.state.velocity
    }

    /// Current kinematics snapshot as a [`crate::motion::MotionState1D`].
    pub fn state(&self) -> crate::motion::MotionState1D {
        self.state.into()
    }

    /// Resumes the spring from a [`crate::motion::MotionState1D`] handoff token,
    /// sanitizing non-finite values.
    pub fn resume_from(&mut self, state: crate::motion::MotionState1D) -> SpringState {
        let clean = state.sanitized();
        self.state = SpringState::new(
            clean
                .position
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
            clean
                .velocity
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
        );
        self.state
    }

    /// Retarget the running spring to a new equilibrium and (optionally) new
    /// physical parameters, **preserving the current velocity**.
    ///
    /// Only `target`, `stiffness` and `damping` change; `state` is left exactly
    /// as it was. The returned value is the state the new motion starts from,
    /// so its `velocity` is the pre-interrupt velocity. A host that used this
    /// result to seed the new motion will therefore continue at the same speed
    /// instead of restarting from zero.
    pub fn retarget(&mut self, target: f32, stiffness: f32, damping: f32) -> SpringState {
        // New goal and physical constants. Sanitize only the parameters;
        // never touch `self.state` — that would drop the carried momentum.
        self.target = if target.is_finite() {
            target
        } else {
            self.target
        };
        self.stiffness = sanitize_stiffness(stiffness, DEFAULT_STIFFNESS);
        self.damping = sanitize_damping(damping, DEFAULT_DAMPING);
        self.state
    }

    /// Whether the spring is within rest thresholds of its target.
    pub fn is_settled(&self) -> bool {
        (self.state.position - self.target).abs() <= self.rest_position
            && self.state.velocity.abs() <= self.rest_speed
    }

    /// Advance the closed-form damped solution by `dt`.
    ///
    /// Returns `true` when the spring settled on this step; settled springs
    /// are pinned exactly on `(target, 0)` so callers can stop ticking.
    /// Non-finite inputs or outputs never propagate.
    pub fn advance(&mut self, dt: Duration) -> bool {
        if !self.target.is_finite() {
            self.target = 0.0;
        }
        let position = if self.state.position.is_finite() {
            self.state.position
        } else {
            0.0
        };
        let velocity = if self.state.velocity.is_finite() {
            self.state.velocity
        } else {
            0.0
        };
        let clean = SpringState::new(position, velocity);
        let next = self.solution_at(clean, dt);
        if !next.position.is_finite() || !next.velocity.is_finite() {
            self.state = clean;
        } else {
            self.state = next;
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
        let m = if self.mass.is_finite() {
            self.mass.max(MASS_FLOOR)
        } else {
            1.0
        };
        let k = sanitize_stiffness(self.stiffness, DEFAULT_STIFFNESS);
        let c = sanitize_damping(self.damping, DEFAULT_DAMPING);
        let target = if self.target.is_finite() {
            self.target
        } else {
            0.0
        };
        let omega_n = (k / m).sqrt();
        let zeta = c / (2.0 * (m * k).sqrt());
        let x0 = state.position - target;
        let v0 = state.velocity;

        let (x, v) = if zeta < 1.0 - 1e-4 {
            // Underdamped: decaying sinusoid.
            let omega_d = omega_n * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega_n * dt).exp();
            let cos = (omega_d * dt).cos();
            let sin = (omega_d * dt).sin();
            let a = x0;
            let b = (v0 + zeta * omega_n * x0) / omega_d;
            let envelope = decay;
            let base = a * cos + b * sin;
            let d_base = -a * omega_d * sin + b * omega_d * cos;
            (
                target + envelope * base,
                envelope * (-zeta * omega_n * base + d_base),
            )
        } else if (zeta - 1.0).abs() <= 1e-4 {
            // Critically damped: `(a + b t) e^{-omega t}`.
            let a = x0;
            let b = v0 + omega_n * x0;
            let envelope = (-omega_n * dt).exp();
            (
                target + envelope * (a + b * dt),
                envelope * (b - omega_n * (a + b * dt)),
            )
        } else {
            // Overdamped: sum of two decaying exponentials.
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
                target + relative,
                r1 * relative + e1 * velocity_coeff * decay,
            )
        };
        SpringState::new(x, v)
    }
}

fn sanitize_stiffness(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.max(STIFFNESS_FLOOR)
    } else {
        fallback
    }
}

fn sanitize_damping(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        fallback
    }
}

impl RetargetSpring {
    /// Converts this retargetable spring into a [`crate::spring_solver::Spring1D`]
    /// preserving current position, velocity, target, stiffness, and damping.
    pub fn to_spring_1d(&self) -> crate::spring_solver::Spring1D {
        let mut s =
            crate::spring_solver::Spring1D::new(self.state.position, self.stiffness, self.damping);
        if self.target.is_finite() {
            s.target = self.target;
        }
        if self.state.velocity.is_finite() {
            s.velocity = self.state.velocity;
        }
        s
    }

    /// Pairs two [`RetargetSpring`] axes into a [`crate::spring_solver::Spring2D`].
    pub fn pair_to_spring_2d(x: &Self, y: &Self) -> crate::spring_solver::Spring2D {
        crate::spring_solver::Spring2D {
            x: x.to_spring_1d(),
            y: y.to_spring_1d(),
        }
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

    /// Advance far enough to build measurable momentum toward `target`.
    fn with_momentum(steps: usize) -> RetargetSpring {
        let mut spring = RetargetSpring::with_defaults(0.0, 200.0);
        for _ in 0..steps {
            spring.advance(DT);
        }
        assert!(spring.velocity() > 0.0, "expected rightward momentum");
        spring
    }

    #[test]
    fn overdamped_near_equal_roots_keep_initial_velocity() {
        let critical = 2.0 * (1.0e6_f32 * 1.0e-6_f32).sqrt();
        let mut spring = RetargetSpring::new(0.0, 0.0, 1.0e-6, critical * (1.0 + 2.0e-4));
        spring.mass = 1.0e6;
        spring.state = SpringState::new(0.0, 1.0);
        let before = spring.position();
        spring.advance(Duration::from_secs(1));
        assert!(
            spring.position() > before + 0.1,
            "initial velocity must move a near-critical overdamped spring"
        );
        assert!(spring.velocity() > 0.0, "velocity must not be discarded");
    }

    #[test]
    fn overdamped_near_equal_roots_keep_nonzero_initial_position() {
        let critical = 2.0 * (1.0e6_f32 * 1.0e-6_f32).sqrt();
        let mut spring = RetargetSpring::new(0.0, 0.0, 1.0e-6, critical * (1.0 + 2.0e-4));
        spring.mass = 1.0e6;
        spring.state = SpringState::new(0.5, 1.0);

        spring.advance(Duration::ZERO);
        assert!(
            (spring.position() - 0.5).abs() < 1e-4,
            "zero-step advance must not erase the initial position"
        );

        spring.advance(Duration::from_millis(16));
        assert!(
            spring.position() > 0.4 && spring.position() < 0.7,
            "frame-sized step must keep the spring near its displacement, got {}",
            spring.position()
        );
    }

    #[test]
    fn retarget_preserves_pre_interrupt_velocity_exactly() {
        // Primary pin: the velocity the new motion starts with is the velocity
        // the interrupted spring had at the retarget instant — not zero.
        let mut spring = with_momentum(10);
        let v_before = spring.velocity();
        let x_before = spring.position();

        let initial = spring.retarget(-50.0, 180.0, 22.0);

        assert_eq!(initial.velocity, v_before, "retarget must keep velocity");
        assert_eq!(spring.velocity(), v_before);
        assert_eq!(initial.position, x_before, "retarget must keep position");
        assert_eq!(spring.position(), x_before);
        assert_eq!(spring.target, -50.0);
    }

    #[test]
    fn retarget_settles_at_the_new_target() {
        // Completion condition: after retarget the spring settles at the new
        // target (and pins exactly on it with zero velocity).
        let mut spring = with_momentum(8);
        spring.retarget(-50.0, 180.0, 22.0);

        let mut settled = false;
        for _ in 0..2_000 {
            if spring.advance(DT) {
                settled = true;
                break;
            }
        }
        assert!(settled, "spring never settled at the new target");
        assert_eq!(spring.position(), -50.0);
        assert_eq!(spring.velocity(), 0.0);
        assert!(spring.is_settled());
    }

    #[test]
    fn velocity_preserving_retarget_differs_from_zero_velocity_restart() {
        // Discriminating pin: a naive implementation that builds a fresh
        // spring at the current position (velocity 0) diverges immediately.
        let mut spring = with_momentum(10);
        let v_before = spring.velocity();
        let x_at = spring.position();

        let preserved = spring.retarget(-100.0, 180.0, 22.0);
        assert_eq!(preserved.velocity, v_before);

        let mut naive = RetargetSpring::new(x_at, -100.0, 180.0, 22.0);
        assert_eq!(naive.velocity(), 0.0);

        spring.advance(DT);
        naive.advance(DT);
        assert!(
            spring.position() > naive.position() + 1.0,
            "preserved momentum must carry the body further right than a zero-velocity restart"
        );
    }

    #[test]
    fn retarget_carries_momentum_past_old_position_before_reversing() {
        // Retarget against the direction of travel: carried velocity should
        // push the body further right before the spring pulls it back.
        let mut spring = with_momentum(6);
        let v_before = spring.velocity();
        let x_before = spring.position();

        spring.retarget(-100.0, 180.0, 22.0);
        assert_eq!(spring.velocity(), v_before);

        let mut max_x = x_before;
        let mut settled = false;
        for _ in 0..2_000 {
            if spring.advance(DT) {
                settled = true;
                break;
            }
            max_x = max_x.max(spring.position());
        }
        assert!(settled);
        assert!(
            max_x > x_before + 1.0,
            "momentum should carry the body past the old position before reversing"
        );
        assert_eq!(spring.position(), -100.0);
    }

    #[test]
    fn retarget_installs_new_physical_parameters() {
        let mut spring = RetargetSpring::with_defaults(0.0, 100.0);
        spring.advance(DT);
        spring.retarget(300.0, 500.0, 8.0);
        assert_eq!(spring.target, 300.0);
        assert_eq!(spring.stiffness, 500.0);
        assert_eq!(spring.damping, 8.0);
        // Unrelated invariants survive.
        assert_eq!(spring.mass, 1.0);
        assert_eq!(spring.rest_position, 0.01);
        assert_eq!(spring.rest_speed, 0.05);
    }

    #[test]
    fn retarget_sanitizes_parameters_without_touching_state() {
        let mut spring = with_momentum(6);
        let before = spring.state;
        let initial = spring.retarget(-10.0, -5.0, f32::NAN);

        assert_eq!(initial, before, "state must survive retarget unchanged");
        assert_eq!(spring.stiffness, STIFFNESS_FLOOR);
        assert_eq!(spring.damping, DEFAULT_DAMPING);
        assert!(spring.state.position.is_finite());
        assert!(spring.state.velocity.is_finite());
    }

    #[test]
    fn non_finite_state_does_not_propagate() {
        let mut spring = RetargetSpring::with_defaults(f32::NAN, 100.0);
        spring.state.velocity = f32::INFINITY;
        spring.advance(DT);
        assert!(spring.position().is_finite());
        assert!(spring.velocity().is_finite());
    }

    #[test]
    fn non_finite_parameters_do_not_poison_solution_or_conversion() {
        let mut spring = RetargetSpring::new(f32::NAN, f32::INFINITY, f32::INFINITY, f32::NAN);
        spring.mass = f32::INFINITY;
        spring.target = f32::NAN;
        spring.advance(DT);
        assert!(spring.position().is_finite());
        assert!(spring.velocity().is_finite());
        assert!(spring.target.is_finite());

        spring.target = f32::INFINITY;
        spring.state.velocity = f32::NAN;
        let s1 = spring.to_spring_1d();
        assert!(s1.target.is_finite());
        assert!(s1.velocity.is_finite());
    }

    #[test]
    fn retarget_spring_converts_to_spring_solver_1d_and_2d() {
        let mut sx = RetargetSpring::with_defaults(10.0, 50.0);
        sx.state.velocity = 12.5;
        let mut sy = RetargetSpring::with_defaults(20.0, -30.0);
        sy.state.velocity = -4.0;

        let s1 = sx.to_spring_1d();
        assert_eq!(s1.value, 10.0);
        assert_eq!(s1.target, 50.0);
        assert_eq!(s1.velocity, 12.5);

        let mut s2 = RetargetSpring::pair_to_spring_2d(&sx, &sy);
        s2.step(0.016);
        assert!(s2.x.value > 10.0);
        assert!(s2.y.value < 20.0);
    }

    #[test]
    fn retarget_spring_round_trips_motion_state_1d() {
        let mut spring = RetargetSpring::with_defaults(0.0, 100.0);
        let token = crate::motion::MotionState1D::new(24.5, 180.0);
        let seeded = spring.resume_from(token);
        assert_eq!(seeded.position, 24.5);
        assert_eq!(seeded.velocity, 180.0);
        assert_eq!(spring.state(), token);
    }
}
