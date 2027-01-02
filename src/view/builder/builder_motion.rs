use super::builder::build_node;
use super::*;

pub(crate) fn build_motion_node(
    view: View,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<Result<(ViewKind, Vec<ViewNode>), View>, ViewBuildError> {
    let result = match view {
        View::Collision {
            frequency_hz,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.05..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "collision frequency must be finite and in [0.05, 8] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Collision { frequency_hz },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Flocking { child } => (
            ViewKind::Flocking {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HeightReveal { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "height reveal must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::HeightReveal { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Minimize { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "minimize duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Minimize { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::RollingNumber {
            value,
            duration_ms,
            child,
        } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "rolling number duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::RollingNumber { value, duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ChartLine { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "chart line duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ChartLine { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ProgressMorph { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "progress morph duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ProgressMorph { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.6).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "haze amplitude must be finite and in [0, 0.6] radians".to_owned(),
                ));
            }
            if !frequency_hz.is_finite() || !(0.02..=4.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "haze frequency must be finite and in [0.02, 4] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Haze {
                    amplitude_rad,
                    frequency_hz,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Glow { child } => (
            ViewKind::Glow {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Float { amplitude, child } => {
            if !amplitude.is_finite() || !(0.0..=4.0).contains(&amplitude) {
                return Err(ViewBuildError::InvalidTree(
                    "float amplitude must be finite and in [0, 4]".to_owned(),
                ));
            }
            (
                ViewKind::Float { amplitude },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Tilt {
            amplitude_rad,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.3).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "tilt amplitude must be finite and in [0, 0.3] radians".to_owned(),
                ));
            }
            (
                ViewKind::Tilt { amplitude_rad },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Orbit {
            revolutions_per_second,
            child,
        } => {
            if !revolutions_per_second.is_finite()
                || !(0.02..=4.0).contains(&revolutions_per_second)
            {
                return Err(ViewBuildError::InvalidTree(
                    "orbit rate must be finite and in [0.02, 4] rev/s".to_owned(),
                ));
            }
            (
                ViewKind::Orbit {
                    revolutions_per_second,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Radiate { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "radiate duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Radiate { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Typewriter {
            chars_per_second,
            child,
        } => {
            if !chars_per_second.is_finite() || !(0.1..=400.0).contains(&chars_per_second) {
                return Err(ViewBuildError::InvalidTree(
                    "typewriter speed must be finite and in [0.1, 400] chars/s".to_owned(),
                ));
            }
            (
                ViewKind::Typewriter { chars_per_second },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Reveal { duration_ms, child } => (
            ViewKind::Reveal { duration_ms },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::BorderTracer { speed, child } => (
            ViewKind::BorderTracer { speed },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.02..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum frequency must be finite and between 0.02 and 8 Hz".to_owned(),
                ));
            }
            if !amplitude_rad.is_finite() || !(0.0..=1.2).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum amplitude must be finite and between 0 and 1.2 radians".to_owned(),
                ));
            }
            if !damping_seconds.is_finite() || damping_seconds <= 0.0 {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum damping must be finite and greater than zero".to_owned(),
                ));
            }
            (
                ViewKind::Pendulum {
                    frequency_hz,
                    amplitude_rad,
                    damping_seconds,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Feel { spec, child } => (
            ViewKind::Feel { spec: spec.clone() },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::PressScale { min_scale, child } => {
            if !min_scale.is_finite() || !(0.1..=2.0).contains(&min_scale) {
                return Err(ViewBuildError::InvalidTree(
                    "press scale must be finite and in [0.1, 2.0]".to_owned(),
                ));
            }
            (
                ViewKind::PressScale { min_scale },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Ripple { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "ripple duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Ripple { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::DragInertia {
            stiffness,
            damping,
            max_offset,
            child,
        } => {
            if !stiffness.is_finite() || !(1.0..=10_000.0).contains(&stiffness) {
                return Err(ViewBuildError::InvalidTree(
                    "drag inertia stiffness must be in [1, 10000]".to_owned(),
                ));
            }
            if !damping.is_finite() || !(0.0..=1_000.0).contains(&damping) {
                return Err(ViewBuildError::InvalidTree(
                    "drag inertia damping must be in [0, 1000]".to_owned(),
                ));
            }
            if !max_offset.is_finite() || !(1.0..=4096.0).contains(&max_offset) {
                return Err(ViewBuildError::InvalidTree(
                    "drag inertia max_offset must be in [1, 4096]".to_owned(),
                ));
            }
            (
                ViewKind::DragInertia {
                    stiffness,
                    damping,
                    max_offset,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        view => return Ok(Err(view)),
    };
    Ok(Ok(result))
}
