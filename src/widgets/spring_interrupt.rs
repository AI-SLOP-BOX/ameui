//! Velocity-preserving spring interruption: pure math slice (REQ-426).
//!
//! A spring animation that is retargeted mid-flight must not come to a dead
//! stop and then start again: doing so produces a visible *snap* (a kink in
//! the motion) exactly at the interruption. The fix is to carry the incoming
//! velocity into the new spring segment. This module holds only the
//! deterministic, finite-safe math primitives for that behaviour:
//!
//! - [`retarget_spring_position`] projects a retarget onto the starting state
//!   of a new segment: the current position plus the *carried* incoming
//!   velocity. It never resets the velocity to `0.0`.
//! - [`spring_displacement`] integrates a damped spring in closed form, so the
//!   carried velocity can be fed straight into the next segment's sample.
//!
//! The carried velocity is the whole point: starting the new segment from
//! `(current, 0.0)` would freeze the value for a frame and visibly snap the
//! motion, whereas `(current, carried_velocity)` keeps `C0`/`C1` continuity
//! across the interruption.
//!
//! This is the math-only slice. The tween binding that feeds the sampler's
//! output back into `retarget_spring_position` on each retarget is pending, so
//! nothing in the renderer consults these helpers yet — only the unit tests
//! below do.
#![allow(dead_code)] // tween wiring pending; tests consume this today

/// Project a mid-flight retarget onto the start state of a new spring segment.
///
/// Returns `(start_position, carried_velocity)`:
///
/// - `start_position` is the value the spring is at *now*, so the new segment
///   begins exactly where the old one left off (no positional jump).
/// - `carried_velocity` is the incoming velocity, passed through unchanged.
///   It is deliberately **never** set to `0.0`: zeroing it would make an
///   interrupted spring stall for a frame and visibly snap.
///
/// `new_target` and `now_ms` describe the destination and start timestamp of
/// the pending tween hand-off; the pure starting-state projection does not
/// need them yet, but they are part of the API the tween layer will call.
///
/// Finite safety: a non-finite `current` or `velocity` fails closed to `0.0`
/// independently, so one bad input cannot poison the whole retarget.
pub(crate) fn retarget_spring_position(
    current: f32,
    velocity: f32,
    new_target: f32,
    now_ms: u64,
) -> (f32, f32) {
    // Reserved for the pending tween wiring: the destination and timestamp
    // describe the new segment, while this slice only pins its start state.
    let _ = (new_target, now_ms);

    let start_position = if current.is_finite() { current } else { 0.0 };
    // Carry a finite incoming velocity verbatim — including its sign and
    // magnitude. Only a non-finite velocity degrades to rest.
    let carried_velocity = if velocity.is_finite() { velocity } else { 0.0 };
    (start_position, carried_velocity)
}

/// Motion-handoff wrapper around [`retarget_spring_position`].
pub(crate) fn retarget_motion_state(
    state: crate::motion::MotionState1D,
    new_target: f32,
    now_ms: u64,
) -> crate::motion::MotionState1D {
    let (pos, vel) = retarget_spring_position(
        state.position as f32,
        state.velocity as f32,
        new_target,
        now_ms,
    );
    crate::motion::MotionState1D::new(f64::from(pos), f64::from(vel))
}

/// The damped spring's animated scalar at `t_secs`, in closed form.
///
/// Models unit mass with `y = position - target`, solving
/// `y'' + damping * y' + stiffness * y = 0` with `y(0) = start - target` and
/// `y'(0) = velocity`, then returning `target + y(t)`. At `t = 0` this is
/// exactly `start`; with `damping > 0` it converges to `target` as `t` grows.
///
/// Three regimes are handled analytically (no step integration, so the result
/// is identical for every caller and costs the same at any timestamp):
///
/// - Underdamped (`(damping/2)^2 < stiffness`): decaying sinusoid.
/// - Critically damped (equal, within a scaled epsilon): `(a + b t) e^{-gamma t}`.
/// - Overdamped / undriven (`(damping/2)^2 > stiffness`): two decaying
///   exponentials via the characteristic roots. This form also covers
///   `stiffness == 0` (no restoring force) without dividing by zero.
///
/// Finite safety: every input is sanitized before the math, time is clamped
/// to `>= 0`, stiffness and damping are clamped to `>= 0`, near-critical
/// discriminants take the stable critical branch, and the final value is
/// guarded so a pathological input can never yield `NaN`/`inf`.
pub(crate) fn spring_displacement(
    start: f32,
    target: f32,
    velocity: f32,
    t_secs: f32,
    stiffness: f32,
    damping: f32,
) -> f32 {
    let start = finite_or_zero(start);
    let target = finite_or_zero(target);
    let velocity = finite_or_zero(velocity);
    let t = if t_secs.is_finite() {
        t_secs.max(0.0)
    } else {
        0.0
    };
    let k = if stiffness.is_finite() {
        stiffness.max(0.0)
    } else {
        0.0
    };
    let c = if damping.is_finite() {
        damping.max(0.0)
    } else {
        0.0
    };

    let y0 = start - target;
    let gamma = c * 0.5;
    // Discriminant of the characteristic equation r^2 + c*r + k = 0,
    // written as gamma^2 - k so the critical point is gamma^2 == k.
    let disc = gamma * gamma - k;
    let scale = (gamma * gamma).max(k).max(1.0);
    let eps = 1e-6 * scale;

    let y = if disc < -eps {
        // Underdamped: omega_d > 0, bounded away from zero by the epsilon.
        let omega_d = (k - gamma * gamma).sqrt();
        let decay = (-gamma * t).exp();
        let b = (velocity + gamma * y0) / omega_d;
        decay * (y0 * (omega_d * t).cos() + b * (omega_d * t).sin())
    } else if disc > eps {
        // Overdamped (and the no-spring k == 0, c > 0 case): two real roots.
        // Both roots are <= 0 for k >= 0, c >= 0, so both terms decay and the
        // expression stays finite for any t >= 0.
        let omega = disc.sqrt();
        let r1 = -gamma + omega;
        let r2 = -gamma - omega;
        let span = r1 - r2; // == 2*omega > 0
        let a = (velocity - r2 * y0) / span;
        let b = (r1 * y0 - velocity) / span;
        a * (r1 * t).exp() + b * (r2 * t).exp()
    } else {
        // Critically damped: the repeated root -gamma.
        (-gamma * t).exp() * (y0 + (velocity + gamma * y0) * t)
    };

    let position = target + y;
    if position.is_finite() {
        position
    } else {
        target
    }
}

/// Maps any non-finite scalar to `0.0` before it can enter the spring math.
fn finite_or_zero(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STIFFNESS: f32 = 180.0;
    const DAMPING: f32 = 18.0;

    /// PIN (REQ-426): a retarget carries a non-zero incoming velocity through
    /// unchanged. The start position is the value at the interruption, and
    /// the velocity is *not* reset to `0.0` — zeroing it is what causes the
    /// visible snap the feature exists to prevent.
    #[test]
    fn retarget_carries_non_zero_velocity() {
        let (start, velocity) = retarget_spring_position(40.0, 75.0, 120.0, 1_000);
        assert_eq!(
            start, 40.0,
            "the new segment must start at the current value"
        );
        assert_eq!(
            velocity, 75.0,
            "incoming velocity must be carried, never reset to zero"
        );
    }

    /// PIN (REQ-426): the closed-form sample begins exactly at `start` and,
    /// with positive damping, converges to `target` as time advances.
    #[test]
    fn displacement_starts_at_start_and_converges_to_target() {
        let start = 10.0;
        let target = 100.0;
        let at_zero = spring_displacement(start, target, 25.0, 0.0, STIFFNESS, DAMPING);
        assert!(
            (at_zero - start).abs() < 1e-6,
            "t=0 must be the start value, got {at_zero}"
        );

        let late = spring_displacement(start, target, 25.0, 3.0, STIFFNESS, DAMPING);
        assert!(
            (late - target).abs() < 1e-3,
            "expected convergence to {target}, got {late}"
        );
    }

    /// PIN (REQ-426): interrupting mid-flight keeps the velocity the spring
    /// had at that instant. A naive implementation that zeroes velocity on
    /// retarget makes the value stall for a frame (a visible snap); this pin
    /// fails if the carried velocity is dropped.
    #[test]
    fn mid_flight_interruption_does_not_zero_velocity() {
        let t_interrupt = 0.12;
        // Reconstruct the instantaneous velocity by a tiny finite difference
        // of the analytic sample (no extra API needed).
        let dt = 1e-4;
        let p0 = spring_displacement(0.0, 100.0, 0.0, t_interrupt, STIFFNESS, DAMPING);
        let p1 = spring_displacement(0.0, 100.0, 0.0, t_interrupt + dt, STIFFNESS, DAMPING);
        let velocity_at_interrupt = (p1 - p0) / dt;
        assert!(
            velocity_at_interrupt > 1e-3,
            "the spring should be moving at the interruption, got {velocity_at_interrupt}"
        );

        let (start, carried) = retarget_spring_position(p0, velocity_at_interrupt, 200.0, 120);
        assert!(
            carried.abs() > 1e-3,
            "interruption must not jump to zero velocity"
        );
        assert_eq!(
            carried, velocity_at_interrupt,
            "the new segment must carry the exact incoming velocity"
        );

        // The new segment is continuous in position at hand-off, and its
        // first step moves in the carried direction rather than stalling.
        let at_handoff = spring_displacement(start, 200.0, carried, 0.0, STIFFNESS, DAMPING);
        // `target + (start - target)` round-trips through f32 with up to one
        // ulp of error (~4e-6 at this scale), so allow a small slack.
        assert!(
            (at_handoff - p0).abs() < 1e-3,
            "new segment must begin where the old one left off"
        );
        let after_step = spring_displacement(start, 200.0, carried, dt, STIFFNESS, DAMPING);
        assert!(
            (after_step - at_handoff).abs() > 1e-6,
            "with carried velocity the value must keep moving immediately"
        );
    }

    /// Non-finite inputs fail closed independently, and the degenerate
    /// no-spring / no-damping cases stay finite.
    #[test]
    fn finite_safety_and_degenerate_springs() {
        let (start, velocity) =
            retarget_spring_position(f32::NAN, f32::INFINITY, f32::NAN, u64::MAX);
        assert_eq!((start, velocity), (0.0, 0.0));

        // No stiffness and no damping: a free particle, still finite.
        let drifting = spring_displacement(0.0, 100.0, 50.0, 2.0, 0.0, 0.0);
        assert!(drifting.is_finite());

        // Non-finite time / params must not leak NaN into the result.
        assert!(spring_displacement(0.0, 100.0, 0.0, f32::NAN, f32::NAN, f32::NAN).is_finite());
    }
}
