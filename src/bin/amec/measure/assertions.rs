use super::*;

pub(crate) fn layout_quality_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    max_overflows: Option<usize>,
    max_clipped_text_pixels: Option<u64>,
) -> (serde_json::Value, bool, bool) {
    let overflow_count = report.overflows.len();
    let clipped_text_pixels = report.text_rasters.iter().fold(0u64, |total, raster| {
        total.saturating_add(raster.clipped_pixels)
    });
    let overflow_matches = max_overflows.is_none_or(|maximum| overflow_count <= maximum);
    let text_clip_matches =
        max_clipped_text_pixels.is_none_or(|maximum| clipped_text_pixels <= maximum);
    (
        serde_json::json!({
            "overflows": {
                "observed": overflow_count,
                "maximum": max_overflows,
                "passed": overflow_matches,
            },
            "clipped_text_pixels": {
                "observed": clipped_text_pixels,
                "maximum": max_clipped_text_pixels,
                "passed": text_clip_matches,
            },
        }),
        overflow_matches,
        text_clip_matches,
    )
}

pub(crate) fn visible_text_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[TextRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::with_capacity(requests.len());
    let mut all_match = true;
    for request in requests {
        // Exact matching keeps semantic checks deterministic; fuzzy OCR-like
        // matching belongs in image tooling and could hide a wrong UI label.
        let targets = report
            .nodes
            .iter()
            .filter(|node| {
                let matches = |candidate: &str| match request.match_mode {
                    TextMatchMode::Exact => candidate == request.expected,
                    TextMatchMode::Contains => candidate.contains(&request.expected),
                };
                node.label.as_deref().is_some_and(matches)
                    || node.accessibility_name.as_deref().is_some_and(matches)
            })
            .collect::<Vec<_>>();
        let passed = !targets.is_empty();
        all_match &= passed;
        assertions.push(serde_json::json!({
            "expected_text": request.expected,
            "match": match request.match_mode {
                TextMatchMode::Exact => "exact",
                TextMatchMode::Contains => "contains",
            },
            "found_count": targets.len(),
            "matches": targets.iter().map(|node| serde_json::json!({
                "label": node.label,
                "accessibility_name": node.accessibility_name,
                "kind": &node.kind,
            })).collect::<Vec<_>>(),
            "passed": passed,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn focus_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    focused_identity: Option<&ame_ui::view::NodePath>,
    requests: &[FocusRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::with_capacity(requests.len());
    let mut all_match = true;
    for request in requests {
        let targets = report
            .nodes
            .iter()
            .filter(|node| {
                node.label.as_deref() == Some(request.label.as_str())
                    || node.accessibility_name.as_deref() == Some(request.label.as_str())
            })
            .collect::<Vec<_>>();
        // Require a unique target; duplicate labels make a focus assertion
        // ambiguous and should be disambiguated in the app's accessible names.
        let passed = match (targets.as_slice(), focused_identity) {
            ([target], Some(focused)) => &target.identity == focused,
            _ => false,
        };
        all_match &= passed;
        assertions.push(serde_json::json!({
            "label": request.label,
            "found_count": targets.len(),
            "focused_identity": focused_identity,
            "passed": passed,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn state_assertions(
    values: &std::collections::HashMap<String, Option<serde_json::Value>>,
    requests: &[StateRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::with_capacity(requests.len());
    let mut all_match = true;
    for request in requests {
        let actual = values.get(&request.name).and_then(Option::as_ref);
        let found = actual.is_some();
        let matched = actual == Some(&request.expected);
        all_match &= matched;
        // State values can contain private user input. Report only whether the
        // binding existed and matched; never echo actual or expected content.
        assertions.push(serde_json::json!({
            "name": request.name,
            "found": found,
            "matched": matched,
            "passed": matched,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn no_overflow_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    labels: &[String],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for label in labels {
        let visible_targets = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label.as_str()))
            .collect::<Vec<_>>();
        let targets = if visible_targets.is_empty() {
            report
                .nodes
                .iter()
                .filter(|node| {
                    node.accessibility_name
                        .as_deref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(label))
                })
                .collect::<Vec<_>>()
        } else {
            visible_targets
        };
        if targets.is_empty() {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": label,
                "found": false,
                "no_overflow": false,
                "passed": false,
                "overflowing_descendants": [],
            }));
            continue;
        }
        for target in targets {
            let overflowing_descendants = report
                .overflows
                .iter()
                .filter_map(|overflow| {
                    let node = report.nodes.iter().find(|node| node.id == overflow.node)?;
                    if !node
                        .identity
                        .segments
                        .starts_with(&target.identity.segments)
                    {
                        return None;
                    }
                    Some(serde_json::json!({
                        "node": overflow.node,
                        "label": node.label,
                        "kind": node.kind,
                        "parent": overflow.parent,
                        "horizontal": overflow.horizontal,
                        "vertical": overflow.vertical,
                        "overflow_x": overflow.overflow_x,
                        "overflow_y": overflow.overflow_y,
                    }))
                })
                .collect::<Vec<_>>();
            let no_overflow = overflowing_descendants.is_empty();
            all_match &= no_overflow;
            assertions.push(serde_json::json!({
                "label": label,
                "node": target.id,
                "found": true,
                "no_overflow": no_overflow,
                "passed": no_overflow,
                "overflowing_descendants": overflowing_descendants,
            }));
        }
    }
    (assertions, all_match)
}

pub(crate) fn no_clip_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    labels: &[String],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for label in labels {
        let targets = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label.as_str()))
            .collect::<Vec<_>>();
        if targets.is_empty() {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": label,
                "found": false,
                "no_clip": false,
                "passed": false,
                "clipped_descendants": [],
            }));
            continue;
        }
        for target in targets {
            let clipped_descendants = report
                .paint_clips
                .iter()
                .filter_map(|clip| {
                    let node = report.nodes.iter().find(|node| node.id == clip.node)?;
                    if !node
                        .identity
                        .segments
                        .starts_with(&target.identity.segments)
                    {
                        return None;
                    }
                    Some(serde_json::json!({
                        "node": clip.node,
                        "label": node.label,
                        "kind": node.kind,
                        "bounds": clip.bounds,
                        "visible_bounds": clip.visible_bounds,
                    }))
                })
                .collect::<Vec<_>>();
            let no_clip = clipped_descendants.is_empty();
            all_match &= no_clip;
            assertions.push(serde_json::json!({
                "label": label,
                "node": target.id,
                "found": true,
                "no_clip": no_clip,
                "passed": no_clip,
                "clipped_descendants": clipped_descendants,
            }));
        }
    }
    (assertions, all_match)
}

pub(crate) fn centered_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[CenteringRequest],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
        let label = &request.label;
        let matches: Vec<_> = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label))
            .collect();
        if matches.is_empty() {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": label,
                "axis": request.axis.as_str(),
                "found": false,
                "centered": false,
                "coordinate_space": "logical_pixels",
                "tolerance": tolerance,
            }));
            continue;
        }
        for node in matches {
            let delta = node
                .geometry
                .and_then(|geometry| geometry.parent_center_delta);
            let centered = delta.is_some_and(|delta| match request.axis {
                CenteringAxis::Both => delta[0].abs() <= tolerance && delta[1].abs() <= tolerance,
                CenteringAxis::Horizontal => delta[0].abs() <= tolerance,
                CenteringAxis::Vertical => delta[1].abs() <= tolerance,
            });
            all_match &= centered;
            assertions.push(serde_json::json!({
                "label": label,
                "axis": request.axis.as_str(),
                "node": node.id,
                "found": true,
                "centered": centered,
                "delta": delta,
                "coordinate_space": "logical_pixels",
                "tolerance": tolerance,
            }));
        }
    }
    (assertions, all_match)
}

pub(crate) fn bounds_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[BoundsRequest],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
        let matches = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.label.as_str()))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": request.label,
                "found": !matches.is_empty(),
                "found_count": matches.len(),
                "passed": false,
                "expected": request.expected,
                "actual": null,
                "delta": null,
                "coordinate_space": "logical_pixels",
                "tolerance": tolerance,
            }));
            continue;
        }
        for node in matches {
            let actual = node.geometry.map(|geometry| geometry.bounds);
            let delta = actual.map(|bounds| {
                std::array::from_fn::<_, 4, _>(|index| bounds[index] - request.expected[index])
            });
            let passed =
                delta.is_some_and(|delta| delta.iter().all(|value| value.abs() <= tolerance));
            all_match &= passed;
            assertions.push(serde_json::json!({
                "label": request.label,
                "node": node.id,
                "found": true,
                "passed": passed,
                "expected": request.expected,
                "actual": actual,
                "delta": delta,
                "coordinate_space": "logical_pixels",
                "tolerance": tolerance,
            }));
        }
    }
    (assertions, all_match)
}

pub(crate) fn size_range_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[SizeRangeRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
        let matches = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.label.as_str()))
            .collect::<Vec<_>>();
        let dimension_index = match request.axis {
            CenteringAxis::Horizontal => 2,
            CenteringAxis::Vertical => 3,
            CenteringAxis::Both => unreachable!("size ranges have one axis"),
        };
        let actual = if matches.len() == 1 {
            matches[0]
                .geometry
                .map(|geometry| geometry.bounds[dimension_index])
        } else {
            None
        };
        let passed = actual.is_some_and(|value| {
            value >= request.minimum - 0.001 && value <= request.maximum + 0.001
        });
        all_match &= passed;
        assertions.push(serde_json::json!({
            "label": request.label,
            "dimension": if dimension_index == 2 { "width" } else { "height" },
            "found": !matches.is_empty(),
            "found_count": matches.len(),
            "actual": actual,
            "minimum": request.minimum,
            "maximum": request.maximum,
            "passed": passed,
            "coordinate_space": "logical_pixels",
        }));
    }
    (assertions, all_match)
}

pub(crate) fn stationary_assertions(
    samples: &[serde_json::Value],
    labels: &[String],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut results = Vec::new();
    let mut all_match = true;
    for label in labels {
        let centers = samples
            .iter()
            .map(|sample| {
                let nodes = sample["frame"]["report"]["nodes"].as_array()?;
                let matches: Vec<_> = nodes
                    .iter()
                    .filter(|node| node["label"].as_str() == Some(label.as_str()))
                    .collect();
                if matches.len() != 1 {
                    return None;
                }
                let center = matches[0]["geometry"]["center"].as_array()?;
                Some([
                    center.first()?.as_f64()? as f32,
                    center.get(1)?.as_f64()? as f32,
                ])
            })
            .collect::<Option<Vec<_>>>();
        let max_displacement = centers.as_ref().and_then(|values| {
            let first = *values.first()?;
            Some(
                values
                    .iter()
                    .map(|center| (center[0] - first[0]).hypot(center[1] - first[1]))
                    .fold(0.0f32, f32::max),
            )
        });
        let stationary = max_displacement.is_some_and(|distance| distance <= tolerance);
        all_match &= stationary;
        results.push(serde_json::json!({
            "label": label,
            "found_uniquely_in_every_sample": centers.is_some(),
            "stationary": stationary,
            "max_displacement_from_first_sample": max_displacement,
            "coordinate_space": "logical_pixels",
            "tolerance": tolerance,
        }));
    }
    (results, all_match)
}

pub(crate) fn motion_assertions(
    samples: &[serde_json::Value],
    labels: &[String],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut results = Vec::new();
    let mut all_match = true;
    for label in labels {
        let geometries = samples
            .iter()
            .map(|sample| {
                let nodes = sample["frame"]["report"]["nodes"].as_array()?;
                let matches: Vec<_> = nodes
                    .iter()
                    .filter(|node| node["label"].as_str() == Some(label.as_str()))
                    .collect();
                if matches.len() != 1 {
                    return None;
                }
                measurement_visual_rect(matches[0])
            })
            .collect::<Option<Vec<_>>>();
        let (max_center_displacement, max_bounds_delta) =
            geometries.as_ref().map_or((None, None), |values| {
                let Some((first_bounds, first_center)) = values.first().copied() else {
                    return (None, None);
                };
                let mut center_distance = 0.0f32;
                let mut bounds_delta = 0.0f32;
                for (bounds, center) in values {
                    center_distance = center_distance
                        .max((center[0] - first_center[0]).hypot(center[1] - first_center[1]));
                    for index in 0..4 {
                        bounds_delta =
                            bounds_delta.max((bounds[index] - first_bounds[index]).abs());
                    }
                }
                (Some(center_distance), Some(bounds_delta))
            });
        let moved = max_center_displacement.is_some_and(|distance| distance > tolerance)
            || max_bounds_delta.is_some_and(|delta| delta > tolerance);
        all_match &= moved;
        results.push(serde_json::json!({
            "label": label,
            "found_uniquely_in_every_sample": geometries.is_some(),
            "moved": moved,
            "max_center_displacement": max_center_displacement,
            "max_bounds_delta": max_bounds_delta,
            "coordinate_space": "logical_pixels_after_presentation_transform",
            "tolerance": tolerance,
        }));
    }
    (results, all_match)
}

pub(crate) fn settled_assertions(
    samples: &[serde_json::Value],
    labels: &[String],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut results = Vec::new();
    let mut all_match = true;
    for label in labels {
        let geometries = samples
            .iter()
            .map(|sample| {
                let nodes = sample["frame"]["report"]["nodes"].as_array()?;
                let matches: Vec<_> = nodes
                    .iter()
                    .filter(|node| node["label"].as_str() == Some(label.as_str()))
                    .collect();
                if matches.len() != 1 {
                    return None;
                }
                measurement_visual_rect(matches[0])
            })
            .collect::<Option<Vec<_>>>();
        let (center_displacement, bounds_delta) = geometries
            .as_ref()
            .and_then(|values| Some((*values.get(values.len().checked_sub(2)?)?, *values.last()?)))
            .map_or((None, None), |(previous, current)| {
                let center_displacement =
                    (current.1[0] - previous.1[0]).hypot(current.1[1] - previous.1[1]);
                let bounds_delta = (0..4)
                    .map(|index| (current.0[index] - previous.0[index]).abs())
                    .fold(0.0f32, f32::max);
                (Some(center_displacement), Some(bounds_delta))
            });
        let settled = center_displacement.is_some_and(|distance| distance <= tolerance)
            && bounds_delta.is_some_and(|delta| delta <= tolerance);
        all_match &= settled;
        results.push(serde_json::json!({
            "label": label,
            "found_uniquely_in_every_sample": geometries.is_some(),
            "settled": settled,
            "last_sample_center_displacement": center_displacement,
            "last_sample_bounds_delta": bounds_delta,
            "coordinate_space": "logical_pixels_after_presentation_transform",
            "tolerance": tolerance,
        }));
    }
    (results, all_match)
}

pub(crate) fn measurement_visual_rect(node: &serde_json::Value) -> Option<([f32; 4], [f32; 2])> {
    let bounds = node["visual_bounds"]
        .as_array()
        .or_else(|| node["geometry"]["bounds"].as_array())?;
    let bounds = [
        bounds.first()?.as_f64()? as f32,
        bounds.get(1)?.as_f64()? as f32,
        bounds.get(2)?.as_f64()? as f32,
        bounds.get(3)?.as_f64()? as f32,
    ];
    Some((
        bounds,
        [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5],
    ))
}

pub(crate) fn aligned_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[AlignmentRequest],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
        let first: Vec<_> = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.first_label.as_str()))
            .collect();
        let second: Vec<_> = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(request.second_label.as_str()))
            .collect();
        let unique = first.len() == 1 && second.len() == 1;
        let coordinate_index = match request.axis {
            CenteringAxis::Horizontal => 0,
            CenteringAxis::Vertical => 1,
            CenteringAxis::Both => unreachable!("alignment requests use one axis"),
        };
        let delta = if unique {
            first[0]
                .geometry
                .zip(second[0].geometry)
                .map(|(a, b)| a.center[coordinate_index] - b.center[coordinate_index])
        } else {
            None
        };
        let aligned = delta.is_some_and(|delta| delta.abs() <= tolerance);
        all_match &= aligned;
        assertions.push(serde_json::json!({
            "labels": [&request.first_label, &request.second_label],
            "axis": request.axis.as_str(),
            "found": unique,
            "aligned": aligned,
            "center_delta": delta,
            "coordinate_space": "logical_pixels",
            "tolerance": tolerance,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn no_overlap_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[OverlapRequest],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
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
        let unique = first.len() == 1 && second.len() == 1;
        let intersection = if unique {
            first[0]
                .visual_bounds
                .or_else(|| first[0].geometry.map(|geometry| geometry.bounds))
                .zip(
                    second[0]
                        .visual_bounds
                        .or_else(|| second[0].geometry.map(|geometry| geometry.bounds)),
                )
                .map(|(a, b)| {
                    let left = a[0].max(b[0]);
                    let top = a[1].max(b[1]);
                    let right = (a[0] + a[2]).min(b[0] + b[2]);
                    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
                    let width = (right - left).max(0.0);
                    let height = (bottom - top).max(0.0);
                    ([left, top, width, height], width, height)
                })
        } else {
            None
        };
        let found = unique && intersection.is_some();
        let (bounds, width, height) = intersection.unwrap_or(([0.0; 4], 0.0, 0.0));
        let overlaps = found && width > tolerance && height > tolerance;
        all_match &= found && !overlaps;
        assertions.push(serde_json::json!({
            "labels": [&request.first_label, &request.second_label],
            "found": found,
            "overlaps": overlaps,
            "passed": found && !overlaps,
            "intersection_bounds": found.then_some(bounds),
            "intersection_size": found.then_some([width, height]),
            "coordinate_space": "logical_pixels_after_presentation_transform",
            "tolerance": tolerance,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn gap_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    requests: &[GapRequest],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for request in requests {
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
        let unique = first.len() == 1 && second.len() == 1;
        let index = match request.axis {
            CenteringAxis::Horizontal => 0,
            CenteringAxis::Vertical => 1,
            CenteringAxis::Both => unreachable!("gap requests use one axis"),
        };
        let actual = unique
            .then(|| {
                first[0]
                    .geometry
                    .zip(second[0].geometry)
                    .map(|(a, b)| b.bounds[index] - (a.bounds[index] + a.bounds[index + 2]))
            })
            .flatten();
        let passed = actual.is_some_and(|actual| (actual - request.expected).abs() <= tolerance);
        all_match &= passed;
        assertions.push(serde_json::json!({
            "labels": [&request.first_label, &request.second_label],
            "axis": request.axis.as_str(),
            "found": actual.is_some(),
            "passed": passed,
            "actual_gap": actual,
            "expected_gap": request.expected,
            "delta": actual.map(|actual| actual - request.expected),
            "coordinate_space": "logical_pixels",
            "tolerance": tolerance,
        }));
    }
    (assertions, all_match)
}

pub(crate) fn ink_centered_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    labels: &[String],
    tolerance: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for label in labels {
        let matching_nodes: Vec<_> = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label))
            .collect();
        if matching_nodes.is_empty() {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": label,
                "found": false,
                "centered": false,
                "coordinate_space": "physical_pixels",
                "tolerance": tolerance,
            }));
            continue;
        }
        for node in matching_nodes {
            let raster = report
                .text_rasters
                .iter()
                .find(|raster| raster.node == node.id);
            let delta = raster.and_then(|raster| raster.parent_center_delta_px);
            let centered = raster.is_some_and(|raster| raster.is_centered(tolerance));
            all_match &= centered;
            assertions.push(serde_json::json!({
                "label": label,
                "node": node.id,
                "found": true,
                "raster_measured": raster.is_some(),
                "centered": centered,
                "delta": delta,
                "coordinate_space": "physical_pixels",
                "tolerance": tolerance,
            }));
        }
    }
    (assertions, all_match)
}

pub(crate) fn ink_layout_centered_assertions(
    report: &ame_ui::testing::HeadlessMeasurementReport,
    labels: &[String],
    tolerance_px: f32,
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::new();
    let mut all_match = true;
    for label in labels {
        let matching_nodes: Vec<_> = report
            .nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label.as_str()))
            .collect();
        if matching_nodes.is_empty() {
            all_match = false;
            assertions.push(serde_json::json!({
                "label": label,
                "found": false,
                "centered": false,
                "coordinate_space": "physical_pixels",
                "reference": "nearest_layout_container",
                "tolerance": tolerance_px,
            }));
            continue;
        }
        for node in matching_nodes {
            let raster = report
                .text_rasters
                .iter()
                .find(|raster| raster.node == node.id);
            let geometry = node.geometry;
            let delta = raster
                .and_then(|raster| raster.ink_centroid_px)
                .zip(geometry.and_then(|geometry| {
                    Some((geometry.bounds, geometry.alignment_reference_bounds?))
                }))
                .map(|(centroid, (bounds, reference))| {
                    let scale = report.scale_factor;
                    let ink_center = [
                        bounds[0] * scale + centroid[0],
                        bounds[1] * scale + centroid[1],
                    ];
                    [
                        ink_center[0] - (reference[0] + reference[2] * 0.5) * scale,
                        ink_center[1] - (reference[1] + reference[3] * 0.5) * scale,
                    ]
                });
            let centered = delta.is_some_and(|delta| {
                delta[0].abs() <= tolerance_px && delta[1].abs() <= tolerance_px
            });
            all_match &= centered;
            assertions.push(serde_json::json!({
                "label": label,
                "node": node.id,
                "found": true,
                "raster_measured": raster.is_some(),
                "reference_available": geometry.and_then(|metrics| metrics.alignment_reference_bounds).is_some(),
                "centered": centered,
                "delta": delta,
                "coordinate_space": "physical_pixels",
                "reference": "nearest_layout_container",
                "tolerance": tolerance_px,
            }));
        }
    }
    (assertions, all_match)
}
