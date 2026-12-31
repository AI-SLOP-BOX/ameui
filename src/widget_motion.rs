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
        let mut remaining = dt_secs.min(2.0);
        while remaining > 0.0 {
            let dt = remaining.min(1.0 / 120.0);
            let accel = -self.params.stiffness * (self.value - self.target)
                - self.params.damping * self.velocity;
            self.velocity += accel * dt;
            self.value += self.velocity * dt;
            remaining -= dt;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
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
