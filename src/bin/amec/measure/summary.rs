pub fn summarize_measurement_output(output: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};

    fn summarize_click_timings(clicks: &Value) -> Value {
        let mut samples = clicks
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|click| click["dispatch_and_rebuild_ms"].as_f64())
            .filter(|sample| sample.is_finite() && *sample >= 0.0)
            .collect::<Vec<_>>();
        if samples.is_empty() {
            return json!({
                "sample_count": 0,
                "p50_ms": null,
                "p95_ms": null,
                "max_ms": null,
            });
        }

        samples.sort_by(f64::total_cmp);
        let p50_ms = if samples.len() % 2 == 0 {
            let upper = samples.len() / 2;
            (samples[upper - 1] + samples[upper]) * 0.5
        } else {
            samples[samples.len() / 2]
        };
        let p95_index = samples
            .len()
            .saturating_mul(95)
            .div_ceil(100)
            .saturating_sub(1);
        json!({
            "sample_count": samples.len(),
            "p50_ms": p50_ms,
            "p95_ms": samples[p95_index],
            "max_ms": samples[samples.len() - 1],
        })
    }

    fn summarize_report(
        metadata: &Value,
        report: &Value,
        viewport: &Value,
        scale_factor: &Value,
        sample_ms: Option<&Value>,
        tracked_labels: &[String],
    ) -> Value {
        let nodes = report["nodes"].as_array().map_or(&[][..], Vec::as_slice);
        let overflows = report["overflows"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let node_for_id = |id: &Value| nodes.iter().find(|node| node["id"] == *id);
        let overflow_details = overflows
            .iter()
            .map(|overflow| {
                let node = node_for_id(&overflow["node"]);
                let parent = node_for_id(&overflow["parent"]);
                json!({
                    "node": overflow["node"],
                    "label": node.and_then(|node| node.get("label")).cloned().unwrap_or(Value::Null),
                    "kind": node.and_then(|node| node.get("kind")).cloned().unwrap_or(Value::Null),
                    "bounds": node.and_then(|node| node.pointer("/geometry/bounds")).cloned().unwrap_or(Value::Null),
                    "parent": {
                        "node": overflow["parent"],
                        "label": parent.and_then(|node| node.get("label")).cloned().unwrap_or(Value::Null),
                        "kind": parent.and_then(|node| node.get("kind")).cloned().unwrap_or(Value::Null),
                        "bounds": parent.and_then(|node| node.pointer("/geometry/bounds")).cloned().unwrap_or(Value::Null),
                    },
                    "horizontal": overflow["horizontal"],
                    "vertical": overflow["vertical"],
                    "overflow_x": overflow["overflow_x"],
                    "overflow_y": overflow["overflow_y"],
                    "unit": "logical_pixels",
                })
            })
            .collect::<Vec<_>>();
        let text_rasters = report["text_rasters"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let clipped_text_pixels = text_rasters
            .iter()
            .filter_map(|raster| raster["clipped_pixels"].as_u64())
            .fold(0u64, u64::saturating_add);
        let missing_glyphs = text_rasters
            .iter()
            .filter_map(|raster| raster["missing_glyphs"].as_u64())
            .fold(0u64, u64::saturating_add);

        fn is_layout_wrapper(node: &Value) -> bool {
            matches!(
                node["kind"].as_str(),
                Some(
                    "stack"
                        | "frame"
                        | "conditional"
                        | "card"
                        | "padding"
                        | "aligned"
                        | "positioned"
                        | "overlay"
                        | "center"
                        | "grow"
                        | "spacer"
                        | "scroll_view"
                        | "horizontal_scroll_view"
                        | "grid"
                        | "adaptive_grid"
                        | "for_each"
                )
            )
        }

        let mut center_offsets = nodes
            .iter()
            .filter_map(|node| {
                if is_layout_wrapper(node) {
                    return None;
                }
                let delta = node["geometry"]["parent_center_delta"].as_array()?;
                let x = delta.first()?.as_f64()?;
                let y = delta.get(1)?.as_f64()?;
                Some((x.hypot(y), node, x, y))
            })
            .collect::<Vec<_>>();
        center_offsets.sort_by(|a, b| b.0.total_cmp(&a.0));
        let largest_center_offsets = center_offsets
            .into_iter()
            .take(3)
            .map(|(distance, node, x, y)| {
                json!({
                    "node": node["id"],
                    "label": node["label"],
                    "delta": [x, y],
                    "distance": distance,
                    "unit": "logical_pixels",
                })
            })
            .collect::<Vec<_>>();

        let mut alignment_center_offsets = nodes
            .iter()
            .filter_map(|node| {
                if is_layout_wrapper(node) {
                    return None;
                }
                let delta = node["geometry"]["alignment_center_delta"].as_array()?;
                let x = delta.first()?.as_f64()?;
                let y = delta.get(1)?.as_f64()?;
                Some((x.hypot(y), node, x, y))
            })
            .collect::<Vec<_>>();
        alignment_center_offsets.sort_by(|a, b| b.0.total_cmp(&a.0));
        let largest_alignment_center_offsets = alignment_center_offsets
            .into_iter()
            .take(3)
            .map(|(distance, node, x, y)| {
                json!({
                    "node": node["id"],
                    "label": node["label"],
                    "delta": [x, y],
                    "distance": distance,
                    "unit": "logical_pixels",
                    "reference": "nearest_layout_container",
                })
            })
            .collect::<Vec<_>>();

        let tracked_nodes = nodes
            .iter()
            .filter(|node| {
                node["label"]
                    .as_str()
                    .is_some_and(|label| tracked_labels.iter().any(|tracked| tracked == label))
            })
            .map(|node| {
                let visual_bounds = node
                    .get("visual_bounds")
                    .filter(|bounds| bounds.is_array())
                    .cloned()
                    .unwrap_or_else(|| node["geometry"]["bounds"].clone());
                let visual_center = visual_bounds.as_array().and_then(|bounds| {
                    Some([
                        bounds.first()?.as_f64()? + bounds.get(2)?.as_f64()? * 0.5,
                        bounds.get(1)?.as_f64()? + bounds.get(3)?.as_f64()? * 0.5,
                    ])
                });
                json!({
                    "id": node["id"],
                    "identity": node["identity"],
                    "label": node["label"],
                    "kind": node["kind"],
                    "bounds": node["geometry"]["bounds"],
                    "center": node["geometry"]["center"],
                    "visual_bounds": visual_bounds,
                    "visual_center": visual_center,
                    "animation": node["animation"],
                    "animation_progress": node["animation_progress"],
                })
            })
            .collect::<Vec<_>>();

        let mut summary = json!({
            "viewport": viewport,
            "scale_factor": scale_factor,
            "node_count": nodes.len(),
            "layout_overflows": overflows.len(),
            "overflow_details": overflow_details,
            "overflow_assertions": metadata["overflow_assertions"].as_array().cloned().unwrap_or_default(),
            "clipped_text_pixels": clipped_text_pixels,
            "missing_glyphs": missing_glyphs,
            "quality_assertions": metadata["quality_assertions"].as_array().cloned().unwrap_or_default(),
            "contrast_audit": metadata["contrast_audit"],
            "a11y_audit": metadata["a11y_audit"],
            "largest_parent_center_offsets": largest_center_offsets,
            "largest_alignment_reference_center_offsets": largest_alignment_center_offsets,
            "tracked_nodes": tracked_nodes,
            "center_assertions": metadata["center_assertions"].as_array().cloned().unwrap_or_default(),
            "bounds_assertions": metadata["bounds_assertions"].as_array().cloned().unwrap_or_default(),
            "region_color_assertions": metadata["region_color_assertions"].as_array().cloned().unwrap_or_default(),
            "text_assertions": metadata["text_assertions"].as_array().cloned().unwrap_or_default(),
            "focus_assertions": metadata["focus_assertions"].as_array().cloned().unwrap_or_default(),
            "focus_order_probe": metadata["focus_order_probe"],
            "target_state_assertions": metadata["target_state_assertions"].as_array().cloned().unwrap_or_default(),
            "state_assertions": metadata["state_assertions"].as_array().cloned().unwrap_or_default(),
            "size_range_assertions": metadata["size_range_assertions"].as_array().cloned().unwrap_or_default(),
            "alignment_assertions": metadata["alignment_assertions"].as_array().cloned().unwrap_or_default(),
            "overlap_assertions": metadata["overlap_assertions"].as_array().cloned().unwrap_or_default(),
            "gap_assertions": metadata["gap_assertions"].as_array().cloned().unwrap_or_default(),
            "visual_alignment_assertions": metadata["visual_alignment_assertions"].as_array().cloned().unwrap_or_default(),
            "ink_center_assertions": metadata["ink_center_assertions"].as_array().cloned().unwrap_or_default(),
            "ink_layout_center_assertions": metadata["ink_layout_center_assertions"].as_array().cloned().unwrap_or_default(),
            "visual_center_assertions": metadata["visual_center_assertions"].as_array().cloned().unwrap_or_default(),
            "paint_clip_assertions": metadata["paint_clip_assertions"].as_array().cloned().unwrap_or_default(),
            "stationary_assertions": metadata["stationary_assertions"].as_array().cloned().unwrap_or_default(),
            "motion_assertions": metadata["motion_assertions"].as_array().cloned().unwrap_or_default(),
            "settled_assertions": metadata["settled_assertions"].as_array().cloned().unwrap_or_default(),
            "visual_regression": metadata["visual_regression"],
            "snapshot_state": metadata["snapshot_state"],
            "diagnostics_ms": metadata["diagnostics_ms"],
            "initial_build_layout_record_ms": metadata["initial_build_layout_record_ms"],
        });
        if let Some(sample_ms) = sample_ms {
            summary["sample_ms"] = sample_ms.clone();
            summary["frame_ms"] = metadata["frame_ms"].clone();
        }
        summary
    }

    let tracked_labels = output["tracked_labels"]
        .as_array()
        .map_or_else(Vec::new, |labels| {
            labels
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
    let mut viewports = Vec::new();
    if let Some(reports) = output["reports"].as_array() {
        for entry in reports {
            if let Some(samples) = entry["animation_samples"].as_array() {
                let mut previous_centers = std::collections::HashMap::new();
                let mut previous_visual_centers = std::collections::HashMap::new();
                for sample in samples {
                    let mut frame = summarize_report(
                        &sample["frame"],
                        &sample["frame"]["report"],
                        &entry["viewport"],
                        &entry["scale_factor"],
                        Some(&sample["time_ms"]),
                        &tracked_labels,
                    );
                    frame["frame_ms"] = sample["frame_ms"].clone();
                    frame["initial_build_layout_record_ms"] =
                        entry["initial_build_layout_record_ms"].clone();
                    frame["within_minimum_window_size"] =
                        entry["within_minimum_window_size"].clone();
                    frame["stationary_assertions"] = entry["stationary_assertions"].clone();
                    frame["motion_assertions"] = entry["motion_assertions"].clone();
                    frame["settled_assertions"] = entry["settled_assertions"].clone();
                    frame["paint_clip_assertions"] = entry["paint_clip_assertions"].clone();
                    if let Some(nodes) = frame["tracked_nodes"].as_array_mut() {
                        for node in nodes {
                            let key = node["id"].to_string();
                            let center = node["center"].as_array().and_then(|center| {
                                Some([center.first()?.as_f64()?, center.get(1)?.as_f64()?])
                            });
                            let delta = center.and_then(|center| {
                                previous_centers.insert(key.clone(), center).map(
                                    |previous: [f64; 2]| {
                                        [center[0] - previous[0], center[1] - previous[1]]
                                    },
                                )
                            });
                            node["delta_from_previous_sample"] =
                                delta.map_or(Value::Null, |delta| json!(delta));
                            let visual_center =
                                node["visual_center"].as_array().and_then(|center| {
                                    Some([center.first()?.as_f64()?, center.get(1)?.as_f64()?])
                                });
                            let visual_delta = visual_center.and_then(|center| {
                                previous_visual_centers.insert(key, center).map(
                                    |previous: [f64; 2]| {
                                        [center[0] - previous[0], center[1] - previous[1]]
                                    },
                                )
                            });
                            node["visual_delta_from_previous_sample"] =
                                visual_delta.map_or(Value::Null, |delta| json!(delta));
                        }
                    }
                    viewports.push(frame);
                }
            } else {
                let report = if entry["report"].is_object() {
                    &entry["report"]
                } else {
                    entry
                };
                viewports.push(summarize_report(
                    entry,
                    report,
                    &entry["viewport"],
                    &entry["scale_factor"],
                    None,
                    &tracked_labels,
                ));
                if let Some(viewport) = viewports.last_mut() {
                    viewport["within_minimum_window_size"] =
                        entry["within_minimum_window_size"].clone();
                }
            }
        }
    } else if output["report"].is_object() {
        viewports.push(summarize_report(
            output,
            &output["report"],
            &output["report"]["viewport"],
            &output["report"]["scale_factor"],
            None,
            &tracked_labels,
        ));
        if let Some(viewport) = viewports.last_mut() {
            viewport["within_minimum_window_size"] = output
                .get("viewport_within_minimum_window_size")
                .cloned()
                .unwrap_or(Value::Null);
        }
    }

    let viewport_checks_passed = viewports.iter().all(|viewport| {
        let assertions_passed = |key: &str| {
            viewport[key].as_array().is_none_or(|assertions| {
                assertions.iter().all(|item| {
                    item["passed"].as_bool().unwrap_or_else(|| {
                        item["centered"] == true
                            || item["aligned"] == true
                            || item["stationary"] == true
                            || item["moved"] == true
                            || item["settled"] == true
                    })
                })
            })
        };
        let regression_passed = viewport["visual_regression"]["matches"] != false;
        let focus_order_passed = viewport["focus_order_probe"]["passed"].as_bool() != Some(false);
        assertions_passed("center_assertions")
            && assertions_passed("bounds_assertions")
            && assertions_passed("region_color_assertions")
            && assertions_passed("text_assertions")
            && assertions_passed("focus_assertions")
            && focus_order_passed
            && assertions_passed("target_state_assertions")
            && assertions_passed("state_assertions")
            && assertions_passed("size_range_assertions")
            && assertions_passed("alignment_assertions")
            && assertions_passed("overlap_assertions")
            && assertions_passed("gap_assertions")
            && assertions_passed("visual_alignment_assertions")
            && assertions_passed("ink_center_assertions")
            && assertions_passed("ink_layout_center_assertions")
            && assertions_passed("visual_center_assertions")
            && assertions_passed("overflow_assertions")
            && assertions_passed("paint_clip_assertions")
            && assertions_passed("stationary_assertions")
            && assertions_passed("motion_assertions")
            && assertions_passed("settled_assertions")
            && assertions_passed("quality_assertions")
            && regression_passed
    });
    let initial_build_max_ms = viewports
        .iter()
        .filter_map(|viewport| viewport["initial_build_layout_record_ms"].as_f64())
        .fold(0.0f64, f64::max);
    let window_titles = output["reports"]
        .as_array()
        .map(|reports| {
            reports
                .iter()
                .map(|report| {
                    json!({
                        "viewport": report["viewport"],
                        "title": report["window_title"],
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![json!({"title": output["window_title"]})]);
    json!({
        "format": "amec.measure.summary.v1",
        "tracked_labels": tracked_labels,
        "window_constraints": output["window_constraints"].clone(),
        "window_titles": window_titles,
        "all_viewports_within_minimum_window_size": viewports
            .iter()
            .all(|viewport| viewport["within_minimum_window_size"] == true),
        "passed": viewport_checks_passed
            && output["overflow_budget_passed"] == true
            && output["overflow_assertions_passed"] == true
            && output["paint_clip_assertions_passed"] == true
            && output["overlap_assertions_passed"] == true
            && output["bounds_assertions_passed"].as_bool().unwrap_or(true)
            && output["region_color_assertions_passed"].as_bool().unwrap_or(true)
            && output["text_assertions_passed"].as_bool().unwrap_or(true)
            && output["focus_assertions_passed"].as_bool().unwrap_or(true)
            && output["focus_order_assertions_passed"].as_bool().unwrap_or(true)
            && output["target_state_assertions_passed"].as_bool().unwrap_or(true)
            && output["state_assertions_passed"].as_bool().unwrap_or(true)
            && output["scenario_passed"].as_bool().unwrap_or(true)
            && output["visual_changed_passed"].as_bool().unwrap_or(true)
            && output["gap_assertions_passed"] == true
            && output["text_clip_budget_passed"] == true
            && output["click_dispatch_budget_passed"] == true
            && output["headless_frame_budget_passed"] == true
            && output["cursor_assertions_passed"].as_bool().unwrap_or(true)
            && output["ime_cursor_area_assertions_passed"]
                .as_bool()
                .unwrap_or(true)
            && output["ime_input_assertions_passed"].as_bool().unwrap_or(true)
            && output["window_title_assertions_passed"].as_bool().unwrap_or(true),
        "timing": {
            "compile_ms": output["compile_ms"],
            "headless_build_layout_and_record_ms": output["headless_build_layout_and_record_ms"],
            "initial_build_layout_record_max_ms": initial_build_max_ms,
            "headless_frame_max_ms": output["headless_frame_max_ms"],
            "headless_frame_budget_ms": output["headless_frame_budget_ms"],
            "click_dispatch_ms": summarize_click_timings(&output["clicks"]),
            "scope": output["timing_scope"],
        },
        "clicks": output["clicks"],
        "drags": output["drags"].as_array().cloned().unwrap_or_default(),
        "gestures": output["gestures"],
        "region_color_assertions_passed": output["region_color_assertions_passed"],
        "typing": output["typing"],
        "key_presses": output["key_presses"],
        "focus_moves": output["focus_moves"],
        "scale_changes": output["scale_changes"],
        "system_theme_changes": output["system_theme_changes"],
        "window_focus_changes": output["window_focus_changes"],
        "cursor_assertions": output["cursor_assertions"],
        "cursor_assertions_passed": output["cursor_assertions_passed"],
        "ime_cursor_area_assertions": output["ime_cursor_area_assertions"],
        "ime_cursor_area_assertions_passed": output["ime_cursor_area_assertions_passed"],
        "file_drops": output["file_drops"],
        "ime_input_assertions": output["ime_input_assertions"],
        "ime_input_assertions_passed": output["ime_input_assertions_passed"],
        "scenario_passed": output["scenario_passed"],
        "visual_changed_passed": output["visual_changed_passed"],
        "window_title_assertions": output["window_title_assertions"],
        "window_title_assertions_passed": output["window_title_assertions_passed"],
        "viewports": viewports,
    })
}

pub fn compact_measurement_output(output: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;

    let summary = summarize_measurement_output(output);
    let passed = summary["passed"].as_bool().unwrap_or(false);
    let source = output["source"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut overflows = 0u64;
    let mut clipped = 0u64;
    let mut missing_glyphs = 0u64;
    let mut issues = Vec::new();

    if let Some(viewports) = summary["viewports"].as_array() {
        for vp in viewports {
            let vp_overflows = vp["layout_overflows"].as_u64().unwrap_or(0);
            let vp_clipped = vp["clipped_text_pixels"].as_u64().unwrap_or(0);
            let vp_missing = vp["missing_glyphs"].as_u64().unwrap_or(0);
            overflows += vp_overflows;
            clipped += vp_clipped;
            missing_glyphs += vp_missing;

            if let Some(details) = vp["overflow_details"].as_array() {
                for detail in details {
                    let mut issue = json!({
                        "kind": "overflow",
                        "node": detail["node"],
                        "parent": detail["parent"],
                        "overflow_x": detail["overflow_x"],
                        "overflow_y": detail["overflow_y"],
                        "hint": "constrain child width/height or allow wrapping/scrolling",
                    });
                    if let Some(src) = &source {
                        issue["location"] = json!(src);
                    }
                    issues.push(issue);
                }
            }
            if vp_clipped > 0 {
                let mut issue = json!({
                    "kind": "clipped_text",
                    "pixels": vp_clipped,
                    "hint": "increase container bounds or shorten label text",
                });
                if let Some(src) = &source {
                    issue["location"] = json!(src);
                }
                issues.push(issue);
            }
            if vp_missing > 0 {
                let mut issue = json!({
                    "kind": "missing_glyphs",
                    "count": vp_missing,
                    "hint": "ensure fallback fonts cover the rendered script/emoji",
                });
                if let Some(src) = &source {
                    issue["location"] = json!(src);
                }
                issues.push(issue);
            }
        }
    }

    if !passed && issues.is_empty() {
        let mut issue = json!({
            "kind": "assertion_failed",
            "hint": "re-run with --output summary or --output json for full details",
        });
        if let Some(src) = &source {
            issue["location"] = json!(src);
        }
        issues.push(issue);
    }

    json!({
        "format": "amec.measure.compact.v1",
        "passed": passed,
        "overflows": overflows,
        "clipped": clipped,
        "missing_glyphs": missing_glyphs,
        "issues": issues,
    })
}

#[cfg(test)]
mod tests {
    use super::{compact_measurement_output, summarize_measurement_output};

    #[test]
    fn summary_preserves_drags_array_and_defaults_to_empty() {
        let mut output = serde_json::json!({
            "compile_ms": 1.0,
            "headless_build_layout_and_record_ms": 2.0,
            "headless_frame_max_ms": 3.0,
            "headless_frame_budget_ms": null,
            "timing_scope": "test",
            "clicks": [],
            "gestures": [],
            "typing": [],
            "key_presses": [],
            "focus_moves": [],
            "scale_changes": [],
            "system_theme_changes": [],
            "window_focus_changes": [],
            "cursor_assertions": [],
            "ime_cursor_area_assertions": [],
            "file_drops": [],
            "ime_input_assertions": [],
            "window_title_assertions": [],
            "overflow_budget_passed": true,
            "overflow_assertions_passed": true,
            "paint_clip_assertions_passed": true,
            "text_clip_budget_passed": true,
            "click_dispatch_budget_passed": true,
            "headless_frame_budget_passed": true,
            "reports": []
        });
        let empty_summary = summarize_measurement_output(&output);
        assert_eq!(empty_summary["drags"], serde_json::json!([]));

        output["drags"] = serde_json::json!([
            {
                "from": [10.0, 20.0],
                "to": [110.0, 20.0],
                "steps": 12,
                "p50_ms": 0.5,
                "p95_ms": 0.9,
                "max_ms": 1.1,
                "mean_ms": 0.6,
                "layout_jitter_count": 0,
                "gpu_p50_ms": null,
                "gpu_p95_ms": null,
                "viewport": [800, 600],
                "scale_factor": 2.0
            },
            {
                "from": [20.0, 40.0],
                "to": [20.0, 140.0],
                "steps": 40,
                "p50_ms": 0.4,
                "p95_ms": 0.8,
                "max_ms": 1.0,
                "mean_ms": 0.5,
                "layout_jitter_count": 1,
                "gpu_p50_ms": 0.3,
                "gpu_p95_ms": 0.5,
                "viewport": [800, 600],
                "scale_factor": 2.0
            }
        ]);
        let populated_summary = summarize_measurement_output(&output);
        let drags = populated_summary["drags"].as_array().expect("drags array");
        assert_eq!(drags.len(), 2);
        assert_eq!(drags[0]["steps"], 12);
        assert_eq!(drags[1]["steps"], 40);
        assert_eq!(drags[1]["gpu_p95_ms"], 0.5);
        assert_eq!(drags[1]["layout_jitter_count"], 1);
    }
    #[test]
    fn compact_output_is_concise_and_surfaces_issues() {
        let passing = serde_json::json!({
            "overflow_budget_passed": true,
            "overflow_assertions_passed": true,
            "paint_clip_assertions_passed": true,
            "overlap_assertions_passed": true,
            "gap_assertions_passed": true,
            "text_clip_budget_passed": true,
            "click_dispatch_budget_passed": true,
            "headless_frame_budget_passed": true,
            "reports": []
        });
        let compact = compact_measurement_output(&passing);
        assert_eq!(compact["format"], "amec.measure.compact.v1");
        assert_eq!(compact["passed"], true);
        assert_eq!(compact["overflows"], 0);
        assert_eq!(compact["clipped"], 0);
        assert_eq!(compact["missing_glyphs"], 0);
        assert_eq!(compact["issues"], serde_json::json!([]));
        let pretty = serde_json::to_string_pretty(&compact).expect("serialize compact");
        assert!(
            pretty.lines().count() < 15,
            "compact output too long:\n{pretty}"
        );

        let failing = serde_json::json!({
            "source": "app.ame",
            "overflow_budget_passed": false,
            "overflow_assertions_passed": true,
            "paint_clip_assertions_passed": true,
            "overlap_assertions_passed": true,
            "gap_assertions_passed": true,
            "text_clip_budget_passed": false,
            "click_dispatch_budget_passed": true,
            "headless_frame_budget_passed": true,
            "reports": [{
                "viewport": { "width": 800, "height": 600 },
                "scale_factor": 1.0,
                "nodes": [],
                "overflows": [{
                    "node": 1,
                    "parent": 0,
                    "horizontal": true,
                    "vertical": false,
                    "overflow_x": 12.0,
                    "overflow_y": 0.0
                }],
                "text_rasters": [{
                    "clipped_pixels": 5,
                    "missing_glyphs": 2
                }]
            }]
        });
        let fail_compact = compact_measurement_output(&failing);
        assert_eq!(fail_compact["passed"], false);
        assert_eq!(fail_compact["overflows"], 1);
        assert_eq!(fail_compact["clipped"], 5);
        assert_eq!(fail_compact["missing_glyphs"], 2);
        let issues = fail_compact["issues"].as_array().expect("issues array");
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0]["kind"], "overflow");
        assert_eq!(issues[0]["location"], "app.ame");
        assert_eq!(issues[1]["kind"], "clipped_text");
        assert_eq!(issues[2]["kind"], "missing_glyphs");
    }

    fn base_output() -> serde_json::Value {
        serde_json::json!({
            "overflow_budget_passed": true,
            "overflow_assertions_passed": true,
            "paint_clip_assertions_passed": true,
            "overlap_assertions_passed": true,
            "gap_assertions_passed": true,
            "text_clip_budget_passed": true,
            "click_dispatch_budget_passed": true,
            "headless_frame_budget_passed": true,
            "reports": []
        })
    }

    #[test]
    fn failing_focus_order_probe_fails_summary_and_compact() {
        let mut output = base_output();
        output["reports"] = serde_json::json!([{
            "viewport": { "width": 800, "height": 600 },
            "scale_factor": 1.0,
            "report": { "nodes": [], "overflows": [], "text_rasters": [] },
            "focus_order_probe": { "passed": false, "forward_labels": [] }
        }]);
        let summary = summarize_measurement_output(&output);
        assert_eq!(summary["passed"], false);
        assert_eq!(
            summary["viewports"][0]["focus_order_probe"]["passed"],
            false
        );
        let compact = compact_measurement_output(&output);
        assert_eq!(compact["passed"], false);
    }

    #[test]
    fn failing_target_state_assertions_fail_summary_and_compact() {
        let mut output = base_output();
        output["reports"] = serde_json::json!([{
            "viewport": { "width": 800, "height": 600 },
            "scale_factor": 1.0,
            "report": { "nodes": [], "overflows": [], "text_rasters": [] },
            "target_state_assertions": [{ "label": "Save", "kind": "focusable", "passed": false }]
        }]);
        let summary = summarize_measurement_output(&output);
        assert_eq!(summary["passed"], false);
        assert_eq!(
            summary["viewports"][0]["target_state_assertions"][0]["passed"],
            false
        );
        let compact = compact_measurement_output(&output);
        assert_eq!(compact["passed"], false);
    }

    #[test]
    fn failing_scenario_and_visual_changed_fail_summary_and_compact() {
        let mut output = base_output();
        output["scenario_passed"] = serde_json::json!(false);
        let summary = summarize_measurement_output(&output);
        assert_eq!(summary["passed"], false);
        assert_eq!(compact_measurement_output(&output)["passed"], false);

        let mut output = base_output();
        output["visual_changed_passed"] = serde_json::json!(false);
        let summary = summarize_measurement_output(&output);
        assert_eq!(summary["passed"], false);
        assert_eq!(compact_measurement_output(&output)["passed"], false);
    }
}
