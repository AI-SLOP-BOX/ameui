//! REQ-561: frame-sampling bridge for the pure animation/paint utilities.
//!
//! `animated_text::NumberRoll`, `micro_interaction::PressScale` and
//! `scroll_driven::ScrollProgress` are stateless functions of a scalar. What
//! they lack is shared *time*: each one is driven by a different raw input
//! (elapsed ms, press progress, scroll offset). This module supplies the
//! missing glue without adding any state to the renderer:
//!
//! - [`FrameClock`] is a caller-supplied millisecond timestamp. There is no
//!   `Instant::now()`, no timer thread and no wall clock here, so the same
//!   clock always produces the same samples on native, wasm and in tests.
//! - [`AnimationSpec`] binds one of the three utilities to a window on that
//!   clock (`start_ms` plus either the utility's own duration or an explicit
//!   `duration_ms` for the two time-less utilities).
//! - [`sample_animations`] walks the specs and returns [`SampledValues`] — the
//!   exact text and transform/property numbers a paint pass would consume on
//!   that frame (plus the intermediate progress/offset for diagnostics).
//!
//! Everything is pure: the caller owns the clock, the specs are `Copy` data,
//! and no widget, view tree or renderer is touched. Arithmetic is finite-safe
//! (saturating clock advance, clamped time fractions, convex-combination
//! interpolation) so hostile inputs cannot poison a painted value with
//! `NaN`/`inf`.
//!
//! Residual (intentional): this is the sampling bridge, not a paint path. The
//! renderer adapters that feed [`SampledValues`] into a Vello scene, the
//! `.ame` modifier declarations and the ScrollView offset plumbing remain
//! pending. The measurement pin `tests/measurement/req561_frame_animation.rs`
//! consumes these samples today.
#![forbid(unsafe_code)]

use crate::animated_text::{NumberRoll, RollFrame};
use crate::micro_interaction::{PressScale, PressState, press_transform_scale};
use crate::scroll_driven::{DrivenValue, ScrollProgress};

/// Caller-supplied animation clock, in milliseconds.
///
/// The timestamp is stored verbatim; advancing it uses saturating `i64`
/// addition so a hostile delta cannot wrap it back into the animation window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameClock {
    now_ms: i64,
}

impl FrameClock {
    /// A clock positioned at `now_ms`. No wall-clock read is performed.
    pub const fn new(now_ms: i64) -> Self {
        Self { now_ms }
    }

    /// Alias for [`Self::new`], for call sites that read as `at(120)`.
    pub const fn at(now_ms: i64) -> Self {
        Self::new(now_ms)
    }

    /// The zero frame.
    pub const fn zero() -> Self {
        Self::new(0)
    }

    /// Current timestamp in milliseconds.
    pub const fn now_ms(&self) -> i64 {
        self.now_ms
    }

    /// Move the clock forward (or backward, for a negative delta) and return
    /// the new timestamp. Saturates at the `i64` bounds instead of wrapping.
    pub fn advance(&mut self, delta_ms: i64) -> i64 {
        self.now_ms = self.now_ms.saturating_add(delta_ms);
        self.now_ms
    }

    /// Owned variant of [`Self::advance`], convenient for building frame lists.
    pub fn advanced(mut self, delta_ms: i64) -> Self {
        self.advance(delta_ms);
        self
    }
}

/// One animation bound to a window on the [`FrameClock`].
///
/// `start_ms` is the timestamp at which the animation begins. Samples before
/// it hold the rest value; samples at/after the end hold the target value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationSpec {
    /// A numeric roll. Its own `duration_ms` defines the window; painted text
    /// comes directly from `NumberRoll::frame_at` (including digit wheels).
    NumberRoll { roll: NumberRoll, start_ms: i64 },

    /// A press-scale transform. Time drives press progress, then `PressScale`
    /// eases it into the transform scale a paint pass would apply.
    PressScale {
        scale: PressScale,
        start_ms: i64,
        duration_ms: u64,
    },

    /// A scroll-driven property. Time sweeps the scroll offset across the
    /// `ScrollProgress` range, then `DrivenValue` maps it to the painted value.
    ScrollProgress {
        progress: ScrollProgress,
        value: DrivenValue,
        start_ms: i64,
        duration_ms: u64,
    },
}

/// A single utility's contribution to one frame.
#[derive(Clone, Debug, PartialEq)]
pub enum SampledValue {
    /// Painted roll text plus its per-column slide recipe.
    Roll(RollFrame),
    /// Painted press transform scale and the (eased) progress behind it.
    Press { scale: f32, progress: f32 },
    /// Painted scroll-driven value, the raw offset and normalized progress.
    Scroll {
        offset: f32,
        progress: f32,
        value: f32,
    },
}

impl SampledValue {
    /// Fixed-width painted text, for the roll variant only.
    pub fn painted_text(&self) -> Option<&str> {
        match self {
            SampledValue::Roll(frame) => Some(&frame.value_text),
            _ => None,
        }
    }

    /// Painted number for this sample, regardless of utility.
    pub fn painted_number(&self) -> f64 {
        match self {
            SampledValue::Roll(frame) => frame.value,
            SampledValue::Press { scale, .. } => f64::from(*scale),
            SampledValue::Scroll { value, .. } => f64::from(*value),
        }
    }
}

/// All utility samples for one frame, in spec order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampledValues {
    /// Clock timestamp these values were sampled at.
    pub now_ms: i64,
    /// One entry per input spec, preserving the caller's order.
    pub samples: Vec<SampledValue>,
}

impl SampledValues {
    /// Number of sampled specs.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// First roll frame, if any spec was a number roll.
    pub fn roll_frame(&self) -> Option<&RollFrame> {
        self.samples.iter().find_map(|sample| match sample {
            SampledValue::Roll(frame) => Some(frame),
            _ => None,
        })
    }

    /// Painted text of the first roll, if any.
    pub fn roll_text(&self) -> Option<&str> {
        self.roll_frame().map(|frame| frame.value_text.as_str())
    }

    /// Continuous value of the first roll, if any.
    pub fn roll_value(&self) -> Option<f64> {
        self.roll_frame().map(|frame| frame.value)
    }

    /// Transform scale of the first press spec, if any.
    pub fn press_scale(&self) -> Option<f32> {
        self.samples.iter().find_map(|sample| match sample {
            SampledValue::Press { scale, .. } => Some(*scale),
            _ => None,
        })
    }

    /// Painted value of the first scroll-driven spec, if any.
    pub fn scroll_value(&self) -> Option<f32> {
        self.samples.iter().find_map(|sample| match sample {
            SampledValue::Scroll { value, .. } => Some(*value),
            _ => None,
        })
    }
}

/// Sample every spec at `clock`, returning the values a paint pass would use.
///
/// The result depends only on `clock` and `specs`: sampling the same pair twice
/// yields identical values, and changing only the clock changes every active
/// animation. That is the discriminating property the measurement pin checks.
pub fn sample_animations(clock: FrameClock, specs: &[AnimationSpec]) -> SampledValues {
    let mut samples = Vec::with_capacity(specs.len());
    for spec in specs {
        let sample = match *spec {
            AnimationSpec::NumberRoll { roll, start_ms } => {
                // `NumberRoll` already owns its duration and clamps progress;
                // hand it the elapsed time relative to this spec's start.
                SampledValue::Roll(roll.frame_at(elapsed_ms(clock, start_ms)))
            }
            AnimationSpec::PressScale {
                scale,
                start_ms,
                duration_ms,
            } => {
                let progress = time_fraction(elapsed_ms(clock, start_ms), duration_ms);
                SampledValue::Press {
                    scale: press_transform_scale(PressState::pressing(progress), &scale),
                    progress,
                }
            }
            AnimationSpec::ScrollProgress {
                progress,
                value,
                start_ms,
                duration_ms,
            } => {
                let t = time_fraction(elapsed_ms(clock, start_ms), duration_ms);
                let offset = lerp_offset(progress.start, progress.end, t);
                SampledValue::Scroll {
                    offset,
                    progress: progress.at(offset),
                    value: progress.drive(&value, offset),
                }
            }
        };
        samples.push(sample);
    }
    SampledValues {
        now_ms: clock.now_ms(),
        samples,
    }
}

/// Elapsed milliseconds since a spec's start, saturating to avoid overflow.
fn elapsed_ms(clock: FrameClock, start_ms: i64) -> i64 {
    clock.now_ms().saturating_sub(start_ms)
}

/// Normalized `0.0..=1.0` progress within a time window.
///
/// A zero duration resolves immediately, matching `NumberRoll::instant`.
/// Negative elapsed time (before the window) clamps to the rest state.
fn time_fraction(elapsed_ms: i64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 1.0;
    }
    let t = elapsed_ms as f64 / duration_ms as f64;
    t.clamp(0.0, 1.0) as f32
}

/// Convex combination of the scroll endpoints at normalized time `t`.
/// Finite-safe and monotonic for both increasing and reversed ranges.
fn lerp_offset(start: f32, end: f32, t: f32) -> f32 {
    if !start.is_finite() || !end.is_finite() {
        return 0.0;
    }
    let from = f64::from(start);
    let to = f64::from(end);
    (from + f64::from(t) * (to - from)) as f32
}

/// Evaluates a keyframe curve from `crate::timeline_tracks` at `clock` relative to `start_ms`.
pub fn evaluate_keyframes_at(
    clock: FrameClock,
    start_ms: i64,
    keyframes: &[crate::timeline_tracks::Keyframe],
) -> Option<f64> {
    let elapsed_sec = (clock.now_ms().saturating_sub(start_ms) as f64) / 1000.0;
    crate::timeline_tracks::evaluate_keyframes(keyframes, elapsed_sec)
}

/// Snaps a candidate millisecond timestamp against a playhead, timeline clips, and a beat/grid step.
pub fn snap_clock_ms(
    candidate_ms: i64,
    playhead_ms: i64,
    clips: &[crate::timeline_tracks::TimelineClip],
    grid_step_sec: f64,
    threshold_sec: f64,
) -> (i64, bool) {
    let (snapped_sec, hit) = crate::timeline_tracks::snap_time(
        (candidate_ms as f64) / 1000.0,
        (playhead_ms as f64) / 1000.0,
        clips,
        grid_step_sec,
        threshold_sec,
    );
    ((snapped_sec * 1000.0).round() as i64, hit)
}

#[cfg(test)]
mod timeline_bridge_tests {
    use super::*;
    use crate::timeline_tracks::{EasingCurve, Keyframe, TimelineClip};

    #[test]
    fn frame_clock_evaluates_and_snaps_timeline_tracks() {
        let kfs = [
            Keyframe {
                time_sec: 0.0,
                value: 0.0,
                curve: EasingCurve::Linear,
            },
            Keyframe {
                time_sec: 2.0,
                value: 100.0,
                curve: EasingCurve::Linear,
            },
        ];
        let val = evaluate_keyframes_at(FrameClock::at(1500), 500, &kfs).unwrap();
        assert!((val - 50.0).abs() < 1e-6);

        let clips = [TimelineClip {
            id: 1,
            track_index: 0,
            start_sec: 2.0,
            duration_sec: 1.0,
            source_offset_sec: 0.0,
        }];
        let (snapped_ms, hit) = snap_clock_ms(2960, 0, &clips, 0.5, 0.05);
        assert!(hit);
        assert_eq!(snapped_ms, 3000);
    }
}
