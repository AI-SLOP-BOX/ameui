//! Standard UI easing curves (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EaseKind {
    Linear,
    QuadIn,
    QuadOut,
    QuadInOut,
    CubicOut,
    CubicInOut,
    ExpoOut,
    BackOut,
    ElasticOut,
}

/// Evaluates `kind` at normalized progress `t` in `[0.0, 1.0]`.
pub fn sample_easing(kind: EaseKind, t: f32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let t = t.clamp(0.0, 1.0);
    match kind {
        EaseKind::Linear => t,
        EaseKind::QuadIn => t * t,
        EaseKind::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
        EaseKind::QuadInOut => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
            }
        }
        EaseKind::CubicOut => 1.0 - (1.0 - t).powi(3),
        EaseKind::CubicInOut => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
            }
        }
        EaseKind::ExpoOut => {
            if t >= 1.0 {
                1.0
            } else {
                1.0 - 2.0_f32.powf(-10.0 * t)
            }
        }
        EaseKind::BackOut => {
            const C1: f32 = 1.70158;
            const C3: f32 = C1 + 1.0;
            1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
        }
        EaseKind::ElasticOut => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                const C4: f32 = (2.0 * PI) / 3.0;
                2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * C4).sin() + 1.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_easings_pin_endpoints_and_overshoot_curves_behave() {
        for kind in [
            EaseKind::Linear,
            EaseKind::QuadIn,
            EaseKind::QuadOut,
            EaseKind::QuadInOut,
            EaseKind::CubicOut,
            EaseKind::CubicInOut,
            EaseKind::ExpoOut,
            EaseKind::BackOut,
            EaseKind::ElasticOut,
        ] {
            assert!((sample_easing(kind, 0.0) - 0.0).abs() < 1e-3);
            assert!((sample_easing(kind, 1.0) - 1.0).abs() < 1e-3);
        }
        assert!(sample_easing(EaseKind::BackOut, 0.7) > 1.0);
    }
}
