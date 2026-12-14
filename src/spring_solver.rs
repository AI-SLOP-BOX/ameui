//! Multi-dimensional damped spring solver for 2D motion & RGBA transitions (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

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
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness: stiffness.max(1.0),
            damping: damping.max(0.1),
        }
    }

    pub fn step(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        let dt = dt_sec.min(0.05);
        let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
        self.velocity += force * dt;
        self.value += self.velocity * dt;
    }

    pub fn is_settled(&self, epsilon: f32) -> bool {
        (self.value - self.target).abs() <= epsilon && self.velocity.abs() <= epsilon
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
        self.x.target = tx;
        self.y.target = ty;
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
}
