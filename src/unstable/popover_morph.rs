//! REQ-436 — anchor-expanding popover morph (Dynamic Island style).
//!
//! A pill-shaped control (the *anchor*) grows into a large panel (the
//! *expanded* rect) while its corner radius grows continuously with it; on
//! dismissal it is sucked back into exactly the anchor rect. This module is the
//! pure, deterministic, `std`-only core of that behavior:
//!
//! * [`MorphRect`] is a rounded rectangle whose **five** components
//!   (`x, y, w, h, radius`) all participate in the morph. [`MorphRect::lerp`]
//!   interpolates every one of them, so the corner stays continuous throughout
//!   the expansion instead of snapping to its final value.
//! * [`eased_progress`] and [`spring_progress`] are the two progress drivers:
//!   a fixed-duration smoothstep tween and a closed-form damped spring. Both
//!   are pure functions of time, finite-safe and pinned to `0 -> 1`.
//! * [`PopoverMorph`] is the expand/collapse state machine. It tracks the
//!   current progress and exposes [`PopoverMorph::frame`] (the rect to paint).
//!   An interruption (collapse while expanding, or vice versa) continues from
//!   the *current* progress, so the geometry never jumps.
//!
//! Nothing here reads a clock, touches view/layout state, or depends on the
//! renderer. The `.ame` DSL nodes, the per-popover timing record and the paint
//! binding are still pending; only the pure API and its pins are consumed today.
//!
//! Why the pins are discriminating:
//! * The corner radius is a fifth interpolated component. An implementation
//!   that lerps only `[x, y, w, h]` (or that keeps the radius fixed) fails the
//!   radius-midpoint pin.
//! * [`PopoverMorph::collapse`] started mid-expand resumes from the rect that is
//!   currently on screen, with progress `0.5` — a naive implementation that
//!   resets progress to `1.0` on collapse fails the interruption pin.
//! * A full expand→collapse cycle lands **exactly** on the anchor rect; an
//!   implementation that accumulates easing error or keeps the last expanded
//!   rect fails the return-to-anchor pin.

/// A rounded rectangle whose corner radius participates in the morph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Uniform corner radius, interpolated alongside the four box components.
    pub radius: f32,
}

impl From<MorphRect> for vello::kurbo::Rect {
    fn from(rect: MorphRect) -> Self {
        rect.to_kurbo()
    }
}

impl From<MorphRect> for vello::kurbo::RoundedRect {
    fn from(rect: MorphRect) -> Self {
        rect.to_kurbo_rounded()
    }
}

impl MorphRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self { x, y, w, h, radius }
    }

    /// Converts the box bounds into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        let x = if self.x.is_finite() { self.x } else { 0.0 };
        let y = if self.y.is_finite() { self.y } else { 0.0 };
        let w = if self.w.is_finite() {
            self.w.max(0.0)
        } else {
            0.0
        };
        let h = if self.h.is_finite() {
            self.h.max(0.0)
        } else {
            0.0
        };
        let x0 = f64::from(x);
        let y0 = f64::from(y);
        vello::kurbo::Rect::new(x0, y0, x0 + f64::from(w), y0 + f64::from(h))
    }

    /// Converts the rounded bounds into [`vello::kurbo::RoundedRect`].
    pub fn to_kurbo_rounded(self) -> vello::kurbo::RoundedRect {
        let r = if self.radius.is_finite() {
            f64::from(self.radius.max(0.0))
        } else {
            0.0
        };
        vello::kurbo::RoundedRect::from_rect(self.to_kurbo(), r)
    }

    /// True when all five components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.radius.is_finite()
    }

    /// Component-wise linear interpolation of all five components, radius
    /// included.
    ///
    /// `t <= 0` returns `self` exactly and `t >= 1` returns `other` exactly, so
    /// the endpoints are stable regardless of floating-point rounding. Interior
    /// values use the weighted form `a*(1-t) + b*t` rather than `a + (b-a)*t`
    /// to avoid overflow from a large opposite-sign difference. A non-finite
    /// `t` fails closed to the anchor (self); a non-finite component fails
    /// closed to `0.0` independently, so the result is always finite.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        if !t.is_finite() || t <= 0.0 {
            return self.sanitized();
        }
        if t >= 1.0 {
            return other.sanitized();
        }
        Self {
            x: lerp_component(self.x, other.x, t),
            y: lerp_component(self.y, other.y, t),
            w: lerp_component(self.w, other.w, t),
            h: lerp_component(self.h, other.h, t),
            radius: lerp_component(self.radius, other.radius, t),
        }
    }

    fn sanitized(self) -> Self {
        Self {
            x: finite_or_zero(self.x),
            y: finite_or_zero(self.y),
            w: finite_or_zero(self.w),
            h: finite_or_zero(self.h),
            radius: finite_or_zero(self.radius),
        }
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn lerp_component(a: f32, b: f32, t: f32) -> f32 {
    if a.is_finite() && b.is_finite() {
        a * (1.0 - t) + b * t
    } else {
        0.0
    }
}

/// Clamp a fraction into `0..=1`, mapping NaN to `0.0`.
fn unit(t: f32) -> f32 {
    if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
}

/// Symmetric smoothstep: `t²(3 - 2t)`, monotonic with exact `0 -> 0`, `1 -> 1`.
fn smoothstep(t: f32) -> f32 {
    let t = unit(t);
    t * t * (3.0 - 2.0 * t)
}

/// Eased `0..=1` progress of a fixed-duration morph at `elapsed_ms`.
///
/// `0` at `elapsed_ms == 0`, `0.5` at the midpoint, `1` at `duration_ms` and
/// pinned to `1` afterwards. A zero duration is instantaneous. The ratio is
/// formed in `f64` and no `elapsed + duration` sum is taken, so large `u64`
/// timestamps cannot wrap or round outside the range.
pub fn eased_progress(elapsed_ms: u64, duration_ms: u64) -> f32 {
    let linear = if duration_ms == 0 || elapsed_ms >= duration_ms {
        1.0
    } else {
        (elapsed_ms as f64 / duration_ms as f64) as f32
    };
    smoothstep(linear)
}

/// Closed-form damped-spring progress from `0` toward `1`, sampled at `t_secs`.
///
/// Solves `y'' + c·y' + k·(y - 1) = 0` with `y(0) = 0, y'(0) = 0`. With a
/// critically- or over-damped parameter set the result rises monotonically from
/// `0` and converges to `1`; underdamped sets may ring, so the value is clamped
/// into `0..=1` to keep [`MorphRect::lerp`] between the two source rects. Inputs
/// are sanitized (time, stiffness and damping clamped to `>= 0`) and a
/// non-finite result fails closed to `0.0`.
pub fn spring_progress(t_secs: f32, stiffness: f32, damping: f32) -> f32 {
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

    // Substitute z = y - 1: z'' + c·z' + k·z = 0, z(0) = -1, z'(0) = 0.
    let gamma = c * 0.5;
    let disc = gamma * gamma - k;
    let scale = (gamma * gamma).max(k).max(1.0);
    let eps = 1e-6 * scale;
    let z = if disc < -eps {
        // Underdamped: decaying sinusoid.
        let omega = (k - gamma * gamma).sqrt();
        let decay = (-gamma * t).exp();
        let b = -(gamma / omega);
        decay * (-(omega * t).cos() + b * (omega * t).sin())
    } else if disc > eps {
        // Overdamped (also covers k == 0 with c > 0): two real roots.
        let omega = disc.sqrt();
        let r1 = -gamma + omega;
        let r2 = -gamma - omega;
        let a = r2 / (r1 - r2);
        let b = -1.0 - a;
        a * (r1 * t).exp() + b * (r2 * t).exp()
    } else {
        // Critically damped: `(a + b t) e^{-gamma t}`.
        (-gamma * t).exp() * (-1.0 - gamma * t)
    };

    let progress = 1.0 + z;
    if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The four states of an anchored-popover morph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MorphPhase {
    /// Collapsed onto the anchor (progress `0`).
    Collapsed,
    /// Walking from the anchor toward the expanded rect.
    Expanding,
    /// Fully expanded (progress `1`).
    Expanded,
    /// Walking from the current rect back toward the anchor.
    Collapsing,
}

impl MorphPhase {
    /// True while the morph is in motion.
    pub const fn is_moving(self) -> bool {
        matches!(self, Self::Expanding | Self::Collapsing)
    }

    /// Stable lowercase name, useful for diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Collapsed => "collapsed",
            Self::Expanding => "expanding",
            Self::Expanded => "expanded",
            Self::Collapsing => "collapsing",
        }
    }
}

/// Expand/collapse state machine driving the rect morph.
///
/// `progress` is `0` on the anchor and `1` fully expanded; [`Self::frame`]
/// maps it to the rectangle to paint. Advancing a leg applies smoothstep easing
/// over `duration_ms`. Interrupting a leg keeps the current progress, so the
/// first frame of the reverse leg is exactly where the previous one left off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopoverMorph {
    pub anchor: MorphRect,
    pub expanded: MorphRect,
    pub phase: MorphPhase,
    /// Current normalized position: `0` = anchor, `1` = expanded.
    pub progress: f32,
    /// Duration of one full leg, in milliseconds.
    pub duration_ms: u64,
    // Progress at the start of the current leg (interruption origin).
    from: f32,
    // Target of the current leg (`0.0` or `1.0`).
    to: f32,
    // Milliseconds elapsed within the current leg.
    elapsed_ms: u64,
}

impl PopoverMorph {
    /// Build a collapsed morph sitting exactly on `anchor`.
    pub fn new(anchor: MorphRect, expanded: MorphRect, duration_ms: u64) -> Self {
        Self {
            anchor,
            expanded,
            phase: MorphPhase::Collapsed,
            progress: 0.0,
            duration_ms,
            from: 0.0,
            to: 0.0,
            elapsed_ms: 0,
        }
    }

    /// Begin (or resume) expanding toward `expanded`.
    ///
    /// If the morph was collapsing, this starts from the current progress
    /// rather than snapping back to the anchor.
    pub fn expand(&mut self) {
        if matches!(self.phase, MorphPhase::Expanded | MorphPhase::Expanding) {
            return;
        }
        self.from = self.progress;
        self.to = 1.0;
        self.elapsed_ms = 0;
        self.phase = MorphPhase::Expanding;
    }

    /// Begin (or resume) collapsing toward `anchor`.
    ///
    /// If the morph was expanding, this starts from the **current** progress
    /// (the rect currently on screen) rather than jumping to fully expanded.
    pub fn collapse(&mut self) {
        if matches!(self.phase, MorphPhase::Collapsed | MorphPhase::Collapsing) {
            return;
        }
        self.from = self.progress;
        self.to = 0.0;
        self.elapsed_ms = 0;
        self.phase = MorphPhase::Collapsing;
    }

    /// The rectangle to paint at the current progress.
    pub fn frame(&self) -> MorphRect {
        self.anchor.lerp(self.expanded, self.progress)
    }

    /// Advance the active leg by `dt_ms` and update progress/phase.
    ///
    /// Returns the newly computed frame. A settled leg pins progress exactly
    /// to its target (`1.0` when expanded, `0.0` when collapsed), which is what
    /// makes the return-to-anchor exact. Idle phases are no-ops.
    pub fn advance(&mut self, dt_ms: u64) -> MorphRect {
        if self.phase.is_moving() {
            self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);
            let linear = if self.duration_ms == 0 || self.elapsed_ms >= self.duration_ms {
                1.0
            } else {
                (self.elapsed_ms as f64 / self.duration_ms as f64) as f32
            };
            self.progress = self.from + (self.to - self.from) * smoothstep(linear);
            if linear >= 1.0 {
                self.progress = self.to;
                self.phase = if self.to >= 1.0 {
                    MorphPhase::Expanded
                } else {
                    MorphPhase::Collapsed
                };
            }
        }
        self.frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1.0e-6;

    fn assert_close(got: f32, want: f32, label: &str) {
        assert!((got - want).abs() <= EPS, "{label}: got {got}, want {want}");
    }

    /// PIN (REQ-436): at `t = 0.5` all **five** components, including the
    /// corner radius, are the component-wise midpoint. A naive `[x, y, w, h]`
    /// lerp, or one that holds the radius fixed, cannot pass this pin.
    #[test]
    fn lerp_interpolates_all_five_components_including_radius() {
        let anchor = MorphRect::new(10.0, 20.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(210.0, 120.0, 300.0, 160.0, 28.0);

        let mid = anchor.lerp(expanded, 0.5);
        assert_eq!(
            mid,
            MorphRect::new(110.0, 70.0, 200.0, 100.0, 24.0),
            "radius must interpolate from 20 to 28 (midpoint 24)"
        );
        assert_close(
            mid.radius,
            (anchor.radius + expanded.radius) * 0.5,
            "radius",
        );
    }

    /// PIN (REQ-436): the corner radius changes continuously across the morph
    /// (it is not pinned to either endpoint) and every interior frame lies
    /// strictly between the two source radii.
    #[test]
    fn radius_is_continuous_strictly_between_endpoints() {
        let anchor = MorphRect::new(0.0, 0.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(200.0, 80.0, 300.0, 120.0, 32.0);
        let mut previous = anchor.radius;
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let r = anchor.lerp(expanded, t).radius;
            assert!(r >= previous, "radius must not decrease at t={t}");
            if t > 0.0 && t < 1.0 {
                assert!(r > anchor.radius && r < expanded.radius, "t={t}: r={r}");
            }
            previous = r;
        }
        assert_eq!(anchor.lerp(expanded, 0.25).radius, 23.0);
        assert_eq!(anchor.lerp(expanded, 0.75).radius, 29.0);
    }

    /// PIN (REQ-436): endpoints are exact and out-of-range / non-finite inputs
    /// fail closed rather than extrapolating or leaking NaNs.
    #[test]
    fn lerp_endpoints_exact_and_inputs_total() {
        let anchor = MorphRect::new(10.0, 20.0, 120.0, 40.0, 20.0);
        let expanded = MorphRect::new(-30.0, 80.0, 360.0, 200.0, 40.0);

        assert_eq!(anchor.lerp(expanded, 0.0), anchor);
        assert_eq!(anchor.lerp(expanded, 1.0), expanded);
        assert_eq!(anchor.lerp(expanded, -2.0), anchor);
        assert_eq!(anchor.lerp(expanded, 7.0), expanded);
        assert_eq!(anchor.lerp(expanded, f32::NAN), anchor);
        assert_eq!(anchor.lerp(expanded, f32::INFINITY), anchor);
        assert_eq!(anchor.lerp(expanded, f32::NEG_INFINITY), anchor);

        let poisoned = MorphRect::new(f32::NAN, 1.0, f32::INFINITY, 4.0, 8.0);
        let mixed = anchor.lerp(poisoned, 0.5);
        assert!(mixed.is_finite(), "non-finite result: {mixed:?}");
        assert_eq!(mixed.x, 0.0);
        assert_eq!(mixed.w, 0.0);
        assert_eq!(mixed.y, 10.5);
        assert_eq!(mixed.radius, 14.0);
    }

    /// PIN (REQ-436): the completion condition — at a mid-open frame every
    /// component (position, size and radius) sits at the midpoint between the
    /// anchor and expanded rects.
    #[test]
    fn mid_open_frame_interpolates_all_geometry_components() {
        let anchor = MorphRect::new(10.0, 20.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(210.0, 120.0, 300.0, 160.0, 28.0);
        let mut morph = PopoverMorph::new(anchor, expanded, 240);

        assert_eq!(morph.frame(), anchor, "opening starts on the anchor");
        morph.expand();
        let frame = morph.advance(120); // half the duration
        assert_eq!(morph.phase, MorphPhase::Expanding);
        assert!((morph.progress - 0.5).abs() <= EPS);
        assert_eq!(
            frame,
            MorphRect::new(110.0, 70.0, 200.0, 100.0, 24.0),
            "mid-open frame must be the 5-component midpoint"
        );
    }

    /// PIN (REQ-436): interior frames at arbitrary progress values equal the
    /// 5-component lerp and lie strictly between the two source rects.
    #[test]
    fn intermediate_frames_are_between_anchor_and_expanded() {
        let anchor = MorphRect::new(10.0, 20.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(210.0, 120.0, 300.0, 160.0, 28.0);
        let mut morph = PopoverMorph::new(anchor, expanded, 100);

        morph.expand();
        for step in 1..=9 {
            let progress = step as f32 / 10.0;
            // Drive progress directly to isolate geometry from the easing curve.
            morph.progress = progress;
            let frame = morph.frame();
            assert_eq!(frame, anchor.lerp(expanded, progress));
            for (got, a, b) in [
                (frame.x, anchor.x, expanded.x),
                (frame.y, anchor.y, expanded.y),
                (frame.w, anchor.w, expanded.w),
                (frame.h, anchor.h, expanded.h),
                (frame.radius, anchor.radius, expanded.radius),
            ] {
                assert!(
                    got > a && got < b,
                    "p={progress}: component {got} not between {a} and {b}"
                );
            }
        }
    }

    /// PIN (REQ-436): a full expand→collapse cycle returns **exactly** to the
    /// anchor rect, radius included, and pins the settled phase/progress.
    #[test]
    fn dismissal_returns_exactly_to_anchor() {
        let anchor = MorphRect::new(12.0, 24.0, 96.0, 44.0, 22.0);
        let expanded = MorphRect::new(-40.0, 90.0, 320.0, 180.0, 30.0);
        let mut morph = PopoverMorph::new(anchor, expanded, 200);

        morph.expand();
        for _ in 0..20 {
            morph.advance(10);
        }
        assert_eq!(morph.phase, MorphPhase::Expanded);
        assert_eq!(morph.progress, 1.0);
        assert_eq!(morph.frame(), expanded);

        morph.collapse();
        let mut last = expanded;
        for _ in 0..20 {
            last = morph.advance(10);
        }
        assert_eq!(morph.phase, MorphPhase::Collapsed);
        assert_eq!(morph.progress, 0.0);
        assert_eq!(last, anchor, "dismissal must land exactly on the anchor");
        assert_eq!(morph.frame(), anchor);
    }

    /// PIN (REQ-436): collapsing mid-expand resumes from the rect currently on
    /// screen. A naive implementation that resets progress to `1.0` on collapse
    /// fails: its first collapse frame would jump to the expanded rect.
    #[test]
    fn collapse_interrupted_mid_expand_retraces_from_current_rect() {
        let anchor = MorphRect::new(0.0, 0.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(200.0, 100.0, 300.0, 120.0, 28.0);
        let mut morph = PopoverMorph::new(anchor, expanded, 200);

        morph.expand();
        let mid = morph.advance(100); // progress 0.5
        assert!((morph.progress - 0.5).abs() <= EPS);

        morph.collapse();
        // No time has elapsed on the new leg: the frame is unchanged.
        assert_eq!(morph.frame(), mid, "collapse must not jump to expanded");
        assert_eq!(morph.progress, 0.5);

        let first_step = morph.advance(10);
        assert!(
            first_step.radius < mid.radius,
            "radius must shrink on collapse"
        );
        for _ in 0..19 {
            morph.advance(10);
        }
        assert_eq!(morph.phase, MorphPhase::Collapsed);
        assert_eq!(morph.frame(), anchor);
    }

    /// PIN (REQ-436): expanding while collapsing also resumes from the current
    /// progress, and redundant state changes are no-ops.
    #[test]
    fn re_expand_interrupted_mid_collapse_is_continuous() {
        let anchor = MorphRect::new(0.0, 0.0, 100.0, 40.0, 20.0);
        let expanded = MorphRect::new(200.0, 100.0, 300.0, 120.0, 28.0);
        let mut morph = PopoverMorph::new(anchor, expanded, 200);

        morph.expand();
        for _ in 0..20 {
            morph.advance(10);
        }
        morph.collapse();
        let mid = morph.advance(100); // back to progress 0.5
        assert!((morph.progress - 0.5).abs() <= EPS);

        morph.expand();
        assert_eq!(morph.frame(), mid, "re-expand must not jump to the anchor");
        morph.expand(); // redundant, no-op
        assert_eq!(morph.phase, MorphPhase::Expanding);
        for _ in 0..20 {
            morph.advance(10);
        }
        assert_eq!(morph.phase, MorphPhase::Expanded);
        assert_eq!(morph.frame(), expanded);
    }

    /// Eased progress pins: exact endpoints, symmetric midpoint, monotonic and
    /// robust to zero/inverted/large durations.
    #[test]
    fn eased_progress_shape_and_totality() {
        assert_eq!(eased_progress(0, 240), 0.0);
        assert_eq!(eased_progress(120, 240), 0.5);
        assert_eq!(eased_progress(240, 240), 1.0);
        assert_eq!(eased_progress(1_000, 240), 1.0);
        assert_eq!(eased_progress(0, 0), 1.0); // instantaneous
        assert_eq!(eased_progress(u64::MAX, 0), 1.0);

        let mut previous = 0.0;
        for ms in 1..=240 {
            let p = eased_progress(ms, 240);
            assert!(p >= previous, "eased progress decreased at {ms}ms");
            // Smoothstep symmetry: p(t) + p(duration - t) == 1.
            assert_close(
                p + eased_progress(240 - ms, 240),
                1.0,
                "smoothstep symmetry",
            );
            previous = p;
        }
    }

    /// Spring progress pins: starts at 0, converges to 1 monotonically for the
    /// default critically-damped pair, and never leaks non-finite values.
    #[test]
    fn spring_progress_converges_and_is_total() {
        // Critically damped: c = 2*sqrt(k), using k = 100 -> c = 20.
        let (k, c) = (100.0, 20.0);
        assert_eq!(spring_progress(0.0, k, c), 0.0);
        let mut previous = 0.0;
        for step in 1..=200 {
            let p = spring_progress(step as f32 * 0.01, k, c);
            assert!(p >= previous, "spring progress decreased at step {step}");
            assert!(
                (0.0..=1.0).contains(&p),
                "spring progress out of range: {p}"
            );
            previous = p;
        }
        assert!((previous - 1.0).abs() < 1e-3, "spring must converge to 1");

        // Pathological inputs stay finite and in range.
        assert_eq!(spring_progress(f32::NAN, f32::NAN, f32::NAN), 0.0);
        assert_eq!(spring_progress(-5.0, 100.0, 20.0), 0.0);
        assert!(spring_progress(f32::INFINITY, 100.0, 5.0).is_finite());
        // A spring with no restoring force stays put rather than exploding.
        assert_eq!(spring_progress(10.0, 0.0, 0.0), 0.0);
    }

    /// Phase-name pin: the diagnostic strings are stable.
    #[test]
    fn phase_names_are_stable() {
        assert_eq!(MorphPhase::Collapsed.as_str(), "collapsed");
        assert_eq!(MorphPhase::Expanding.as_str(), "expanding");
        assert_eq!(MorphPhase::Expanded.as_str(), "expanded");
        assert_eq!(MorphPhase::Collapsing.as_str(), "collapsing");
        assert!(!MorphPhase::Collapsed.is_moving());
        assert!(MorphPhase::Expanding.is_moving());
        assert!(MorphPhase::Collapsing.is_moving());
        assert!(!MorphPhase::Expanded.is_moving());
    }

    #[test]
    fn endpoints_sanitize_non_finite_components() {
        let poisoned = MorphRect::new(f32::NAN, 1.0, f32::INFINITY, 4.0, 8.0);
        let good = MorphRect::new(0.0, 0.0, 100.0, 40.0, 20.0);
        let start = poisoned.lerp(good, 0.0);
        let end = good.lerp(poisoned, 1.0);
        assert!(
            start.is_finite(),
            "start frame leaked non-finite: {start:?}"
        );
        assert!(end.is_finite(), "end frame leaked non-finite: {end:?}");
    }
}
