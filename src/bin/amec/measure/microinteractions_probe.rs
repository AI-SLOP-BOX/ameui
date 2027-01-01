//! Headless micro-interaction audit (`--probe-microinteractions`).
//!
//! Probes `button`, `card`, `hit_area`, and `tab` nodes for hover,
//! `pointer_down`, and `focus` feedback as well as zero layout jitter.

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};

use super::motion_probe::snapshot_changed_pixels;

const MAX_AUDITED_TARGETS: usize = 32;
const JITTER_TOLERANCE_PX: f32 = 0.5;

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

fn record_result<T, E: std::fmt::Display>(
    result: Result<T, E>,
    context: &str,
    errors: &mut Vec<String>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            errors.push(format!("{context}: {error}"));
            None
        }
    }
}

fn probe_passed(errors: &[String], jitter_violations: usize, targets_checked: usize) -> bool {
    errors.is_empty() && jitter_violations == 0 && targets_checked > 0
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
    let mut errors = Vec::new();
    record_result(
        harness.move_pointer(-1000.0, -1000.0),
        "baseline move_pointer",
        &mut errors,
    );
    let baseline_snapshot = record_result(
        harness.capture_snapshot(),
        "baseline capture_snapshot",
        &mut errors,
    );

    let mut details = Vec::with_capacity(targets.len());
    let mut jitter_violations = 0usize;
    let mut hover_feedback_count = 0usize;
    let mut press_feedback_count = 0usize;
    let mut focus_feedback_count = 0usize;

    for (id, identity, kind, label, center, bounds) in &targets {
        let cx = f64::from(center[0]);
        let cy = f64::from(center[1]);

        // 1. Hover probe (advance past the 110ms control hover tween)
        record_result(
            harness.move_pointer(cx, cy),
            "hover move_pointer",
            &mut errors,
        );
        record_result(
            harness.advance_time_by(std::time::Duration::from_millis(120)),
            "hover advance_time_by",
            &mut errors,
        );
        let hover_snapshot = record_result(
            harness.capture_snapshot(),
            "hover capture_snapshot",
            &mut errors,
        );
        let hover_changed_pixels = match (&baseline_snapshot, &hover_snapshot) {
            (Some(base), Some(cur)) => Some(snapshot_changed_pixels(base, cur)),
            _ => None,
        };
        if hover_changed_pixels.is_some_and(|pixels| pixels > 0) {
            hover_feedback_count += 1;
        }
        let hover_jitter_px = record_result(
            harness.measurement_report(),
            "hover measurement_report",
            &mut errors,
        )
        .map(|r| max_layout_jitter(&baseline_bounds, &layout_bounds_by_id(&r)));

        // 2. pointer_down probe (advance past the 75ms control press tween)
        record_result(
            harness.pointer_down(cx, cy),
            "press pointer_down",
            &mut errors,
        );
        record_result(
            harness.advance_time_by(std::time::Duration::from_millis(90)),
            "press advance_time_by",
            &mut errors,
        );
        let press_snapshot = record_result(
            harness.capture_snapshot(),
            "press capture_snapshot",
            &mut errors,
        );
        let press_changed_pixels = match (&hover_snapshot, &press_snapshot) {
            (Some(hov), Some(cur)) => Some(snapshot_changed_pixels(hov, cur)),
            _ => None,
        };
        if press_changed_pixels.is_some_and(|pixels| pixels > 0) {
            press_feedback_count += 1;
        }
        let press_jitter_px = record_result(
            harness.measurement_report(),
            "press measurement_report",
            &mut errors,
        )
        .map(|r| max_layout_jitter(&baseline_bounds, &layout_bounds_by_id(&r)));
        record_result(
            harness.pointer_up(-1000.0, -1000.0),
            "press pointer_up",
            &mut errors,
        );

        // 3. Focus probe (reset hover and let hover tween settle so focus feedback is isolated)
        record_result(
            harness.move_pointer(-1000.0, -1000.0),
            "focus reset move_pointer",
            &mut errors,
        );
        record_result(
            harness.advance_time_by(std::time::Duration::from_millis(120)),
            "focus settle advance_time_by",
            &mut errors,
        );
        let _ = harness.focus_at(cx, cy);
        let focused = harness.focused_node_identity().as_ref() == Some(identity);
        let focus_snapshot = record_result(
            harness.capture_snapshot(),
            "focus capture_snapshot",
            &mut errors,
        );
        let focus_changed_pixels = match (&baseline_snapshot, &focus_snapshot) {
            (Some(base), Some(cur)) if focused => Some(snapshot_changed_pixels(base, cur)),
            (Some(_), Some(_)) => Some(0),
            _ => None,
        };
        if focus_changed_pixels.is_some_and(|pixels| pixels > 0) {
            focus_feedback_count += 1;
        }
        let focus_measurement = record_result(
            harness.measurement_report(),
            "focus measurement_report",
            &mut errors,
        );
        let focus_jitter_px = if focused {
            focus_measurement
                .as_ref()
                .map(|r| max_layout_jitter(&baseline_bounds, &layout_bounds_by_id(r)))
        } else {
            Some(0.0)
        };
        record_result(
            harness.restore_focus_state(saved_focus.clone()),
            "restore_focus_state",
            &mut errors,
        );

        let jitter_measured =
            hover_jitter_px.is_some() && press_jitter_px.is_some() && focus_jitter_px.is_some();
        let measured_jitter = [hover_jitter_px, press_jitter_px, focus_jitter_px]
            .into_iter()
            .flatten()
            .fold(0.0f32, f32::max);
        let jitter_px = jitter_measured.then_some(measured_jitter);
        let jitter_ok = jitter_px.is_some_and(|jitter| jitter <= JITTER_TOLERANCE_PX);
        if !jitter_ok {
            jitter_violations += 1;
        }

        details.push(serde_json::json!({
            "id": id,
            "kind": kind,
            "label": label,
            "bounds": bounds,
            "hover_changed_pixels": hover_changed_pixels,
            "has_hover_feedback": hover_changed_pixels.is_some_and(|pixels| pixels > 0),
            "hover_layout_jitter_px": hover_jitter_px,
            "press_changed_pixels": press_changed_pixels,
            "has_press_feedback": press_changed_pixels.is_some_and(|pixels| pixels > 0),
            "press_layout_jitter_px": press_jitter_px,
            "focused": focused,
            "focus_changed_pixels": focus_changed_pixels,
            "has_focus_feedback": focus_changed_pixels.is_some_and(|pixels| pixels > 0),
            "focus_layout_jitter_px": focus_jitter_px,
            "max_layout_jitter_px": jitter_px,
            "jitter_ok": jitter_ok,
        }));
    }

    // Reset pointer off-screen so downstream audits start from a neutral state.
    record_result(
        harness.move_pointer(-1000.0, -1000.0),
        "final move_pointer",
        &mut errors,
    );

    let capture_ok = errors.is_empty();
    let passed = probe_passed(&errors, jitter_violations, targets.len());
    serde_json::json!({
        "kind": "microinteractions_probe",
        "targets_checked": targets.len(),
        "hover_feedback_count": hover_feedback_count,
        "press_feedback_count": press_feedback_count,
        "focus_feedback_count": focus_feedback_count,
        "layout_jitter_violations": jitter_violations,
        "jitter_tolerance_px": JITTER_TOLERANCE_PX,
        "capture_ok": capture_ok,
        "errors": errors,
        "details": details,
        "passed": passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_fails_closed_on_harness_errors_and_empty_targets() {
        assert!(!probe_passed(
            &["hover measurement_report: boom".to_owned()],
            0,
            1
        ));
        assert!(!probe_passed(&[], 1, 1));
        assert!(!probe_passed(&[], 0, 0));
        assert!(probe_passed(&[], 0, 1));
    }

    #[test]
    fn probe_does_not_trigger_click_actions() {
        let source = r#"
app MicroProbeClick {
  window { title: "Micro probe" size: 320, 200 min_size: 240, 160 }
  bind opened: Bool = false;
  action open { opened = true; }
  view { VStack(spacing: 8) { Button("Open", action: open) Text("Other") } }
}
"#;
        let runtime = ame_ui::lang::compile("micro_probe_click.ame", source).unwrap();
        let mut harness = UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 320,
                height: 200,
            },
        )
        .unwrap();
        let report = harness.measurement_report().unwrap();
        let probe = probe_microinteractions(&mut harness, &report);
        assert_eq!(probe["targets_checked"], 1);
        assert_eq!(
            harness.state_json("opened"),
            Some(serde_json::json!(false)),
            "press probe must not trigger the click action"
        );
    }

    #[test]
    fn record_result_collects_error_messages() {
        let mut errors = Vec::new();
        let value = record_result(Err::<bool, _>("boom"), "scroll_at", &mut errors);
        assert_eq!(value, None);
        assert_eq!(errors, vec!["scroll_at: boom".to_owned()]);
    }
}
