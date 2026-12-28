//! Multi-track timeline, magnetic snapping & keyframe curve evaluator (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EasingCurve {
    Step,
    Linear,
    EaseInOut,
    CubicBezier {
        x1_milli: u16,
        y1_milli: i16,
        x2_milli: u16,
        y2_milli: i16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    pub time_sec: f64,
    pub value: f64,
    pub curve: EasingCurve,
}

/// Evaluates a sorted or unsorted slice of keyframes at `time_sec`.
pub fn evaluate_keyframes(keyframes: &[Keyframe], time_sec: f64) -> Option<f64> {
    if keyframes.is_empty() || !time_sec.is_finite() {
        return None;
    }
    let mut sorted: Vec<Keyframe> = keyframes
        .iter()
        .copied()
        .filter(|k| k.time_sec.is_finite() && k.value.is_finite())
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));

    if time_sec <= sorted[0].time_sec {
        return Some(sorted[0].value);
    }
    if time_sec >= sorted[sorted.len() - 1].time_sec {
        return Some(sorted[sorted.len() - 1].value);
    }

    for pair in sorted.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if time_sec >= a.time_sec && time_sec < b.time_sec {
            if time_sec == a.time_sec {
                return Some(a.value);
            }
            let span = b.time_sec - a.time_sec;
            let t = if span.is_finite() {
                ((time_sec - a.time_sec) / span).clamp(0.0, 1.0)
            } else {
                let half_span = b.time_sec * 0.5 - a.time_sec * 0.5;
                ((time_sec * 0.5 - a.time_sec * 0.5) / half_span).clamp(0.0, 1.0)
            };
            let eased = match a.curve {
                EasingCurve::Step => 0.0,
                EasingCurve::Linear => t,
                EasingCurve::EaseInOut => t * t * (3.0 - 2.0 * t),
                EasingCurve::CubicBezier {
                    x1_milli,
                    y1_milli,
                    x2_milli,
                    y2_milli,
                } => eval_cubic_bezier_y(
                    t,
                    f64::from(x1_milli.min(1000)) / 1000.0,
                    f64::from(y1_milli) / 1000.0,
                    f64::from(x2_milli.min(1000)) / 1000.0,
                    f64::from(y2_milli) / 1000.0,
                ),
            };
            return Some(a.value * (1.0 - eased) + b.value * eased);
        }
    }
    Some(sorted[sorted.len() - 1].value)
}

fn eval_cubic_bezier_y(x_target: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = x_target;
    for _ in 0..16 {
        u = 0.5 * (lo + hi);
        let x = cubic_sample(u, x1, x2);
        if x < x_target {
            lo = u;
        } else {
            hi = u;
        }
    }
    cubic_sample(u, y1, y2)
}

fn cubic_sample(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimelineClip {
    pub id: u64,
    pub track_index: usize,
    pub start_sec: f64,
    pub duration_sec: f64,
    pub source_offset_sec: f64,
}

impl TimelineClip {
    pub fn end_sec(&self) -> f64 {
        self.start_sec + self.duration_sec.max(0.0)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.track_index == other.track_index
            && self.duration_sec > 0.0
            && other.duration_sec > 0.0
            && self.start_sec < other.end_sec()
            && self.end_sec() > other.start_sec
    }
}

/// Snaps `candidate_sec` to the nearest playhead, clip edge, or beat/grid tick within `threshold_sec`.
pub fn snap_time(
    candidate_sec: f64,
    playhead_sec: f64,
    clips: &[TimelineClip],
    grid_step_sec: f64,
    threshold_sec: f64,
) -> (f64, bool) {
    if !candidate_sec.is_finite() || !threshold_sec.is_finite() || threshold_sec <= 0.0 {
        return (candidate_sec, false);
    }
    let mut best = candidate_sec;
    let mut best_dist = threshold_sec;
    let mut snapped = false;

    let mut consider = |target: f64| {
        if target.is_finite() {
            let d = (candidate_sec - target).abs();
            if d <= best_dist {
                best_dist = d;
                best = target;
                snapped = true;
            }
        }
    };

    consider(0.0);
    consider(playhead_sec);
    for clip in clips {
        consider(clip.start_sec);
        consider(clip.end_sec());
    }
    if grid_step_sec.is_finite() && grid_step_sec > 0.0 {
        let tick = (candidate_sec / grid_step_sec).round() * grid_step_sec;
        consider(tick);
    }
    (best.max(0.0), snapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframe_interpolation_and_clip_snapping_compute_expected_positions() {
        let kfs = vec![
            Keyframe {
                time_sec: 0.0,
                value: 10.0,
                curve: EasingCurve::Linear,
            },
            Keyframe {
                time_sec: 2.0,
                value: 30.0,
                curve: EasingCurve::EaseInOut,
            },
            Keyframe {
                time_sec: 4.0,
                value: 30.0,
                curve: EasingCurve::Step,
            },
        ];
        assert!((evaluate_keyframes(&kfs, 1.0).unwrap() - 20.0).abs() < 1e-6);
        assert!((evaluate_keyframes(&kfs, 5.0).unwrap() - 30.0).abs() < 1e-6);

        let clips = vec![TimelineClip {
            id: 1,
            track_index: 0,
            start_sec: 2.0,
            duration_sec: 3.0,
            source_offset_sec: 0.0,
        }];
        let (snapped, hit) = snap_time(4.94, 10.0, &clips, 1.0, 0.1);
        assert!(hit);
        assert!((snapped - 5.0).abs() < 1e-6);
    }

    #[test]
    fn non_finite_keyframes_and_snap_threshold_are_ignored() {
        let kfs = vec![
            Keyframe {
                time_sec: 0.0,
                value: 10.0,
                curve: EasingCurve::Linear,
            },
            Keyframe {
                time_sec: f64::NAN,
                value: 999.0,
                curve: EasingCurve::Linear,
            },
            Keyframe {
                time_sec: 2.0,
                value: 30.0,
                curve: EasingCurve::Linear,
            },
        ];
        assert!((evaluate_keyframes(&kfs, 2.0).unwrap() - 30.0).abs() < 1e-6);
        assert_eq!(evaluate_keyframes(&kfs[1..2], 1.0), None);
        assert_eq!(snap_time(4.94, 10.0, &[], 1.0, f64::NAN), (4.94, false));
    }

    /// Regression for #1214: exact interior keyframe timestamps return that
    /// keyframe's declared value for all curve kinds including Step.
    #[test]
    fn exact_interior_step_and_unsorted_keyframes_return_declared_value() {
        let keys = [
            Keyframe {
                time_sec: 2.0,
                value: 20.0,
                curve: EasingCurve::Step,
            },
            Keyframe {
                time_sec: 0.0,
                value: 0.0,
                curve: EasingCurve::Step,
            },
            Keyframe {
                time_sec: 1.0,
                value: 10.0,
                curve: EasingCurve::Step,
            },
        ];
        assert_eq!(evaluate_keyframes(&keys, 0.0), Some(0.0));
        assert_eq!(evaluate_keyframes(&keys, 0.999), Some(0.0));
        assert_eq!(evaluate_keyframes(&keys, 1.0), Some(10.0));
        assert_eq!(evaluate_keyframes(&keys, 1.5), Some(10.0));
        assert_eq!(evaluate_keyframes(&keys, 2.0), Some(20.0));
    }
}

#[cfg(test)]
mod empty_clip_overlap_tests {
    use super::*;

    #[test]
    fn empty_clips_do_not_overlap_nonempty_clips() {
        let a = TimelineClip {
            id: 1,
            track_index: 0,
            start_sec: 0.0,
            duration_sec: 10.0,
            source_offset_sec: 0.0,
        };
        let b = TimelineClip {
            id: 2,
            track_index: 0,
            start_sec: 5.0,
            duration_sec: 0.0,
            source_offset_sec: 0.0,
        };
        assert!(!a.overlaps(&b));
        assert!(!b.overlaps(&a));
    }
}

#[cfg(test)]
mod short_and_extreme_keyframe_tests {
    use super::*;

    #[test]
    fn evaluates_short_intervals_and_extreme_finite_values() {
        let k = |t, v| Keyframe {
            time_sec: t,
            value: v,
            curve: EasingCurve::Linear,
        };
        let short = [k(0.0, 0.0), k(1e-10, 1.0)];
        assert_eq!(evaluate_keyframes(&short, 5e-11), Some(0.5));
        let extreme = [k(0.0, -f64::MAX), k(2.0, f64::MAX)];
        assert_eq!(evaluate_keyframes(&extreme, 1.0), Some(0.0));
    }
}
