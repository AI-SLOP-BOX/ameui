//! Animation and motion primitives.

pub mod spring;

/// Minimal kinematics handoff token shared across gesture and spring state machines.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MotionState1D {
    /// Current position (or normalized progress `0.0..=1.0`).
    pub position: f64,
    /// Current velocity (`units/sec` or `progress/sec`).
    pub velocity: f64,
}

impl MotionState1D {
    pub const ZERO: Self = Self {
        position: 0.0,
        velocity: 0.0,
    };

    pub const fn new(position: f64, velocity: f64) -> Self {
        Self { position, velocity }
    }

    /// Returns a finite-safe copy, replacing non-finite values with `0.0`.
    pub fn sanitized(self) -> Self {
        Self {
            position: if self.position.is_finite() {
                self.position
            } else {
                0.0
            },
            velocity: if self.velocity.is_finite() {
                self.velocity
            } else {
                0.0
            },
        }
    }
}
