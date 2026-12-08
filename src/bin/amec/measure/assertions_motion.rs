use super::super::*;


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
