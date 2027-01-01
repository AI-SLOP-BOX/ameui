//! Pure, deterministic spring-driven interactive widget motion state (`#721`).
//!
//! Covers Switch/Toggle thumb sliding, Tabs/Segmented indicator bar sliding,
//! and Button press-scale + hover-tint interpolation, honoring `reduced_motion`
//! and stopping redraw requests once settled.

/// Spring parameters for interactive widget transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetSpringParams {
    pub stiffness: f32,
    pub damping: f32,
}

impl Default for WidgetSpringParams {
    fn default() -> Self {
        Self {
            stiffness: 380.0,
            damping: 32.0,
        }
    }
}

/// Scalar spring state for Switch thumb (`0.0..=1.0`), Tab indicator offset,
/// or Button hover/press interpolation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetSpring {
    value: f32,
    velocity: f32,
    target: f32,
    params: WidgetSpringParams,
    reduced_motion: bool,
}

impl WidgetSpring {
    #[must_use]
    pub fn new(initial: f32, params: WidgetSpringParams, reduced_motion: bool) -> Self {
        let initial = if initial.is_finite() { initial } else { 0.0 };
        let defaults = WidgetSpringParams::default();
        let params = WidgetSpringParams {
            stiffness: if params.stiffness.is_finite() {
                params.stiffness.max(1.0)
            } else {
                defaults.stiffness
            },
            damping: if params.damping.is_finite() {
                params.damping.max(0.0)
            } else {
                defaults.damping
            },
        };
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            params,
            reduced_motion,
        }
    }

    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }

    #[must_use]
    pub fn target(&self) -> f32 {
        self.target
    }

    #[must_use]
    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.001 && self.velocity.abs() < 0.005
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if reduced {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn set_target(&mut self, target: f32) {
        if !target.is_finite() {
            return;
        }
        // Project the new segment onto the current state, carrying the
        // incoming velocity across the retarget (REQ-426 / #3171). Starting
        // from `(current, 0.0)` would stall for a frame and visibly snap.
        let (start, carried) = crate::widgets::spring_interrupt::retarget_spring_position(
            self.value,
            self.velocity,
            target,
            0,
        );
        self.value = start;
        self.velocity = carried;
        self.target = target;
        if self.reduced_motion {
            self.value = target;
            self.velocity = 0.0;
        }
    }

    /// Advances the spring by `dt_secs`, integrating large steps in stable
    /// substeps. Returns `true` if another frame redraw is needed.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if self.reduced_motion {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return !self.is_settled();
        }
        let defaults = WidgetSpringParams::default();
        let stiffness = if self.params.stiffness.is_finite() {
            self.params.stiffness.max(1.0)
        } else {
            defaults.stiffness
        };
        let damping = if self.params.damping.is_finite() {
            self.params.damping.max(0.0)
        } else {
            defaults.damping
        };
        let next_value = crate::widgets::spring_interrupt::spring_displacement(
            self.value,
            self.target,
            self.velocity,
            dt_secs,
            stiffness,
            damping,
        );
        let mut scratch_value = self.value;
        let mut next_velocity = self.velocity;
        advance_damped_spring(
            &mut scratch_value,
            &mut next_velocity,
            self.target,
            stiffness,
            damping,
            dt_secs,
        );
        if next_value.is_finite() {
            self.value = next_value;
        } else {
            self.value = scratch_value;
        }
        self.velocity = next_velocity;
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Advances a unit-mass damped spring by `dt_secs` using the closed-form
/// solution, which stays stable for every finite tuning and frame delta.
fn advance_damped_spring(
    value: &mut f32,
    velocity: &mut f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) {
    let k = f64::from(stiffness.max(1e-6));
    let c = f64::from(damping.max(0.0));
    let x0 = f64::from(*value) - f64::from(target);
    let v0 = f64::from(*velocity);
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

    let next_value = (f64::from(target) + x) as f32;
    let next_velocity = v as f32;
    if next_value.is_finite() && next_velocity.is_finite() {
        *value = next_value;
        *velocity = next_velocity;
    } else {
        *value = target;
        *velocity = 0.0;
    }
}

/// Convenience spring set for a Switch/Toggle control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchSpring {
    thumb: WidgetSpring,
}

impl SwitchSpring {
    #[must_use]
    pub fn new(checked: bool, reduced_motion: bool) -> Self {
        Self {
            thumb: WidgetSpring::new(
                if checked { 1.0 } else { 0.0 },
                WidgetSpringParams::default(),
                reduced_motion,
            ),
        }
    }

    pub fn set_checked(&mut self, checked: bool) {
        self.thumb.set_target(if checked { 1.0 } else { 0.0 });
    }

    pub fn step(&mut self, dt_secs: f32) -> bool {
        self.thumb.step(dt_secs)
    }

    #[must_use]
    pub fn thumb_progress(&self) -> f32 {
        self.thumb.value().clamp(0.0, 1.0)
    }
}

/// Convenience spring set for a Button's hover tint and press scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonStateSpring {
    hover: WidgetSpring,
    press_scale: WidgetSpring,
}

impl ButtonStateSpring {
    #[must_use]
    pub fn new(reduced_motion: bool) -> Self {
        let params = WidgetSpringParams {
            stiffness: 420.0,
            damping: 36.0,
        };
        Self {
            hover: WidgetSpring::new(0.0, params, reduced_motion),
            press_scale: WidgetSpring::new(1.0, params, reduced_motion),
        }
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hover.set_target(if hovered { 1.0 } else { 0.0 });
    }

    pub fn set_pressed(&mut self, pressed: bool) {
        self.press_scale
            .set_target(if pressed { 0.96 } else { 1.0 });
    }

    pub fn step(&mut self, dt_secs: f32) -> bool {
        let h = self.hover.step(dt_secs);
        let p = self.press_scale.step(dt_secs);
        h || p
    }

    #[must_use]
    pub fn hover_amount(&self) -> f32 {
        self.hover.value().clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn scale(&self) -> f32 {
        self.press_scale.value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_spring_slides_and_stops_requesting_redraws() {
        let mut sw = SwitchSpring::new(false, false);
        assert_eq!(sw.thumb_progress(), 0.0);
        sw.set_checked(true);
        let mut needs_redraw = true;
        for _ in 0..90 {
            needs_redraw = sw.step(1.0 / 60.0);
            if !needs_redraw {
                break;
            }
        }
        assert!(!needs_redraw);
        assert_eq!(sw.thumb_progress(), 1.0);
    }

    #[test]
    fn zero_or_non_finite_dt_keeps_the_spring_running() {
        for dt in [0.0, -0.016, f32::NAN, f32::INFINITY] {
            let mut spring = WidgetSpring::new(0.0, WidgetSpringParams::default(), false);
            spring.set_target(1.0);
            assert!(
                spring.step(dt),
                "unsettled spring must keep redrawing for dt={dt}"
            );
            assert_eq!(spring.value(), 0.0, "dt={dt} must not snap to the target");
            assert_eq!(spring.velocity, 0.0);
        }
    }

    #[test]
    fn large_dt_advances_through_stable_substeps() {
        let mut spring = WidgetSpring::new(0.0, WidgetSpringParams::default(), false);
        spring.set_target(1.0);
        let mut stepped = WidgetSpring::new(0.0, WidgetSpringParams::default(), false);
        stepped.set_target(1.0);

        let _ = spring.step(1.0);
        for _ in 0..120 {
            stepped.step(1.0 / 120.0);
        }
        assert!(
            (spring.value() - stepped.value()).abs() < 1e-5,
            "a large frame delta must match smaller substeps: large={} small={}",
            spring.value(),
            stepped.value()
        );
        assert!(spring.is_settled());
    }

    /// PIN (#3171): retargeting mid-flight keeps the incoming velocity, so
    /// folding into the opposite target never freezes for a frame.
    #[test]
    fn mid_flight_retarget_preserves_velocity_and_does_not_stall() {
        let mut s = WidgetSpring::new(0.0, WidgetSpringParams::default(), false);
        s.set_target(1.0);
        for _ in 0..6 {
            s.step(1.0 / 60.0);
        }
        let before = s.value();
        let velocity_before = s.velocity;
        assert!(velocity_before > 0.0, "moving toward target");
        assert!(before > 0.0 && before < 1.0);

        // Reverse the target mid-flight: the carried velocity must not reset.
        s.set_target(0.0);
        assert_eq!(s.velocity, velocity_before, "retarget must carry velocity");
        assert_eq!(s.value(), before, "retarget must not jump position");
        s.step(1.0 / 60.0);
        assert!(
            s.value() > before,
            "carried velocity keeps moving for a frame instead of stalling"
        );
    }

    #[test]
    fn reduced_motion_jumps_immediately_without_redraw() {
        let mut btn = ButtonStateSpring::new(true);
        btn.set_hovered(true);
        btn.set_pressed(true);
        assert!(!btn.step(1.0 / 60.0));
        assert_eq!(btn.hover_amount(), 1.0);
        assert!((btn.scale() - 0.96).abs() < 1e-5);
    }
}

#[cfg(test)]
mod spring_sanitization_tests {
    use super::*;

    #[test]
    fn non_finite_params_never_poison_state() {
        let mut s = WidgetSpring::new(
            0.0,
            WidgetSpringParams {
                stiffness: f32::NAN,
                damping: 32.0,
            },
            false,
        );
        s.set_target(1.0);
        for _ in 0..100 {
            s.step(1.0 / 60.0);
        }
        assert!(s.value().is_finite(), "value={}", s.value());
    }

    #[test]
    fn stiff_spring_first_frame_stays_bounded() {
        let mut s = WidgetSpring::new(
            0.0,
            WidgetSpringParams {
                stiffness: 10_000.0,
                damping: 200.0,
            },
            false,
        );
        s.set_target(1.0);
        s.step(1.0 / 60.0);
        assert!(s.value() > 0.0 && s.value() < 2.0, "value={}", s.value());
    }
}
