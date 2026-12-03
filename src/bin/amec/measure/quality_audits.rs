use ame_ui::testing::{
    HeadlessMeasurementReport, UiTestHarness, audit_text_contrast,
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct QualityAuditOptions {
    pub(crate) max_missing_glyphs: Option<u64>,
    pub(crate) max_low_contrast_texts: Option<usize>,
    pub(crate) min_contrast_ratio: f64,
    pub(crate) dump_a11y: bool,
    pub(crate) assert_a11y_complete: bool,
    pub(crate) sweep_scroll: bool,
    pub(crate) assert_no_jitter: bool,
    pub(crate) gpu_probe: bool,
    pub(crate) assert_touch_targets: bool,
}

impl Default for QualityAuditOptions {
    fn default() -> Self {
        Self {
            max_missing_glyphs: None,
            max_low_contrast_texts: None,
            min_contrast_ratio: 4.5,
            dump_a11y: false,
            assert_a11y_complete: false,
            sweep_scroll: false,
            assert_no_jitter: false,
            gpu_probe: false,
            assert_touch_targets: false,
        }
    }
}

pub(crate) fn is_boolean_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--assert-no-missing-glyphs"
            | "--dump-a11y"
            | "--assert-a11y-complete"
            | "--sweep-scroll"
            | "--assert-no-jitter"
            | "--gpu"
            | "--assert-touch-targets"
    )
}

pub(crate) fn parse_flag(
    flag: &str,
    value: &str,
    opts: &mut QualityAuditOptions,
) -> Result<bool, String> {
    match flag {
        "--assert-no-missing-glyphs" => {
            opts.max_missing_glyphs = Some(0);
            Ok(true)
        }
        "--max-missing-glyphs" => {
            opts.max_missing_glyphs = Some(
                value
                    .parse()
                    .map_err(|_| "maximum missing glyphs must be a non-negative integer")?,
            );
            Ok(true)
        }
        "--max-low-contrast-texts" => {
            opts.max_low_contrast_texts = Some(
                value
                    .parse()
                    .map_err(|_| "maximum low contrast texts must be a non-negative integer")?,
            );
            Ok(true)
        }
        "--min-contrast-ratio" => {
            let ratio: f64 = value
                .parse()
                .map_err(|_| "minimum contrast ratio must be a positive number")?;
            if !ratio.is_finite() || ratio < 1.0 {
                return Err("minimum contrast ratio must be >= 1.0".into());
            }
            opts.min_contrast_ratio = ratio;
            Ok(true)
        }
        "--dump-a11y" => {
            opts.dump_a11y = true;
            Ok(true)
        }
        "--assert-a11y-complete" => {
            opts.assert_a11y_complete = true;
            Ok(true)
        }
        "--sweep-scroll" => {
            opts.sweep_scroll = true;
            Ok(true)
        }
        "--assert-no-jitter" => {
            opts.assert_no_jitter = true;
            Ok(true)
        }
        "--assert-touch-targets" => {
            opts.assert_touch_targets = true;
            Ok(true)
        }
        "--gpu" => {
            opts.gpu_probe = true;
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub(crate) fn evaluate_frame(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &HeadlessMeasurementReport,
    snapshot_image: Option<&image::RgbaImage>,
    opts: &QualityAuditOptions,
) -> (serde_json::Value, bool, Vec<String>) {
    let mut assertions = Vec::new();
    let mut all_passed = true;

    let missing_glyphs = report
        .text_rasters
        .iter()
        .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
    if let Some(max_missing) = opts.max_missing_glyphs {
        let passed = missing_glyphs <= max_missing;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "missing_glyphs",
            "observed": missing_glyphs,
            "maximum": max_missing,
            "passed": passed,
        }));
    }

    let mut contrast_json = serde_json::Value::Null;
    if let (Some(max_low), Some(image)) = (opts.max_low_contrast_texts, snapshot_image) {
        let audit = audit_text_contrast(image, report, opts.min_contrast_ratio);
        let passed = audit.low_contrast_count <= max_low;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "text_contrast",
            "observed_low_contrast": audit.low_contrast_count,
            "maximum": max_low,
            "min_contrast_ratio": audit.min_contrast_ratio,
            "required_ratio": opts.min_contrast_ratio,
            "passed": passed,
        }));
        contrast_json = serde_json::to_value(audit).unwrap_or(serde_json::Value::Null);
    }

    let mut a11y_json = serde_json::Value::Null;
    if opts.dump_a11y || opts.assert_a11y_complete {
        let audit = harness.audit_accessibility();
        if opts.assert_a11y_complete {
            let passed = audit.unlabeled_interactive_count == 0;
            all_passed &= passed;
            assertions.push(serde_json::json!({
                "kind": "a11y_complete",
                "interactive_nodes": audit.interactive_nodes,
                "unlabeled_interactive_count": audit.unlabeled_interactive_count,
                "unlabeled_roles": audit.unlabeled_roles,
                "passed": passed,
            }));
        }
        if opts.dump_a11y {
            a11y_json = serde_json::to_value(audit).unwrap_or(serde_json::Value::Null);
        }
    }

    // REQ-717: jitter is a *passive* re-measurement of the same state. It must
    // run before any audit that mutates scroll offsets; measuring after the
    // sweep made every scrollable example look jittery even with stable layout.
    if opts.assert_no_jitter {
        let mut shifted_nodes = 0usize;
        if let Ok(next_report) = harness.measurement_report() {
            for before in &report.nodes {
                let Some(b_geom) = before.geometry else {
                    continue;
                };
                if let Some(after) = next_report.nodes.iter().find(|n| n.id == before.id)
                    && let Some(a_geom) = after.geometry
                {
                    let dx = (a_geom.bounds[0] - b_geom.bounds[0]).abs();
                    let dy = (a_geom.bounds[1] - b_geom.bounds[1]).abs();
                    if dx > 0.5 || dy > 0.5 {
                        shifted_nodes += 1;
                    }
                }
            }
        }
        let passed = shifted_nodes == 0;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "no_jitter",
            "shifted_nodes": shifted_nodes,
            "passed": passed,
        }));
    }

    if opts.sweep_scroll {
        let scroll_centers = report
            .nodes
            .iter()
            .filter(|n| matches!(n.kind.as_str(), "scroll_view" | "virtual_list"))
            .filter_map(|n| n.geometry.map(|g| g.bounds))
            .filter(|b| b[2] > 0.0 && b[3] > 0.0)
            .take(4)
            .map(|b| (f64::from(b[0] + b[2] * 0.5), f64::from(b[1] + b[3] * 0.5)))
            .collect::<Vec<_>>();
        let mut steps_swept = 0usize;
        let mut sweep_overflows = 0usize;
        let mut sweep_clipped_pixels = 0u64;
        let mut sweep_missing_glyphs = 0u64;
        for (cx, cy) in scroll_centers {
            for _ in 0..8 {
                if !harness.scroll_at(cx, cy, 0.0, -240.0, true).unwrap_or(false) {
                    break;
                }
                steps_swept += 1;
                if let Ok(step_report) = harness.measurement_report() {
                    sweep_overflows = sweep_overflows.max(step_report.overflows.len());
                    sweep_clipped_pixels += step_report
                        .text_rasters
                        .iter()
                        .fold(0u64, |acc, r| acc.saturating_add(r.clipped_pixels));
                    sweep_missing_glyphs += step_report
                        .text_rasters
                        .iter()
                        .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
                }
            }
        }
        let passed = sweep_overflows == 0 && sweep_clipped_pixels == 0 && sweep_missing_glyphs == 0;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "scroll_sweep",
            "steps_swept": steps_swept,
            "max_overflows": sweep_overflows,
            "clipped_text_pixels": sweep_clipped_pixels,
            "missing_glyphs": sweep_missing_glyphs,
            "passed": passed,
        }));
    }

    if opts.gpu_probe {
        let probe = ame_ui::testing::probe_headless_wgpu();
        let passed = probe.adapter_available && probe.vello_render_ok;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "gpu_probe",
            "adapter_available": probe.adapter_available,
            "vello_render_ok": probe.vello_render_ok,
            "adapter_name": probe.adapter_name,
            "backend": probe.backend,
            "device_type": probe.device_type,
            "error": probe.error,
            "passed": passed,
        }));
    }

    if opts.assert_touch_targets {
        let small = report
            .nodes
            .iter()
            .filter(|n| {
                matches!(
                    n.kind.as_str(),
                    "button" | "checkbox" | "switch" | "slider" | "text_field" | "select"
                )
            })
            .filter_map(|n| {
                let b = n.geometry?.bounds;
                if b[2] > 0.0 && b[3] > 0.0 && (b[2] < 44.0 || b[3] < 44.0) {
                    Some(serde_json::json!({
                        "id": n.id.0,
                        "kind": n.kind,
                        "label": n.label,
                        "width": b[2],
                        "height": b[3],
                    }))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let passed = small.is_empty();
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "touch_targets",
            "min_dp": 44.0,
            "small_touch_targets": small.len(),
            "details": small,
            "passed": passed,
        }));
    }

    // Keep the failing assertion kinds separate from the pass/fail bit: the
    // CLI uses them to say *which* audit failed instead of blaming an
    // unrelated visual-regression budget.
    let failed_kinds = assertions
        .iter()
        .filter(|assertion| {
            assertion
                .get("passed")
                .and_then(serde_json::Value::as_bool)
                == Some(false)
        })
        .filter_map(|assertion| {
            assertion
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    (
        serde_json::json!({
            "missing_glyphs": missing_glyphs,
            "quality_assertions": assertions,
            "contrast_audit": contrast_json,
            "a11y_audit": a11y_json,
        }),
        all_passed,
        failed_kinds,
    )
}
