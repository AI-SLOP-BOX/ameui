//! Tactile micro-interaction primitives: tap spring-scale, expanding ripple
//! rings, and elastic rubber-band drag with spring-back inertia.
//!
//! These are the pure motion slices behind the `.press_scale(...)`, `.ripple()`
//! and `.drag_inertia()` `.ame` modifiers. Every step is deterministic and
//! finite-safe; a non-finite sample never poisons the painted state.

#![forbid(unsafe_code)]

/// Default pressed scale for `.press_scale()`.
pub const DEFAULT_PRESS_SCALE: f32 = 0.96;
/// Default ripple ring lifetime in milliseconds.
pub const DEFAULT_RIPPLE_DURATION_MS: u32 = 480;
/// Default rubber-band spring stiffness.
pub const DEFAULT_DRAG_STIFFNESS: f32 = 180.0;
/// Default rubber-band spring damping (underdamped so release gently overshoots).
pub const DEFAULT_DRAG_DAMPING: f32 = 14.0;
/// Default rubber-band drag travel limit in logical pixels.
pub const DEFAULT_DRAG_MAX_OFFSET: f32 = 96.0;

const REST_POSITION: f32 = 0.001;
const REST_SPEED: f32 = 0.01;

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Spring-driven press scale for a tapped control.
///
/// Pressing retargets the spring to `min_scale`; releasing retargets to `1.0`.
/// The spring keeps its velocity across retargets so a rapid press/release
/// reads as a tactile squash-and-spring-back rather than two linear tweens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapSpring {
    pub min_scale: f32,
    pub stiffness: f32,
    pub damping: f32,
    value: f32,
    velocity: f32,
    target: f32,
}

impl TapSpring {
    /// Creates a resting spring that sinks to `min_scale` while pressed.
    pub fn new(min_scale: f32) -> Self {
        let min_scale = if min_scale.is_finite() {
            min_scale.clamp(0.1, 2.0)
        } else {
            DEFAULT_PRESS_SCALE
        };
        Self {
            min_scale,
            stiffness: 420.0,
            damping: 22.0,
            value: 1.0,
            velocity: 0.0,
            target: 1.0,
        }
    }

    /// Creates a resting spring with explicit tuning.
    pub fn with_tuning(min_scale: f32, stiffness: f32, damping: f32) -> Self {
        let mut spring = Self::new(min_scale);
        spring.stiffness = finite_or(stiffness, 420.0).clamp(1.0, 10_000.0);
        spring.damping = finite_or(damping, 22.0).clamp(0.0, 1_000.0);
        spring
    }

    /// Retargets the spring for a pressed or released control.
    pub fn set_pressed(&mut self, pressed: bool) {
        self.target = if pressed { self.min_scale } else { 1.0 };
    }

    /// Immediately pins the spring on its current target (reduced motion).
    pub fn snap_to_target(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
    }

    /// Current scale to paint (`1.0` is identity).
    pub fn scale(&self) -> f32 {
        finite_or(self.value, 1.0)
    }

    /// Current spring target.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Current velocity for inspection by callers and tests.
    pub fn velocity(&self) -> f32 {
        finite_or(self.velocity, 0.0)
    }

    /// Whether the spring has settled at its target.
    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= REST_POSITION && self.velocity.abs() <= REST_SPEED
    }

    /// Advances the spring by `dt_secs`. Returns `true` while still animating.
    pub fn advance(&mut self, dt_secs: f32) -> bool {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return !self.is_settled();
        }
        advance_damped_spring(
            &mut self.value,
            &mut self.velocity,
            self.target,
            self.stiffness,
            self.damping,
            dt_secs,
        );
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// One sampled frame of an expanding ripple ring.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RippleFrame {
    /// Normalized ring radius in `0.0..=1.0` of the maximum ripple extent.
    pub radius: f32,
    /// Ring opacity in `0.0..=1.0`, fading to zero at the end of its life.
    pub alpha: f32,
}

/// Lifetime policy for a tap ripple ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RippleSpec {
    pub duration_ms: u32,
}

impl RippleSpec {
    /// Creates a ripple lifetime, clamping invalid values to the default.
    pub fn new(duration_ms: u32) -> Self {
        Self {
            duration_ms: if duration_ms == 0 || duration_ms > 10_000 {
                DEFAULT_RIPPLE_DURATION_MS
            } else {
                duration_ms
            },
        }
    }

    /// Whether a ripple of `age_ms` is still visible.
    pub fn is_active(&self, age_ms: f32) -> bool {
        age_ms.is_finite() && (0.0..self.duration_ms as f32).contains(&age_ms)
    }

    /// Samples ring radius and alpha at `age_ms` since the tap.
    ///
    /// Radius eases out cubically while alpha fades quadratically, so the ring
    /// expands quickly from the touch point and dissolves at the rim. Negative,
    /// non-finite, or expired ages produce an invisible frame.
    pub fn sample(&self, age_ms: f32) -> RippleFrame {
        if !age_ms.is_finite() || age_ms < 0.0 {
            return RippleFrame::default();
        }
        let t = (age_ms / self.duration_ms as f32).clamp(0.0, 1.0);
        if t >= 1.0 {
            return RippleFrame {
                radius: 1.0,
                alpha: 0.0,
            };
        }
        let inverted = 1.0 - t;
        RippleFrame {
            radius: 1.0 - inverted * inverted * inverted,
            alpha: inverted * inverted,
        }
    }
}

impl Default for RippleSpec {
    fn default() -> Self {
        Self::new(DEFAULT_RIPPLE_DURATION_MS)
    }
}

/// Elastic drag offset with rubber-band resistance and spring-back inertia.
///
/// While dragged, offsets past `max_offset` compress through
/// [`Self::rubber_band`] so the control feels tethered. Releasing keeps the
/// recorded velocity and lets the underdamped spring return to rest, briefly
/// overshooting for a tactile bounce.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragInertia {
    pub stiffness: f32,
    pub damping: f32,
    pub max_offset: f32,
    offset: f32,
    velocity: f32,
}

impl DragInertia {
    /// Creates a resting drag state with explicit spring tuning.
    pub fn new(stiffness: f32, damping: f32) -> Self {
        let stiffness = finite_or(stiffness, DEFAULT_DRAG_STIFFNESS);
        let damping = finite_or(damping, DEFAULT_DRAG_DAMPING);
        Self {
            stiffness: if stiffness > 0.0 {
                stiffness.clamp(1.0, 10_000.0)
            } else {
                DEFAULT_DRAG_STIFFNESS
            },
            damping: damping.max(0.0),
            max_offset: DEFAULT_DRAG_MAX_OFFSET,
            offset: 0.0,
            velocity: 0.0,
        }
    }

    /// Default underdamped spring-back defaults.
    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_DRAG_STIFFNESS, DEFAULT_DRAG_DAMPING)
    }

    /// Sets the rubber-band travel limit in logical pixels.
    pub fn set_max_offset(&mut self, max_offset: f32) {
        if max_offset.is_finite() && (1.0..=4096.0).contains(&max_offset) {
            self.max_offset = max_offset;
        }
    }

    /// Applies rubber-band resistance to a raw drag offset.
    ///
    /// Inside `|raw| <= limit` the offset tracks the pointer exactly. Beyond
    /// the limit, excess travel is asymptotically compressed toward
    /// `2 * limit`, so the control can still be stretched but never detached.
    pub fn rubber_band(raw: f32, limit: f32) -> f32 {
        if !raw.is_finite() || !limit.is_finite() || limit <= 0.0 {
            return 0.0;
        }
        let magnitude = raw.abs();
        if magnitude <= limit {
            return raw;
        }
        let excess = magnitude - limit;
        let compressed = limit + excess / (1.0 + excess / limit);
        compressed.copysign(raw)
    }

    /// Current painted offset in logical pixels.
    pub fn offset(&self) -> f32 {
        finite_or(self.offset, 0.0)
    }

    /// Current offset velocity in pixels per second.
    pub fn velocity(&self) -> f32 {
        finite_or(self.velocity, 0.0)
    }

    /// Whether the spring-back has returned to rest.
    pub fn is_settled(&self) -> bool {
        self.offset.abs() <= REST_POSITION && self.velocity.abs() <= REST_SPEED
    }

    /// Updates the dragged offset from a raw pointer delta, recording velocity.
    pub fn drag_to(&mut self, raw_offset: f32, dt_secs: f32) {
        let next = Self::rubber_band(raw_offset, self.max_offset);
        let dt = if dt_secs.is_finite() && dt_secs > 0.0 {
            dt_secs.min(0.25)
        } else {
            0.0
        };
        if dt > 0.0 {
            self.velocity = ((next - self.offset) / dt).clamp(-4_000.0, 4_000.0);
        } else {
            self.velocity = 0.0;
        }
        self.offset = next;
    }

    /// Seeds the release velocity (finite-safe, magnitude-clamped).
    pub fn release(&mut self, velocity: f32) {
        self.velocity = finite_or(velocity, 0.0).clamp(-4_000.0, 4_000.0);
    }

    /// Immediately returns the offset to rest (reduced motion).
    pub fn snap_to_rest(&mut self) {
        self.offset = 0.0;
        self.velocity = 0.0;
    }

    /// Advances the spring-back toward zero. Returns `true` while animating.
    pub fn advance(&mut self, dt_secs: f32) -> bool {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return !self.is_settled();
        }
        advance_damped_spring(
            &mut self.offset,
            &mut self.velocity,
            0.0,
            self.stiffness,
            self.damping,
            dt_secs,
        );
        if self.is_settled() {
            self.offset = 0.0;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Advances a unit-mass damped spring by `dt` using the closed-form solution.
///
/// The exact solution is stable for every finite spring tuning and frame
/// delta, unlike a fixed-step explicit integrator which diverges when
/// `damping * dt > 2` or `stiffness * dt^2 > 4`.
fn advance_damped_spring(
    value: &mut f32,
    velocity: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) {
    let target = finite_or(target, 0.0);
    let k = if stiffness.is_finite() {
        f64::from(stiffness.max(1e-6))
    } else {
        1.0
    };
    let c = if damping.is_finite() {
        f64::from(damping.max(0.0))
    } else {
        0.0
    };
    let x0 = f64::from(finite_or(*value, target)) - f64::from(target);
    let v0 = f64::from(finite_or(*velocity, 0.0));
    let t = f64::from(dt);
    let omega = k.sqrt();
    let zeta = c / (2.0 * omega);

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

    let next_value = f64::from(target) + x;
    let next_velocity = v;
    let next_value_f32 = next_value as f32;
    let next_velocity_f32 = next_velocity as f32;
    if next_value_f32.is_finite() && next_velocity_f32.is_finite() {
        *value = next_value_f32;
        *velocity = next_velocity_f32;
    } else {
        *value = target;
        *velocity = 0.0;
    }
}

impl Default for DragInertia {
    fn default() -> Self {
        Self::with_defaults()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_spring_sinks_while_pressed_and_springs_back_with_overshoot() {
        let mut spring = TapSpring::new(0.94);
        spring.set_pressed(true);
        let mut lowest = spring.scale();
        while spring.advance(1.0 / 60.0) {
            lowest = lowest.min(spring.scale());
        }
        assert_eq!(spring.scale(), 0.94);
        assert!(
            lowest <= 0.94,
            "press may briefly undershoot min_scale, got {lowest}"
        );

        spring.set_pressed(false);
        let mut highest = spring.scale();
        while spring.advance(1.0 / 60.0) {
            highest = highest.max(spring.scale());
        }
        assert_eq!(spring.scale(), 1.0);
        assert!(
            highest > 1.0,
            "release should gently overshoot the rest scale, got {highest}"
        );
    }

    #[test]
    fn tap_spring_is_finite_safe() {
        let mut spring = TapSpring::new(f32::NAN);
        assert_eq!(spring.scale(), 1.0);
        spring.set_pressed(true);
        spring.advance(f32::NAN);
        assert!(spring.scale().is_finite());
        let mut spring = TapSpring::with_tuning(0.9, f32::INFINITY, f32::NEG_INFINITY);
        spring.set_pressed(true);
        for _ in 0..120 {
            spring.advance(1.0 / 60.0);
        }
        assert!(spring.scale().is_finite());
    }

    #[test]
    fn ripple_expands_and_fades_over_its_lifetime() {
        let spec = RippleSpec::new(400);
        let start = spec.sample(0.0);
        assert_eq!(start.radius, 0.0);
        assert_eq!(start.alpha, 1.0);
        assert!(spec.is_active(100.0));

        let mid = spec.sample(200.0);
        assert!(mid.radius > start.radius && mid.radius < 1.0);
        assert!(mid.alpha > 0.0 && mid.alpha < start.alpha);

        let end = spec.sample(400.0);
        assert_eq!(end.radius, 1.0);
        assert_eq!(end.alpha, 0.0);
        assert!(!spec.is_active(400.0));

        let mut previous = 0.0_f32;
        for step in 0..=40 {
            let frame = spec.sample(step as f32 * 10.0);
            assert!(frame.radius >= previous);
            assert!((0.0..=1.0).contains(&frame.radius));
            assert!((0.0..=1.0).contains(&frame.alpha));
            previous = frame.radius;
        }
        assert_eq!(spec.sample(-5.0), RippleFrame::default());
        assert_eq!(spec.sample(f32::NAN), RippleFrame::default());
    }

    #[test]
    fn rubber_band_tracks_inside_limit_and_resists_beyond_it() {
        assert_eq!(DragInertia::rubber_band(30.0, 100.0), 30.0);
        assert_eq!(DragInertia::rubber_band(-40.0, 100.0), -40.0);
        let past = DragInertia::rubber_band(300.0, 100.0);
        assert!(past > 100.0 && past < 300.0);
        assert!(past < 200.0);
        let far = DragInertia::rubber_band(1_000_000.0, 100.0);
        assert!(far > past && far < 201.0);
        assert_eq!(DragInertia::rubber_band(f32::NAN, 100.0), 0.0);
        assert_eq!(DragInertia::rubber_band(10.0, 0.0), 0.0);
    }

    #[test]
    fn drag_inertia_springs_back_to_rest_after_release() {
        let mut drag = DragInertia::with_defaults();
        drag.set_max_offset(80.0);
        drag.drag_to(150.0, 1.0 / 60.0);
        assert!(drag.offset() > 80.0 && drag.offset() < 150.0);
        drag.release(600.0);
        let mut overshot = false;
        while drag.advance(1.0 / 60.0) {
            if drag.offset() < -0.5 {
                overshot = true;
            }
        }
        assert_eq!(drag.offset(), 0.0);
        assert!(drag.is_settled());
        assert!(overshot, "underdamped spring-back should overshoot rest");

        drag.drag_to(f32::NAN, 0.0);
        drag.release(f32::INFINITY);
        assert!(drag.offset().is_finite() && drag.velocity().is_finite());
    }
}

#[cfg(test)]
mod tactile_spring_stability_tests {
    use super::*;

    #[test]
    fn overdamped_tap_spring_tuning_stays_bounded() {
        let mut spring = TapSpring::with_tuning(0.96, 420.0, 1_000.0);
        spring.set_pressed(true);
        for _ in 0..10 {
            spring.advance(1.0 / 60.0);
        }
        let s = spring.scale();
        assert!(s.is_finite() && (0.5..=1.5).contains(&s), "scale={s}");
    }

    #[test]
    fn overdamped_drag_inertia_tuning_stays_bounded() {
        let mut drag = DragInertia::new(180.0, 1_000.0);
        drag.drag_to(60.0, 1.0 / 60.0);
        drag.release(0.0);
        for _ in 0..10 {
            drag.advance(1.0 / 60.0);
        }
        let o = drag.offset();
        assert!(o.is_finite() && o.abs() <= 100.0, "offset={o}");
    }
}
