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
