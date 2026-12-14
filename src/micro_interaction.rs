//! REQ-430 — pure interactive micro-interaction math (`.press_scale` /
//! `.pointer_glow`).
//!
//! This is the algorithm slice only: deterministic, finite-safe, side-effect
//! free helpers for the two one-line modifiers requested for buttons/cards:
//!
//! - [`PressScale`] maps a normalized press progress onto a scale factor
//!   between `1.0` (idle) and a configured `min_scale` (e.g. `.press_scale(0.97)`),
//!   through a selectable **easing** curve. [`press_transform_scale`] turns a
//!   [`PressState`] snapshot into the concrete transform scale, so a pressed
//!   state yields a value other than the identity `1.0`.
//! - [`PointerGlow`] treats the pointer as a light source: [`Point`] is a pixel
//!   coordinate, [`PointerGlow::distance_to`] is a finite-safe Euclidean
//!   distance from a pixel to the pointer, and [`PointerGlow::intensity_at`]
//!   applies a radial falloff. The peak is exactly at the pointer
//!   ([`PointerGlow::center`] / [`PointerGlow::brightest_pixel`]), so moving the
//!   pointer moves the light and changes the intensity at any fixed pixel.
//!
//! Everything here is plain math: no widget state, no event plumbing, no Vello
//! scene or paint. The `.ame` modifier declarations, pointer down/up/move
//! binding, tween integration and renderer path are all still pending — today
//! only the pins below consume these helpers. (An earlier, smaller linear/1-D
//! helper lives in `widgets::micro_interaction`; this module is the reusable
//! top-level slice with eased scale and true 2-D pointer geometry.)

/// Easing curve applied to a press transition, in normalized `0.0..=1.0` space.
///
/// All curves map `0.0 -> 0.0` and `1.0 -> 1.0` and are clamped to that range,
/// so they never overshoot the configured endpoints. They intentionally differ
/// in between: the pins exploit that to prove a real curve is in use instead of
/// a straight line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PressEasing {
    /// Straight-line interpolation (the degenerate "no easing" case).
    Linear,
    /// Quadratic ease-out: `1 - (1 - t)^2` — sinks quickly, settles softly.
    EaseOut,
    /// Cubic ease-out: `1 - (1 - t)^3` — even faster initial sink.
    EaseOutCubic,
    /// `3t^2 - 2t^3` — symmetric soft start and finish (the default).
    #[default]
    Smoothstep,
}

impl PressEasing {
    /// Sample the curve at normalized `t`, returning a finite value in `0..=1`.
    ///
    /// `t` is clamped to `0.0..=1.0`; a non-finite `t` fails closed to `0.0`
    /// (the unpressed rest state), so a bad animation clock can never leave a
    /// control visually stuck down.
    pub fn sample(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        let y = match self {
            PressEasing::Linear => t,
            PressEasing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            PressEasing::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
            PressEasing::Smoothstep => t * t * (3.0 - 2.0 * t),
        };
        y.clamp(0.0, 1.0)
    }
}

/// Declarative policy for a `.press_scale(min_scale)` modifier.
///
/// `min_scale` is the transform scale at full press. The usual value is below
/// `1.0` (the control sinks); a value above `1.0` makes it grow, which remains
/// monotonic. Non-finite `min_scale` is normalized to `1.0` at construction so
/// the rest state is always safe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressScale {
    pub min_scale: f32,
    pub easing: PressEasing,
}

impl PressScale {
    /// Build a policy with the default [`PressEasing::Smoothstep`] easing.
    pub fn new(min_scale: f32) -> Self {
        Self::with_easing(min_scale, PressEasing::default())
    }

    /// Build a policy with an explicit easing curve.
    pub fn with_easing(min_scale: f32, easing: PressEasing) -> Self {
        Self {
            min_scale: if min_scale.is_finite() {
                min_scale
            } else {
                1.0
            },
            easing,
        }
    }

    /// Eased progress in `0.0..=1.0` for a raw press `progress`.
    pub fn eased_progress(&self, progress: f32) -> f32 {
        self.easing.sample(progress)
    }

    /// Transform scale at raw press `progress`.
    ///
    /// Interpolates `1.0 -> min_scale` along the configured easing curve. The
    /// math runs in `f64` so extreme `f32` inputs cannot overflow into `NaN`,
    /// and the result is clamped between the two endpoints. Non-finite
    /// `progress` fails closed to `1.0` (unpressed).
    pub fn scale_at(&self, progress: f32) -> f32 {
        if !progress.is_finite() || !self.min_scale.is_finite() {
            return 1.0;
        }
        let eased = f64::from(self.eased_progress(progress));
        let target = f64::from(self.min_scale);
        let scale = 1.0 + eased * (target - 1.0);
        let lo = target.min(1.0);
        let hi = target.max(1.0);
        scale.clamp(lo, hi) as f32
    }
}

/// Snapshot of the press lifecycle used to evaluate the transform.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum PressState {
    /// Resting, unpressed state — always renders at scale `1.0`.
    #[default]
    Idle,
    /// Pressed, with the sink animation at `progress` (`0.0..=1.0`).
    Pressed { progress: f32 },
}

impl PressState {
    pub fn idle() -> Self {
        PressState::Idle
    }

    /// Fully pressed (`progress == 1.0`) — the settled, sunk state.
    pub fn pressed() -> Self {
        PressState::pressing(1.0)
    }

    /// Pressed at an explicit sink `progress` (e.g. mid-animation).
    pub fn pressing(progress: f32) -> Self {
        PressState::Pressed { progress }
    }
}

/// Transform scale produced by a press-state snapshot under `config`.
///
/// This is the value a renderer would apply to the widget transform: the idle
/// state is the identity `1.0`, while a pressed state yields the eased scale
/// (so it is strictly different from `1.0` for any `min_scale != 1.0`).
pub fn press_transform_scale(state: PressState, config: &PressScale) -> f32 {
    match state {
        PressState::Idle => 1.0,
        PressState::Pressed { progress } => config.scale_at(progress),
    }
}

/// A finite 2-D point in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Point {
    /// Converts this point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Creates a [`Point`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x as f32, point.y as f32)
    }
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

/// Radial falloff curve for a pointer glow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlowFalloff {
    /// Linear `1 - d/r` — bright core, steady fade to the rim.
    Linear,
    /// Smoothstep-shaped `1 - smoothstep(d/r)` — soft shoulder near the core.
    #[default]
    Smooth,
}

/// Declarative policy for a `.pointer_glow(radius:, intensity:)` modifier.
///
/// The pointer is a light source: [`PointerGlow::intensity_at`] is `intensity`
/// at the pointer and falls to `0.0` at distance `radius`. Non-finite
/// `radius`/`intensity` are normalized to `0.0` (no glow) at construction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerGlow {
    pub radius: f32,
    pub intensity: f32,
    pub falloff: GlowFalloff,
}

impl PointerGlow {
    pub fn new(radius: f32, intensity: f32) -> Self {
        Self::with_falloff(radius, intensity, GlowFalloff::default())
    }

    pub fn with_falloff(radius: f32, intensity: f32, falloff: GlowFalloff) -> Self {
        Self {
            radius: nonneg_finite(radius),
            intensity: nonneg_finite(intensity),
            falloff,
        }
    }

    /// Finite-safe Euclidean distance from pixel `to` to the pointer at `from`.
    ///
    /// Either endpoint being non-finite yields `f32::MAX` (i.e. "infinitely
    /// far"), which makes [`PointerGlow::intensity_at`] fail closed to no glow.
    /// The subtraction and square are done in `f64` and the result clamped to
    /// `f32::MAX`, so even opposite `f32::MAX` corners cannot overflow to `inf`.
    pub fn distance_to(pointer: Point, pixel: Point) -> f32 {
        if !pointer.is_finite() || !pixel.is_finite() {
            return f32::MAX;
        }
        let dx = f64::from(pixel.x) - f64::from(pointer.x);
        let dy = f64::from(pixel.y) - f64::from(pointer.y);
        (dx * dx + dy * dy).sqrt().min(f64::from(f32::MAX)) as f32
    }

    /// Falloff weight in `0.0..=1.0` for a distance, total for any input.
    fn weight(&self, distance: f32) -> f32 {
        if !self.radius.is_finite() || self.radius <= 0.0 || !distance.is_finite() {
            return 0.0;
        }
        let d = distance.max(0.0);
        if d >= self.radius {
            return 0.0;
        }
        let t = d / self.radius;
        let w = match self.falloff {
            GlowFalloff::Linear => 1.0 - t,
            GlowFalloff::Smooth => {
                let s = t * t * (3.0 - 2.0 * t);
                1.0 - s
            }
        };
        w.clamp(0.0, 1.0)
    }

    /// Glow intensity at `pixel` for a pointer at `pointer`.
    ///
    /// Peak (`intensity`) at the pointer, `0.0` at/beyond the radius. Negative
    /// intensity means no glow; non-finite intensity or a non-positive radius
    /// fail closed to `0.0` so invalid geometry can never light a widget.
    pub fn intensity_at(&self, pointer: Point, pixel: Point) -> f32 {
        if !self.intensity.is_finite() || self.intensity <= 0.0 {
            return 0.0;
        }
        let distance = Self::distance_to(pointer, pixel);
        (self.intensity * self.weight(distance)).clamp(0.0, self.intensity)
    }

    /// The peak-intensity pixel is exactly the pointer position.
    ///
    /// This is the light-source invariant: the glow *position* tracks the
    /// pointer by construction.
    pub fn center(pointer: Point) -> Point {
        pointer
    }

    /// Scan a `width x height` region and return `(x, y, intensity)` of the
    /// brightest pixel (row-major tie-breaking), or `None` for an empty region.
    ///
    /// For an in-bounds pointer this equals the pointer pixel, so comparing
    /// results across two pointer positions pins that the glow *moves* with
    /// the pointer rather than being a fixed decoration.
    pub fn brightest_pixel(
        &self,
        pointer: Point,
        width: u32,
        height: u32,
    ) -> Option<(u32, u32, f32)> {
        let mut best: Option<(u32, u32, f32)> = None;
        for y in 0..height {
            for x in 0..width {
                let value = self.intensity_at(pointer, Point::new(x as f32, y as f32));
                if best.is_none_or(|(_, _, peak)| value > peak) {
                    best = Some((x, y, value));
                }
            }
        }
        best
    }
}

/// Normalize to a finite, non-negative value: NaN -> `0.0`, negatives -> `0.0`,
/// `+inf` -> `f32::MAX`.
fn nonneg_finite(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, f32::MAX)
    }
}

/// Both modifiers applied to one view — the `.press_scale(...)` and
/// `.pointer_glow(...)` chain. Pure data; the renderer adapter is pending.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicroInteraction {
    pub press: PressScale,
    pub glow: PointerGlow,
}

impl MicroInteraction {
    pub fn new(min_scale: f32, radius: f32, intensity: f32) -> Self {
        Self {
            press: PressScale::new(min_scale),
            glow: PointerGlow::new(radius, intensity),
        }
    }

    /// Evaluate both modifiers for a press snapshot, pointer and sampled pixel.
    pub fn sample(&self, state: PressState, pointer: Point, pixel: Point) -> Feedback {
        Feedback {
            scale: press_transform_scale(state, &self.press),
            glow: self.glow.intensity_at(pointer, pixel),
        }
    }
}

/// Numeric outputs of [`MicroInteraction::sample`] for one frame/pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feedback {
    /// Apply to the widget transform (1.0 = identity).
    pub scale: f32,
    /// Additional light contribution at the sampled pixel (0.0 = none).
    pub glow: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    /// PIN (REQ-430): a pressed state produces a *scaled transform value* —
    /// never the identity. Idle is exactly `1.0`; fully pressed is exactly the
    /// configured `min_scale` (the `.press_scale(0.97)` case). This is the
    /// pressed-state half of the completion condition: a stub that always
    /// returns `1.0` fails.
    #[test]
    fn pin_pressed_state_produces_scaled_transform() {
        let cfg = PressScale::new(0.97);
        assert_eq!(press_transform_scale(PressState::idle(), &cfg), 1.0);
        let pressed = press_transform_scale(PressState::pressed(), &cfg);
        assert_eq!(pressed, 0.97, "fully pressed must reach min_scale");
        assert!(pressed < 1.0 && pressed != 1.0, "press must actually scale");
        let mid = press_transform_scale(PressState::pressing(0.5), &cfg);
        assert!(
            mid < 1.0 && mid > 0.97,
            "mid-press must be strictly between"
        );
        // A different curve/config still yields a non-identity pressed scale.
        let grown = PressScale::with_easing(1.2, PressEasing::EaseOutCubic);
        assert_eq!(press_transform_scale(PressState::pressed(), &grown), 1.2);
    }

    /// PIN (REQ-430): the scale *trajectory* is genuinely eased, not linear.
    /// At `t = 0.25` the three curves land on distinct values in a known order
    /// (cubic < linear < smoothstep), and the default smoothstep path is
    /// monotonic non-increasing for a sinking press. A linear-only stub or a
    /// swapped curve fails this pin.
    #[test]
    fn pin_press_scale_eased_trajectory() {
        let linear = PressScale::with_easing(0.5, PressEasing::Linear);
        let smooth = PressScale::with_easing(0.5, PressEasing::Smoothstep);
        let cubic = PressScale::with_easing(0.5, PressEasing::EaseOutCubic);

        assert!((linear.scale_at(0.0) - 1.0).abs() < EPS);
        assert!((linear.scale_at(1.0) - 0.5).abs() < EPS);

        let l = linear.scale_at(0.25); // 1 + 0.25 * (0.5 - 1) = 0.875
        let s = smooth.scale_at(0.25); // smoothstep(0.25)=0.15625 -> 0.921875
        let c = cubic.scale_at(0.25); // 1 - 0.75^3 = 0.578125 -> 0.7109375
        assert!((l - 0.875).abs() < EPS, "linear t=0.25 -> {l}");
        assert!((s - 0.921875).abs() < EPS, "smoothstep t=0.25 -> {s}");
        assert!((c - 0.7109375).abs() < EPS, "ease-out-cubic t=0.25 -> {c}");
        assert!(
            c < l && l < s,
            "curves must be distinguishable: {c}, {l}, {s}"
        );

        let mut previous = 1.0_f32;
        for step in 0..=20 {
            let progress = step as f32 / 20.0;
            let value = smooth.scale_at(progress);
            assert!(
                value <= previous + EPS,
                "sink must not grow back at {progress}"
            );
            assert!((0.5..=1.0).contains(&value));
            previous = value;
        }
        // A min_scale > 1 grows monotonically instead.
        let grow = PressScale::with_easing(1.5, PressEasing::Smoothstep);
        let mut previous = 1.0_f32;
        for step in 0..=20 {
            let value = grow.scale_at(step as f32 / 20.0);
            assert!(value >= previous - EPS);
            previous = value;
        }
    }

    /// PIN (REQ-430): out-of-range progress saturates, non-finite progress or
    /// scale fails closed to `1.0`, and easing never overshoots the endpoint.
    #[test]
    #[allow(clippy::manual_clamp)]
    fn pin_press_scale_is_total_and_finite_safe() {
        let cfg = PressScale::new(0.8);
        assert_eq!(cfg.scale_at(-3.0), 1.0);
        assert_eq!(cfg.scale_at(7.0), 0.8);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(cfg.scale_at(bad), 1.0);
            assert_eq!(PressScale::new(bad).scale_at(0.5), 1.0);
            assert_eq!(bad.clamp(0.0, 1.0).max(0.0).min(1.0), bad.max(0.0).min(1.0));
        }
        for easing in [
            PressEasing::Linear,
            PressEasing::EaseOut,
            PressEasing::EaseOutCubic,
            PressEasing::Smoothstep,
        ] {
            for step in 0..=100 {
                let value = PressScale::with_easing(0.7, easing).scale_at(step as f32 / 100.0);
                assert!(value.is_finite() && (0.7 - EPS..=1.0 + EPS).contains(&value));
            }
        }
    }

    /// PIN (REQ-430): the glow's brightest pixel is the pointer, and moving the
    /// pointer moves that center — the *position tracks the pointer* half of
    /// the completion condition. A fixed vignette or a center locked to the
    /// widget fails.
    #[test]
    fn pin_glow_center_tracks_pointer() {
        let glow = PointerGlow::with_falloff(12.0, 0.8, GlowFalloff::Smooth);
        assert_eq!(
            PointerGlow::center(Point::new(7.0, 8.0)),
            Point::new(7.0, 8.0)
        );

        let a = glow.brightest_pixel(Point::new(3.0, 4.0), 20, 20).unwrap();
        assert_eq!((a.0, a.1), (3, 4), "peak must sit on the pointer");
        assert!(
            (a.2 - 0.8).abs() < EPS,
            "peak intensity is the configured max"
        );

        let b = glow.brightest_pixel(Point::new(14.0, 9.0), 20, 20).unwrap();
        assert_eq!((b.0, b.1), (14, 9), "peak must follow a moved pointer");
        assert_ne!((a.0, a.1), (b.0, b.1));
        assert_eq!(glow.brightest_pixel(Point::new(5.0, 5.0), 0, 0), None);
    }

    /// PIN (REQ-430): at a fixed pixel, intensity rises as the pointer nears
    /// and falls as it leaves; peak intensity is constant at the pointer. This
    /// pins that *intensity* tracks pointer position, not just the center.
    #[test]
    fn pin_glow_intensity_tracks_pointer() {
        let glow = PointerGlow::with_falloff(10.0, 0.6, GlowFalloff::Linear);
        let pixel = Point::new(10.0, 10.0);
        let far = glow.intensity_at(Point::new(0.0, 0.0), pixel); // d ≈ 14.1 >= r
        let near = glow.intensity_at(Point::new(5.0, 10.0), pixel); // d = 5 -> 0.3
        let on = glow.intensity_at(pixel, pixel); // d = 0 -> 0.6
        assert_eq!(far, 0.0);
        assert!(
            (near - 0.3).abs() < EPS,
            "half-radius -> half intensity, got {near}"
        );
        assert_eq!(on, 0.6);
        assert!(
            far < near && near < on,
            "intensity must rise as pointer approaches"
        );
        // Peak is invariant to where the pointer is.
        assert_eq!(
            glow.intensity_at(Point::new(1.0, 2.0), Point::new(1.0, 2.0)),
            0.6
        );
        assert_eq!(
            glow.intensity_at(Point::new(99.0, -3.0), Point::new(99.0, -3.0)),
            0.6
        );
    }

    /// PIN (REQ-430): the two falloff curves are distinct, so a `Linear` stub
    /// cannot satisfy a smooth glow (and vice versa). At distance `2` in a
    /// radius-`8` glow (`t = 0.25`): linear = `0.75`, smooth = `0.84375`.
    #[test]
    fn pin_glow_falloff_curves_are_distinct() {
        let pointer = Point::new(0.0, 0.0);
        let pixel = Point::new(2.0, 0.0);
        let linear = PointerGlow::with_falloff(8.0, 1.0, GlowFalloff::Linear);
        let smooth = PointerGlow::with_falloff(8.0, 1.0, GlowFalloff::Smooth);
        let lv = linear.intensity_at(pointer, pixel);
        let sv = smooth.intensity_at(pointer, pixel);
        assert!((lv - 0.75).abs() < EPS, "linear t=0.25 -> {lv}");
        assert!((sv - 0.84375).abs() < EPS, "smoothstep t=0.25 -> {sv}");
        assert!(sv > lv, "smooth falloff keeps more light near the core");
        // Both reach zero at and beyond the rim.
        let rim = Point::new(8.0, 0.0);
        assert_eq!(linear.intensity_at(pointer, rim), 0.0);
        assert_eq!(smooth.intensity_at(pointer, rim), 0.0);
    }

    /// PIN (REQ-430): geometry/intensity are total and finite-safe. Non-finite
    /// pointer or pixel yields no glow, non-positive radius or negative
    /// intensity yields no glow, and extreme coordinates stay finite.
    #[test]
    fn pin_glow_is_total_and_finite_safe() {
        let glow = PointerGlow::with_falloff(10.0, 0.5, GlowFalloff::Linear);
        let pixel = Point::new(1.0, 1.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                PointerGlow::distance_to(Point::new(bad, 0.0), pixel),
                f32::MAX
            );
            assert_eq!(glow.intensity_at(Point::new(bad, 0.0), pixel), 0.0);
            assert_eq!(glow.intensity_at(pixel, Point::new(bad, 0.0)), 0.0);
        }
        let degenerate = PointerGlow::with_falloff(f32::NAN, f32::NAN, GlowFalloff::Smooth);
        assert_eq!(degenerate.intensity_at(pixel, pixel), 0.0);
        assert_eq!(PointerGlow::new(0.0, 0.6).intensity_at(pixel, pixel), 0.0);
        assert_eq!(PointerGlow::new(8.0, -0.6).intensity_at(pixel, pixel), 0.0);
        let huge = PointerGlow::distance_to(
            Point::new(-f32::MAX, -f32::MAX),
            Point::new(f32::MAX, f32::MAX),
        );
        assert!(huge.is_finite());
        assert_eq!(
            glow.intensity_at(Point::new(-f32::MAX, -f32::MAX), pixel),
            0.0
        );
    }

    /// PIN (REQ-430): the combined model keeps the channels independent —
    /// pointer motion changes only glow, press state changes only scale.
    #[test]
    fn pin_combined_feedback_is_independent() {
        let interaction = MicroInteraction::new(0.97, 10.0, 0.6);
        let pixel = Point::new(10.0, 10.0);

        let idle = interaction.sample(PressState::idle(), pixel, pixel);
        assert_eq!(idle.scale, 1.0);
        assert_eq!(idle.glow, 0.6);

        let pressed = interaction.sample(PressState::pressed(), pixel, pixel);
        assert_eq!(pressed.scale, 0.97);
        assert_eq!(pressed.glow, 0.6);

        let moved = interaction.sample(PressState::pressed(), Point::new(100.0, 100.0), pixel);
        assert_eq!(moved.scale, 0.97, "pointer must not affect press scale");
        assert_eq!(moved.glow, 0.0, "glow must leave with the pointer");
    }
}
