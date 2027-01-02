#[path = "assertions_extra.rs"]
mod assertions_extra;
pub(crate) use assertions_extra::*;
#[path = "assertions_motion.rs"]
mod assertions_motion;
pub(crate) use assertions_motion::*;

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

pub(crate) fn target_state_assertions(
    targets: &[serde_json::Value],
    requests: &[TargetStateRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut assertions = Vec::with_capacity(requests.len());
    let mut all_match = true;
    for request in requests {
        let matched_targets = targets
            .iter()
            .filter(|target| target["label"].as_str() == Some(request.label.as_str()))
            .collect::<Vec<_>>();
        let key = request.kind.as_str();
        let (actual, passed) = match matched_targets.as_slice() {
            [target] => {
                let actual = target[key].as_bool();
                (actual, actual == Some(request.expected))
            }
            [] => (
                None,
                matches!(request.kind, TargetStateKind::Visible) && !request.expected,
            ),
            _ => (None, false),
        };
        all_match &= passed;
        assertions.push(serde_json::json!({
            "label": request.label,
            "property": key,
            "expected": request.expected,
            "actual": actual,
            "found_count": matched_targets.len(),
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

pub(crate) fn region_diff_assertions(
    before: &image::RgbaImage,
    after: &image::RgbaImage,
    scale: f32,
    requests: &[RegionDiffRequest],
    pixel_threshold: u8,
) -> Result<(Vec<serde_json::Value>, bool), String> {
    if before.dimensions() != after.dimensions() {
        return Err(format!(
            "region diff snapshot sizes differ: {:?} vs {:?}",
            before.dimensions(),
            after.dimensions()
        ));
    }
    let mut results = Vec::with_capacity(requests.len());
    let mut all_passed = true;
    let img_w = after.width();
    let img_h = after.height();
    for request in requests {
        let [lx, ly, lw, lh] = request.rect;
        let px0 = ((lx * scale).round().max(0.0) as u32).min(img_w);
        let py0 = ((ly * scale).round().max(0.0) as u32).min(img_h);
        let px1 = (((lx + lw) * scale).round().max(0.0) as u32)
            .min(img_w)
            .max(px0);
        let py1 = (((ly + lh) * scale).round().max(0.0) as u32)
            .min(img_h)
            .max(py0);
        let pw = px1 - px0;
        let ph = py1 - py0;
        let total_pixels = u64::from(pw) * u64::from(ph);
        let mut changed_pixels = 0u64;
        for py in py0..py1 {
            for px in px0..px1 {
                let a = before.get_pixel(px, py).0;
                let b = after.get_pixel(px, py).0;
                let delta = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
                if delta > pixel_threshold {
                    changed_pixels += 1;
                }
            }
        }
        let changed_ratio = if total_pixels == 0 {
            0.0
        } else {
            changed_pixels as f64 / total_pixels as f64
        };
        let passed = total_pixels > 0 && changed_ratio >= request.min_ratio;
        all_passed &= passed;
        results.push(serde_json::json!({
            "rect": request.rect,
            "physical_rect": [px0, py0, pw, ph],
            "scale_factor": scale,
            "pixel_threshold": pixel_threshold,
            "min_ratio": request.min_ratio,
            "changed_pixels": changed_pixels,
            "total_pixels": total_pixels,
            "changed_ratio": changed_ratio,
            "passed": passed,
        }));
    }
    Ok((results, all_passed))
}

pub(crate) fn region_color_assertions(
    image: &image::RgbaImage,
    scale: f32,
    requests: &[RegionColorRequest],
) -> (Vec<serde_json::Value>, bool) {
    let mut results = Vec::with_capacity(requests.len());
    let mut all_passed = true;
    let img_w = image.width();
    let img_h = image.height();
    for request in requests {
        let [lx, ly, lw, lh] = request.rect;
        let px0 = ((lx * scale).round().max(0.0) as u32).min(img_w);
        let py0 = ((ly * scale).round().max(0.0) as u32).min(img_h);
        let px1 = (((lx + lw) * scale).round().max(0.0) as u32)
            .min(img_w)
            .max(px0);
        let py1 = (((ly + lh) * scale).round().max(0.0) as u32)
            .min(img_h)
            .max(py0);
        let pw = px1 - px0;
        let ph = py1 - py0;
        let total_pixels = u64::from(pw) * u64::from(ph);
        let mut matched_pixels = 0u64;
        for py in py0..py1 {
            for px in px0..px1 {
                let pixel = image.get_pixel(px, py).0;
                let within = (0..4)
                    .all(|c| pixel[c].abs_diff(request.expected_rgba[c]) <= request.tolerance);
                if within {
                    matched_pixels += 1;
                }
            }
        }
        let match_ratio = if total_pixels == 0 {
            0.0
        } else {
            matched_pixels as f64 / total_pixels as f64
        };
        let passed = total_pixels > 0 && match_ratio >= request.min_ratio;
        all_passed &= passed;
        results.push(serde_json::json!({
            "rect": request.rect,
            "physical_rect": [px0, py0, pw, ph],
            "scale_factor": scale,
            "expected_color": request.expected_hex,
            "tolerance": request.tolerance,
            "min_ratio": request.min_ratio,
            "matched_pixels": matched_pixels,
            "total_pixels": total_pixels,
            "match_ratio": match_ratio,
            "passed": passed,
        }));
    }
    (results, all_passed)
}

#[cfg(test)]
mod tests {
    use super::super::{RegionColorRequest, RegionDiffRequest};
    use super::{region_color_assertions, region_diff_assertions};

    #[test]
    fn region_diff_assertions_measure_local_change_only() {
        let before = image::RgbaImage::from_pixel(100, 100, image::Rgba([0, 0, 0, 255]));
        let mut after = before.clone();
        for y in 10..30 {
            for x in 10..30 {
                after.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let requests = [RegionDiffRequest {
            rect: [10.0, 10.0, 20.0, 20.0],
            min_ratio: 0.9,
        }];
        let (results, passed) = region_diff_assertions(&before, &after, 1.0, &requests, 2).unwrap();
        assert!(passed);
        assert_eq!(results[0]["changed_ratio"], 1.0);
        let outside = [RegionDiffRequest {
            rect: [60.0, 60.0, 10.0, 10.0],
            min_ratio: 0.01,
        }];
        let (_, passed) = region_diff_assertions(&before, &after, 1.0, &outside, 2).unwrap();
        assert!(!passed);
    }

    #[test]
    fn region_color_assertions_respect_dpi_and_isolation() {
        let mut img = image::RgbaImage::from_pixel(200, 200, image::Rgba([20, 20, 20, 255]));
        for y in 20..60 {
            for x in 20..60 {
                img.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }

        let req_pass = [RegionColorRequest {
            rect: [10.0, 10.0, 20.0, 20.0],
            expected_rgba: [255, 0, 0, 255],
            expected_hex: "#ff0000".into(),
            tolerance: 4,
            min_ratio: 0.95,
        }];
        let (results, passed) = region_color_assertions(&img, 2.0, &req_pass);
        assert!(passed);
        assert_eq!(
            results[0]["physical_rect"],
            serde_json::json!([20, 20, 40, 40])
        );
        assert_eq!(results[0]["match_ratio"], serde_json::json!(1.0));

        let req_fail = [RegionColorRequest {
            rect: [10.0, 10.0, 20.0, 20.0],
            expected_rgba: [0, 255, 0, 255],
            expected_hex: "#00ff00".into(),
            tolerance: 4,
            min_ratio: 0.95,
        }];
        let (fail_results, failed_passed) = region_color_assertions(&img, 2.0, &req_fail);
        assert!(!failed_passed);
        assert_eq!(fail_results[0]["passed"], serde_json::json!(false));
        assert_eq!(fail_results[0]["match_ratio"], serde_json::json!(0.0));
    }
}
