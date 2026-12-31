//! Multi-dimensional damped spring solver for 2D motion & RGBA transitions (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring1D {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        let initial = finite_or(initial, 0.0);
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness: finite_or(stiffness, 1.0).max(1.0),
            damping: finite_or(damping, 0.1).max(0.1),
        }
    }

    pub fn step(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        let target = finite_or(self.target, 0.0);
        let value = finite_or(self.value, target);
        let velocity = finite_or(self.velocity, 0.0);
        let stiffness = finite_or(self.stiffness, 1.0).max(1.0);
        let damping = finite_or(self.damping, 0.1).max(0.1);
        let k = f64::from(stiffness);
        let c = f64::from(damping);
        let t = f64::from(dt_sec);
        let omega = k.sqrt();
        let zeta = c / (2.0 * omega);
        let x0 = f64::from(value) - f64::from(target);
        let v0 = f64::from(velocity);
        let (x, v) = if zeta < 1.0 - 1e-4 {
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * t).exp();
            let (sin, cos) = (omega_d * t).sin_cos();
            let a = x0;
            let b = (v0 + zeta * omega * x0) / omega_d;
            let base = a * cos + b * sin;
            let d_base = -a * omega_d * sin + b * omega_d * cos;
            (decay * base, decay * (-zeta * omega * base + d_base))
        } else if (zeta - 1.0).abs() <= 1e-4 {
            let a = x0;
            let b = v0 + omega * x0;
            let envelope = (-omega * t).exp();
            (envelope * (a + b * t), envelope * (b - omega * (a + b * t)))
        } else {
            let disc = (c * c - 4.0 * k).max(0.0).sqrt();
            let r1 = -2.0 * k / (c + disc);
            let r2 = (-c - disc) / 2.0;
            let rate_gap = r1 - r2;
            let e1 = (r1 * t).exp();
            let decay = (-rate_gap * t).exp();
            let blend = -(-rate_gap * t).exp_m1() / rate_gap;
            let velocity_coeff = v0 - r1 * x0;
            let relative = e1 * (x0 + velocity_coeff * blend);
            (relative, r1 * relative + e1 * velocity_coeff * decay)
        };
        let next_value = (f64::from(target) + x) as f32;
        let next_velocity = v as f32;
        if next_value.is_finite() && next_velocity.is_finite() {
            self.value = next_value;
            self.velocity = next_velocity;
        } else {
            self.value = target;
            self.velocity = 0.0;
        }
        self.target = target;
        self.stiffness = stiffness;
        self.damping = damping;
    }

    pub fn is_settled(&self, epsilon: f32) -> bool {
        let eps = finite_or(epsilon, 0.0).max(0.0);
        (self.value - self.target).abs() <= eps && self.velocity.abs() <= eps
    }

    /// Current kinematics snapshot as a [`crate::motion::MotionState1D`].
    pub fn state(&self) -> crate::motion::MotionState1D {
        crate::motion::MotionState1D::new(f64::from(self.value), f64::from(self.velocity))
            .sanitized()
    }

    /// Resumes position and velocity from a [`crate::motion::MotionState1D`] handoff token.
    pub fn resume_from(&mut self, state: crate::motion::MotionState1D) {
        let clean = state.sanitized();
        self.value = clean
            .position
            .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
        self.velocity = clean
            .velocity
            .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    }
}

impl From<&Spring1D> for crate::motion::MotionState1D {
    fn from(spring: &Spring1D) -> Self {
        spring.state()
    }
}

impl From<Spring1D> for crate::motion::MotionState1D {
    fn from(spring: Spring1D) -> Self {
        spring.state()
    }
}

/// 2D spring follower for smooth pointer tracking, cards, and camera pan inertia.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    pub fn new(x: f32, y: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            x: Spring1D::new(x, stiffness, damping),
            y: Spring1D::new(y, stiffness, damping),
        }
    }

    pub fn set_target(&mut self, tx: f32, ty: f32) {
        if tx.is_finite() {
            self.x.target = tx;
        }
        if ty.is_finite() {
            self.y.target = ty;
        }
    }

    pub fn step(&mut self, dt_sec: f32) {
        self.x.step(dt_sec);
        self.y.step(dt_sec);
    }

    pub fn is_settled(&self, epsilon: f32) -> bool {
        self.x.is_settled(epsilon) && self.y.is_settled(epsilon)
    }
}

/// Closed-form (analytic) damped harmonic oscillator solver (`#720`).
///
/// Produces frame-rate-independent `(position, velocity)` at any elapsed time
/// across underdamped, critically damped, and overdamped regimes, and preserves
/// instantaneous position and velocity across mid-flight [`Self::retarget`] calls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalyticSpring1D {
    pub initial_position: f64,
    pub initial_velocity: f64,
    pub target: f64,
    /// Undamped natural angular frequency (rad/s, `sqrt(k / m)`).
    pub stiffness: f64,
    /// Damping ratio (`< 1` underdamped, `= 1` critical, `> 1` overdamped).
    pub damping_ratio: f64,
}

impl AnalyticSpring1D {
    pub fn new(initial: f64, target: f64, stiffness: f64, damping_ratio: f64) -> Self {
        let initial = if initial.is_finite() { initial } else { 0.0 };
        let target = if target.is_finite() { target } else { initial };
        Self {
            initial_position: initial,
            initial_velocity: 0.0,
            target,
            stiffness: if stiffness.is_finite() {
                stiffness.max(1.0)
            } else {
                200.0
            },
            damping_ratio: if damping_ratio.is_finite() {
                damping_ratio.max(0.0)
            } else {
                1.0
            },
        }
    }

    /// Evaluate `(position, velocity)` at `elapsed_sec` from the current anchor.
    pub fn sample(&self, elapsed_sec: f64) -> (f64, f64) {
        let t = if elapsed_sec.is_finite() {
            elapsed_sec.max(0.0)
        } else {
            0.0
        };
        let x0 = self.initial_position - self.target;
        let v0 = self.initial_velocity;
        let omega = self.stiffness.max(1.0).sqrt();
        let zeta = self.damping_ratio.max(0.0);

        let (x, v) = if (zeta - 1.0).abs() < 1e-4 {
            // Critically damped: (A + B*t) * e^(-w*t)
            let exp = (-omega * t).exp();
            let b = v0 + omega * x0;
            let pos = (x0 + b * t) * exp;
            let vel = (b - omega * (x0 + b * t)) * exp;
            (pos, vel)
        } else if zeta < 1.0 {
            // Underdamped
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let exp = (-zeta * omega * t).exp();
            let c1 = x0;
            let c2 = (v0 + zeta * omega * x0) / omega_d;
            let cos = (omega_d * t).cos();
            let sin = (omega_d * t).sin();
            let pos = exp * (c1 * cos + c2 * sin);
            let vel = exp
                * ((-zeta * omega * c1 + omega_d * c2) * cos
                    + (-zeta * omega * c2 - omega_d * c1) * sin);
            (pos, vel)
        } else {
            // Overdamped
            let root = (zeta * zeta - 1.0).sqrt();
            let r2 = -omega * (zeta + root);
            let r1 = -omega / (zeta + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let e1 = (r1 * t).exp();
            let e2 = (r2 * t).exp();
            let pos = c1 * e1 + c2 * e2;
            let vel = c1 * r1 * e1 + c2 * r2 * e2;
            (pos, vel)
        };

        let pos = self.target + x;
        if pos.is_finite() && v.is_finite() {
            (pos, v)
        } else {
            (self.target, 0.0)
        }
    }

    /// Sample respecting `reduced_motion`: snaps instantly to `(target, 0.0)`.
    pub fn sample_with_policy(&self, elapsed_sec: f64, reduced_motion: bool) -> (f64, f64) {
        if reduced_motion {
            (self.target, 0.0)
        } else {
            self.sample(elapsed_sec)
        }
    }

    /// Retarget at `elapsed_sec`, preserving instantaneous position and velocity.
    pub fn retarget(&mut self, elapsed_sec: f64, new_target: f64) {
        let (pos, vel) = self.sample(elapsed_sec);
        self.initial_position = pos;
        self.initial_velocity = vel;
        if new_target.is_finite() {
            self.target = new_target;
        }
    }

    /// True once position and velocity are both within their settle thresholds.
    pub fn is_settled(&self, elapsed_sec: f64, epsilon_pos: f64, epsilon_vel: f64) -> bool {
        let (pos, vel) = self.sample(elapsed_sec);
        let ep = if epsilon_pos.is_finite() {
            epsilon_pos.max(0.0)
        } else {
            0.0
        };
        let ev = if epsilon_vel.is_finite() {
            epsilon_vel.max(0.0)
        } else {
            0.0
        };
        (pos - self.target).abs() <= ep && vel.abs() <= ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring1d_large_dt_is_integrated_in_substeps() {
        let mut jumped = Spring1D::new(0.0, 220.0, 28.0);
        jumped.target = 100.0;
        jumped.step(1.0);

        let mut stepped = Spring1D::new(0.0, 220.0, 28.0);
        stepped.target = 100.0;
        for _ in 0..20 {
            stepped.step(0.05);
        }
        assert!(
            (jumped.value - stepped.value).abs() < 1e-4,
            "large dt must not be truncated to a single 50ms step"
        );
        assert!((jumped.value - 100.0).abs() < 1.0);
    }

    #[test]
    fn spring2d_converges_to_target() {
        let mut s = Spring2D::new(0.0, 0.0, 220.0, 28.0);
        s.set_target(100.0, -50.0);
        for _ in 0..120 {
            s.step(1.0 / 60.0);
        }
        assert!(s.is_settled(0.1));
        assert!((s.x.value - 100.0).abs() < 0.1);
        assert!((s.y.value + 50.0).abs() < 0.1);
    }

    #[test]
    fn spring1d_round_trips_motion_state_1d() {
        let mut s = Spring1D::new(0.0, 220.0, 28.0);
        let token = crate::motion::MotionState1D::new(18.0, -45.0);
        s.resume_from(token);
        assert_eq!(s.state(), token);
    }

    #[test]
    fn non_finite_inputs_do_not_poison_spring() {
        let mut s = Spring1D::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
        assert_eq!(s.value, 0.0);
        assert_eq!(s.target, 0.0);
        assert_eq!(s.stiffness, 1.0);
        assert_eq!(s.damping, 0.1);

        s.value = f32::INFINITY;
        s.velocity = f32::NAN;
        s.target = 10.0;
        s.step(1.0 / 60.0);
        assert!(s.value.is_finite());
        assert!(s.velocity.is_finite());

        s.stiffness = f32::MAX;
        s.value = f32::MAX;
        s.step(0.05);
        assert_eq!(s.value, 10.0);
        assert_eq!(s.velocity, 0.0);

        let mut s2 = Spring2D::new(1.0, 2.0, 200.0, 20.0);
        s2.set_target(f32::NAN, f32::INFINITY);
        assert_eq!(s2.x.target, 1.0);
        assert_eq!(s2.y.target, 2.0);
    }

    #[test]
    fn analytic_spring_is_refresh_rate_independent_and_preserves_velocity_on_retarget() {
        for zeta in [0.6, 1.0, 1.4] {
            let s = AnalyticSpring1D::new(0.0, 100.0, 220.0, zeta);
            // Sampling at 60Hz vs 120Hz for the same elapsed time must match exactly.
            let t_60 = 12.0 / 60.0;
            let t_120 = 24.0 / 120.0;
            let (p60, v60) = s.sample(t_60);
            let (p120, v120) = s.sample(t_120);
            assert!((p60 - p120).abs() < 1e-12);
            assert!((v60 - v120).abs() < 1e-12);
            assert!(s.is_settled(3.0, 0.05, 0.05));
        }

        let mut s = AnalyticSpring1D::new(0.0, 100.0, 220.0, 0.8);
        let (p_before, v_before) = s.sample(0.1);
        s.retarget(0.1, -50.0);
        let (p_after, v_after) = s.sample(0.0);
        assert!((p_before - p_after).abs() < 1e-10);
        assert!((v_before - v_after).abs() < 1e-10);

        assert_eq!(s.sample_with_policy(0.01, true), (-50.0, 0.0));
    }
}

#[cfg(test)]
mod handoff_clamp_tests {
    use super::*;

    #[test]
    fn resume_from_clamps_out_of_f32_range_values() {
        let mut s = Spring1D::new(0.0, 100.0, 10.0);
        s.resume_from(crate::motion::MotionState1D::new(1e40, 1e40));
        assert!(s.value.is_finite());
        assert!(s.velocity.is_finite());
    }
}

#[cfg(test)]
mod overdamped_cancellation_tests {
    use super::*;

    #[test]
    fn overdamped_large_zeta_does_not_freeze() {
        let s = AnalyticSpring1D::new(0.0, 1.0, 100.0, 1e8);
        let (p, v) = s.sample(1e8);
        assert!(p > 0.9 && p < 1.0 && v.is_finite());
    }
}

#[cfg(test)]
mod stiff_spring_stability_tests {
    use super::*;

    #[test]
    fn stiff_spring_first_frame_does_not_overshoot() {
        let mut s = Spring1D::new(0.0, 10_000.0, 28.0);
        s.target = 100.0;
        s.step(1.0 / 60.0);
        assert!(s.value > 0.0 && s.value < 100.0, "value={}", s.value);
        assert!(s.velocity.is_finite());
    }
}
