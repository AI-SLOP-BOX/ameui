//! Headless micro-interaction audit (`--probe-microinteractions`).
//!
//! Probes `button`, `card`, `hit_area`, and `tab` nodes for hover,
//! `pointer_down`, and `focus` feedback as well as zero layout jitter.

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};

const MAX_AUDITED_TARGETS: usize = 32;
const JITTER_TOLERANCE_PX: f32 = 0.5;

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

fn layout_bounds_by_id(
    report: &HeadlessMeasurementReport,
) -> std::collections::HashMap<u64, [f32; 4]> {
    report
        .nodes
        .iter()
        .filter_map(|n| n.geometry.map(|g| (n.id.0, g.bounds)))
        .collect()
}

fn max_layout_jitter(
    before: &std::collections::HashMap<u64, [f32; 4]>,
    after: &std::collections::HashMap<u64, [f32; 4]>,
) -> f32 {
    let mut max_delta = 0.0f32;
    for (id, b0) in before {
        if let Some(b1) = after.get(id) {
            for i in 0..4 {
                let d = (b1[i] - b0[i]).abs();
                if d.is_finite() {
                    max_delta = max_delta.max(d);
                }
            }
        }
    }
    max_delta
}

pub(crate) fn probe_microinteractions<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    report: &HeadlessMeasurementReport,
) -> serde_json::Value {
    let targets: Vec<_> = report
        .nodes
        .iter()
        .filter(|n| {
            matches!(
                n.kind.as_str(),
                "button" | "card" | "hit_area" | "tab" | "tab_item"
            )
        })
        .filter_map(|n| {
            let g = n.geometry?;
            if g.bounds[2] <= 0.0 || g.bounds[3] <= 0.0 {
                return None;
            }
            Some((
                n.id.0,
                n.identity.clone(),
                n.kind.clone(),
                n.label.clone(),
                g.center,
                g.bounds,
            ))
        })
        .take(MAX_AUDITED_TARGETS)
        .collect();

    let baseline_bounds = layout_bounds_by_id(report);
    let saved_focus = harness.snapshot_focus_state();
    let _ = harness.move_pointer(-1000.0, -1000.0);
    let baseline_snapshot = harness.capture_snapshot().ok();

    let mut details = Vec::with_capacity(targets.len());
    let mut jitter_violations = 0usize;
    let mut hover_feedback_count = 0usize;
    let mut press_feedback_count = 0usize;
    let mut focus_feedback_count = 0usize;

    for (id, identity, kind, label, center, bounds) in &targets {
        let cx = f64::from(center[0]);
        let cy = f64::from(center[1]);

        // 1. Hover probe (advance past the 110ms control hover tween)
        let _ = harness.move_pointer(cx, cy);
        let _ = harness.advance_time_by(std::time::Duration::from_millis(120));
        let hover_snapshot = harness.capture_snapshot().ok();
        let hover_changed_pixels = match (&baseline_snapshot, &hover_snapshot) {
            (Some(base), Some(cur)) => snapshot_changed_pixels(base, cur),
            _ => 0,
        };
        if hover_changed_pixels > 0 {
            hover_feedback_count += 1;
        }
        let hover_bounds = harness
            .measurement_report()
            .ok()
            .map(|r| layout_bounds_by_id(&r))
            .unwrap_or_default();
        let hover_jitter_px = max_layout_jitter(&baseline_bounds, &hover_bounds);

        // 2. pointer_down probe (advance past the 75ms control press tween)
        let _ = harness.pointer_down(cx, cy);
        let _ = harness.advance_time_by(std::time::Duration::from_millis(90));
        let press_snapshot = harness.capture_snapshot().ok();
        let press_changed_pixels = match (&hover_snapshot, &press_snapshot) {
            (Some(hov), Some(cur)) => snapshot_changed_pixels(hov, cur),
            _ => 0,
        };
        if press_changed_pixels > 0 {
            press_feedback_count += 1;
        }
        let press_bounds = harness
            .measurement_report()
            .ok()
            .map(|r| layout_bounds_by_id(&r))
            .unwrap_or_default();
        let press_jitter_px = max_layout_jitter(&baseline_bounds, &press_bounds);
        let _ = harness.pointer_up(cx, cy);

        // 3. Focus probe (reset hover and let hover tween settle so focus feedback is isolated)
        let _ = harness.move_pointer(-1000.0, -1000.0);
        let _ = harness.advance_time_by(std::time::Duration::from_millis(120));
        let _ = harness.focus_at(cx, cy);
        let focused = harness.focused_node_identity().as_ref() == Some(identity);
        let focus_snapshot = harness.capture_snapshot().ok();
        let focus_changed_pixels = match (&baseline_snapshot, &focus_snapshot) {
            (Some(base), Some(cur)) if focused => snapshot_changed_pixels(base, cur),
            _ => 0,
        };
        if focus_changed_pixels > 0 {
            focus_feedback_count += 1;
        }
        let focus_bounds = harness
            .measurement_report()
            .ok()
            .map(|r| layout_bounds_by_id(&r))
            .unwrap_or_default();
        let focus_jitter_px = if focused {
            max_layout_jitter(&baseline_bounds, &focus_bounds)
        } else {
            0.0
        };
        let _ = harness.restore_focus_state(saved_focus.clone());

        let jitter_px = hover_jitter_px.max(press_jitter_px).max(focus_jitter_px);
        let jitter_ok = jitter_px <= JITTER_TOLERANCE_PX;
        if !jitter_ok {
            jitter_violations += 1;
        }

        details.push(serde_json::json!({
            "id": id,
            "kind": kind,
            "label": label,
            "bounds": bounds,
            "hover_changed_pixels": hover_changed_pixels,
            "has_hover_feedback": hover_changed_pixels > 0,
            "hover_layout_jitter_px": hover_jitter_px,
            "press_changed_pixels": press_changed_pixels,
            "has_press_feedback": press_changed_pixels > 0,
            "press_layout_jitter_px": press_jitter_px,
            "focused": focused,
            "focus_changed_pixels": focus_changed_pixels,
            "has_focus_feedback": focus_changed_pixels > 0,
            "focus_layout_jitter_px": focus_jitter_px,
            "max_layout_jitter_px": jitter_px,
            "jitter_ok": jitter_ok,
        }));
    }

    // Reset pointer off-screen so downstream audits start from a neutral state.
    let _ = harness.move_pointer(-1000.0, -1000.0);

    let passed = jitter_violations == 0;
    serde_json::json!({
        "kind": "microinteractions_probe",
        "targets_checked": targets.len(),
        "hover_feedback_count": hover_feedback_count,
        "press_feedback_count": press_feedback_count,
        "focus_feedback_count": focus_feedback_count,
        "layout_jitter_violations": jitter_violations,
        "jitter_tolerance_px": JITTER_TOLERANCE_PX,
        "details": details,
        "passed": passed,
    })
}
