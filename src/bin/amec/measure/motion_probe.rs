//! Headless 60fps (`16.67ms` step) motion trajectory probe (`--probe-motion`).

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const FRAME_STEP_MICROS: u64 = 16_667;
const DEFAULT_MOTION_FRAMES: usize = 12;

fn snapshot_changed_pixels(a: &image::RgbaImage, b: &image::RgbaImage) -> u64 {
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
    image.save(&path).ok()?;
    Some(path.display().to_string())
}

pub(crate) fn probe_motion<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    frames_override: Option<usize>,
    max_step_jump_px: f32,
    settle_tolerance_px: f32,
    out_dir: Option<&Path>,
) -> serde_json::Value {
    let frames = frames_override
        .unwrap_or(DEFAULT_MOTION_FRAMES)
        .clamp(2, 120);
    let max_step_jump_px = if max_step_jump_px.is_finite() && max_step_jump_px > 0.0 {
        max_step_jump_px
    } else {
        400.0
    };
    let settle_tolerance_px = if settle_tolerance_px.is_finite() && settle_tolerance_px >= 0.0 {
        settle_tolerance_px
    } else {
        0.5
    };
    let step = Duration::from_micros(FRAME_STEP_MICROS);

    let initial_snapshot = harness.capture_snapshot().ok();
    let mut saved_frames = Vec::new();
    let frame0_path = save_motion_frame(out_dir, 0, initial_snapshot.as_ref());
    if let Some(ref p) = frame0_path {
        saved_frames.push(p.clone());
    }
    let mut prev_snapshot = initial_snapshot.clone();
    let initial_report = harness.measurement_report().ok();
    let mut prev_centers = initial_report
        .as_ref()
        .map(node_center_map)
        .unwrap_or_default();

    let mut timeline = Vec::with_capacity(frames + 1);
    let mut max_step_displacement = 0.0f32;
    let mut last_step_displacement = 0.0f32;
    let mut any_animation_seen = false;
    let mut first_frame_changed = false;
    let mut first_frame_pixels = 0u64;
    let mut max_coherent_drop_nodes = 0usize;
    let mut max_coherent_drop_ratio = 0.0f32;
    let mut screen_drop_in_detected = false;

    timeline.push(serde_json::json!({
        "frame": 0,
        "elapsed_ms": 0.0,
        "changed_pixels_from_prev": 0,
        "changed_pixels_from_start": 0,
        "max_node_delta_px": 0.0,
        "active_animations": any_animation_seen,
        "image": frame0_path,
    }));

    for frame_idx in 1..=frames {
        let advanced_anim = harness.advance_time_by(step).unwrap_or(false);
        let active_now = advanced_anim;
        any_animation_seen |= active_now;

        let snap = harness.capture_snapshot().ok();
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

        let cur_report = harness.measurement_report().ok();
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

        if frame_idx == 1 {
            first_frame_pixels = changed_prev;
            first_frame_changed = changed_prev > 0 || frame_max_delta > 0.0;
        }
        max_step_displacement = max_step_displacement.max(frame_max_delta);
        last_step_displacement = frame_max_delta;

        timeline.push(serde_json::json!({
            "frame": frame_idx,
            "elapsed_ms": ((frame_idx as f64) * (FRAME_STEP_MICROS as f64 / 1000.0) * 100.0).round() / 100.0,
            "changed_pixels_from_prev": changed_prev,
            "changed_pixels_from_start": changed_start,
            "max_node_delta_px": frame_max_delta,
            "active_animations": active_now,
            "image": frame_path,
        }));
    }

    let first_frame_ok = !any_animation_seen || first_frame_changed;
    let no_teleport_ok = max_step_displacement <= max_step_jump_px;
    let no_drop_in_ok = !screen_drop_in_detected;
    let settled = last_step_displacement <= settle_tolerance_px;
    let passed = first_frame_ok && no_teleport_ok && no_drop_in_ok && settled;

    serde_json::json!({
        "kind": "motion_probe",
        "step_ms": 16.667,
        "frames_stepped": frames,
        "any_animation_active": any_animation_seen,
        "first_frame_changed": first_frame_changed,
        "first_frame_changed_pixels": first_frame_pixels,
        "first_frame_responsive": first_frame_ok,
        "max_step_displacement_px": max_step_displacement,
        "max_step_jump_limit_px": max_step_jump_px,
        "last_step_displacement_px": last_step_displacement,
        "settle_tolerance_px": settle_tolerance_px,
        "settled": settled,
        "no_teleport": no_teleport_ok,
        "no_drop_in": no_drop_in_ok,
        "screen_drop_in_detected": screen_drop_in_detected,
        "max_coherent_drop_nodes": max_coherent_drop_nodes,
        "max_coherent_drop_ratio": max_coherent_drop_ratio,
        "saved_frames": saved_frames,
        "timeline": timeline,
        "passed": passed,
    })
}
