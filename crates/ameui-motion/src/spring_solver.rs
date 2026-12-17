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
        let dt = dt_sec.min(0.05);
        let force = -stiffness * (value - target) - damping * velocity;
        let next_velocity = velocity + force * dt;
        let next_value = value + next_velocity * dt;
        self.target = target;
        self.stiffness = stiffness;
        self.damping = damping;
        if next_velocity.is_finite() && next_value.is_finite() {
            self.velocity = next_velocity;
            self.value = next_value;
        } else {
            self.velocity = 0.0;
            self.value = target;
        }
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
        self.value = clean.position as f32;
        self.velocity = clean.velocity as f32;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
