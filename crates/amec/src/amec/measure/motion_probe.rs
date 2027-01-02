//! Headless configurable-fps motion trajectory probe (`--probe-motion`).

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const DEFAULT_FPS: u32 = 60;
const DEFAULT_MOTION_FRAMES: usize = 60;

/// Options controlling [`probe_motion_with_options`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct MotionProbeOptions {
    pub(crate) frames_override: Option<usize>,
    pub(crate) fps: u32,
    pub(crate) max_step_jump_px: f32,
    pub(crate) settle_tolerance_px: f32,
    /// When `true`, an inert control with no observed animation/change fails.
    pub(crate) expect_motion: bool,
}

impl Default for MotionProbeOptions {
    fn default() -> Self {
        Self {
            frames_override: None,
            fps: DEFAULT_FPS,
            max_step_jump_px: 400.0,
            settle_tolerance_px: 0.5,
            expect_motion: false,
        }
    }
}

/// Exact elapsed duration at `frame_idx` for a rational frame rate `fps`.
pub(crate) fn frame_elapsed(frame_idx: usize, fps: u32) -> Duration {
    let fps = fps.clamp(1, 240) as u64;
    let total_nanos = (frame_idx as u128).saturating_mul(1_000_000_000) / (fps as u128);
    Duration::from_nanos(total_nanos.min(u64::MAX as u128) as u64)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ProbeOutcomeInput {
    pub(crate) fps: u32,
    pub(crate) expect_motion: bool,
    pub(crate) any_animation_seen: bool,
    pub(crate) any_visual_or_geom_change: bool,
    pub(crate) first_frame_changed: bool,
    pub(crate) last_active: bool,
    pub(crate) last_changed_pixels: u64,
    pub(crate) last_step_displacement: f32,
    pub(crate) max_step_displacement: f32,
    pub(crate) max_step_jump_px: f32,
    pub(crate) settle_tolerance_px: f32,
    pub(crate) screen_drop_in_detected: bool,
    pub(crate) error_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ProbeOutcome {
    pub(crate) capture_ok: bool,
    pub(crate) motion_observed: bool,
    pub(crate) first_frame_ok: bool,
    pub(crate) no_teleport_ok: bool,
    pub(crate) no_drop_in_ok: bool,
    pub(crate) settled: bool,
    pub(crate) status: &'static str,
    pub(crate) passed: bool,
}

pub(crate) fn evaluate_probe_outcome(input: ProbeOutcomeInput) -> ProbeOutcome {
    let capture_ok = input.error_count == 0;
    let motion_observed = input.any_visual_or_geom_change;
    let first_frame_ok = if input.expect_motion {
        motion_observed && input.first_frame_changed
    } else {
        !input.any_animation_seen || input.first_frame_changed
    };
    let no_teleport_ok = input.max_step_displacement <= input.max_step_jump_px;
    let no_drop_in_ok = !input.screen_drop_in_detected;
    let settled = !input.last_active
        && input.last_changed_pixels == 0
        && input.last_step_displacement <= input.settle_tolerance_px;

    let status = if !capture_ok {
        "capture_error"
    } else if input.any_animation_seen && !input.any_visual_or_geom_change {
        "animation_without_visual_change"
    } else if input.expect_motion && !motion_observed {
        "missing_motion"
    } else if !settled {
        "still_active"
    } else if !first_frame_ok || !no_teleport_ok || !no_drop_in_ok {
        "failed_check"
    } else if motion_observed {
        "settled"
    } else {
        "idle"
    };

    let passed = capture_ok && first_frame_ok && no_teleport_ok && no_drop_in_ok && settled;
    ProbeOutcome {
        capture_ok,
        motion_observed,
        first_frame_ok,
        no_teleport_ok,
        no_drop_in_ok,
        settled,
        status,
        passed,
    }
}

pub(super) fn snapshot_changed_pixels(a: &image::RgbaImage, b: &image::RgbaImage) -> u64 {
    if a.dimensions() != b.dimensions() {
        return u64::from(a.width()).saturating_mul(u64::from(a.height()));
    }
    a.as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_raw().as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| pa != pb)
        .count() as u64
}

fn node_center_map(
    report: &HeadlessMeasurementReport,
) -> HashMap<ame_ui::view::NodePath, [f32; 4]> {
    let mut map = HashMap::new();
    for node in &report.nodes {
        let Some(rect) = node
            .visual_bounds
            .or_else(|| node.geometry.map(|g| g.bounds))
        else {
            continue;
        };
        map.entry(node.identity.clone()).or_insert(rect);
    }
    map
}

fn save_motion_frame(
    out_dir: Option<&Path>,
    frame_idx: usize,
    snapshot: Option<&image::RgbaImage>,
) -> Option<String> {
    let dir = out_dir?;
    let image = snapshot?;
    if std::fs::create_dir_all(dir).is_err() {
        return None;
    }
    let filename = format!("motion_frame_{frame_idx:03}.png");
    let path = dir.join(&filename);
    ame_ui::testing::save_snapshot_png(image, &path).ok()?;
    Some(path.display().to_string())
}

pub(crate) fn probe_motion<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    frames_override: Option<usize>,
    max_step_jump_px: f32,
    settle_tolerance_px: f32,
    out_dir: Option<&Path>,
) -> serde_json::Value {
    probe_motion_with_options(
        harness,
        MotionProbeOptions {
            frames_override,
            max_step_jump_px,
            settle_tolerance_px,
            ..MotionProbeOptions::default()
        },
        out_dir,
    )
}

pub(crate) fn probe_motion_with_options<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    options: MotionProbeOptions,
    out_dir: Option<&Path>,
) -> serde_json::Value {
    let frames = options
        .frames_override
        .unwrap_or(DEFAULT_MOTION_FRAMES)
        .clamp(2, 120);
    let fps = options.fps.clamp(1, 240);
    let max_step_jump_px = if options.max_step_jump_px.is_finite() && options.max_step_jump_px > 0.0
    {
        options.max_step_jump_px
    } else {
        400.0
    };
    let settle_tolerance_px =
        if options.settle_tolerance_px.is_finite() && options.settle_tolerance_px >= 0.0 {
            options.settle_tolerance_px
        } else {
            0.5
        };

    let mut errors = Vec::new();
    let initial_snapshot = match harness.capture_snapshot() {
        Ok(img) => Some(img),
        Err(err) => {
            errors.push(format!("frame 0 capture_snapshot failed: {err:?}"));
            None
        }
    };
    let mut saved_frames = Vec::new();
    let frame0_path = save_motion_frame(out_dir, 0, initial_snapshot.as_ref());
    if let Some(ref p) = frame0_path {
        saved_frames.push(p.clone());
    }
    let mut prev_snapshot = initial_snapshot.clone();
    let initial_report = match harness.measurement_report() {
        Ok(report) => Some(report),
        Err(err) => {
            errors.push(format!("frame 0 measurement_report failed: {err:?}"));
            None
        }
    };
    let mut prev_centers = initial_report
        .as_ref()
        .map(node_center_map)
        .unwrap_or_default();

    let mut timeline = Vec::with_capacity(frames + 1);
    let mut max_step_displacement = 0.0f32;
    let mut last_step_displacement = 0.0f32;
    let mut last_changed_pixels = 0u64;
    let mut last_active = false;
    let mut any_animation_seen = false;
    let mut any_visual_or_geom_change = false;
    let mut first_frame_changed = false;
    let mut first_frame_pixels = 0u64;
    let mut max_velocity_px_per_sec = 0.0f32;
    let mut max_accel_px_per_sec2 = 0.0f32;
    let mut prev_velocity_px_per_sec = 0.0f32;
    let mut max_coherent_drop_nodes = 0usize;
    let mut max_coherent_drop_ratio = 0.0f32;
    let mut screen_drop_in_detected = false;
    let mut prev_elapsed = Duration::ZERO;

    timeline.push(serde_json::json!({
        "frame": 0,
        "elapsed_ms": 0.0,
        "changed_pixels_from_prev": 0,
        "changed_pixels_from_start": 0,
        "max_node_delta_px": 0.0,
        "velocity_px_per_sec": 0.0,
        "active_animations": false,
        "image": frame0_path,
    }));

    for frame_idx in 1..=frames {
        let elapsed = frame_elapsed(frame_idx, fps);
        let step = elapsed.saturating_sub(prev_elapsed);
        let step_secs = step.as_secs_f32().max(f32::EPSILON);
        prev_elapsed = elapsed;

        let active_now = match harness.advance_time_by(step) {
            Ok(active) => active,
            Err(err) => {
                errors.push(format!("frame {frame_idx} advance_time_by failed: {err:?}"));
                false
            }
        };
        any_animation_seen |= active_now;
        last_active = active_now;

        let snap = match harness.capture_snapshot() {
            Ok(img) => Some(img),
            Err(err) => {
                errors.push(format!(
                    "frame {frame_idx} capture_snapshot failed: {err:?}"
                ));
                None
            }
        };
        let frame_path = save_motion_frame(out_dir, frame_idx, snap.as_ref());
        if let Some(ref p) = frame_path {
            saved_frames.push(p.clone());
        }
        let (changed_prev, changed_start) = match (&snap, &prev_snapshot, &initial_snapshot) {
            (Some(cur), Some(prev), Some(start)) => (
                snapshot_changed_pixels(prev, cur),
                snapshot_changed_pixels(start, cur),
            ),
            _ => (0, 0),
        };
        prev_snapshot = snap;

        let cur_report = match harness.measurement_report() {
            Ok(report) => Some(report),
            Err(err) => {
                errors.push(format!(
                    "frame {frame_idx} measurement_report failed: {err:?}"
                ));
                None
            }
        };
        let cur_centers = cur_report.as_ref().map(node_center_map).unwrap_or_default();
        let mut frame_max_delta = 0.0f32;
        let mut compared_nodes = 0usize;
        let mut dropped_down_nodes = 0usize;
        for (identity, rect) in &cur_centers {
            if let Some(prev_rect) = prev_centers.get(identity) {
                let cx0 = prev_rect[0] + prev_rect[2] * 0.5;
                let cy0 = prev_rect[1] + prev_rect[3] * 0.5;
                let cx1 = rect[0] + rect[2] * 0.5;
                let cy1 = rect[1] + rect[3] * 0.5;
                let dy = cy1 - cy0;
                let d = (cx1 - cx0).hypot(dy);
                if d.is_finite() {
                    compared_nodes += 1;
                    if dy > 16.0 {
                        dropped_down_nodes += 1;
                    }
                    frame_max_delta = frame_max_delta.max(d);
                }
            }
        }
        let drop_ratio = if compared_nodes > 0 {
            dropped_down_nodes as f32 / compared_nodes as f32
        } else {
            0.0
        };
        if dropped_down_nodes > max_coherent_drop_nodes {
            max_coherent_drop_nodes = dropped_down_nodes;
        }
        if drop_ratio > max_coherent_drop_ratio {
            max_coherent_drop_ratio = drop_ratio;
        }
        if compared_nodes >= 4 && drop_ratio >= 0.6 {
            screen_drop_in_detected = true;
        }
        prev_centers = cur_centers;

        let velocity = frame_max_delta / step_secs;
        let accel = (velocity - prev_velocity_px_per_sec).abs() / step_secs;
        prev_velocity_px_per_sec = velocity;
        max_velocity_px_per_sec = max_velocity_px_per_sec.max(velocity);
        max_accel_px_per_sec2 = max_accel_px_per_sec2.max(accel);

        if changed_prev > 0 || changed_start > 0 || frame_max_delta > 0.0 {
            any_visual_or_geom_change = true;
        }
        if frame_idx == 1 {
            first_frame_pixels = changed_prev;
            first_frame_changed = changed_prev > 0 || frame_max_delta > 0.0;
        }
        max_step_displacement = max_step_displacement.max(frame_max_delta);
        last_step_displacement = frame_max_delta;
        last_changed_pixels = changed_prev;

        timeline.push(serde_json::json!({
            "frame": frame_idx,
            "elapsed_ms": ((elapsed.as_secs_f64() * 1000.0) * 100.0).round() / 100.0,
            "changed_pixels_from_prev": changed_prev,
            "changed_pixels_from_start": changed_start,
            "max_node_delta_px": frame_max_delta,
            "velocity_px_per_sec": velocity,
            "active_animations": active_now,
            "image": frame_path,
        }));
    }

    let outcome = evaluate_probe_outcome(ProbeOutcomeInput {
        fps,
        expect_motion: options.expect_motion,
        any_animation_seen,
        any_visual_or_geom_change,
        first_frame_changed,
        last_active,
        last_changed_pixels,
        last_step_displacement,
        max_step_displacement,
        max_step_jump_px,
        settle_tolerance_px,
        screen_drop_in_detected,
        error_count: errors.len(),
    });
    let step_ms = ((1000.0 / f64::from(fps)) * 1000.0).round() / 1000.0;

    serde_json::json!({
        "kind": "motion_probe",
        "fps": fps,
        "step_ms": step_ms,
        "frames_stepped": frames,
        "expect_motion": options.expect_motion,
        "any_animation_active": any_animation_seen,
        "motion_observed": outcome.motion_observed,
        "still_active_at_end": last_active,
        "first_frame_changed": first_frame_changed,
        "first_frame_changed_pixels": first_frame_pixels,
        "first_frame_responsive": outcome.first_frame_ok,
        "max_step_displacement_px": max_step_displacement,
        "max_step_jump_limit_px": max_step_jump_px,
        "max_velocity_px_per_sec": max_velocity_px_per_sec,
        "max_accel_px_per_sec2": max_accel_px_per_sec2,
        "last_step_displacement_px": last_step_displacement,
        "last_step_changed_pixels": last_changed_pixels,
        "settle_tolerance_px": settle_tolerance_px,
        "settled": outcome.settled,
        "no_teleport": outcome.no_teleport_ok,
        "no_drop_in": outcome.no_drop_in_ok,
        "screen_drop_in_detected": screen_drop_in_detected,
        "max_coherent_drop_nodes": max_coherent_drop_nodes,
        "max_coherent_drop_ratio": max_coherent_drop_ratio,
        "capture_ok": outcome.capture_ok,
        "errors": errors,
        "status": outcome.status,
        "saved_frames": saved_frames,
        "timeline": timeline,
        "passed": outcome.passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> ProbeOutcomeInput {
        ProbeOutcomeInput {
            fps: 60,
            expect_motion: false,
            any_animation_seen: false,
            any_visual_or_geom_change: false,
            first_frame_changed: false,
            last_active: false,
            last_changed_pixels: 0,
            last_step_displacement: 0.0,
            max_step_displacement: 0.0,
            max_step_jump_px: 400.0,
            settle_tolerance_px: 0.5,
            screen_drop_in_detected: false,
            error_count: 0,
        }
    }

    #[test]
    fn static_idle_passes_unless_motion_is_expected() {
        let idle = evaluate_probe_outcome(base_input());
        assert!(idle.passed);
        assert_eq!(idle.status, "idle");

        let missing = evaluate_probe_outcome(ProbeOutcomeInput {
            expect_motion: true,
            ..base_input()
        });
        assert!(!missing.passed);
        assert_eq!(missing.status, "missing_motion");
    }

    #[test]
    fn capture_failure_always_fails_probe() {
        let outcome = evaluate_probe_outcome(ProbeOutcomeInput {
            error_count: 1,
            ..base_input()
        });
        assert!(!outcome.capture_ok);
        assert!(!outcome.passed);
        assert_eq!(outcome.status, "capture_error");
    }

    #[test]
    fn active_opacity_transition_at_end_is_not_settled() {
        let active_flag = evaluate_probe_outcome(ProbeOutcomeInput {
            any_animation_seen: true,
            any_visual_or_geom_change: true,
            first_frame_changed: true,
            last_active: true,
            ..base_input()
        });
        assert!(!active_flag.settled);
        assert!(!active_flag.passed);
        assert_eq!(active_flag.status, "still_active");

        let pixel_only = evaluate_probe_outcome(ProbeOutcomeInput {
            any_visual_or_geom_change: true,
            first_frame_changed: true,
            last_changed_pixels: 120,
            ..base_input()
        });
        assert!(!pixel_only.settled);
        assert!(!pixel_only.passed);
        assert_eq!(pixel_only.status, "still_active");
    }

    #[test]
    fn frame_elapsed_is_exact_at_60_and_120_fps() {
        assert_eq!(frame_elapsed(60, 60), Duration::from_secs(1));
        assert_eq!(frame_elapsed(120, 120), Duration::from_secs(1));
        assert_eq!(frame_elapsed(1, 120), Duration::from_nanos(8_333_333));
    }
}
