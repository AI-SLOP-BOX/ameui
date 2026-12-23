//! Opt-in morphing card shell for Arc/Dia-style fixed-window onboarding transitions.
//!
//! Instead of resizing the OS window every frame (which causes swapchain churn,
//! flicker, and platform-specific positioning limits), hosts can open a single
//! fixed-size transparent, frameless window sized via
//! [`MorphShell::required_window_size`] and animate the rendered card geometry
//! inside it using velocity-preserving [`RetargetSpring`]s.

use std::time::Duration;

use crate::spring_retarget::RetargetSpring;

const DEFAULT_STIFFNESS: f32 = 210.0;
const DEFAULT_DAMPING: f32 = 24.0;
const DEFAULT_OVERSHOOT_MARGIN_FACTOR: f32 = 1.0;

fn sanitize_non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn sanitize_finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Logical geometry and shadow parameters for a morphing card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphShellSpec {
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub shadow_blur: f32,
    pub shadow_offset_y: f32,
}

impl MorphShellSpec {
    /// Creates a sanitized shell spec (non-finite or negative sizes/radii/blur clamp to `0.0`).
    pub fn new(
        width: f32,
        height: f32,
        corner_radius: f32,
        shadow_blur: f32,
        shadow_offset_y: f32,
    ) -> Self {
        Self {
            width: sanitize_non_negative(width),
            height: sanitize_non_negative(height),
            corner_radius: sanitize_non_negative(corner_radius),
            shadow_blur: sanitize_non_negative(shadow_blur),
            shadow_offset_y: sanitize_finite(shadow_offset_y),
        }
    }

    fn sanitized(self) -> Self {
        Self::new(
            self.width,
            self.height,
            self.corner_radius,
            self.shadow_blur,
            self.shadow_offset_y,
        )
    }
}

/// Spring tuning used by [`MorphShell`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphShellConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl MorphShellConfig {
    pub const fn new(stiffness: f32, damping: f32) -> Self {
        Self { stiffness, damping }
    }

    /// Crisp, slightly soft transition suited for step-by-step onboarding cards.
    pub const fn smooth() -> Self {
        Self {
            stiffness: DEFAULT_STIFFNESS,
            damping: DEFAULT_DAMPING,
        }
    }

    /// Faster transition suited for compact popovers and command palettes.
    pub const fn snappy() -> Self {
        Self {
            stiffness: 320.0,
            damping: 30.0,
        }
    }
}

impl Default for MorphShellConfig {
    fn default() -> Self {
        Self::smooth()
    }
}

/// Velocity-preserving spring driver for a morphing card inside a fixed transparent window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphShell {
    width: RetargetSpring,
    height: RetargetSpring,
    corner_radius: RetargetSpring,
    shadow_blur: RetargetSpring,
    shadow_offset_y: RetargetSpring,
    config: MorphShellConfig,
}

impl MorphShell {
    /// Initializes a settled shell at `initial`.
    pub fn new(initial: MorphShellSpec, config: MorphShellConfig) -> Self {
        let initial = initial.sanitized();
        let make = |v: f32| RetargetSpring::new(v, v, config.stiffness, config.damping);
        Self {
            width: make(initial.width),
            height: make(initial.height),
            corner_radius: make(initial.corner_radius),
            shadow_blur: make(initial.shadow_blur),
            shadow_offset_y: make(initial.shadow_offset_y),
            config,
        }
    }

    /// Retargets all animated properties while preserving current velocities.
    pub fn retarget(&mut self, target: MorphShellSpec) {
        let target = target.sanitized();
        let k = self.config.stiffness;
        let d = self.config.damping;
        self.width.retarget(target.width, k, d);
        self.height.retarget(target.height, k, d);
        self.corner_radius.retarget(target.corner_radius, k, d);
        self.shadow_blur.retarget(target.shadow_blur, k, d);
        self.shadow_offset_y.retarget(target.shadow_offset_y, k, d);
    }

    /// Immediately jumps to `spec` with zero velocity (e.g. for reduced-motion mode).
    pub fn snap(&mut self, spec: MorphShellSpec) {
        *self = Self::new(spec, self.config);
    }

    /// Updates spring tuning for subsequent retargets.
    pub fn set_config(&mut self, config: MorphShellConfig) {
        self.config = config;
    }

    /// Advances all springs by `dt`. Returns `true` when every property has settled.
    pub fn advance(&mut self, dt: Duration) -> bool {
        let w = self.width.advance(dt);
        let h = self.height.advance(dt);
        let r = self.corner_radius.advance(dt);
        let b = self.shadow_blur.advance(dt);
        let y = self.shadow_offset_y.advance(dt);
        w && h && r && b && y
    }

    /// Returns `true` when all properties are at rest on their targets.
    pub fn is_settled(&self) -> bool {
        self.width.is_settled()
            && self.height.is_settled()
            && self.corner_radius.is_settled()
            && self.shadow_blur.is_settled()
            && self.shadow_offset_y.is_settled()
    }

    /// Current sanitized card geometry. Negative spring undershoot is clamped to `0.0`
    /// for dimensions, corner radius, and shadow blur.
    pub fn current(&self) -> MorphShellSpec {
        MorphShellSpec::new(
            self.width.position(),
            self.height.position(),
            self.corner_radius.position(),
            self.shadow_blur.position(),
            self.shadow_offset_y.position(),
        )
    }

    /// Current target geometry.
    pub fn target(&self) -> MorphShellSpec {
        MorphShellSpec::new(
            self.width.target,
            self.height.target,
            self.corner_radius.target,
            self.shadow_blur.target,
            self.shadow_offset_y.target,
        )
    }

    /// Current card width velocity in logical pixels per second.
    pub fn width_velocity(&self) -> f32 {
        self.width.velocity()
    }

    /// Current card height velocity in logical pixels per second.
    pub fn height_velocity(&self) -> f32 {
        self.height.velocity()
    }

    /// Returns `(x, y, width, height)` centered within a transparent host viewport.
    pub fn centered_rect(&self, viewport_w: f32, viewport_h: f32) -> (f32, f32, f32, f32) {
        let current = self.current();
        let vw = sanitize_non_negative(viewport_w);
        let vh = sanitize_non_negative(viewport_h);
        let x = (vw - current.width) * 0.5;
        let y = (vh - current.height) * 0.5;
        (x, y, current.width, current.height)
    }

    /// Computes a fixed transparent host window size large enough to hold every
    /// target spec plus `margin` on each side (for shadows and spring overshoot).
    pub fn required_window_size(targets: &[MorphShellSpec], margin: f32) -> (f32, f32) {
        let pad = sanitize_non_negative(margin) * 2.0 * DEFAULT_OVERSHOOT_MARGIN_FACTOR;
        let mut max_w = 0.0_f32;
        let mut max_h = 0.0_f32;
        for spec in targets {
            let s = spec.sanitized();
            let shadow_pad = s.shadow_blur * 2.0;
            max_w = max_w.max(s.width + shadow_pad);
            max_h = max_h.max(s.height + shadow_pad + s.shadow_offset_y.abs());
        }
        (max_w + pad, max_h + pad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_preserves_velocity_and_settles_on_target() {
        let start = MorphShellSpec::new(360.0, 220.0, 18.0, 24.0, 8.0);
        let mid = MorphShellSpec::new(620.0, 440.0, 24.0, 36.0, 14.0);
        let end = MorphShellSpec::new(480.0, 300.0, 20.0, 28.0, 10.0);

        let mut shell = MorphShell::new(start, MorphShellConfig::smooth());
        assert!(shell.is_settled());

        shell.retarget(mid);
        for _ in 0..4 {
            shell.advance(Duration::from_millis(16));
        }

        let vx_before = shell.width_velocity();
        let vy_before = shell.height_velocity();
        assert!(vx_before > 0.0 && vy_before > 0.0);

        shell.retarget(end);
        assert_eq!(shell.width_velocity(), vx_before);
        assert_eq!(shell.height_velocity(), vy_before);

        for _ in 0..240 {
            if shell.advance(Duration::from_millis(16)) {
                break;
            }
        }
        assert!(shell.is_settled());
        assert_eq!(shell.current(), end);
    }

    #[test]
    fn sanitizes_non_finite_and_negative_values() {
        let bad = MorphShellSpec::new(f32::NAN, -50.0, f32::INFINITY, -12.0, f32::NEG_INFINITY);
        assert_eq!(bad, MorphShellSpec::new(0.0, 0.0, 0.0, 0.0, 0.0));

        let mut shell = MorphShell::new(
            MorphShellSpec::new(400.0, 300.0, 16.0, 20.0, 6.0),
            MorphShellConfig::snappy(),
        );
        shell.snap(bad);
        assert_eq!(
            shell.current(),
            MorphShellSpec::new(0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert!(shell.is_settled());
    }

    #[test]
    fn centered_rect_and_required_window_size_account_for_shadows_and_margin() {
        let step1 = MorphShellSpec::new(360.0, 240.0, 18.0, 20.0, 8.0);
        let step2 = MorphShellSpec::new(640.0, 420.0, 24.0, 32.0, 12.0);
        let (win_w, win_h) = MorphShell::required_window_size(&[step1, step2], 24.0);
        assert_eq!(win_w, 640.0 + 64.0 + 48.0);
        assert_eq!(win_h, 420.0 + 64.0 + 12.0 + 48.0);

        let shell = MorphShell::new(step1, MorphShellConfig::default());
        let (x, y, w, h) = shell.centered_rect(win_w, win_h);
        assert_eq!((w, h), (360.0, 240.0));
        assert_eq!(x, (win_w - 360.0) * 0.5);
        assert_eq!(y, (win_h - 240.0) * 0.5);
    }
}
