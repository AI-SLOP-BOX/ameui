//! REQ-530 — pure interaction-feedback foundation: hover wash, press scale and
//! a spring-following selection-highlight pill.
//!
//! Three small, self-contained (`std`-only) pieces cover the visual feedback a
//! control gives a pointer/keyboard interaction, without any view tree, winit
//! event, timer thread or Vello scene:
//!
//! * [`HoverSpec`] carries the hover background colour: white at `0.04` alpha
//!   ([`Rgba::WHITE_04`]). This is the exact value the pin checks; a host reads
//!   it back through [`HoverSpec::background`] and paints the wash itself.
//! * [`PressSpec`] maps press progress onto a transform scale whose fully
//!   pressed value is exactly `0.96`. [`PressSpec::scale_at`] eases from `1.0`
//!   (idle) to that value and is total/finite-safe.
//! * [`SelectionPill`] is the physical state of a selection-highlight pill that
//!   *follows* its target rather than snapping to it: `position`, `velocity`,
//!   `target` and the last caller-clock step `dt_ms`. [`SelectionPill::advance_by`]
//!   integrates a critically damped spring (analytic solution, so it is stable
//!   for any frame delta) and pins exactly on `(target, 0)` once settled. The
//!   spring is tuned to settle in about **0.08 s** ([`SETTLE_S`]) for a typical
//!   selection jump. Retargeting preserves velocity, so a second selection
//!   change mid-glide continues smoothly instead of stopping dead.
//!
//! A caller owns the clock: [`PillClock::tick`] turns successive millisecond
//! timestamps into the `dt_ms` fed to [`SelectionPill::advance_by`]. There is no
//! wall-clock read here, so the same timestamps always produce the same pill
//! position on native, wasm and in tests.
//!
//! Residual (intentional): this is the numeric/policy slice only. No real
//! `View` variant, `.ame` modifier, pointer/keyboard event binding, renderer
//! paint pass or theme lookup is wired here; hosts read these values and drive
//! the clock themselves. The pins below consume the pure API today.

#![forbid(unsafe_code)]

/// Nominal settle time of the selection pill spring, in seconds (~0.08 s).
pub const SETTLE_S: f32 = 0.08;

/// Critically damped angular frequency derived from [`SETTLE_S`].
///
/// For a step response the remaining fraction is `(1 + ωt)·e^(-ωt)`, which
/// falls below ~0.3% at `ωt ≈ 8`; with `ω = 8 / SETTLE_S` a typical ~120 px
/// selection jump is sub-pixel close after one 0.08 s window (4-5 frames).
const SPRING_OMEGA: f32 = 8.0 / SETTLE_S;

/// Position tolerance (logical px) for declaring the pill settled.
const REST_POSITION: f32 = 0.5;
/// Speed tolerance (px/s) for declaring the pill settled. Derived from the
/// spring: at this speed a single ~16 ms frame moves at most `REST_POSITION`
/// px, so pinning to the target on settle is a sub-pixel correction even for a
/// large travel. Velocity in a critically damped step response scales with the
/// travel distance, so a fixed absolute speed would delay settling for long
/// jumps and break the ~0.08 s target.
const REST_SPEED: f32 = SPRING_OMEGA * REST_POSITION;

const MS_PER_S: f32 = 1000.0;

/// Non-finite inputs collapse to `fallback` so no painted value can be poisoned
/// by `NaN`/`inf`.
fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// An RGBA colour with `f32` channels in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// White at `0.04` alpha — the hover wash pinned by REQ-530.
    pub const WHITE_04: Self = Self::new(1.0, 1.0, 1.0, 0.04);

    /// Converts this color into [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        let c = |v: f32| (finite_or(v, 0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        vello::peniko::Color::from_rgba8(c(self.r), c(self.g), c(self.b), c(self.a))
    }

    /// Creates an [`Rgba`] from [`vello::peniko::Color`].
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::new(
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
            f32::from(c.a) / 255.0,
        )
    }
}

impl From<Rgba> for vello::peniko::Color {
    fn from(color: Rgba) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for Rgba {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

/// Declarative hover feedback for a control.
///
/// The default background is exactly `rgba(255, 255, 255, 0.04)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverSpec {
    pub background: Rgba,
}

impl HoverSpec {
    /// The pinned REQ-530 default: white at 0.04 alpha.
    pub const DEFAULT: Self = Self {
        background: Rgba::WHITE_04,
    };

    pub const fn new(background: Rgba) -> Self {
        Self { background }
    }

    /// Background wash a paint pass would draw while hovered.
    pub const fn background(&self) -> Rgba {
        self.background
    }
}

impl Default for HoverSpec {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Declarative press feedback for a control.
///
/// `scale` is the transform scale at full press; the REQ-530 default is exactly
/// `0.96`. [`PressSpec::scale_at`] eases from `1.0` (idle) down to that value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressSpec {
    pub scale: f32,
}

impl PressSpec {
    /// The pinned REQ-530 default: pressed scale `0.96`.
    pub const DEFAULT: Self = Self { scale: 0.96 };

    pub const fn new(scale: f32) -> Self {
        Self { scale }
    }

    /// Transform scale when fully pressed.
    pub const fn pressed_scale(&self) -> f32 {
        self.scale
    }

    /// Eased transform scale at raw press `progress` (`0.0..=1.0`).
    ///
    /// Uses smoothstep so the sink starts and ends softly. Progress is clamped
    /// to `0.0..=1.0`; a non-finite progress or scale fails closed to `1.0`
    /// (the unpressed rest state), and the result never overshoots the endpoints.
    pub fn scale_at(&self, progress: f32) -> f32 {
        if !progress.is_finite() || !self.scale.is_finite() {
            return 1.0;
        }
        let t = progress.clamp(0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        let scale = 1.0 + eased * (self.scale - 1.0);
        scale.clamp(self.scale.min(1.0), self.scale.max(1.0))
    }
}

impl Default for PressSpec {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Physical state of a selection-highlight pill that follows a moving target.
///
/// All four fields are public so a host (and the pins) can inspect the motion:
/// `position` is the currently painted coordinate, `velocity` its rate of
/// change, `target` the last requested selection position, and `dt_ms` the most
/// recent caller-clock step consumed by [`Self::advance_by`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionPill {
    pub position: f32,
    pub velocity: f32,
    pub target: f32,
    pub dt_ms: f32,
}

impl SelectionPill {
    /// A pill parked at `position` with zero velocity and `target == position`.
    pub fn new(position: f32) -> Self {
        let position = finite_or(position, 0.0);
        Self {
            position,
            velocity: 0.0,
            target: position,
            dt_ms: 0.0,
        }
    }

    /// A pill currently at `position` but already assigned a new `target`.
    pub fn at(position: f32, target: f32) -> Self {
        let mut pill = Self::new(position);
        pill.target = finite_or(target, position);
        pill
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn dt_ms(&self) -> f32 {
        self.dt_ms
    }

    /// Assign a new selection target.
    ///
    /// Position **and velocity are untouched**: an interrupted glide keeps its
    /// momentum and curves toward the new target, matching
    /// [`crate::spring_retarget`]'s velocity-preserving contract. A non-finite
    /// target is ignored so a bad input cannot send the pill to `NaN`.
    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Advance the spring by `dt_ms` milliseconds from the caller's clock.
    ///
    /// Returns `true` if the pill settled on this step (after being pinned
    /// exactly on `target` with zero velocity). The consumed delta is recorded
    /// in [`Self::dt_ms`]. Non-finite or negative deltas are treated as zero.
    pub fn advance_by(&mut self, dt_ms: f32) -> bool {
        let dt_ms = if dt_ms.is_finite() {
            dt_ms.max(0.0)
        } else {
            0.0
        };
        self.dt_ms = dt_ms;
        self.integrate(dt_ms / MS_PER_S)
    }

    /// Advance from a caller clock at timestamp `now_ms` through `clock`.
    ///
    /// Convenience wrapper: [`PillClock::tick`] supplies the elapsed `dt_ms`.
    pub fn advance_to(&mut self, clock: &mut PillClock, now_ms: f64) -> bool {
        self.advance_by(clock.tick(now_ms) as f32)
    }

    /// Whether the pill is within the rest thresholds of its target.
    pub fn is_settled(&self) -> bool {
        (self.position - self.target).abs() <= REST_POSITION && self.velocity.abs() <= REST_SPEED
    }

    /// Closed-form critically damped solution at `dt_s` seconds.
    fn integrate(&mut self, dt_s: f32) -> bool {
        let dt = dt_s.max(0.0);
        let mut position = finite_or(self.position, self.target);
        let mut velocity = finite_or(self.velocity, 0.0);
        let target = self.target;

        if dt > 0.0 {
            // x(t) = target + (a + b t) e^(-ω t),
            // v(t) = (b - ω (a + b t)) e^(-ω t).
            let a = position - target;
            let b = velocity + SPRING_OMEGA * a;
            let envelope = (-SPRING_OMEGA * dt).exp();
            let shape = a + b * dt;
            let next_position = target + shape * envelope;
            let next_velocity = (b - SPRING_OMEGA * shape) * envelope;
            if next_position.is_finite() && next_velocity.is_finite() {
                position = next_position;
                velocity = next_velocity;
            }
        }

        self.position = position;
        self.velocity = velocity;
        if self.is_settled() {
            // Exact rest so callers can stop ticking and pins can compare `==`.
            self.position = self.target;
            self.velocity = 0.0;
            return true;
        }
        false
    }
}

/// Caller-owned millisecond clock that feeds [`SelectionPill::advance_by`].
///
/// It stores no wall-clock state beyond the previous timestamp, so a given
/// sequence of `now_ms` values always yields the same deltas. A backward or
/// repeated timestamp produces a zero delta rather than a negative step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillClock {
    last_ms: f64,
}

impl PillClock {
    pub fn new(start_ms: f64) -> Self {
        Self {
            last_ms: if start_ms.is_finite() { start_ms } else { 0.0 },
        }
    }

    /// Elapsed milliseconds since the previous tick, clamped to `>= 0`.
    pub fn tick(&mut self, now_ms: f64) -> f64 {
        let now_ms = if now_ms.is_finite() {
            now_ms
        } else {
            self.last_ms
        };
        let delta = (now_ms - self.last_ms).max(0.0);
        self.last_ms = now_ms;
        delta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;
    const FRAME_MS: f32 = 1000.0 / 60.0;

    /// PIN (REQ-530): hover background is exactly white at 0.04 alpha.
    #[test]
    fn pin_hover_background_is_white_004() {
        let hover = HoverSpec::default();
        assert_eq!(hover.background, Rgba::new(1.0, 1.0, 1.0, 0.04));
        assert_eq!(hover.background().r, 1.0);
        assert_eq!(hover.background().g, 1.0);
        assert_eq!(hover.background().b, 1.0);
        assert_eq!(
            hover.background().a,
            0.04,
            "hover alpha must be exactly 0.04"
        );
        assert_eq!(HoverSpec::DEFAULT, hover);
    }

    /// PIN (REQ-530): fully pressed scale is exactly 0.96; the eased trajectory
    /// starts at 1.0, ends at 0.96, is monotonic and distinguishable from linear.
    #[test]
    fn pin_press_scale_is_exactly_096() {
        let press = PressSpec::default();
        assert_eq!(press.scale, 0.96);
        assert_eq!(press.pressed_scale(), 0.96);
        assert_eq!(PressSpec::DEFAULT, press);
        assert_eq!(press.scale_at(0.0), 1.0);
        assert_eq!(press.scale_at(1.0), 0.96);
        // Smoothstep(0.25) = 0.15625 -> 1 - 0.00625 = 0.99375 (linear: 0.99).
        assert!((press.scale_at(0.25) - 0.99375).abs() < EPS);
        assert!(press.scale_at(0.25) > 0.99, "easing must not be linear");

        let mut previous = 1.0_f32;
        for step in 0..=20 {
            let value = press.scale_at(step as f32 / 20.0);
            assert!(value <= previous + EPS, "press must not grow back");
            assert!((0.96 - EPS..=1.0 + EPS).contains(&value));
            previous = value;
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(press.scale_at(bad), 1.0);
            assert_eq!(PressSpec::new(bad).scale_at(0.5), 1.0);
        }
    }

    /// PIN (REQ-530): a selection jump drives the pill toward the target but
    /// does not snap in one frame, and settles exactly on it within ~0.08 s.
    #[test]
    fn pin_selection_pill_follows_and_settles() {
        let mut pill = SelectionPill::new(0.0);
        assert_eq!(pill.target(), 0.0);
        assert!(pill.is_settled());

        pill.set_target(120.0);
        assert_eq!(pill.target(), 120.0);
        assert!(!pill.is_settled(), "a fresh target must start a glide");

        // One frame: strictly between the endpoints, never the target (a
        // snap-to-target stub fails here).
        assert!(!pill.advance_by(FRAME_MS));
        assert!(pill.position() > 0.0 && pill.position() < 120.0);
        assert_eq!(pill.dt_ms(), FRAME_MS, "caller dt must be recorded");
        assert!(pill.velocity() > 0.0);

        // Monotonic, overshoot-free step response.
        let mut frames_to_settle = None;
        let mut previous = 0.0_f32;
        for frame in 2..=12 {
            let settled = pill.advance_by(FRAME_MS);
            assert!(pill.position() >= previous - EPS, "pill must not move back");
            assert!(
                pill.position() <= 120.0 + EPS,
                "no overshoot on a step response"
            );
            previous = pill.position();
            if settled {
                frames_to_settle = Some(frame);
                break;
            }
        }
        let frames = frames_to_settle.expect("pill never settled");
        let settle_s = frames as f32 * FRAME_MS / 1000.0;
        assert!(
            (0.06..=0.1).contains(&settle_s),
            "settle time should be ~0.08 s, got {settle_s:.3}s"
        );
        // Exact rest on settle.
        assert_eq!(pill.position(), 120.0);
        assert_eq!(pill.velocity(), 0.0);
        assert!(pill.is_settled());
    }

    /// PIN (REQ-530): retargeting an in-flight pill keeps its velocity exactly;
    /// a naive implementation that zeroes velocity on retarget fails this.
    #[test]
    fn pin_retarget_preserves_velocity_then_settles_at_new_target() {
        let mut pill = SelectionPill::new(0.0);
        pill.set_target(200.0);
        for _ in 0..3 {
            pill.advance_by(FRAME_MS);
        }
        assert!(pill.velocity() > 0.0, "expected momentum toward target");
        let v_before = pill.velocity();
        let x_before = pill.position();

        pill.set_target(-40.0);
        assert_eq!(pill.velocity(), v_before, "retarget must keep velocity");
        assert_eq!(pill.position(), x_before, "retarget must keep position");
        assert_eq!(pill.target(), -40.0);

        let mut settled = false;
        for _ in 0..60 {
            if pill.advance_by(FRAME_MS) {
                settled = true;
                break;
            }
        }
        assert!(settled, "pill never settled at the new target");
        assert_eq!(pill.position(), -40.0);
        assert_eq!(pill.velocity(), 0.0);
    }

    /// PIN (REQ-530): the caller clock turns timestamps into the `dt_ms` step;
    /// backward/repeated timestamps never move the pill backwards.
    #[test]
    fn pin_caller_clock_drives_the_pill() {
        let mut clock = PillClock::new(0.0);
        let mut pill = SelectionPill::new(0.0);
        pill.set_target(80.0);

        assert!(!pill.advance_to(&mut clock, 16.0));
        assert_eq!(pill.dt_ms(), 16.0);
        let forward = pill.position();
        assert!(forward > 0.0);

        // Repeated / backward clock -> zero dt -> no change at all.
        pill.advance_to(&mut clock, 16.0);
        assert_eq!(pill.position(), forward);
        pill.advance_to(&mut clock, 5.0);
        assert_eq!(pill.position(), forward);
        assert_eq!(pill.dt_ms(), 0.0);
    }

    /// PIN (REQ-530): state and inputs are total and finite-safe.
    #[test]
    fn pin_state_is_total_and_finite_safe() {
        assert_eq!(SelectionPill::new(f32::NAN).position(), 0.0);
        let mut pill = SelectionPill::at(10.0, f32::INFINITY);
        assert_eq!(pill.target(), 10.0, "non-finite target is ignored");
        pill.set_target(f32::NAN);
        assert_eq!(pill.target(), 10.0);
        pill.position = f32::NAN;
        pill.velocity = f32::INFINITY;
        pill.advance_by(f32::NAN);
        assert!(pill.position.is_finite());
        assert!(pill.velocity.is_finite());
        assert_eq!(pill.dt_ms(), 0.0);
    }
}
