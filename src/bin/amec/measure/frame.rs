use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_frame(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    viewport: ame_ui::app::Viewport,
    scale: f32,
    sample_ms: Option<u64>,
    snapshot_path: &Option<PathBuf>,
    sweep_scroll_dir: Option<&std::path::Path>,
    full_page: bool,
    baseline_path: &Option<PathBuf>,
    baseline_masks: &[String],
    approve_baseline_path: &Option<PathBuf>,
    diff_path: &Option<PathBuf>,
    pixel_threshold: u8,
    max_changed_ratio: f64,
    centering_requests: &[CenteringRequest],
    center_tolerance: f32,
    bounds_requests: &[BoundsRequest],
    bounds_tolerance: f32,
    region_color_requests: &[RegionColorRequest],
    text_requests: &[TextRequest],
    text_assertion_failed: &mut bool,
    focus_requests: &[FocusRequest],
    focus_assertion_failed: &mut bool,
    probe_focus_order: bool,
    focus_order_expectations: &[focus_order::FocusOrderExpectation],
    focus_order_failed: &mut bool,
    target_state_requests: &[TargetStateRequest],
    target_state_assertion_failed: &mut bool,
    state_requests: &[StateRequest],
    state_assertion_failed: &mut bool,
    size_range_requests: &[SizeRangeRequest],
    size_range_failed: &mut bool,
    alignment_requests: &[AlignmentRequest],
    overlap_requests: &[OverlapRequest],
    gap_requests: &[GapRequest],
    visual_alignment_requests: &[AlignmentRequest],
    alignment_tolerance: f32,
    overlap_tolerance: f32,
    gap_tolerance: f32,
    alignment_failed: &mut bool,
    overlap_failed: &mut bool,
    gap_failed: &mut bool,
    ink_centered_labels: &[String],
    ink_layout_centered_labels: &[String],
    ink_center_tolerance: f32,
    visual_center_labels: &[String],
    visual_center_layout_labels: &[String],
    visual_center_tolerance: f32,
    visual_center_failed: &mut bool,
    regression_failed: &mut bool,
    centering_failed: &mut bool,
    bounds_failed: &mut bool,
    region_color_failed: &mut bool,
    max_overflows: Option<usize>,
    max_clipped_text_pixels: Option<u64>,
    quality_options: &QualityAuditOptions,
    no_overflow_labels: &[String],
    no_clip_labels: &[String],
    overflow_budget_failed: &mut bool,
    overflow_assertion_failed: &mut bool,
    paint_clip_assertion_failed: &mut bool,
    text_clip_budget_failed: &mut bool,
) -> Result<serde_json::Value, String> {
    let report_started = std::time::Instant::now();
    let report = harness
        .measurement_report()
        .map_err(|error| error.to_string())?;
    let (center_assertions, center_matches) =
        centered_assertions(&report, centering_requests, center_tolerance);
    let (bounds_assertions, bounds_match) =
        bounds_assertions(&report, bounds_requests, bounds_tolerance);
    *bounds_failed |= !bounds_match;
    let (text_assertions, text_matches) = visible_text_assertions(&report, text_requests);
    *text_assertion_failed |= !text_matches;
    let focused_identity = harness.focused_node_identity();
    let (focus_assertions, focus_matches) =
        focus_assertions(&report, focused_identity.as_ref(), focus_requests);
    *focus_assertion_failed |= !focus_matches;
    let focus_order_probe = if probe_focus_order {
        let (probe, passed) = focus_order::probe_focus_order(harness, focus_order_expectations)?;
        *focus_order_failed |= !passed;
        probe
    } else {
        serde_json::Value::Null
    };
    let (target_state_assertions, target_state_matches) = if target_state_requests.is_empty() {
        (Vec::new(), true)
    } else {
        let targets = crate::agent_cli::collect_targets_with_state(
            harness.tree(),
            scale,
            "",
            true,
            |id| harness.layout_bounds(id),
            |id| Some(harness.is_focusable(id)),
        );
        target_state_assertions(&targets, target_state_requests)
    };
    *target_state_assertion_failed |= !target_state_matches;
    let state_values = state_requests
        .iter()
        .map(|request| (request.name.clone(), harness.state_json(&request.name)))
        .collect::<std::collections::HashMap<_, _>>();
    let (state_assertions, state_matches) = state_assertions(&state_values, state_requests);
    *state_assertion_failed |= !state_matches;
    let (size_range_assertions, size_range_matches) =
        size_range_assertions(&report, size_range_requests);
    *size_range_failed |= !size_range_matches;
    let (alignment_assertions, alignment_matches) =
        aligned_assertions(&report, alignment_requests, alignment_tolerance);
    *alignment_failed |= !alignment_matches;
    let (overlap_assertions, no_overlap_matches) =
        no_overlap_assertions(&report, overlap_requests, overlap_tolerance);
    *overlap_failed |= !no_overlap_matches;
    let (gap_assertions, gap_matches) = gap_assertions(&report, gap_requests, gap_tolerance);
    *gap_failed |= !gap_matches;
    let (ink_center_assertions, ink_center_matches) =
        ink_centered_assertions(&report, ink_centered_labels, ink_center_tolerance);
    let (ink_layout_center_assertions, ink_layout_center_matches) =
        ink_layout_centered_assertions(&report, ink_layout_centered_labels, ink_center_tolerance);
    *centering_failed |= !center_matches || !ink_center_matches || !ink_layout_center_matches;
    let mut visual_alignment_assertions = Vec::new();
    let mut visual_alignment_targets = Vec::new();
    for request in visual_alignment_requests {
        let first = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.first_label.as_str()))
            .collect::<Vec<_>>();
        let second = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.second_label.as_str()))
            .collect::<Vec<_>>();
        if let ([first], [second]) = (first.as_slice(), second.as_slice()) {
            visual_alignment_targets.push((request, first.id, second.id));
        } else {
            visual_alignment_assertions.push(serde_json::json!({
                "first_label": request.first_label,
                "second_label": request.second_label,
                "axis": request.axis.as_str(),
                "found_counts": [first.len(), second.len()],
                "aligned": false,
                "passed": false,
                "tolerance_px": alignment_tolerance,
                "coordinate_space": "physical_pixels",
            }));
            *alignment_failed = true;
        }
    }
    let mut visual_center_assertions = Vec::new();
    let mut visual_targets = Vec::new();
    for (label, in_layout) in visual_center_labels
        .iter()
        .map(|label| (label, false))
        .chain(
            visual_center_layout_labels
                .iter()
                .map(|label| (label, true)),
        )
    {
        let candidates = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label.as_str()))
            .collect::<Vec<_>>();
        if let [node] = candidates.as_slice() {
            visual_targets.push((label, node.id, in_layout));
        } else {
            visual_center_assertions.push(serde_json::json!({
                "label": label,
                "node": null,
                "found_count": candidates.len(),
                "centered": false,
                "centered_in_layout": false,
                "passed": false,
                "reference": if in_layout { "nearest_layout_container" } else { "node_bounds" },
                "tolerance_px": visual_center_tolerance,
                "coordinate_space": "physical_pixels",
            }));
            *visual_center_failed = true;
        }
    }
    let visual_center_target_count = visual_targets.len();
    let mut visual_metric_ids = visual_targets
        .iter()
        .map(|(_, id, _)| *id)
        .collect::<Vec<_>>();
    visual_metric_ids.extend(
        visual_alignment_targets
            .iter()
            .flat_map(|(_, first, second)| [*first, *second]),
    );
    let visual_measurements = if visual_metric_ids.is_empty() {
        Vec::new()
    } else {
        harness
            .visual_mass_metrics_many(&visual_metric_ids)
            .map_err(|error| error.to_string())?
    };
    for ((label, id, in_layout), measurement) in visual_targets
        .into_iter()
        .zip(&visual_measurements[..visual_center_target_count])
    {
        let centered = measurement.center_delta_px.is_some_and(|delta| {
            delta[0].abs() <= visual_center_tolerance && delta[1].abs() <= visual_center_tolerance
        });
        let centered_in_layout = measurement.alignment_center_delta_px.is_some_and(|delta| {
            delta[0].abs() <= visual_center_tolerance && delta[1].abs() <= visual_center_tolerance
        });
        let passed = if in_layout {
            centered_in_layout
        } else {
            centered
        };
        *visual_center_failed |= !passed;
        visual_center_assertions.push(serde_json::json!({
            "label": label,
            "node": id,
            "centered": centered,
            "centered_in_layout": centered_in_layout,
            "passed": passed,
            "reference": if in_layout { "nearest_layout_container" } else { "node_bounds" },
            "bounds_px": measurement.bounds_px,
            "centroid_px": measurement.centroid_px,
            "center_delta_px": measurement.center_delta_px,
            "alignment_reference_bounds_px": measurement.alignment_reference_bounds_px,
            "alignment_center_delta_px": measurement.alignment_center_delta_px,
            "contrast_mass": measurement.contrast_mass,
            "contributing_pixels": measurement.contributing_pixels,
            "tolerance_px": visual_center_tolerance,
            "coordinate_space": "physical_pixels",
        }));
    }
    for ((request, first_id, second_id), pair) in visual_alignment_targets.into_iter().zip(
        visual_measurements[visual_center_target_count..]
            .as_chunks::<2>()
            .0,
    ) {
        let delta = pair[0]
            .centroid_px
            .zip(pair[1].centroid_px)
            .map(|(first, second)| [first[0] - second[0], first[1] - second[1]]);
        let aligned = delta.is_some_and(|delta| match request.axis {
            CenteringAxis::Both => {
                delta[0].abs() <= alignment_tolerance && delta[1].abs() <= alignment_tolerance
            }
            CenteringAxis::Horizontal => delta[0].abs() <= alignment_tolerance,
            CenteringAxis::Vertical => delta[1].abs() <= alignment_tolerance,
        });
        *alignment_failed |= !aligned;
        visual_alignment_assertions.push(serde_json::json!({
            "first_label": request.first_label,
            "second_label": request.second_label,
            "first_node": first_id,
            "second_node": second_id,
            "axis": request.axis.as_str(),
            "aligned": aligned,
            "passed": aligned,
            "centroid_delta_px": delta,
            "tolerance_px": alignment_tolerance,
            "coordinate_space": "physical_pixels",
        }));
    }
    let (layout_assertions, layout_matches, text_clip_matches) =
        layout_quality_assertions(&report, max_overflows, max_clipped_text_pixels);
    let (overflow_assertions, no_overflow_matches) =
        no_overflow_assertions(&report, no_overflow_labels);
    let (paint_clip_assertions, no_clip_matches) = no_clip_assertions(&report, no_clip_labels);
    *overflow_budget_failed |= !layout_matches;
    *overflow_assertion_failed |= !no_overflow_matches;
    *paint_clip_assertion_failed |= !no_clip_matches;
    *text_clip_budget_failed |= !text_clip_matches;
    let mut snapshot_result = None;
    let mut captured_image = None;
    if snapshot_path.is_some()
        || baseline_path.is_some()
        || approve_baseline_path.is_some()
        || quality_options.max_low_contrast_texts.is_some()
        || !region_color_requests.is_empty()
    {
        let image = if full_page {
            harness.capture_full_page_snapshot()
        } else {
            harness.capture_snapshot()
        }
        .map_err(|error| error.to_string())?;
        if let Some(path) = snapshot_path {
            let path = measurement_output_path(path, viewport, scale, sample_ms);
            ame_ui::testing::save_snapshot_png(&image, &path)?;
        }
        if let Some(path) = baseline_path {
            let path = measurement_output_path(path, viewport, scale, sample_ms);
            let expected = image::open(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?
                .to_rgba8();
            if baseline_masks.is_empty() {
                let diff = ame_ui::testing::compare_snapshots(&expected, &image, pixel_threshold)
                    .map_err(|error| error.to_string())?;
                let diff_output = diff_path
                    .as_ref()
                    .map(|path| {
                        let path = measurement_output_path(path, viewport, scale, sample_ms);
                        diff.image
                            .save(&path)
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        Ok::<_, String>(path.display().to_string())
                    })
                    .transpose()?;
                let matches = diff.matches(max_changed_ratio);
                *regression_failed |= !matches;
                snapshot_result = Some(serde_json::json!({
                    "baseline": path.display().to_string(),
                    "changed_pixels": diff.changed_pixels,
                    "total_pixels": diff.total_pixels,
                    "changed_ratio": diff.changed_ratio,
                    "changed_bounds": diff.bounds,
                    "pixel_threshold": pixel_threshold,
                    "max_changed_ratio": max_changed_ratio,
                    "matches": matches,
                    "diff_image": diff_output,
                }));
            } else {
                let (img_w, img_h) = image.dimensions();
                let resolved_masks = crate::baseline_mask::resolve_masks(
                    baseline_masks,
                    Some(&report),
                    scale,
                    img_w,
                    img_h,
                )?;
                let masked = crate::baseline_mask::compare_images_with_masks(
                    &expected,
                    &image,
                    pixel_threshold,
                    false,
                    &resolved_masks,
                )?;
                let diff_output = diff_path
                    .as_ref()
                    .map(|path| {
                        let path = measurement_output_path(path, viewport, scale, sample_ms);
                        masked
                            .diff_image
                            .save(&path)
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        Ok::<_, String>(path.display().to_string())
                    })
                    .transpose()?;
                let matches = masked.changed_ratio <= max_changed_ratio;
                *regression_failed |= !matches;
                snapshot_result = Some(serde_json::json!({
                    "baseline": path.display().to_string(),
                    "changed_pixels": masked.changed_pixels,
                    "total_pixels": masked.total_pixels,
                    "masked_pixels": masked.masked_pixels,
                    "compared_pixels": masked.compared_pixels,
                    "changed_ratio": masked.changed_ratio,
                    "changed_bounds": masked.bounds,
                    "excluded_regions": masked.excluded_regions,
                    "mask_diagnostics": masked.diagnostics,
                    "pixel_threshold": pixel_threshold,
                    "max_changed_ratio": max_changed_ratio,
                    "matches": matches,
                    "diff_image": diff_output,
                }));
            }
        } else {
            if let Some(path) = approve_baseline_path {
                let path = measurement_output_path(path, viewport, scale, sample_ms);
                ame_ui::testing::save_snapshot_png(&image, &path)?;
                snapshot_result = Some(serde_json::json!({
                    "baseline": path.display().to_string(),
                    "approved": true,
                    "physical_size": [image.width(), image.height()],
                }));
            } else if snapshot_path.is_some() {
                snapshot_result = Some(serde_json::json!({
                    "snapshot": snapshot_path.as_ref().map(|path| measurement_output_path(path, viewport, scale, sample_ms).display().to_string()),
                    "physical_size": [image.width(), image.height()],
                }));
            }
        }
        captured_image = Some(image);
    }
    let (region_color_assertions, region_color_matches) = if region_color_requests.is_empty() {
        (Vec::new(), true)
    } else if let Some(image) = captured_image.as_ref() {
        region_color_assertions(image, scale, region_color_requests)
    } else {
        (Vec::new(), false)
    };
    *region_color_failed |= !region_color_matches;
    let (quality_json, quality_passed, failed_quality_assertions) = quality_audits::evaluate_frame(
        harness,
        &report,
        captured_image.as_ref(),
        quality_options,
        viewport,
        scale,
        sweep_scroll_dir,
    )?;
    *regression_failed |= !quality_passed;
    Ok(serde_json::json!({
        "report": report,
        "diagnostics_ms": report_started.elapsed().as_secs_f64() * 1000.0,
        "visual_regression": snapshot_result,
        "center_assertions": center_assertions,
        "bounds_assertions": bounds_assertions,
        "region_color_assertions": region_color_assertions,
        "text_assertions": text_assertions,
        "focus_assertions": focus_assertions,
        "focus_order_probe": focus_order_probe,
        "target_state_assertions": target_state_assertions,
        "state_assertions": state_assertions,
        "size_range_assertions": size_range_assertions,
        "alignment_assertions": alignment_assertions,
        "overlap_assertions": overlap_assertions,
        "gap_assertions": gap_assertions,
        "visual_alignment_assertions": visual_alignment_assertions,
        "ink_center_assertions": ink_center_assertions,
        "ink_layout_center_assertions": ink_layout_center_assertions,
        "visual_center_assertions": visual_center_assertions,
        "layout_assertions": layout_assertions["overflows"],
        "overflow_assertions": overflow_assertions,
        "paint_clip_assertions": paint_clip_assertions,
        "text_clip_assertions": layout_assertions["clipped_text_pixels"],
        "quality_assertions": quality_json["quality_assertions"],
        "contrast_audit": quality_json["contrast_audit"],
        "a11y_audit": quality_json["a11y_audit"],
        "failed_quality_assertions": failed_quality_assertions,
    }))
}
