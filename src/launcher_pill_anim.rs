//! Host-side spring-glide bridge for the launcher's selection-highlight pill.
//!
//! Arrow-key navigation changes the *selected row index*. A naive launcher
//! repaints the highlight at `index * row_height` and the pill jumps. This
//! module turns that index into a target in **pixel space** and lets the
//! critically damped spring in [`crate::interaction_feedback::SelectionPill`]
//! carry the painted Y offset toward it over ~0.08 s, so the highlight glides.
//!
//! Design points:
//!
//! * [`PillAnimator`] owns a `SelectionPill` plus the row height. The spring
//!   state lives in pixels, not rows, so it is independent of how many rows
//!   exist and scales linearly with `row_height`.
//! * [`PillAnimator::current_y`] is the **target-relative** offset
//!   (`position - target`): `0` once settled, negative while the pill is still
//!   above its target row. A paint pass adds it to the already-final layout Y
//!   to draw the pill where it is *coming from*, then eases it to `0` — the
//!   same "presentation-only delta" model as
//!   [`crate::widgets::render::anim_paint::PaintOverride`]. It never touches
//!   layout, hit bounds or the selected index itself.
//! * The caller owns the clock. [`PillClock::tick`] turns successive
//!   millisecond timestamps into `dt_ms`; `paint_offset_with_clock` is the
//!   one-call host helper that retargets, advances and returns the offset.
//!   There is no `Instant::now()`, timer thread or GPU access here.
//!
//! Everything is finite-safe: hostile row heights, indices and deltas resolve
//! to a neutral, finite offset, and indices are clamped before the pixel
//! multiplication so an overflow cannot poison the spring target.
//!
//! Residual (intentional): this is a host-side bridge only. Wiring the painted
//! Y offset into the launcher example's Vello draw pass is owned by the example
//! (the parent of this module), and the live event-loop clock must be supplied
//! by the host. No `.ame` modifier, `View` variant or renderer adapter is added
//! here.

#![forbid(unsafe_code)]

use crate::interaction_feedback::PillClock;

/// Upper bound on a requested row index before it is used in the pixel
/// multiplication. Keeps `(index as f64) * row_height` comfortably inside the
/// finite `f32` range the spring uses, even for `usize::MAX` inputs.
const MAX_INDEX: usize = 1_000_000;

/// Alpha floor of a travelling pill. It rises linearly to `1.0` as the pill
/// closes on its target, mirroring the rest-alpha convention used by the other
/// paint bridges.
pub const REST_ALPHA: f64 = 0.5;

/// A spring-driven selection pill in pixel space, addressed by row index.
///
/// The spring itself is the pure [`crate::interaction_feedback::SelectionPill`];
/// this type only maps row indices to pixel targets and maps the resulting
/// position back to a paint-relative Y offset. No clock is stored — the caller
/// supplies each `dt_ms` (or uses [`paint_offset_with_clock`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillAnimator {
    pill: crate::interaction_feedback::SelectionPill,
    row_height: f64,
}

impl PillAnimator {
    /// A pill parked at row 0. A non-finite or negative `row_height` collapses
    /// to `0.0`, which keeps every target at the origin instead of poisoning
    /// the spring with `NaN`/`inf`.
    pub fn new(row_height: f64) -> Self {
        let row_height = if row_height.is_finite() {
            row_height.max(0.0)
        } else {
            0.0
        };
        Self {
            pill: crate::interaction_feedback::SelectionPill::new(0.0),
            row_height,
        }
    }

    /// Effective height of one row, in logical pixels (always finite, `>= 0`).
    pub fn row_height(&self) -> f64 {
        self.row_height
    }

    /// Request the given row as the new selection target.
    ///
    /// The index is clamped to [`MAX_INDEX`] and turned into a pixel target
    /// `index * row_height`. Position and velocity are untouched, so retargeting
    /// mid-glide preserves momentum. Non-finite conversions leave the previous
    /// target in place.
    pub fn set_target_index(&mut self, index: usize) {
        let index = index.min(MAX_INDEX);
        let target_px = (index as f64) * self.row_height;
        if target_px.is_finite() {
            let target = target_px as f32;
            if target.is_finite() {
                self.pill.set_target(target);
            }
        }
    }

    /// Advance the spring by `dt_ms` milliseconds from the caller's clock.
    ///
    /// Non-finite or negative deltas are treated as zero; very large finite
    /// deltas are capped to the spring's `f32` range so the analytic step cannot
    /// overflow. The result is always a finite position.
    pub fn advance_ms(&mut self, dt_ms: f64) {
        let dt = if dt_ms.is_finite() {
            dt_ms.max(0.0).min(f32::MAX as f64)
        } else {
            0.0
        };
        self.pill.advance_by(dt as f32);
    }

    /// Target-relative pixel offset a paint pass should apply on top of the
    /// final layout Y: `position - target`. It is `0` when settled and finite
    /// for every input.
    pub fn current_y(&self) -> f64 {
        let y = (self.pill.position() as f64) - (self.pill.target() as f64);
        if y.is_finite() { y } else { 0.0 }
    }

    /// The row nearest the pill's current (animated) position.
    ///
    /// Derived from the live position, not the requested target, so it reports
    /// the row the highlight is visually closest to during a glide. Non-finite
    /// or zero row heights report row 0.
    pub fn index(&self) -> usize {
        if !(self.row_height > 0.0) {
            return 0;
        }
        let rows = (self.pill.position() as f64) / self.row_height;
        if !rows.is_finite() || rows <= 0.0 {
            return 0;
        }
        let nearest = rows.round();
        if nearest <= 0.0 {
            return 0;
        }
        (nearest as f64) as usize
    }

    /// Whether the pill has settled on its target (and is pinned exactly there).
    pub fn settled(&self) -> bool {
        self.pill.is_settled()
    }
}

/// One frame's presentation values for the selection pill, ready for a
/// renderer host to consume.
///
/// `y` is the same target-relative offset as [`PillAnimator::current_y`] and
/// `alpha` eases from [`REST_ALPHA`] (while travelling) to `1.0` (once settled).
/// Both are finite and need no further sanitization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePill {
    /// Relative Y shift in logical pixels, applied after layout.
    pub y: f64,
    /// Multiplicative opacity in `0.0..=1.0`.
    pub alpha: f64,
}

impl FramePill {
    /// No-op descriptor: no shift, fully opaque.
    pub const fn identity() -> Self {
        Self { y: 0.0, alpha: 1.0 }
    }

    /// Snapshot `anim` into a paint-ready descriptor.
    ///
    /// The remaining distance to the target is normalised by one row height:
    /// a pill a full row (or more) away sits at [`REST_ALPHA`], and the alpha
    /// rises linearly to `1.0` as it lands. A settled pill is exactly
    /// [`FramePill::identity`].
    pub fn from_animator(anim: &PillAnimator) -> Self {
        let y = anim.current_y();
        let remaining = y.abs();
        let span = if anim.row_height > 0.0 {
            anim.row_height
        } else {
            1.0
        };
        let closeness = (1.0 - remaining / span).clamp(0.0, 1.0);
        let alpha = REST_ALPHA + (1.0 - REST_ALPHA) * closeness;
        let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
        Self { y, alpha }
    }
}

/// Retarget `anim` to `target_index`, advance it to the clock timestamp
/// `now_ms`, and return the paint-relative Y offset for this frame.
///
/// This is the single host-callable helper: the caller owns `clock` (seeded
/// once with `PillClock::new(start_ms)`) and feeds it event-loop timestamps.
/// Repeating a timestamp yields a zero delta, so calling this twice with the
/// same `now_ms` and target is idempotent and never double-advances the spring.
pub fn paint_offset_with_clock(
    anim: &mut PillAnimator,
    clock: &mut PillClock,
    now_ms: f64,
    target_index: usize,
) -> f64 {
    anim.set_target_index(target_index);
    let dt_ms = clock.tick(now_ms);
    anim.advance_ms(dt_ms);
    anim.current_y()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-4;
    const FRAME_MS: f64 = 1000.0 / 60.0;
    const ROW: f64 = 44.0;

    fn animator() -> PillAnimator {
        PillAnimator::new(ROW)
    }

    /// Advance `a` with fixed simulated frames until it settles, returning the
    /// number of frames consumed (or a generous cap if it never settles).
    fn advance_until_settled(a: &mut PillAnimator) -> u32 {
        for frame in 1..=30 {
            a.advance_ms(FRAME_MS);
            if a.settled() {
                return frame;
            }
        }
        30
    }

    /// FIXTURE (fixture-first): an index-2 jump at 44 px is an 88 px move — far
    /// enough that a snap-to-target stub (which would report `current_y == 0`
    /// after one frame) and a frozen non-animating stub (which would keep
    /// `-88`) are both clearly distinguishable from a glide. The spring's rest
    /// threshold is ~0.5 px, so the two outcomes differ by ~176x.
    #[test]
    fn pin_fixture_snap_and_glide_are_distinguishable() {
        let mut a = animator();
        a.set_target_index(2);
        let distance = (2.0 * ROW).abs();
        assert!(
            distance > 16.0,
            "fixture jump ({distance}px) must dwarf one frame of motion"
        );
        assert!(
            distance > 10.0 * 0.5,
            "fixture must dwarf the ~0.5px rest threshold"
        );
        assert_eq!(a.current_y(), -distance, "full offset is the starting state");
        assert_ne!(a.current_y(), 0.0, "a snap stub would already be at 0");
    }

    /// PIN: the pill glides toward its target — it neither snaps in one frame
    /// nor stays frozen — and each frame moves monotonically toward `0`.
    #[test]
    fn pin_glides_toward_target_not_snap() {
        let mut a = animator();
        a.set_target_index(2);
        let before = a.current_y();
        assert!((before + 88.0).abs() < EPS, "fixture: start at -88 px");

        a.advance_ms(FRAME_MS);
        let after = a.current_y();
        assert!(after.abs() > EPS, "must NOT snap to the target in one frame");
        assert!((after - before).abs() > EPS, "must have actually moved");
        assert!(after > before && after < 0.0, "glide monotonically toward 0");

        let mut previous = after;
        while !a.settled() {
            a.advance_ms(FRAME_MS);
            assert!(a.current_y() >= previous - 1e-9, "no backward motion");
            assert!(a.current_y() <= 0.0 + 1e-9, "no overshoot past target");
            previous = a.current_y();
        }
    }

    /// PIN: the glide settles exactly on the target within ~0.08 s of simulated
    /// time (matching the underlying SelectionPill's settle pin).
    #[test]
    fn pin_settles_exactly_within_about_80ms() {
        let mut a = animator();
        a.set_target_index(2);
        let frames = advance_until_settled(&mut a);
        let settle_s = frames as f64 * FRAME_MS / 1000.0;
        assert!(
            (0.05..=0.12).contains(&settle_s),
            "settle time should be ~0.08 s, got {settle_s:.3}s"
        );
        assert!(a.settled());
        assert_eq!(a.current_y(), 0.0, "exact rest: no residual offset");
        assert_eq!(a.index(), 2, "nearest row is the target row once settled");
    }

    /// PIN: retargeting mid-flight keeps position and velocity exactly, so a
    /// second arrow key continues the glide instead of restarting it.
    #[test]
    fn pin_retarget_mid_flight_preserves_motion() {
        let mut a = animator();
        a.set_target_index(4);
        for _ in 0..3 {
            a.advance_ms(FRAME_MS);
        }
        assert!(!a.settled(), "still travelling before retarget");
        let velocity = a.pill.velocity();
        let position = a.pill.position();
        assert!(velocity > 0.0, "expected momentum toward the first target");

        a.set_target_index(0);
        assert_eq!(a.pill.velocity(), velocity, "retarget keeps momentum");
        assert_eq!(a.pill.position(), position, "retarget keeps position");

        advance_until_settled(&mut a);
        assert!(a.settled(), "settles at the new target");
        assert_eq!(a.current_y(), 0.0);
        assert_eq!(a.index(), 0);
    }

    /// PIN: the spring moves in pixel space and scales with row height — index
    /// 2 at 44 px targets 88 px, while the same index at 22 px targets 44 px.
    #[test]
    fn pin_row_height_scaling() {
        let mut a = PillAnimator::new(44.0);
        a.set_target_index(2);
        assert_eq!(a.pill.target(), 88.0, "index 2 @ 44px -> 88px target");
        assert_eq!(a.current_y(), -88.0);
        advance_until_settled(&mut a);
        assert_eq!(a.pill.position(), 88.0);
        assert_eq!(a.index(), 2);

        let mut b = PillAnimator::new(22.0);
        b.set_target_index(2);
        assert_eq!(b.pill.target(), 44.0, "index 2 @ 22px -> 44px target");
    }

    /// PIN: hostile row heights, indices, deltas and timestamps still produce
    /// a finite offset and bounded index. No wall clock or GPU involved.
    #[test]
    fn pin_hostile_inputs_stay_finite() {
        let mut a = PillAnimator::new(f64::NAN);
        assert!(a.current_y().is_finite());
        assert_eq!(a.index(), 0);
        a.set_target_index(usize::MAX);
        assert!(a.current_y().is_finite());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, -1.0] {
            a.advance_ms(bad);
            assert!(a.current_y().is_finite(), "offset must stay finite");
            assert!(a.index() <= MAX_INDEX, "index must stay bounded");
        }

        let mut b = PillAnimator::new(44.0);
        b.set_target_index(usize::MAX);
        assert!(b.current_y().is_finite(), "clamped huge index is finite");
        assert_eq!(b.pill.target(), (MAX_INDEX as f64 * 44.0) as f32);

        let mut clock = PillClock::new(0.0);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let y = paint_offset_with_clock(&mut b, &mut clock, bad, usize::MAX);
            assert!(y.is_finite(), "clock helper must stay finite");
        }
    }

    /// PIN: the clock helper is idempotent for repeated (and backward)
    /// timestamps, and advances only on a strictly forward timestamp.
    #[test]
    fn pin_clock_helper_idempotent_for_repeated_timestamps() {
        let mut a = animator();
        let mut clock = PillClock::new(0.0);

        let y0 = paint_offset_with_clock(&mut a, &mut clock, 16.0, 2);
        let y1 = paint_offset_with_clock(&mut a, &mut clock, 16.0, 2);
        assert_eq!(y0, y1, "repeated timestamp must not advance the spring");

        let y2 = paint_offset_with_clock(&mut a, &mut clock, 32.0, 2);
        assert!(y2 > y1 && y2 < 0.0, "a forward timestamp advances the glide");

        let y3 = paint_offset_with_clock(&mut a, &mut clock, 10.0, 2);
        assert_eq!(y3, y2, "a backward timestamp is a no-op");
    }

    /// PIN: the paint descriptor mirrors the animator, fades in while travelling
    /// and becomes an identity once the pill lands.
    #[test]
    fn pin_frame_pill_descriptor_tracks_the_animator() {
        let mut a = animator();
        a.set_target_index(2);
        let frame = FramePill::from_animator(&a);
        assert_eq!(frame.y, a.current_y());
        assert!((0.0..=1.0).contains(&frame.alpha));
        assert_eq!(frame.alpha, REST_ALPHA, "a full-row-away pill is at REST_ALPHA");

        advance_until_settled(&mut a);
        let settled_frame = FramePill::from_animator(&a);
        assert_eq!(settled_frame.y, 0.0);
        assert_eq!(settled_frame.alpha, 1.0);
        assert_eq!(settled_frame, FramePill::identity());
    }
}
