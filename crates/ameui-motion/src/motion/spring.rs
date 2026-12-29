//! Velocity-carrying spring motion (REQ-356).
//!
//! Unlike `Easing::Spring` — a closed-form, finite-duration curve used by
//! `AnimationSpec{ duration_ms }` — this module provides the general physics
//! contract: a spring that integrates `x`/`v` continuously, so changing the
//! target mid-flight keeps the current position *and* velocity and retargets
//! naturally.
//!
//! Hosts that opt in hold a `SpringDriver`, call `advance(dt)` per frame,
//! and read `position()`. `AnimationSpec` users are unaffected; the two
//! contracts compose but do not talk to each other yet (see the module
//! comments in `REQUESTS.md`).
//!
//! Contract:
//! * `advance(dt)` integrates any fixed step forward. The closed form is
//!   stable for any `dt >= 0`; variable frame times pass the actual delta.
//! * `retarget(target)` sets a new equilibrium target without touching
//!   `x`/`v`. Because both are stored inside the driver, the motion
//!   continues toward the new goal from wherever it is.
//! * `is_settled` reports convergence: `|x - target| <= rest_position` and
//!   `|v| <= rest_speed`. Hosts use it to stop scheduling frames.
//! * Negative `stiffness` or `damping` is handled by clamping; non-finite
//!   state never propagates — `advance` falls back to the prior state.

use std::time::Duration;

/// Damping regime classification for a spring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    Underdamped,
    CriticallyDamped,
    Overdamped,
}

/// Closed-form damped spring driven by target position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// Spring constant (k). Must be > 0; clamped to a small positive floor.
    pub stiffness: f32,
    /// Damping coefficient (c). Must be >= 0; clamped to 0.
    pub damping: f32,
    /// Mass (m). Values <= 0 are clamped to a small positive floor.
    pub mass: f32,
    /// Resting position tolerance: |x - target| < value to settle.
    pub rest_position: f32,
    /// Resting velocity tolerance: |v| < value to settle.
    pub rest_speed: f32,
}

impl Spring {
    /// Creates a spring with sensible defaults (180, 22, 1, 0.01, 0.05).
    pub const fn with_defaults() -> Self {
        Self {
            stiffness: 180.0,
            damping: 22.0,
            mass: 1.0,
            rest_position: 0.01,
            rest_speed: 0.05,
        }
    }

    /// Natural frequency ωₙ (rad/s).
    pub fn natural_frequency(&self) -> f32 {
        (self.stiffness_clamped() / self.mass_clamped()).sqrt()
    }

    /// Damping ratio ζ.
    pub fn damping_ratio(&self) -> f32 {
        let k = self.stiffness_clamped();
        let m = self.mass_clamped();
        let c = self.damping_clamped();
        c / (2.0 * (m * k).sqrt())
    }

    /// Which regime this spring is operating in.
    pub fn regime(&self) -> Regime {
        let ratio = self.damping_ratio();
        if (ratio - 1.0).abs() <= 1e-4 {
            Regime::CriticallyDamped
        } else if ratio < 1.0 {
            Regime::Underdamped
        } else {
            Regime::Overdamped
        }
    }

    /// Creates a critically-damped spring tuned to settle within roughly
    /// `duration` from the rest state to the target.
    pub fn critically_damped(duration: Duration) -> Self {
        let seconds = duration.as_secs_f32().max(1e-3);
        let omega = 5.0 / seconds;
        let mass = 1.0_f32;
        Self {
            stiffness: omega * omega * mass,
            damping: 2.0 * omega * mass,
            mass,
            rest_position: 0.01,
            rest_speed: 0.05,
        }
    }

    fn stiffness_clamped(&self) -> f32 {
        if self.stiffness.is_finite() {
            self.stiffness.max(1e-6)
        } else {
            180.0
        }
    }

    fn damping_clamped(&self) -> f32 {
        if self.damping.is_finite() {
            self.damping.max(0.0)
        } else {
            22.0
        }
    }

    fn mass_clamped(&self) -> f32 {
        if self.mass.is_finite() {
            self.mass.max(1e-6)
        } else {
            1.0
        }
    }
}

/// Continuous position/velocity state for one spring-driven property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    /// Current position (x).
    pub position: f32,
    /// Current velocity (v = dx/dt), units of x per second.
    pub velocity: f32,
}

impl Default for SpringState {
    fn default() -> Self {
        Self {
            position: 0.0,
            velocity: 0.0,
        }
    }
}

impl SpringState {
    pub const fn new(position: f32, velocity: f32) -> Self {
        Self { position, velocity }
    }
}

impl Spring {
    /// Closed-form solution at `elapsed` after `state` while moving toward
    /// `target`. Useful for headless assertions; `advance` is the per-frame
    /// entry point.
    pub fn solution_at(&self, state: SpringState, target: f32, elapsed: Duration) -> (f32, f32) {
        let dt = elapsed.as_secs_f32().max(0.0);
        let m = self.mass_clamped();
        let k = self.stiffness_clamped();
        let c = self.damping_clamped();
        let target = if target.is_finite() { target } else { 0.0 };
        let omega_n = (k / m).sqrt();
        let zeta = c / (2.0 * (m * k).sqrt());
        let x0 = state.position - target;
        let v0 = state.velocity;

        if zeta < 1.0 - 1e-4 {
            let omega_d = omega_n * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega_n * dt).exp();
            let cos = (omega_d * dt).cos();
            let sin = (omega_d * dt).sin();
            let a = x0;
            let b = (v0 + zeta * omega_n * x0) / omega_d;
            let x = target + decay * (a * cos + b * sin);
            let dxdt = decay
                * ((-zeta * omega_n) * (a * cos + b * sin)
                    + (-a * omega_d * sin + b * omega_d * cos));
            (x, dxdt)
        } else if (zeta - 1.0).abs() <= 1e-4 {
            let a = x0;
            let b = v0 + omega_n * x0;
            let envelope = (-omega_n * dt).exp();
            let x = target + envelope * (a + b * dt);
            let dxdt = envelope * (b - omega_n * (a + b * dt));
            (x, dxdt)
        } else {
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
        }
    }

    /// Advance the state by `dt` toward `target`. Non-finite inputs/outputs
    /// never propagate; the prior state is returned on numerical fault.
    pub fn advance(&self, state: SpringState, target: f32, dt: Duration) -> SpringState {
        // Never propagate non-finite inputs: reset them to finite defaults.
        let position = if state.position.is_finite() {
            state.position
        } else {
            0.0
        };
        let velocity = if state.velocity.is_finite() {
            state.velocity
        } else {
            0.0
        };
        let target = if target.is_finite() { target } else { 0.0 };
        let (next_position, next_velocity) =
            self.solution_at(SpringState::new(position, velocity), target, dt);
        if !next_position.is_finite() || !next_velocity.is_finite() {
            return SpringState::new(position, velocity);
        }
        SpringState::new(next_position, next_velocity)
    }

    /// Whether `state` is within rest thresholds of `target`.
    pub fn is_settled(&self, state: SpringState, target: f32) -> bool {
        (state.position - target).abs() <= self.rest_position
            && state.velocity.abs() <= self.rest_speed
    }
}

/// Spring driver holding equilibrium target plus continuous position/velocity.
/// Retargeting changes the goal without disturbing `x`/`v`.
#[derive(Debug, Clone)]
pub struct SpringDriver {
    /// Physics parameters.
    pub config: Spring,
    /// Equilibrium target of the current motion.
    pub target: f32,
    /// Continuous physical state; position and velocity travel together.
    pub state: SpringState,
}

impl SpringDriver {
    pub const fn new(config: Spring, position: f32, target: f32) -> Self {
        Self {
            config,
            target,
            state: SpringState {
                position,
                velocity: 0.0,
            },
        }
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

    /// Resumes the driver from a [`crate::motion::MotionState1D`] handoff token,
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

    /// Change the goal without touching `x`/`v`. The body keeps its
    /// rightward speed at the retarget moment and curves toward the new
    /// target, exactly the behavior `.ame` motion consumers need.
    pub fn retarget(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Hard-sync the value to a user-driven position (e.g. drag). Resets
    /// velocity to zero so the next release does not oscillate.
    pub fn drag_to(&mut self, position: f32) {
        if position.is_finite() {
            self.state.position = position;
        }
        self.state.velocity = 0.0;
    }

    /// Enter spring motion from an explicit outgoing velocity (units/s) and
    /// a target. Headless hosts use this for flick-to-settle simulations.
    pub fn release(&mut self, velocity: f32, target: f32) {
        self.state.velocity = if velocity.is_finite() { velocity } else { 0.0 };
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Advance one step. Returns whether the driver has settled; settled
    /// drivers pin exactly on `(target, 0)` so callers can stop ticking.
    pub fn advance(&mut self, dt: Duration) -> bool {
        if !self.target.is_finite() {
            self.target = 0.0;
        }
        self.state = self.config.advance(self.state, self.target, dt);
        if self.config.is_settled(self.state, self.target) {
            self.state = SpringState::new(self.target, 0.0);
            return true;
        }
        false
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

    #[test]
    fn settled_driver_pins_to_target_and_stops() {
        let config = Spring::with_defaults();
        let mut driver = SpringDriver::new(config, 0.0, 200.0);
        let dt = Duration::from_millis(16);
        for _ in 0..2_000 {
            if driver.advance(dt) {
                assert_eq!(driver.state.position, 200.0);
                assert_eq!(driver.state.velocity, 0.0);
                return;
            }
        }
        panic!("driver never settled within 32 seconds");
    }

    #[test]
    fn critically_damped_factory_settles_quickly() {
        let spring = Spring::critically_damped(Duration::from_millis(250));
        let mut state = SpringState::default();
        for _ in 0..1_000 {
            state = spring.advance(state, 100.0, Duration::from_millis(1));
            if spring.is_settled(state, 100.0) {
                break;
            }
        }
        assert!(
            spring.is_settled(state, 100.0),
            "critically damped spring did not settle within 1 second"
        );
    }

    #[test]
    fn retarget_mid_flight_carries_velocity_to_new_target() {
        let config = Spring::with_defaults();
        let mut driver = SpringDriver::new(config, 0.0, 100.0);
        let dt = Duration::from_millis(16);
        for _ in 0..10 {
            driver.advance(dt);
        }
        let before = driver.state;
        assert!(before.position > 0.0 && before.velocity > 0.0);

        driver.retarget(-50.0);
        assert_eq!(driver.state, before, "retarget must not perturb x/v");

        driver.advance(dt);
        // The old velocity is still present at the retarget instant, so the
        // body keeps drifting rightward or holds before curving back.
        assert!(driver.state.velocity > 0.0 || driver.state.position >= before.position);
        // The motion must eventually reach and settle at the new target.
        for _ in 0..2_000 {
            if driver.advance(dt) {
                assert_eq!(driver.state.position, -50.0);
                return;
            }
        }
        panic!("never settled at the new target");
    }

    #[test]
    fn release_carries_flick_velocity_into_the_spring() {
        let config = Spring::with_defaults();
        let mut driver = SpringDriver::new(config, 300.0, 0.0);
        driver.drag_to(300.0);
        driver.release(500.0, 0.0);
        let start = driver.state.position;
        driver.advance(Duration::from_millis(16));
        // The flick carries the body away from the drag point before the
        // spring re-centers it.
        assert!(driver.state.position > start);
    }

    #[test]
    fn non_finite_inputs_become_finite() {
        let spring = Spring::with_defaults();
        let state = SpringState::new(f32::NAN, f32::INFINITY);
        let result = spring.advance(state, 100.0, Duration::from_millis(16));
        assert!(result.position.is_finite());
        assert!(result.velocity.is_finite());
    }

    #[test]
    fn non_finite_config_and_driver_targets_are_sanitized() {
        let spring = Spring {
            stiffness: f32::INFINITY,
            damping: f32::INFINITY,
            mass: f32::INFINITY,
            rest_position: 0.01,
            rest_speed: 0.05,
        };
        assert!(spring.natural_frequency().is_finite());
        assert!(spring.damping_ratio().is_finite());
        let stepped = spring.advance(SpringState::default(), f32::NAN, Duration::from_millis(16));
        assert!(stepped.position.is_finite());
        assert!(stepped.velocity.is_finite());

        let mut driver = SpringDriver::new(spring, 10.0, 20.0);
        driver.retarget(f32::NAN);
        assert_eq!(driver.target, 20.0);
        driver.drag_to(f32::INFINITY);
        assert_eq!(driver.state.position, 10.0);
        driver.release(f32::NAN, f32::INFINITY);
        assert_eq!(driver.state.velocity, 0.0);
        assert_eq!(driver.target, 20.0);
        driver.target = f32::NAN;
        driver.advance(Duration::from_millis(16));
        assert!(driver.target.is_finite());
        assert!(driver.position().is_finite());
    }

    #[test]
    fn underdamped_spring_overshoots_and_returns() {
        let spring = Spring {
            stiffness: 500.0,
            damping: 8.0,
            mass: 1.0,
            rest_position: 1e-4,
            rest_speed: 1e-4,
        };
        assert_eq!(spring.regime(), Regime::Underdamped);
        let mut state = SpringState::default();
        let mut max_x = 0.0_f32;
        for _ in 0..4_000 {
            state = spring.advance(state, 100.0, Duration::from_millis(1));
            max_x = max_x.max(state.position);
            if spring.is_settled(state, 100.0) {
                break;
            }
        }
        assert!(
            max_x > 100.0,
            "underdamped spring should overshoot the target"
        );
        assert!(
            spring.is_settled(state, 100.0),
            "spring should settle after overshoot"
        );
    }

    #[test]
    fn overdamped_spring_never_overshoots() {
        let spring = Spring {
            stiffness: 300.0,
            damping: 60.0,
            mass: 1.0,
            rest_position: 1e-2,
            rest_speed: 1e-2,
        };
        assert_eq!(spring.regime(), Regime::Overdamped);
        let mut state = SpringState::default();
        for _ in 0..10_000 {
            state = spring.advance(state, 100.0, Duration::from_millis(1));
            assert!(
                state.position <= 100.0 + 1e-3,
                "overshoot in overdamped regime ({})",
                state.position
            );
            if spring.is_settled(state, 100.0) {
                return;
            }
        }
        panic!("overdamped spring never settled");
    }

    #[test]
    fn spring_driver_round_trips_motion_state_1d() {
        let mut driver = SpringDriver::new(Spring::with_defaults(), 0.0, 100.0);
        let token = crate::motion::MotionState1D::new(32.5, 240.0);
        let seeded = driver.resume_from(token);
        assert_eq!(seeded.position, 32.5);
        assert_eq!(seeded.velocity, 240.0);
        assert_eq!(driver.state(), token);
    }
}
