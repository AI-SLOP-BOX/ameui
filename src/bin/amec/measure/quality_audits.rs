#[path = "microinteractions_probe.rs"]
pub(super) mod microinteractions_probe;
#[path = "motion_probe.rs"]
pub(super) mod motion_probe;
#[path = "sweep_scroll_audit.rs"]
pub(super) mod sweep_scroll_audit;
#[path = "visual_gap_audits.rs"]
pub(super) mod visual_gap_audits;

use ame_ui::testing::{
    HeadlessMeasurementReport, UiTestHarness, audit_text_contrast_with_occluded,
    occluded_overlay_node_ids,
};

#[derive(Debug, Clone)]
pub(crate) struct QualityAuditOptions {
    pub(crate) max_missing_glyphs: Option<u64>,
    pub(crate) max_low_contrast_texts: Option<usize>,
    pub(crate) min_contrast_ratio: f64,
    pub(crate) dump_a11y: bool,
    pub(crate) assert_a11y_complete: bool,
    pub(crate) sweep_scroll: bool,
    pub(crate) sweep_scroll_selectors: Vec<String>,
    pub(crate) assert_scroll_isolated: bool,
    pub(crate) assert_no_jitter: bool,
    pub(crate) gpu_probe: bool,
    pub(crate) assert_pixel_snapped: bool,
    pub(crate) assert_touch_targets: bool,
    pub(crate) probe_ime: bool,
    pub(crate) probe_render_parity: bool,
    pub(crate) probe_production: bool,
    pub(crate) bench_frames: Option<usize>,
    pub(crate) bench_interaction: bool,
    pub(crate) sweep_focus: bool,
    pub(crate) max_p95_ms: Option<f64>,
    pub(crate) max_gpu_p95_ms: Option<f64>,
    pub(crate) probe_motion: bool,
    pub(crate) probe_motion_frames: Option<usize>,
    pub(crate) probe_motion_out_dir: Option<std::path::PathBuf>,
    pub(crate) probe_microinteractions: bool,
    pub(crate) assert_media_ink: bool,
    pub(crate) assert_no_scroll_dead_space: bool,
    pub(crate) assert_selection_contrast: bool,
    pub(crate) assert_no_ellipsis: bool,
    pub(crate) max_unexpected_multiline: Option<usize>,
    pub(crate) audit_modal_occlusion: bool,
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
            sweep_scroll_selectors: Vec::new(),
            assert_scroll_isolated: false,
            assert_no_jitter: false,
            gpu_probe: false,
            assert_pixel_snapped: false,
            assert_touch_targets: false,
            probe_ime: false,
            probe_render_parity: false,
            probe_production: false,
            bench_frames: None,
            bench_interaction: false,
            sweep_focus: false,
            max_p95_ms: None,
            max_gpu_p95_ms: None,
            probe_motion: false,
            probe_motion_frames: None,
            probe_motion_out_dir: None,
            probe_microinteractions: false,
            assert_media_ink: false,
            assert_no_scroll_dead_space: false,
            assert_selection_contrast: false,
            assert_no_ellipsis: false,
            max_unexpected_multiline: None,
            audit_modal_occlusion: false,
        }
    }
}

pub(crate) fn is_boolean_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--assert-no-missing-glyphs"
            | "--dump-a11y"
            | "--assert-a11y-complete"
            | "--assert-scroll-isolated"
            | "--assert-no-jitter"
            | "--gpu"
            | "--assert-touch-targets"
            | "--assert-pixel-snapped"
            | "--bench-interaction"
            | "--sweep-focus"
            | "--probe-ime"
            | "--probe-render-parity"
            | "--probe-production"
            | "--probe-motion"
            | "--probe-microinteractions"
            | "--assert-media-ink"
            | "--assert-no-scroll-dead-space"
            | "--assert-selection-contrast"
            | "--assert-no-ellipsis"
            | "--assert-no-unexpected-multiline"
            | "--audit-modal-occlusion"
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
            if !value.is_empty() && value != "true" {
                for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                    opts.sweep_scroll_selectors.push(part.to_owned());
                }
            }
            Ok(true)
        }
        "--assert-scroll-isolated" => {
            opts.assert_scroll_isolated = true;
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
        "--assert-pixel-snapped" => {
            opts.assert_pixel_snapped = true;
            Ok(true)
        }
        "--bench-interaction" => {
            opts.bench_interaction = true;
            Ok(true)
        }
        "--sweep-focus" => {
            opts.sweep_focus = true;
            Ok(true)
        }
        "--probe-ime" => {
            opts.probe_ime = true;
            Ok(true)
        }
        "--probe-render-parity" => {
            opts.probe_render_parity = true;
            Ok(true)
        }
        "--probe-production" => {
            opts.probe_production = true;
            opts.max_missing_glyphs.get_or_insert(0);
            opts.assert_no_jitter = true;
            opts.assert_a11y_complete = true;
            opts.probe_render_parity = true;
            Ok(true)
        }
        "--bench-frames" => {
            let count: usize = value
                .parse()
                .map_err(|_| "bench frames must be a positive integer (1..=1000)")?;
            if count == 0 || count > 1000 {
                return Err("bench frames must be between 1 and 1000".into());
            }
            opts.bench_frames = Some(count);
            Ok(true)
        }
        "--max-p95-ms" => {
            let ms: f64 = value
                .parse()
                .map_err(|_| "max p95 ms must be a positive finite number")?;
            if !ms.is_finite() || ms <= 0.0 {
                return Err("max p95 ms must be a positive finite number".into());
            }
            opts.max_p95_ms = Some(ms);
            Ok(true)
        }
        "--max-gpu-p95-ms" => {
            let ms: f64 = value
                .parse()
                .map_err(|_| "max gpu p95 ms must be a positive finite number")?;
            if !ms.is_finite() || ms <= 0.0 {
                return Err("max gpu p95 ms must be a positive finite number".into());
            }
            opts.max_gpu_p95_ms = Some(ms);
            Ok(true)
        }
        "--probe-motion" => {
            opts.probe_motion = true;
            Ok(true)
        }
        "--probe-motion-frames" => {
            let count: usize = value
                .parse()
                .map_err(|_| "probe motion frames must be a positive integer (2..=120)")?;
            if !(2..=120).contains(&count) {
                return Err("probe motion frames must be between 2 and 120".into());
            }
            opts.probe_motion = true;
            opts.probe_motion_frames = Some(count);
            Ok(true)
        }
        "--probe-motion-out-dir" => {
            if value.trim().is_empty() {
                return Err("probe motion out dir must not be empty".into());
            }
            opts.probe_motion = true;
            opts.probe_motion_out_dir = Some(std::path::PathBuf::from(value));
            Ok(true)
        }
        "--probe-microinteractions" => {
            opts.probe_microinteractions = true;
            Ok(true)
        }
        "--assert-media-ink" => {
            opts.assert_media_ink = true;
            Ok(true)
        }
        "--assert-no-scroll-dead-space" => {
            opts.assert_no_scroll_dead_space = true;
            Ok(true)
        }
        "--assert-selection-contrast" => {
            opts.assert_selection_contrast = true;
            Ok(true)
        }
        "--assert-no-ellipsis" => {
            opts.assert_no_ellipsis = true;
            Ok(true)
        }
        "--assert-no-unexpected-multiline" => {
            opts.max_unexpected_multiline = Some(0);
            Ok(true)
        }
        "--max-unexpected-multiline" => {
            opts.max_unexpected_multiline = Some(value.parse().map_err(
                |_| "maximum unexpected multiline labels must be a non-negative integer",
            )?);
            Ok(true)
        }
        "--audit-modal-occlusion" => {
            opts.audit_modal_occlusion = true;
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
    viewport: ame_ui::app::Viewport,
    scale: f32,
    sweep_scroll_dir: Option<&std::path::Path>,
) -> Result<(serde_json::Value, bool, Vec<String>), String> {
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
        let occluded = occluded_overlay_node_ids(harness.tree(), report);
        let audit =
            audit_text_contrast_with_occluded(image, report, opts.min_contrast_ratio, &occluded);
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

    let has_scroll = report
        .nodes
        .iter()
        .any(|n| matches!(n.kind.as_str(), "scroll_view" | "virtual_list"));
    if opts.sweep_scroll || (opts.probe_production && has_scroll) {
        let (entry, passed) = sweep_scroll_audit::run_sweep_scroll_audit(
            harness,
            report,
            sweep_scroll_audit::SweepScrollAuditConfig {
                selectors: &opts.sweep_scroll_selectors,
                assert_isolated: opts.assert_scroll_isolated,
                max_p95_ms: opts.max_p95_ms,
                viewport,
                scale,
                sweep_scroll_dir,
            },
        )?;
        all_passed &= passed;
        assertions.push(entry);
    }

    if opts.sweep_focus {
        let (probe_json, probe_passed) = super::focus_order::probe_focus_order(harness, &[])?;
        let forward_len = probe_json["forward"].as_array().map_or(0, Vec::len);
        let initial_snapshot = harness.snapshot_focus_state();
        let mut focus_ring_visual_changes = Vec::new();
        let mut dead_stops = 0usize;
        let steps = forward_len.clamp(1, 64);
        for _ in 0..steps {
            let before = harness
                .capture_snapshot()
                .map_err(|error| error.to_string())?;
            let _ = harness
                .tab_and_rebuild(false)
                .map_err(|error| error.to_string())?;
            if harness.focused_node_identity().is_none() {
                dead_stops += 1;
            }
            let after = harness
                .capture_snapshot()
                .map_err(|error| error.to_string())?;
            let diff = ame_ui::testing::compare_snapshots(&before, &after, 4)?;
            focus_ring_visual_changes.push(diff.changed_ratio);
        }
        let _ = harness.restore_focus_state(initial_snapshot);
        let all_focus_rings_visible = !focus_ring_visual_changes.is_empty()
            && focus_ring_visual_changes.iter().all(|r| *r > 0.0);
        let passed = probe_passed && dead_stops == 0;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "focus_sweep",
            "forward": probe_json["forward"],
            "reverse": probe_json["reverse"],
            "wraps": probe_json["wraps"],
            "disabled_or_hidden_included": probe_json["disabled_or_hidden_included"],
            "dialog_restore_passed": probe_json["dialog_restore_passed"],
            "dead_stops": dead_stops,
            "focus_ring_visual_changes": focus_ring_visual_changes,
            "all_focus_rings_visible": all_focus_rings_visible,
            "passed": passed,
        }));
    }

    if opts.assert_pixel_snapped {
        let scale_f = report.scale_factor;
        let mut checked_nodes = 0usize;
        let mut misaligned_nodes = Vec::new();
        for node in &report.nodes {
            let bounds = node.geometry.as_ref().map(|g| g.bounds);
            let Some([x, y, w, h]) = bounds else {
                continue;
            };
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let is_hairline = w <= 2.0 || h <= 2.0;
            let is_target_kind = matches!(
                node.kind.as_str(),
                "svg" | "icon" | "icon_button" | "divider" | "text"
            );
            if !is_hairline && !is_target_kind {
                continue;
            }
            checked_nodes += 1;
            let physical = [x * scale_f, y * scale_f, w * scale_f, h * scale_f];
            let max_err = physical
                .iter()
                .map(|v| (*v - v.round()).abs())
                .fold(0.0_f32, f32::max);
            if max_err > 0.05 {
                misaligned_nodes.push(serde_json::json!({
                    "node": node.identity,
                    "kind": node.kind,
                    "label": node.label,
                    "bounds": [x, y, w, h],
                    "physical_bounds": physical,
                    "max_subpixel_error": max_err,
                }));
            }
        }
        let passed = misaligned_nodes.is_empty();
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "pixel_snapped",
            "scale_factor": scale_f,
            "checked_nodes": checked_nodes,
            "misaligned_nodes": misaligned_nodes,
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

    let has_text_input = report.nodes.iter().any(|n| {
        matches!(n.kind.as_str(), "text_field" | "text_area")
            && n.geometry.is_some()
            && crate::measure_ime_assertions::is_ime_editable_text_node(harness.tree(), n.id)
    });
    if opts.probe_ime || (opts.probe_production && has_text_input) {
        let probe = crate::measure_ime_assertions::probe_ime_round_trip(harness, report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.probe_render_parity {
        let probe = crate::measure_render_parity::probe_render_parity(harness, report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.probe_motion {
        let probe = motion_probe::probe_motion(
            harness,
            opts.probe_motion_frames,
            400.0,
            0.5,
            opts.probe_motion_out_dir.as_deref(),
        );
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.probe_microinteractions {
        let probe = microinteractions_probe::probe_microinteractions(harness, report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.assert_media_ink
        && let Some(image) = snapshot_image
    {
        let probe = visual_gap_audits::audit_media_ink(image, report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.assert_no_scroll_dead_space {
        let probe = visual_gap_audits::audit_scroll_dead_space(harness, report, viewport);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.assert_selection_contrast {
        let probe = visual_gap_audits::audit_selection_contrast(
            &harness.visible_theme(),
            opts.min_contrast_ratio,
        );
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.assert_no_ellipsis {
        let probe = visual_gap_audits::audit_no_ellipsis(harness.tree(), report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if let Some(max_multiline) = opts.max_unexpected_multiline {
        let probe =
            visual_gap_audits::audit_unexpected_multiline(harness.tree(), report, max_multiline);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if opts.audit_modal_occlusion {
        let probe = visual_gap_audits::audit_modal_occlusion(harness.tree(), report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    if let Some(frames) = opts.bench_frames {
        let mut samples_ms = Vec::with_capacity(frames);
        let mut record_samples_ms = Vec::with_capacity(frames);
        let mut gpu_samples_ms = Vec::with_capacity(frames);
        // Warm up GPU pipeline/surface once so frame latencies reflect steady-state redraws.
        let mut bench_ok = harness.render_frame_no_readback().is_ok();
        if bench_ok {
            for _ in 0..frames {
                harness.invalidate_for_benchmark_frame();
                let Ok(sample) = harness.render_frame_no_readback() else {
                    bench_ok = false;
                    break;
                };
                samples_ms.push(sample.total_ms);
                record_samples_ms.push(sample.record_ms);
                gpu_samples_ms.push(sample.gpu_ms);
            }
        }
        samples_ms.sort_by(f64::total_cmp);
        record_samples_ms.sort_by(f64::total_cmp);
        gpu_samples_ms.sort_by(f64::total_cmp);
        let p50_ms = percentile_ms(&samples_ms, 0.50);
        let p95_ms = percentile_ms(&samples_ms, 0.95);
        let max_ms = samples_ms.last().copied().unwrap_or(0.0);
        let mean_ms = if samples_ms.is_empty() {
            0.0
        } else {
            samples_ms.iter().sum::<f64>() / samples_ms.len() as f64
        };
        let gpu_render_p50_ms = percentile_ms(&gpu_samples_ms, 0.50);
        let gpu_render_p95_ms = percentile_ms(&gpu_samples_ms, 0.95);
        let budget_ok =
            !samples_ms.is_empty() && opts.max_p95_ms.is_none_or(|budget| p95_ms <= budget);
        let gpu_budget_ok = !samples_ms.is_empty()
            && opts
                .max_gpu_p95_ms
                .is_none_or(|budget| gpu_render_p95_ms <= budget);
        let passed = bench_ok && !samples_ms.is_empty() && budget_ok && gpu_budget_ok;
        all_passed &= passed;
        let mut entry = serde_json::json!({
            "kind": "frame_benchmark",
            "frames": samples_ms.len(),
            "p50_ms": p50_ms,
            "p95_ms": p95_ms,
            "max_ms": max_ms,
            "mean_ms": mean_ms,
            "max_p95_ms": opts.max_p95_ms,
            "max_gpu_p95_ms": opts.max_gpu_p95_ms,
            "passed": passed,
        });
        if opts.gpu_probe {
            entry["gpu_p50_ms"] = serde_json::json!(p50_ms);
            entry["gpu_p95_ms"] = serde_json::json!(p95_ms);
            entry["gpu_max_ms"] = serde_json::json!(max_ms);
            entry["record_p50_ms"] = serde_json::json!(percentile_ms(&record_samples_ms, 0.50));
            entry["gpu_render_p50_ms"] = serde_json::json!(gpu_render_p50_ms);
            entry["gpu_render_p95_ms"] = serde_json::json!(gpu_render_p95_ms);
            entry["timing_scope"] = serde_json::json!(
                "wgpu + Vello offscreen render (persistent pipeline, no readback)"
            );
        }
        assertions.push(entry);
    }

    // Keep the failing assertion kinds separate from the pass/fail bit: the
    // CLI uses them to say *which* audit failed instead of blaming an
    // unrelated visual-regression budget.
    let failed_kinds = assertions
        .iter()
        .filter(|assertion| {
            assertion.get("passed").and_then(serde_json::Value::as_bool) == Some(false)
        })
        .filter_map(|assertion| {
            assertion
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    Ok((
        serde_json::json!({
            "missing_glyphs": missing_glyphs,
            "quality_assertions": assertions,
            "contrast_audit": contrast_json,
            "a11y_audit": a11y_json,
        }),
        all_passed,
        failed_kinds,
    ))
}

fn percentile_ms(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_scroll_dir_saves_per_step_pngs_with_offsets() {
        let source = r#"
app ScrollSweepProbe {
  window { title: "Scroll sweep" size: 320, 200 min_size: 240, 160 }
  view {
    ScrollView(120) {
      VStack(spacing: 30) {
        Text("Row 1") Text("Row 2") Text("Row 3") Text("Row 4")
        Text("Row 5") Text("Row 6") Text("Row 7") Text("Row 8")
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("scroll_sweep_test.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 320,
            height: 200,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let report = harness.measurement_report().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "ame_sweep_scroll_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let opts = QualityAuditOptions {
            sweep_scroll: true,
            ..Default::default()
        };
        let (json, passed, _) = evaluate_frame(
            &mut harness,
            &report,
            None,
            &opts,
            viewport,
            1.0,
            Some(&dir),
        )
        .unwrap();
        assert!(passed);
        let sweep = &json["quality_assertions"][0];
        assert_eq!(sweep["kind"], "scroll_sweep");
        let snapshots = sweep["snapshots"].as_array().unwrap();
        assert!(snapshots.len() >= 2);
        assert_eq!(snapshots[0]["step"], 0);
        assert_eq!(snapshots[0]["offset_y"], 0.0);
        assert_eq!(snapshots[0]["viewport"], serde_json::json!([320, 200]));
        assert_eq!(snapshots[0]["scale_factor"], 1.0);
        let first_path = std::path::Path::new(snapshots[0]["path"].as_str().unwrap());
        let second_path = std::path::Path::new(snapshots[1]["path"].as_str().unwrap());
        assert!(first_path.exists());
        assert!(second_path.exists());
        assert!(snapshots[1]["offset_y"].as_f64().unwrap() > 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sweep_scroll_all_and_selector_audits_multiple_and_nested_scroll_views() {
        let source = r#"
app NestedScrollProbe {
  window { title: "Nested scroll probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  view {
    HStack(spacing: 8) {
      ScrollView(160) {
        VStack(spacing: 30) {
          Text("Left 1") Text("Left 2") Text("Left 3") Text("Left 4")
          Text("Left 5") Text("Left 6") Text("Left 7") Text("Left 8")
        }
      }
      ScrollView(160) {
        VStack(spacing: 30) {
          Text("Right 1") Text("Right 2") Text("Right 3") Text("Right 4")
          Text("Right 5") Text("Right 6") Text("Right 7") Text("Right 8")
        }
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("nested_scroll_probe.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 640,
            height: 480,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let report = harness.measurement_report().unwrap();

        let opts_all = QualityAuditOptions {
            sweep_scroll: true,
            sweep_scroll_selectors: vec!["all".into()],
            assert_scroll_isolated: true,
            ..Default::default()
        };
        let (json_all, passed_all, _) =
            evaluate_frame(&mut harness, &report, None, &opts_all, viewport, 1.0, None).unwrap();
        assert!(passed_all, "all scroll audit failed: {json_all}");
        let containers = json_all["quality_assertions"][0]["containers"]
            .as_array()
            .unwrap();
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0]["viewport"], serde_json::json!([640, 480]));
        assert_eq!(containers[0]["positions"].as_array().unwrap().len(), 3);
        assert_eq!(containers[0]["positions"][0]["position"], "top");
        assert_eq!(containers[0]["positions"][1]["position"], "middle");
        assert_eq!(containers[0]["positions"][2]["position"], "bottom");

        let opts_left = QualityAuditOptions {
            sweep_scroll: true,
            sweep_scroll_selectors: vec!["Left 1".into()],
            assert_scroll_isolated: true,
            ..Default::default()
        };
        let (json_left, passed_left, _) =
            evaluate_frame(&mut harness, &report, None, &opts_left, viewport, 1.0, None).unwrap();
        assert!(passed_left);
        let left_containers = json_left["quality_assertions"][0]["containers"]
            .as_array()
            .unwrap();
        assert_eq!(left_containers.len(), 1);
        assert_eq!(left_containers[0]["container_selector"], "Left 1");
    }

    #[test]
    fn sweep_scroll_nested_scroll_views_track_parent_and_isolation() {
        let source = r#"
app DeepNestedScroll {
  window { title: "Deep nested scroll" size: 480, 400 min_size: 320, 240 }
  view {
    ScrollView(300) {
      VStack(spacing: 20) {
        Text("Outer Header")
        ScrollView(120) {
          VStack(spacing: 28) {
            Text("Inner 1") Text("Inner 2") Text("Inner 3")
            Text("Inner 4") Text("Inner 5") Text("Inner 6")
          }
        }
        Text("Outer Footer 1")
        Text("Outer Footer 2")
        Text("Outer Footer 3")
        Text("Outer Footer 4")
        Text("Outer Footer 5")
        Text("Outer Footer 6")
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("deep_nested.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 480,
            height: 400,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let report = harness.measurement_report().unwrap();

        let opts = QualityAuditOptions {
            sweep_scroll: true,
            sweep_scroll_selectors: vec!["Inner 1".into()],
            assert_scroll_isolated: true,
            ..Default::default()
        };
        let (json, passed, _) =
            evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
        let c = &json["quality_assertions"][0]["containers"][0];
        assert_eq!(c["container_selector"], "Inner 1");
        assert_eq!(c["is_nested"], serde_json::json!(true));
        assert!(c["parent_selector"].as_str().is_some());
        assert!(passed, "nested scroll isolation failed: {json}");
    }

    #[test]
    fn probe_motion_and_microinteractions_parse_flags_and_emit_reports() {
        let mut opts = QualityAuditOptions::default();
        assert!(is_boolean_flag("--probe-motion"));
        assert!(is_boolean_flag("--probe-microinteractions"));
        let out_dir = std::env::temp_dir().join("amec_motion_probe_test");
        let _ = std::fs::remove_dir_all(&out_dir);
        assert!(parse_flag("--probe-motion-frames", "6", &mut opts).unwrap());
        assert!(
            parse_flag(
                "--probe-motion-out-dir",
                out_dir.to_str().unwrap(),
                &mut opts
            )
            .unwrap()
        );
        assert!(parse_flag("--max-gpu-p95-ms", "12.5", &mut opts).unwrap());
        assert!(parse_flag("--probe-microinteractions", "true", &mut opts).unwrap());
        assert_eq!(opts.probe_motion_frames, Some(6));
        assert_eq!(opts.max_gpu_p95_ms, Some(12.5));
        assert!(opts.probe_motion);
        assert!(opts.probe_microinteractions);

        let source = r#"
app MotionAndMicroProbe {
  window { title: "Probe" size: 320, 200 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      Card { Text("Card body") }
      Button("Trigger") {}
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("motion_micro_probe.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 320,
            height: 200,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let report = harness.measurement_report().unwrap();
        let (json, passed, _) =
            evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
        assert!(passed, "motion+microinteractions probe failed: {json}");
        let list = json["quality_assertions"].as_array().unwrap();
        let motion = list.iter().find(|a| a["kind"] == "motion_probe").unwrap();
        assert_eq!(motion["frames_stepped"], 6);
        assert_eq!(motion["timeline"].as_array().unwrap().len(), 7);
        assert_eq!(motion["step_ms"], 16.667);
        assert_eq!(motion["saved_frames"].as_array().unwrap().len(), 7);
        let _ = std::fs::remove_dir_all(&out_dir);
        let micro = list
            .iter()
            .find(|a| a["kind"] == "microinteractions_probe")
            .unwrap();
        assert!(micro["targets_checked"].as_u64().unwrap() >= 1);
        assert_eq!(micro["layout_jitter_violations"], 0);
        assert!(micro.get("press_feedback_count").is_some());
        assert!(micro.get("focus_feedback_count").is_some());
    }
    #[test]
    fn media_ink_scroll_dead_space_and_selection_contrast_audits() {
        let source = r##"
app AmecAuditGapsProbe {
  theme {
    mode: dark;
    selection: "#F28B3C";
  }
  window { title: "Audit Gaps Probe" size: 640, 480 min_size: 320, 240 }
  bind query: String = "日本語テスト文字列";
  view {
    VStack(spacing: 12) {
      TextField(query, "入力...")
      ScrollView(100) {
        VStack(spacing: 24) {
          Text("Item 1") Text("Item 2") Text("Item 3")
          Text("Item 4") Text("Item 5") Text("Item 6")
        }
      }
    }
  }
}
"##;
        let runtime = ame_ui::lang::compile("audit_gaps_probe.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 640,
            height: 480,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 2.0).unwrap();
        let report = harness.measurement_report().unwrap();
        let img = harness.capture_snapshot().unwrap();

        let opts = QualityAuditOptions {
            assert_media_ink: true,
            assert_no_scroll_dead_space: true,
            assert_selection_contrast: true,
            probe_ime: true,
            ..Default::default()
        };
        let (json, passed, failed) = evaluate_frame(
            &mut harness,
            &report,
            Some(&img),
            &opts,
            viewport,
            2.0,
            None,
        )
        .unwrap();
        assert!(
            !passed,
            "expected audit gaps probe to catch scroll_dead_space: {json}"
        );
        assert!(
            failed.contains(&"scroll_dead_space".to_owned()),
            "fixed ScrollView(100) with spare height must fail scroll_dead_space: {json}"
        );
        let list = json["quality_assertions"].as_array().unwrap();
        let ime = list.iter().find(|a| a["kind"] == "ime_probe").unwrap();
        assert_eq!(
            ime["retina_coord_ok"],
            serde_json::json!(true),
            "Retina 2x coord check must pass: {ime}"
        );
        assert_eq!(
            ime["mid_insert_ok"],
            serde_json::json!(true),
            "mid-text IME insertion must pass: {ime}"
        );
        assert_eq!(
            ime["post_commit_esc_bs_ok"],
            serde_json::json!(true),
            "post-commit Esc+Backspace must pass: {ime}"
        );

        // Opaque #F28B3C selection on dark theme text must fail WCAG contrast.
        let mut bad_theme = ame_ui::theme::Theme::dark();
        bad_theme.selection = vello::peniko::Color::from_rgb8(0xF2, 0x8B, 0x3C);
        let sel_bad = visual_gap_audits::audit_selection_contrast(&bad_theme, 4.5);
        assert_eq!(
            sel_bad["passed"],
            serde_json::json!(false),
            "opaque #F28B3C selection must fail: {sel_bad}"
        );

        // Blank synthetic SVG box must be flagged by audit_media_ink.
        let blank_img = image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 20, 24, 255]));
        let mut svg_report = report.clone();
        svg_report.scale_factor = 1.0;
        svg_report.nodes = vec![ame_ui::testing::HeadlessNodeMeasurement {
            id: ame_ui::view::ViewId(99),
            identity: Default::default(),
            kind: "svg".into(),
            label: Some("empty_icon".into()),
            input_text: None,
            accessibility_name: None,
            geometry: Some(ame_ui::testing::LayoutMetrics {
                bounds: [10.0, 10.0, 20.0, 20.0],
                center: [20.0, 20.0],
                parent_bounds: None,
                parent_center_delta: None,
                alignment_reference_bounds: None,
                alignment_center_delta: None,
            }),
            visual_bounds: Some([10.0, 10.0, 20.0, 20.0]),
            animation: None,
            animation_progress: None,
            adaptive_grid: None,
            text_baseline: None,
            paint_centered: false,
        }];
        let media = visual_gap_audits::audit_media_ink(&blank_img, &svg_report);
        assert_eq!(media["checked_media"], 1);
        assert_eq!(media["blank_media_count"], 1);
        assert_eq!(media["passed"], serde_json::json!(false));
    }

    #[test]
    fn ellipsis_multiline_and_modal_occlusion_audits() {
        let mut opts = QualityAuditOptions::default();
        assert!(is_boolean_flag("--assert-no-ellipsis"));
        assert!(is_boolean_flag("--assert-no-unexpected-multiline"));
        assert!(is_boolean_flag("--audit-modal-occlusion"));
        assert!(parse_flag("--assert-no-ellipsis", "true", &mut opts).unwrap());
        assert!(parse_flag("--max-unexpected-multiline", "0", &mut opts).unwrap());
        assert!(parse_flag("--audit-modal-occlusion", "true", &mut opts).unwrap());
        assert!(opts.assert_no_ellipsis);
        assert_eq!(opts.max_unexpected_multiline, Some(0));
        assert!(opts.audit_modal_occlusion);

        let source = r#"
app ModalAndEllipsisAuditProbe {
  theme dark;
  window { title: "Audit Probe" size: 480, 320 min_size: 320, 240 }
  bind modal_open: Bool = true;
  action noop {}
  material GlassCard { kind: liquid_glass specular_border: 24 elevation: 16 }
  view {
    Modal(is_open: modal_open, on_close: noop) {
      base: Center {
        VStack(spacing: 8) {
          Text("Background text behind modal")
          Caption("Very long background caption content behind modal card")
        }
      }
      content: Center {
        MaxWidth(400) {
          Card(hover_strength: 0.0, hover_elevation: 0.0) {
            Padding(16) {
              VStack(spacing: 12) {
                Text("Unsaved changes", size: 18)
                Caption("Save before closing.")
                HStack(spacing: 8) {
                  Spacer
                  Button("Cancel", action: noop, tone: secondary)
                  Button("Save", action: noop, tone: primary)
                }
              }
            }
          }.material(GlassCard)
        }
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("quality_probe.ame", source).unwrap();
        let viewport = ame_ui::app::Viewport {
            width: 480,
            height: 320,
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0).unwrap();
        let report = harness.measurement_report().unwrap();

        let (json, _passed, _failed) =
            evaluate_frame(&mut harness, &report, None, &opts, viewport, 1.0, None).unwrap();
        let list = json["quality_assertions"].as_array().unwrap();
        let ellipsis = list.iter().find(|a| a["kind"] == "no_ellipsis").unwrap();
        assert!(ellipsis["checked_nodes"].as_u64().unwrap() >= 1);
        let multiline = list
            .iter()
            .find(|a| a["kind"] == "unexpected_multiline_labels")
            .unwrap();
        assert!(multiline["checked_nodes"].as_u64().unwrap() >= 1);
        let modal = list
            .iter()
            .find(|a| a["kind"] == "modal_occlusion")
            .unwrap();
        assert_eq!(modal["overlay_count"], 1);
        assert!(modal["checked_cards"].as_u64().unwrap() >= 1);
        assert_eq!(
            modal["passed"],
            serde_json::json!(false),
            "expected glass card over bg text to fail modal_occlusion: {modal}"
        );
    }
}
