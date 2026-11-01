//! Shared interpolation state and easing curves for widget animations.

use std::time::Instant;

pub(super) struct SplitPaneTween {
    pub(super) target: f32,
    pub(super) from: f32,
    pub(super) started: Instant,
    pub(super) duration: std::time::Duration,
    pub(super) easing: crate::view::Easing,
}

pub(super) struct InsetsTween {
    pub(super) target: [f32; 4],
    pub(super) from: [f32; 4],
    pub(super) started: Instant,
    pub(super) duration: std::time::Duration,
    pub(super) easing: crate::view::Easing,
}

impl InsetsTween {
    pub(super) fn sample(&self, now: Instant) -> [f32; 4] {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = apply_easing(self.easing, progress);
        std::array::from_fn(|index| {
            self.from[index] + (self.target[index] - self.from[index]) * eased
        })
    }
}

pub(super) struct PositionTween {
    pub(super) target: [f32; 6],
    pub(super) from: [f32; 6],
    pub(super) started: Instant,
    pub(super) duration: std::time::Duration,
    pub(super) easing: crate::view::Easing,
}

pub(super) struct FrameTween {
    pub(super) target: [Option<f32>; 2],
    pub(super) from: [Option<f32>; 2],
    pub(super) started: Instant,
    pub(super) duration: std::time::Duration,
    pub(super) easing: crate::view::Easing,
}

impl FrameTween {
    pub(super) fn sample(&self, now: Instant) -> [Option<f32>; 2] {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = apply_easing(self.easing, progress);
        std::array::from_fn(|index| match (self.from[index], self.target[index]) {
            (Some(from), Some(target)) => Some(from + (target - from) * eased),
            (_, target) => target,
        })
    }
}

impl PositionTween {
    pub(super) fn sample(&self, now: Instant) -> [f32; 6] {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = apply_easing(self.easing, progress);
        std::array::from_fn(|index| {
            self.from[index] + (self.target[index] - self.from[index]) * eased
        })
    }
}

pub(super) type OpacityTween = SplitPaneTween;

pub(super) fn apply_easing(easing: crate::view::Easing, progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    match easing {
        crate::view::Easing::Linear => progress,
        crate::view::Easing::EaseIn => progress * progress,
        crate::view::Easing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
        crate::view::Easing::EaseInOut => {
            if progress < 0.5 {
                2.0 * progress * progress
            } else {
                1.0 - (-2.0 * progress + 2.0).powi(2) / 2.0
            }
        }
        crate::view::Easing::EaseInOutCubic => {
            if progress < 0.5 {
                4.0 * progress.powi(3)
            } else {
                1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
            }
        }
        crate::view::Easing::EaseOutCubic => 1.0 - (1.0 - progress).powi(3),
        crate::view::Easing::EaseOutBack => {
            let overshoot = 1.70158;
            1.0 + (overshoot + 1.0) * (progress - 1.0).powi(3)
                + overshoot * (progress - 1.0).powi(2)
        }
        crate::view::Easing::Spring {
            damping_ratio_milli,
        } => {
            // Normalize the damped step response to land exactly on the
            // requested target at the configured duration.
            fn response(t: f32, damping: f32) -> f32 {
                let omega = 7.0;
                if damping < 0.999 {
                    let damped_omega = omega * (1.0 - damping * damping).sqrt();
                    1.0 - (-damping * omega * t).exp()
                        * ((damped_omega * t).cos()
                            + damping / (1.0 - damping * damping).sqrt() * (damped_omega * t).sin())
                } else if damping <= 1.001 {
                    1.0 - (-omega * t).exp() * (1.0 + omega * t)
                } else {
                    let root = (damping * damping - 1.0).sqrt();
                    let slow = -omega * (damping - root);
                    let fast = -omega * (damping + root);
                    1.0 + (slow * (fast * t).exp() - fast * (slow * t).exp()) / (fast - slow)
                }
            }
            let damping = f32::from(damping_ratio_milli) / 1000.0;
            let end = response(1.0, damping);
            if end.abs() > f32::EPSILON {
                response(progress, damping) / end
            } else {
                progress
            }
        }
    }
}

impl SplitPaneTween {
    pub(super) fn sample(&self, now: Instant) -> f32 {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = apply_easing(self.easing, progress);
        self.from + (self.target - self.from) * eased
    }
}
