#[path = "annotate.rs"]
pub(super) mod annotate;
#[path = "microinteractions_probe.rs"]
pub(super) mod microinteractions_probe;
#[path = "motion_probe.rs"]
pub(super) mod motion_probe;
#[path = "snapshot_state.rs"]
pub(super) mod snapshot_state;
#[path = "sweep_scroll_audit.rs"]
pub(super) mod sweep_scroll_audit;
#[path = "touch_target_audit.rs"]
mod touch_target_audit;
#[path = "visual_gap_audits.rs"]
pub(super) mod visual_gap_audits;

use ame_ui::testing::{
    HeadlessMeasurementReport, UiTestHarness, audit_text_contrast_with_occluded,
    occluded_overlay_node_ids,
};

#[derive(Debug, Clone, PartialEq)]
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
    pub(crate) touch_target_min_dp: f32,
    pub(crate) probe_ime: bool,
    pub(crate) ime_field: Option<String>,
    pub(crate) probe_render_parity: bool,
    pub(crate) probe_production: bool,
    pub(crate) bench_frames: Option<usize>,
    pub(crate) bench_interaction: bool,
    pub(crate) sweep_focus: bool,
    pub(crate) max_p95_ms: Option<f64>,
    pub(crate) max_gpu_p95_ms: Option<f64>,
    /// Active interaction timings collected by `--bench-interaction`.
    pub(crate) bench_interaction_samples: Vec<f64>,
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
    pub(crate) annotate_path: Option<std::path::PathBuf>,
    pub(crate) snapshot_state: Option<snapshot_state::SnapshotStateSpec>,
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
            touch_target_min_dp: 44.0,
            probe_ime: false,
            ime_field: None,
            probe_render_parity: false,
            probe_production: false,
            bench_frames: None,
            bench_interaction: false,
            sweep_focus: false,
            max_p95_ms: None,
            max_gpu_p95_ms: None,
            bench_interaction_samples: Vec::new(),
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
            annotate_path: None,
            snapshot_state: None,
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
        "--min-touch-target" => {
            let dp: f32 = value
                .parse()
                .map_err(|_| "min touch target must be a positive number")?;
            if !dp.is_finite() || dp <= 0.0 {
                return Err("min touch target must be > 0".into());
            }
            opts.touch_target_min_dp = dp;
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
        "--ime-field" => {
            if value.trim().is_empty() {
                return Err("--ime-field requires a non-empty label or placeholder".into());
            }
            opts.ime_field = Some(value.to_owned());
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
        "--annotate" => {
            if value.trim().is_empty() {
                return Err("--annotate requires a non-empty PNG output path".into());
            }
            opts.annotate_path = Some(std::path::PathBuf::from(value));
            Ok(true)
        }
        "--snapshot-state" => {
            opts.snapshot_state = Some(snapshot_state::parse(value)?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn no_jitter_assertion(
    report: &HeadlessMeasurementReport,
    next_report: Result<HeadlessMeasurementReport, String>,
) -> (serde_json::Value, bool) {
    match next_report {
        Ok(next_report) => {
            let mut shifted_nodes = 0usize;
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
            let passed = shifted_nodes == 0;
            (
                serde_json::json!({
                    "kind": "no_jitter",
                    "shifted_nodes": shifted_nodes,
                    "passed": passed,
                }),
                passed,
            )
        }
        Err(error) => (
            serde_json::json!({
                "kind": "no_jitter",
                "passed": false,
                "error": error,
            }),
            false,
        ),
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
    if let Some(max_low) = opts.max_low_contrast_texts {
        if let Some(image) = snapshot_image {
            let occluded = occluded_overlay_node_ids(harness.tree(), report);
            let audit = audit_text_contrast_with_occluded(
                image,
                report,
                opts.min_contrast_ratio,
                &occluded,
            );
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
        } else {
            all_passed = false;
            assertions.push(serde_json::json!({
                "kind": "text_contrast",
                "maximum": max_low,
                "required_ratio": opts.min_contrast_ratio,
                "passed": false,
                "error": "text contrast audit requires a captured snapshot",
            }));
        }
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
        let (assertion, passed) = no_jitter_assertion(
            report,
            harness
                .measurement_report()
                .map_err(|error| error.to_string()),
        );
        all_passed &= passed;
        assertions.push(assertion);
    }

    // Run render parity before mutating audits (sweep_scroll, sweep_focus, probe_ime)
    // so CPU/GPU snapshots compare the clean baseline matching `report` (#680).
    if opts.probe_render_parity {
        let probe = crate::measure_render_parity::probe_render_parity(harness, report);
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    }

    let has_scroll = report
        .nodes
        .iter()
        .any(|n| matches!(n.kind.as_str(), "scroll_view" | "virtual_list"));
    if opts.probe_production && !opts.sweep_scroll && !has_scroll {
        assertions.push(serde_json::json!({
            "kind": "sweep_scroll",
            "skipped": true,
            "reason": "no scrollable view in view tree",
            "passed": true,
        }));
    }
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
        let skipped = forward_len == 0;
        if !skipped {
            for _ in 0..forward_len.min(64) {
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
        }
        let _ = harness.restore_focus_state(initial_snapshot);
        let (all_focus_rings_visible, passed) = focus_sweep_verdict(
            skipped,
            probe_passed,
            dead_stops,
            &focus_ring_visual_changes,
        );
        all_passed &= passed;
        let audit = FocusSweepAudit {
            kind: "focus_sweep",
            forward: &probe_json["forward"],
            reverse: &probe_json["reverse"],
            forward_wraps: &probe_json["forward_wraps"],
            reverse_wraps: &probe_json["reverse_wraps"],
            wraps: probe_json["forward_wraps"].as_bool() == Some(true)
                && probe_json["reverse_wraps"].as_bool() == Some(true),
            disabled_or_hidden_included: &probe_json["disabled_or_hidden_included"],
            dead_stops,
            focus_ring_visual_changes,
            all_focus_rings_visible,
            skipped,
            skip_reason: if skipped {
                Some("no focusable controls in view")
            } else {
                None
            },
            passed,
        };
        assertions.push(serde_json::to_value(&audit).map_err(|error| error.to_string())?);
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
        let occluded = occluded_overlay_node_ids(harness.tree(), report);
        let (passed, assertion) = touch_target_audit::evaluate_measured_touch_targets(
            &report.nodes,
            &occluded,
            opts.touch_target_min_dp,
        );
        all_passed &= passed;
        assertions.push(assertion);
    }

    let has_text_input = report.nodes.iter().any(|n| {
        matches!(n.kind.as_str(), "text_field" | "text_area")
            && n.geometry.is_some()
            && crate::measure_ime_assertions::is_ime_editable_text_node(harness.tree(), n.id)
    });
    if opts.probe_ime || (opts.probe_production && has_text_input) {
        let probe = crate::measure_ime_assertions::probe_ime_round_trip(
            harness,
            report,
            opts.ime_field.as_deref(),
        );
        let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
        all_passed &= passed;
        assertions.push(probe);
    } else if opts.probe_production {
        assertions.push(serde_json::json!({
            "kind": "ime_probe",
            "skipped": true,
            "reason": "no editable text_field or text_area in view tree",
            "passed": true,
        }));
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

    if opts.assert_media_ink {
        if let Some(image) = snapshot_image {
            let probe = visual_gap_audits::audit_media_ink(image, report);
            let passed = probe.get("passed").and_then(serde_json::Value::as_bool) == Some(true);
            all_passed &= passed;
            assertions.push(probe);
        } else {
            all_passed = false;
            assertions.push(serde_json::json!({
                "kind": "media_ink",
                "passed": false,
                "error": "media-ink audit requires a captured snapshot",
            }));
        }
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

    if let Some(path) = &opts.annotate_path {
        let image = snapshot_image.ok_or("--annotate requires a captured snapshot")?;
        let entry = annotate::write_annotated_overlay(image, report, scale, path)?;
        assertions.push(entry);
    }

    if opts.bench_interaction && (!opts.bench_interaction_samples.is_empty() || !opts.sweep_scroll)
    {
        let mut samples_ms = opts.bench_interaction_samples.clone();
        samples_ms.sort_by(f64::total_cmp);
        let p50_ms = percentile_ms(&samples_ms, 0.50);
        let p95_ms = percentile_ms(&samples_ms, 0.95);
        let max_ms = samples_ms.last().copied().unwrap_or(0.0);
        let mean_ms = if samples_ms.is_empty() {
            0.0
        } else {
            samples_ms.iter().sum::<f64>() / samples_ms.len() as f64
        };
        let budget_ok = opts.max_p95_ms.is_none_or(|budget| p95_ms <= budget);
        let passed = !samples_ms.is_empty() && budget_ok;
        all_passed &= passed;
        assertions.push(serde_json::json!({
            "kind": "interaction_benchmark",
            "samples": samples_ms.len(),
            "p50_ms": p50_ms,
            "p95_ms": p95_ms,
            "max_ms": max_ms,
            "mean_ms": mean_ms,
            "max_p95_ms": opts.max_p95_ms,
            "passed": passed,
        }));
    }

    if let Some(frames) = opts.bench_frames {
        let mut samples_ms = Vec::with_capacity(frames);
        let mut layout_samples_ms = Vec::with_capacity(frames);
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
                layout_samples_ms.push(sample.layout_ms);
                record_samples_ms.push(sample.record_ms);
                gpu_samples_ms.push(sample.gpu_ms);
            }
        }
        let (entry, passed) = frame_benchmark_assertion(
            &mut samples_ms,
            &mut layout_samples_ms,
            &mut record_samples_ms,
            &mut gpu_samples_ms,
            opts,
            bench_ok,
        );
        all_passed &= passed;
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

#[derive(serde::Serialize)]
struct FocusSweepAudit<'a> {
    kind: &'static str,
    forward: &'a serde_json::Value,
    reverse: &'a serde_json::Value,
    forward_wraps: &'a serde_json::Value,
    reverse_wraps: &'a serde_json::Value,
    wraps: bool,
    disabled_or_hidden_included: &'a serde_json::Value,
    dead_stops: usize,
    focus_ring_visual_changes: Vec<f64>,
    all_focus_rings_visible: bool,
    skipped: bool,
    skip_reason: Option<&'static str>,
    passed: bool,
}

fn focus_sweep_verdict(
    skipped: bool,
    probe_passed: bool,
    dead_stops: usize,
    visual_changes: &[f64],
) -> (bool, bool) {
    let all_focus_rings_visible =
        skipped || (!visual_changes.is_empty() && visual_changes.iter().all(|ratio| *ratio > 0.0));
    let passed = skipped || (probe_passed && dead_stops == 0 && all_focus_rings_visible);
    (all_focus_rings_visible, passed)
}

fn frame_benchmark_assertion(
    samples_ms: &mut [f64],
    layout_samples_ms: &mut [f64],
    record_samples_ms: &mut [f64],
    gpu_samples_ms: &mut [f64],
    opts: &QualityAuditOptions,
    bench_ok: bool,
) -> (serde_json::Value, bool) {
    samples_ms.sort_by(f64::total_cmp);
    layout_samples_ms.sort_by(f64::total_cmp);
    record_samples_ms.sort_by(f64::total_cmp);
    gpu_samples_ms.sort_by(f64::total_cmp);
    let p50_ms = percentile_ms(samples_ms, 0.50);
    let p95_ms = percentile_ms(samples_ms, 0.95);
    let max_ms = samples_ms.last().copied().unwrap_or(0.0);
    let mean_ms = if samples_ms.is_empty() {
        0.0
    } else {
        samples_ms.iter().sum::<f64>() / samples_ms.len() as f64
    };
    let gpu_render_p50_ms = percentile_ms(gpu_samples_ms, 0.50);
    let gpu_render_p95_ms = percentile_ms(gpu_samples_ms, 0.95);
    let gpu_render_max_ms = gpu_samples_ms.last().copied().unwrap_or(0.0);
    let budget_ok = !samples_ms.is_empty() && opts.max_p95_ms.is_none_or(|budget| p95_ms <= budget);
    let gpu_budget_ok = !samples_ms.is_empty()
        && opts
            .max_gpu_p95_ms
            .is_none_or(|budget| gpu_render_p95_ms <= budget);
    let passed = bench_ok && !samples_ms.is_empty() && budget_ok && gpu_budget_ok;
    let mut entry = serde_json::json!({
        "kind": "frame_benchmark",
        "frames": samples_ms.len(),
        "p50_ms": p50_ms,
        "p95_ms": p95_ms,
        "max_ms": max_ms,
        "mean_ms": mean_ms,
        "layout_p50_ms": percentile_ms(layout_samples_ms, 0.50),
        "layout_p95_ms": percentile_ms(layout_samples_ms, 0.95),
        "paint_p50_ms": percentile_ms(record_samples_ms, 0.50),
        "paint_p95_ms": percentile_ms(record_samples_ms, 0.95),
        "raster_p50_ms": percentile_ms(gpu_samples_ms, 0.50),
        "raster_p95_ms": percentile_ms(gpu_samples_ms, 0.95),
        "max_p95_ms": opts.max_p95_ms,
        "max_gpu_p95_ms": opts.max_gpu_p95_ms,
        "passed": passed,
    });
    if opts.gpu_probe {
        entry["gpu_p50_ms"] = serde_json::json!(gpu_render_p50_ms);
        entry["gpu_p95_ms"] = serde_json::json!(gpu_render_p95_ms);
        entry["gpu_max_ms"] = serde_json::json!(gpu_render_max_ms);
        entry["record_p50_ms"] = serde_json::json!(percentile_ms(record_samples_ms, 0.50));
        entry["gpu_render_p50_ms"] = serde_json::json!(gpu_render_p50_ms);
        entry["gpu_render_p95_ms"] = serde_json::json!(gpu_render_p95_ms);
        entry["timing_scope"] =
            serde_json::json!("wgpu + Vello offscreen render (persistent pipeline, no readback)");
    }
    (entry, passed)
}

fn percentile_ms(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
#[path = "quality_audits/tests.rs"]
mod tests;
