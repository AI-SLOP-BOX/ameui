//! Headless micro-interaction audit (`--probe-microinteractions`).
//!
//! Probes `button`, `card`, `hit_area`, and `tab` nodes for hover feedback and
//! zero layout jitter during pointer hover.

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
                max_delta = max_delta.max((b1[i] - b0[i]).abs());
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
            Some((n.id.0, n.kind.clone(), n.label.clone(), g.center, g.bounds))
        })
        .take(MAX_AUDITED_TARGETS)
        .collect();

    let baseline_bounds = layout_bounds_by_id(report);
    let _ = harness.move_pointer(-1000.0, -1000.0);
    let baseline_snapshot = harness.capture_snapshot().ok();

    let mut details = Vec::with_capacity(targets.len());
    let mut jitter_violations = 0usize;
    let mut hover_feedback_count = 0usize;

    for (id, kind, label, center, bounds) in &targets {
        let _ = harness.move_pointer(f64::from(center[0]), f64::from(center[1]));
        let hover_snapshot = harness.capture_snapshot().ok();
        let hover_changed_pixels = match (&baseline_snapshot, &hover_snapshot) {
            (Some(base), Some(cur)) => snapshot_changed_pixels(base, cur),
            _ => 0,
        };
        if hover_changed_pixels > 0 {
            hover_feedback_count += 1;
        }
        let after_bounds = harness
            .measurement_report()
            .ok()
            .map(|r| layout_bounds_by_id(&r))
            .unwrap_or_default();
        let jitter_px = max_layout_jitter(&baseline_bounds, &after_bounds);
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
        "layout_jitter_violations": jitter_violations,
        "jitter_tolerance_px": JITTER_TOLERANCE_PX,
        "details": details,
        "passed": passed,
    })
}
