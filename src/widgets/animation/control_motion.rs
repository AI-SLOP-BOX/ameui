//! Spring and easing state helpers for Switch, Tabs, and Button motion (#721).
//!
//! Pure, deterministic, `reduced_motion`-aware motion states that mirror the
//! shared `MotionTokens` timings (fast 70ms press, normal 140ms hover/focus,
//! smooth 240ms critically damped spring). Each helper returns whether it
//! still needs another frame from `advance(dt_secs)` so callers stop
//! requesting redraws as soon as the state settles.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
const POS_EPSILON: f32 = 0.001;
const VEL_EPSILON: f32 = 0.01;

const SWITCH_SPRING_DURATION_SECS: f32 = 0.24;
const TAB_SPRING_DURATION_SECS: f32 = 0.24;
const BUTTON_PRESS_DURATION_SECS: f32 = 0.07;
const BUTTON_HOVER_DURATION_SECS: f32 = 0.14;
const BUTTON_PRESSED_SCALE: f32 = 0.97;

#[derive(Debug, Clone, Copy, PartialEq)]
struct ScalarSpring {
    value: f32,
    target: f32,
    velocity: f32,
    omega: f32,
}

impl ScalarSpring {
    fn new(initial: f32, settle_duration_secs: f32) -> Self {
        // Approximate natural frequency for a critically damped spring that
        // settles within ~99% over `settle_duration_secs`.
        let duration = settle_duration_secs.max(0.016);
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            omega: 6.6 / duration,
        }
    }

    fn set_target(&mut self, target: f32, reduced_motion: bool) {
        self.target = target;
        if reduced_motion {
            self.value = target;
            self.velocity = 0.0;
        }
    }

    fn is_settled(&self) -> bool {
        (self.target - self.value).abs() <= POS_EPSILON && self.velocity.abs() <= VEL_EPSILON
    }

    fn advance(&mut self, dt_secs: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return true;
        }
        let dt = dt_secs;

        // Exact analytical step for a critically damped spring so fast springs
        // (e.g. 70ms button press) remain unconditionally stable at any dt.
        let x0 = self.value - self.target;
        let c2 = self.velocity + self.omega * x0;
        let exp = (-self.omega * dt).exp();
        self.value = self.target + (x0 + c2 * dt) * exp;
        self.velocity = (self.velocity - self.omega * c2 * dt) * exp;

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Critically damped spring driving a Switch / Toggle thumb between `0.0` (off)
/// and `1.0` (on).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SwitchThumbMotion {
    spring: ScalarSpring,
}

impl SwitchThumbMotion {
    /// Creates a new switch motion settled at `on`.
    pub(crate) fn new(on: bool) -> Self {
        let initial = if on { 1.0 } else { 0.0 };
        Self {
            spring: ScalarSpring::new(initial, SWITCH_SPRING_DURATION_SECS),
        }
    }

    /// Updates the target state, jumping immediately when `reduced_motion` is true.
    pub(crate) fn set_on(&mut self, on: bool, reduced_motion: bool) {
        self.spring
            .set_target(if on { 1.0 } else { 0.0 }, reduced_motion);
    }

    /// Advances the spring by `dt_secs` and returns `true` while still animating.
    pub(crate) fn advance(&mut self, dt_secs: f32) -> bool {
        self.spring.advance(dt_secs)
    }

    /// Returns `true` when the target state is on (`>= 0.5`).
    pub(crate) fn is_on(&self) -> bool {
        self.spring.target >= 0.5
    }

    /// Returns whether the thumb has settled at its target.
    pub(crate) fn is_settled(&self) -> bool {
        self.spring.is_settled()
    }

    /// Normalized thumb progress in `[0.0, 1.0]`.
    pub(crate) fn progress(&self) -> f32 {
        self.spring.value.clamp(0.0, 1.0)
    }

    /// Computes the horizontal thumb offset inside a track of `track_width`.
    pub(crate) fn thumb_offset(&self, track_width: f32, thumb_size: f32, padding: f32) -> f32 {
        let travel = (track_width - thumb_size - padding * 2.0).max(0.0);
        padding + travel * self.progress()
    }
}

/// Dual-axis critically damped spring driving a Tabs / Segmented control active
/// indicator across `(x, width)` bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TabIndicatorMotion {
    x: ScalarSpring,
    width: ScalarSpring,
    initialized: bool,
}

impl TabIndicatorMotion {
    /// Creates an uninitialized indicator motion that snaps on its first target.
    pub(crate) fn new() -> Self {
        Self {
            x: ScalarSpring::new(0.0, TAB_SPRING_DURATION_SECS),
            width: ScalarSpring::new(0.0, TAB_SPRING_DURATION_SECS),
            initialized: false,
        }
    }

    /// Sets the target indicator bounds. Snaps immediately on the first call or
    /// when `reduced_motion` is true.
    pub(crate) fn set_target(&mut self, x: f32, width: f32, reduced_motion: bool) {
        let snap = reduced_motion || !self.initialized;
        self.x.set_target(x, snap);
        self.width.set_target(width.max(0.0), snap);
        self.initialized = true;
    }

    /// Advances both indicator axes and returns `true` while either is animating.
    pub(crate) fn advance(&mut self, dt_secs: f32) -> bool {
        let x_active = self.x.advance(dt_secs);
        let w_active = self.width.advance(dt_secs);
        x_active || w_active
    }

    /// Returns whether the indicator has settled at its target bounds.
    pub(crate) fn is_settled(&self) -> bool {
        self.x.is_settled() && self.width.is_settled()
    }

    /// Current indicator `(x, width)` tuple.
    pub(crate) fn rect(&self) -> (f32, f32) {
        (self.x.value, self.width.value.max(0.0))
    }
}

impl Default for TabIndicatorMotion {
    fn default() -> Self {
        Self::new()
    }
}

/// Press scale and hover/press tint interpolation state for Buttons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ButtonStateMotion {
    hover: ScalarSpring,
    press: ScalarSpring,
}

impl ButtonStateMotion {
    /// Creates a resting button motion state.
    pub(crate) fn new() -> Self {
        Self {
            hover: ScalarSpring::new(0.0, BUTTON_HOVER_DURATION_SECS),
            press: ScalarSpring::new(0.0, BUTTON_PRESS_DURATION_SECS),
        }
    }

    /// Updates hover/press targets, jumping immediately when `reduced_motion` is true.
    pub(crate) fn set_interaction(&mut self, hovered: bool, pressed: bool, reduced_motion: bool) {
        self.hover
            .set_target(if hovered { 1.0 } else { 0.0 }, reduced_motion);
        self.press
            .set_target(if pressed { 1.0 } else { 0.0 }, reduced_motion);
    }

    /// Advances hover and press transitions and returns `true` while still animating.
    pub(crate) fn advance(&mut self, dt_secs: f32) -> bool {
        let hover_active = self.hover.advance(dt_secs);
        let press_active = self.press.advance(dt_secs);
        hover_active || press_active
    }

    /// Returns `true` when either hover or press is currently engaged.
    pub(crate) fn is_active(&self) -> bool {
        self.hover.target > 0.0 || self.press.target > 0.0
    }

    /// Returns whether both hover and press states have settled.
    pub(crate) fn is_settled(&self) -> bool {
        self.hover.is_settled() && self.press.is_settled()
    }

    /// Smooth hover tint factor in `[0.0, 1.0]`.
    pub(crate) fn hover_factor(&self) -> f32 {
        self.hover.value.clamp(0.0, 1.0)
    }

    /// Smooth press tint factor in `[0.0, 1.0]`.
    pub(crate) fn press_factor(&self) -> f32 {
        self.press.value.clamp(0.0, 1.0)
    }

    /// Subtle press scale interpolating from `1.0` down to `0.97`.
    pub(crate) fn scale(&self) -> f32 {
        1.0 + (BUTTON_PRESSED_SCALE - 1.0) * self.press_factor()
    }
}

impl Default for ButtonStateMotion {
    fn default() -> Self {
        Self::new()
    }
}

/// Linearly interpolates between two RGBA colors, clamping `t` to `[0.0, 1.0]`.
pub(crate) fn interpolate_rgba(from: [f32; 4], to: [f32; 4], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
        from[3] + (to[3] - from[3]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_springs_and_settles_without_extra_redraws() {
        let mut sw = SwitchThumbMotion::new(false);
        assert_eq!(sw.progress(), 0.0);
        assert!(sw.is_settled());

        sw.set_on(true, false);
        assert!(!sw.is_settled());
        assert!(sw.advance(0.016));
        let mid = sw.progress();
        assert!(mid > 0.0 && mid < 1.0);

        let mut active = true;
        for _ in 0..60 {
            active = sw.advance(0.016);
            if !active {
                break;
            }
        }
        assert!(!active);
        assert!(sw.is_settled());
        assert_eq!(sw.progress(), 1.0);
        assert!((sw.thumb_offset(44.0, 20.0, 2.0) - 22.0).abs() < 0.01);
    }

    #[test]
    fn switch_respects_reduced_motion() {
        let mut sw = SwitchThumbMotion::new(false);
        sw.set_on(true, true);
        assert!(sw.is_on());
        assert!(sw.is_settled());
        assert_eq!(sw.progress(), 1.0);
        assert!(!sw.advance(0.016));

        sw.set_on(false, false);
        assert!(!sw.is_on());
        assert!(sw.advance(f32::NAN));
        assert!(sw.progress().is_finite());
    }

    #[test]
    fn tab_indicator_snaps_first_then_springs_on_change() {
        let mut ind = TabIndicatorMotion::new();
        ind.set_target(12.0, 60.0, false);
        assert!(ind.is_settled());
        assert_eq!(ind.rect(), (12.0, 60.0));

        ind.set_target(80.0, 96.0, false);
        assert!(!ind.is_settled());
        assert!(ind.advance(0.016));
        let (x, w) = ind.rect();
        assert!(x > 12.0 && x < 80.0);
        assert!(w > 60.0 && w < 96.0);

        for _ in 0..60 {
            if !ind.advance(0.016) {
                break;
            }
        }
        assert!(ind.is_settled());
        assert_eq!(ind.rect(), (80.0, 96.0));
    }

    #[test]
    fn button_motion_handles_press_hover_and_reduced_motion() {
        let mut btn = ButtonStateMotion::new();
        assert_eq!(btn.scale(), 1.0);
        btn.set_interaction(true, true, false);
        assert!(btn.advance(0.016));
        assert!(btn.hover_factor() > 0.0 && btn.hover_factor() < 1.0);
        assert!(btn.scale() < 1.0 && btn.scale() > BUTTON_PRESSED_SCALE);

        assert!(btn.is_active());
        btn.set_interaction(false, false, true);
        assert!(!btn.is_active());
        assert!(btn.is_settled());
        assert_eq!(btn.hover_factor(), 0.0);
        assert_eq!(btn.press_factor(), 0.0);
        assert_eq!(btn.scale(), 1.0);
    }

    #[test]
    fn large_dt_matches_small_steps_instead_of_stalling_at_the_clamp() {
        let mut jumped = SwitchThumbMotion::new(false);
        jumped.set_on(true, false);
        assert!(
            !jumped.advance(1.0),
            "1s is long enough for the critically damped thumb to settle"
        );

        let mut stepped = SwitchThumbMotion::new(false);
        stepped.set_on(true, false);
        for _ in 0..20 {
            stepped.advance(0.05);
        }
        assert!(
            (jumped.progress() - stepped.progress()).abs() < 1e-5,
            "1s in one call must match 20 x 0.05s steps"
        );
        assert_eq!(jumped.progress(), 1.0);
    }

    #[test]
    fn interpolate_rgba_clamps_endpoints() {
        let a = [0.0, 0.2, 0.4, 1.0];
        let b = [1.0, 0.6, 0.8, 0.0];
        assert_eq!(interpolate_rgba(a, b, -1.0), a);
        assert_eq!(interpolate_rgba(a, b, 2.0), b);
        let mid = interpolate_rgba(a, b, 0.5);
        for (actual, expected) in mid.iter().zip([0.5_f32, 0.4, 0.6, 0.5]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }
}
