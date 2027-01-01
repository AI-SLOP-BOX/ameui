use super::*;

pub(super) struct MeasureFrameRequest<'a> {
    pub viewport: ame_ui::app::Viewport,
    pub scale: f32,
    pub sample_ms: Option<u64>,
    pub snapshot_path: &'a Option<PathBuf>,
    pub canvas_images: &'a [(String, image::RgbaImage)],
    pub sweep_scroll_dir: Option<&'a std::path::Path>,
    pub full_page: bool,
    pub baseline_path: &'a Option<PathBuf>,
    pub baseline_masks: &'a [String],
    pub approve_baseline_path: &'a Option<PathBuf>,
    pub diff_path: &'a Option<PathBuf>,
    pub pixel_threshold: u8,
    pub max_changed_ratio: f64,
    pub centering_requests: &'a [CenteringRequest],
    pub center_tolerance: f32,
    pub bounds_requests: &'a [BoundsRequest],
    pub bounds_tolerance: f32,
    pub region_color_requests: &'a [RegionColorRequest],
    pub text_requests: &'a [TextRequest],
    pub focus_requests: &'a [FocusRequest],
    pub probe_focus_order: bool,
    pub focus_order_expectations: &'a [focus_order::FocusOrderExpectation],
    pub target_state_requests: &'a [TargetStateRequest],
    pub state_requests: &'a [StateRequest],
    pub size_range_requests: &'a [SizeRangeRequest],
    pub alignment_requests: &'a [AlignmentRequest],
    pub overlap_requests: &'a [OverlapRequest],
    pub gap_requests: &'a [GapRequest],
    pub visual_alignment_requests: &'a [AlignmentRequest],
    pub alignment_tolerance: f32,
    pub overlap_tolerance: f32,
    pub gap_tolerance: f32,
    pub ink_centered_labels: &'a [String],
    pub ink_layout_centered_labels: &'a [String],
    pub ink_center_tolerance: f32,
    pub visual_center_labels: &'a [String],
    pub visual_center_layout_labels: &'a [String],
    pub visual_center_tolerance: f32,
    pub max_overflows: Option<usize>,
    pub max_clipped_text_pixels: Option<u64>,
    pub quality_options: &'a QualityAuditOptions,
    pub no_overflow_labels: &'a [String],
    pub no_clip_labels: &'a [String],
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct MeasureFrameFailures {
    pub text_assertion_failed: bool,
    pub focus_assertion_failed: bool,
    pub focus_order_failed: bool,
    pub target_state_assertion_failed: bool,
    pub state_assertion_failed: bool,
    pub size_range_failed: bool,
    pub alignment_failed: bool,
    pub overlap_failed: bool,
    pub gap_failed: bool,
    pub visual_center_failed: bool,
    pub regression_failed: bool,
    pub centering_failed: bool,
    pub bounds_failed: bool,
    pub region_color_failed: bool,
    pub overflow_budget_failed: bool,
    pub overflow_assertion_failed: bool,
    pub paint_clip_assertion_failed: bool,
    pub text_clip_budget_failed: bool,
}

impl MeasureFrameFailures {
    pub(super) fn failed_names(&self) -> Vec<String> {
        let mut failures = Vec::new();
        for (flag, name) in [
            (self.overflow_budget_failed, "max_overflows"),
            (self.text_clip_budget_failed, "max_clipped_text_pixels"),
            (self.overflow_assertion_failed, "assert_no_overflow"),
            (self.paint_clip_assertion_failed, "assert_no_clip"),
            (self.text_assertion_failed, "assert_text"),
            (self.focus_assertion_failed, "assert_focused"),
            (self.focus_order_failed, "focus_order"),
            (self.target_state_assertion_failed, "assert_target_state"),
            (self.state_assertion_failed, "assert_state"),
            (self.size_range_failed, "assert_size_range"),
            (self.alignment_failed, "assert_aligned"),
            (self.overlap_failed, "assert_no_overlap"),
            (self.gap_failed, "assert_gap"),
            (self.centering_failed, "assert_centered"),
            (self.bounds_failed, "assert_bounds"),
            (self.region_color_failed, "assert_region_color"),
            (self.visual_center_failed, "assert_visual_center"),
            (self.regression_failed, "quality_audits"),
        ] {
            if flag {
                failures.push(name.to_owned());
            }
        }
        failures
    }
}

pub(super) struct MeasureFrameOutcome {
    pub frame: serde_json::Value,
    pub failures: MeasureFrameFailures,
}

fn masked_baseline_matches(
    compared_pixels: u64,
    changed_ratio: f64,
    max_changed_ratio: f64,
) -> bool {
    compared_pixels > 0 && changed_ratio <= max_changed_ratio
}

pub(super) fn measure_frame(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    req: &MeasureFrameRequest<'_>,
) -> Result<MeasureFrameOutcome, String> {
    let MeasureFrameRequest {
        viewport,
        scale,
        sample_ms,
        snapshot_path,
        canvas_images,
        sweep_scroll_dir,
        full_page,
        baseline_path,
        baseline_masks,
        approve_baseline_path,
        diff_path,
        pixel_threshold,
        max_changed_ratio,
        centering_requests,
        center_tolerance,
        bounds_requests,
        bounds_tolerance,
        region_color_requests,
        text_requests,
        focus_requests,
        probe_focus_order,
        focus_order_expectations,
        target_state_requests,
        state_requests,
        size_range_requests,
        alignment_requests,
        overlap_requests,
        gap_requests,
        visual_alignment_requests,
        alignment_tolerance,
        overlap_tolerance,
        gap_tolerance,
        ink_centered_labels,
        ink_layout_centered_labels,
        ink_center_tolerance,
        visual_center_labels,
        visual_center_layout_labels,
        visual_center_tolerance,
        max_overflows,
        max_clipped_text_pixels,
        quality_options,
        no_overflow_labels,
        no_clip_labels,
    } = *req;
    let mut failures = MeasureFrameFailures::default();
    let text_assertion_failed = &mut failures.text_assertion_failed;
    let focus_assertion_failed = &mut failures.focus_assertion_failed;
    let focus_order_failed = &mut failures.focus_order_failed;
    let target_state_assertion_failed = &mut failures.target_state_assertion_failed;
    let state_assertion_failed = &mut failures.state_assertion_failed;
    let size_range_failed = &mut failures.size_range_failed;
    let alignment_failed = &mut failures.alignment_failed;
    let overlap_failed = &mut failures.overlap_failed;
    let gap_failed = &mut failures.gap_failed;
    let visual_center_failed = &mut failures.visual_center_failed;
    let regression_failed = &mut failures.regression_failed;
    let centering_failed = &mut failures.centering_failed;
    let bounds_failed = &mut failures.bounds_failed;
    let region_color_failed = &mut failures.region_color_failed;
    let overflow_budget_failed = &mut failures.overflow_budget_failed;
    let overflow_assertion_failed = &mut failures.overflow_assertion_failed;
    let paint_clip_assertion_failed = &mut failures.paint_clip_assertion_failed;
    let text_clip_budget_failed = &mut failures.text_clip_budget_failed;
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
    let mut snapshot_state_metadata = None;
    let mut captured_image = None;
    if snapshot_path.is_some()
        || baseline_path.is_some()
        || approve_baseline_path.is_some()
        || quality_options.max_low_contrast_texts.is_some()
        || quality_options.assert_media_ink
        || quality_options.annotate_path.is_some()
        || !region_color_requests.is_empty()
    {
        let saved_state = quality_options
            .snapshot_state
            .as_ref()
            .map(|spec| quality_audits::snapshot_state::apply(harness, &report, spec));
        let image_result = if full_page {
            harness.capture_full_page_snapshot()
        } else {
            harness.capture_snapshot()
        }
        .map_err(|error| error.to_string());
        if let Some(saved) = saved_state {
            snapshot_state_metadata = Some(saved.metadata.clone());
            quality_audits::snapshot_state::restore(harness, saved);
        }
        let mut image = image_result?;
        if !canvas_images.is_empty() {
            let unresolved =
                canvas_images::composite_canvas_images(&mut image, harness, scale, canvas_images);
            if !unresolved.is_empty() {
                return Err(format!(
                    "--canvas-image references unknown canvas id(s): {}",
                    unresolved.join(", ")
                ));
            }
        }
        if let Some(path) = snapshot_path {
            let path = measurement_output_path(path, viewport, scale, sample_ms);
            ame_ui::testing::save_snapshot_png(&image, &path)?;
        }
        if let Some(path) = baseline_path {
            let path = measurement_output_path(path, viewport, scale, sample_ms);
            let expected = crate::io_guard::decode_rgba_bounded(&path)?;
            if baseline_masks.is_empty() {
                let diff = ame_ui::testing::compare_snapshots(&expected, &image, pixel_threshold)
                    .map_err(|error| error.to_string())?;
                let diff_output = diff_path
                    .as_ref()
                    .map(|path| {
                        let path = measurement_output_path(path, viewport, scale, sample_ms);
                        ame_ui::testing::save_snapshot_png(&diff.image, &path)?;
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
                        ame_ui::testing::save_snapshot_png(&masked.diff_image, &path)?;
                        Ok::<_, String>(path.display().to_string())
                    })
                    .transpose()?;
                let matches = masked_baseline_matches(
                    masked.compared_pixels,
                    masked.changed_ratio,
                    max_changed_ratio,
                );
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
    let payload = serde_json::json!({
        "report": report,
        "diagnostics_ms": report_started.elapsed().as_secs_f64() * 1000.0,
        "visual_regression": snapshot_result,
        "snapshot_state": snapshot_state_metadata,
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
    });
    Ok(MeasureFrameOutcome {
        frame: payload,
        failures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_names_includes_region_color() {
        let failures = MeasureFrameFailures {
            region_color_failed: true,
            ..Default::default()
        };
        assert_eq!(
            failures.failed_names(),
            vec!["assert_region_color".to_owned()]
        );
    }

    #[test]
    fn masked_baseline_requires_compared_pixels() {
        assert!(!masked_baseline_matches(0, 0.0, 1.0));
        assert!(masked_baseline_matches(10, 0.5, 1.0));
        assert!(!masked_baseline_matches(10, 1.5, 1.0));
    }
}
