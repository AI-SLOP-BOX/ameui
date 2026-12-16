use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};
use std::collections::HashSet;

fn format_identity(path: &ame_ui::view::NodePath) -> String {
    path.segments
        .iter()
        .map(|seg| format!("{seg:?}"))
        .collect::<Vec<_>>()
        .join("/")
}

fn container_label(
    container: &ame_ui::widgets::ScrollContainerSnapshot,
    index: usize,
    report: &HeadlessMeasurementReport,
) -> String {
    if let Some(node) = report
        .nodes
        .iter()
        .find(|n| n.identity == container.identity)
        && let Some(label) = node
            .accessibility_name
            .as_deref()
            .or(node.label.as_deref())
            .filter(|s| !s.is_empty())
    {
        return label.to_owned();
    }
    if container.horizontal {
        format!("horizontal_scroll_view#{index}")
    } else {
        format!("scroll_view#{index}")
    }
}

fn resolve_container_indices(
    containers: &[ame_ui::widgets::ScrollContainerSnapshot],
    report: &HeadlessMeasurementReport,
    selectors: &[String],
) -> Result<Vec<(usize, String)>, String> {
    if selectors.is_empty() || selectors.iter().any(|s| s.eq_ignore_ascii_case("all")) {
        return Ok(containers
            .iter()
            .enumerate()
            .map(|(idx, c)| (idx, container_label(c, idx, report)))
            .collect());
    }

    let mut chosen = Vec::new();
    let mut seen = HashSet::new();
    for raw in selectors {
        let trimmed = raw.trim();
        let matched_idx = if let Some(idx_str) = trimmed.strip_prefix("index:") {
            let idx = idx_str
                .parse::<usize>()
                .map_err(|_| format!("invalid scroll container index `{trimmed}`"))?;
            if idx >= containers.len() {
                return Err(format!(
                    "--sweep-scroll `{trimmed}` out of range (found {} scroll containers)",
                    containers.len()
                ));
            }
            Some(idx)
        } else if let Some(id_str) = trimmed.strip_prefix("id:") {
            containers
                .iter()
                .position(|c| format_identity(&c.identity) == id_str)
        } else {
            let direct = containers
                .iter()
                .enumerate()
                .find(|(idx, c)| {
                    format_identity(&c.identity) == trimmed
                        || container_label(c, *idx, report) == trimmed
                })
                .map(|(idx, _)| idx);
            if direct.is_some() {
                direct
            } else {
                // Match by descendant text/accessibility label, preferring the
                // innermost enclosing scroll container when nested.
                let matching_nodes: Vec<&ame_ui::view::NodePath> = report
                    .nodes
                    .iter()
                    .filter(|n| {
                        n.label.as_deref() == Some(trimmed)
                            || n.accessibility_name.as_deref() == Some(trimmed)
                    })
                    .map(|n| &n.identity)
                    .collect();
                containers
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| {
                        matching_nodes.iter().any(|node_id| {
                            ame_ui::dsl_runtime_parity::scope_contains(node_id, &c.identity)
                        })
                    })
                    .max_by_key(|(_, c)| c.identity.segments.len())
                    .map(|(idx, _)| idx)
            }
        };

        let Some(idx) = matched_idx else {
            return Err(format!(
                "--sweep-scroll selector `{trimmed}` matched no scroll container"
            ));
        };
        if seen.insert(idx) {
            chosen.push((idx, trimmed.to_owned()));
        }
    }
    Ok(chosen)
}

pub(crate) struct SweepScrollAuditConfig<'a> {
    pub(crate) selectors: &'a [String],
    pub(crate) assert_isolated: bool,
    pub(crate) max_p95_ms: Option<f64>,
    pub(crate) viewport: ame_ui::app::Viewport,
    pub(crate) scale: f32,
    pub(crate) sweep_scroll_dir: Option<&'a std::path::Path>,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run_sweep_scroll_audit(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &HeadlessMeasurementReport,
    config: SweepScrollAuditConfig<'_>,
) -> Result<(serde_json::Value, bool), String> {
    let SweepScrollAuditConfig {
        selectors,
        assert_isolated,
        max_p95_ms,
        viewport,
        scale,
        sweep_scroll_dir,
    } = config;
    let containers = harness.scroll_containers();
    let initial_offsets: Vec<(ame_ui::view::NodePath, f32)> = containers
        .iter()
        .map(|c| (c.identity.clone(), c.offset))
        .collect();
    let selected = resolve_container_indices(&containers, report, selectors)?;

    let resolved_sweep_dir = sweep_scroll_dir.map(|dir| {
        crate::measure::measure_tail::measurement_output_path(dir, viewport, scale, None)
    });
    if let Some(dir) = resolved_sweep_dir.as_ref() {
        std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }

    let mut steps_swept = 0usize;
    let mut sweep_overflows = 0usize;
    let mut sweep_clipped_pixels = 0u64;
    let mut sweep_missing_glyphs = 0u64;
    let mut sweep_snapshots = Vec::new();
    let mut container_reports = Vec::new();
    let mut any_leaked_to_outer = false;
    let mut any_stalled_before_end = false;
    let mut all_monotonic = true;
    let mut all_frame_ms: Vec<f64> = Vec::new();

    for (region_idx, (container_idx, selector)) in selected.iter().enumerate() {
        let target = &containers[*container_idx];
        let parent_idx = containers
            .iter()
            .enumerate()
            .filter(|(idx, other)| {
                *idx != *container_idx
                    && ame_ui::dsl_runtime_parity::scope_contains(&target.identity, &other.identity)
            })
            .max_by_key(|(_, other)| other.identity.segments.len())
            .map(|(idx, _)| idx);
        let parent_selector = parent_idx.map(|p| container_label(&containers[p], p, report));

        // Reset all containers to top before auditing this container independently.
        for (id, _) in &initial_offsets {
            let _ = harness.set_scroll_offset(id, 0.0);
        }

        let (cx, cy) = {
            let default = (
                f64::from(target.x + target.width * 0.5),
                f64::from(target.y + target.height * 0.5),
            );
            let obscured_by_child = |px: f64, py: f64| {
                containers.iter().enumerate().any(|(idx, other)| {
                    idx != *container_idx
                        && ame_ui::dsl_runtime_parity::scope_contains(
                            &other.identity,
                            &target.identity,
                        )
                        && px >= f64::from(other.x)
                        && px < f64::from(other.x + other.width)
                        && py >= f64::from(other.y)
                        && py < f64::from(other.y + other.height)
                })
            };
            if !obscured_by_child(default.0, default.1) {
                default
            } else {
                let mut picked = None;
                'probe: for yi in [0.1, 0.9, 0.25, 0.75, 0.5] {
                    for xi in [0.5, 0.1, 0.9, 0.25, 0.75] {
                        let px = f64::from(target.x + target.width * xi);
                        let py = f64::from(target.y + target.height * yi);
                        if !obscured_by_child(px, py) {
                            picked = Some((px, py));
                            break 'probe;
                        }
                    }
                }
                picked.unwrap_or(default)
            }
        };
        let mut leaked_to_outer = false;
        let mut stalled_before_end = false;
        let mut monotonic = true;
        let mut step_timings: Vec<serde_json::Value> = Vec::new();
        let mut consumed_containers: Vec<String> = Vec::new();

        if let Some(dir) = resolved_sweep_dir.as_ref() {
            let (offset_y, max_offset_y) = harness.scroll_offset_at(cx, cy).unwrap_or((0.0, 0.0));
            let image = harness
                .capture_snapshot()
                .map_err(|error| error.to_string())?;
            let file_path = dir.join(format!(
                "sweep_{}x{}_scale{}_r{}_step{:02}_y{:.0}.png",
                viewport.width, viewport.height, scale, region_idx, 0, offset_y
            ));
            ame_ui::testing::save_snapshot_png(&image, &file_path)?;
            sweep_snapshots.push(serde_json::json!({
                "region": region_idx,
                "container_selector": selector,
                "step": 0,
                "offset_y": offset_y,
                "max_offset_y": max_offset_y,
                "viewport": [viewport.width, viewport.height],
                "scale_factor": scale,
                "path": file_path.display().to_string(),
            }));
        }

        // Exercise wheel input from top toward bottom and record which container(s) consumed it.
        if target.max_offset > 0.5 && target.width > 0.0 && target.height > 0.0 {
            for step_idx in 1..=8 {
                let before_all = harness.scroll_containers();
                let self_before = before_all
                    .iter()
                    .find(|c| c.identity == target.identity)
                    .map_or(0.0, |c| c.offset);
                let remaining = f64::from((target.max_offset - self_before).max(0.0));
                if remaining <= 0.5 {
                    break;
                }
                // Keep each wheel step within the target container's remaining
                // travel so outer-leak checks catch true misrouting rather than
                // intentional overscroll chaining past the end.
                let step_mag = (f64::from(target.max_offset) / 4.0)
                    .clamp(16.0, 120.0)
                    .min(remaining);
                let (dx, dy) = if target.horizontal {
                    (-step_mag, 0.0)
                } else {
                    (0.0, -step_mag)
                };
                let step_started = std::time::Instant::now();
                let consumed = harness.scroll_at(cx, cy, dx, dy, true).unwrap_or(false);
                let frame_ms = step_started.elapsed().as_secs_f64() * 1000.0;
                all_frame_ms.push(frame_ms);
                let after_all = harness.scroll_containers();
                let self_after = after_all
                    .iter()
                    .find(|c| c.identity == target.identity)
                    .map_or(self_before, |c| c.offset);
                if self_after + 0.01 < self_before {
                    monotonic = false;
                }
                step_timings.push(serde_json::json!({
                    "step": step_idx,
                    "delta_x": dx,
                    "delta_y": dy,
                    "scroll_offset": self_after,
                    "frame_ms": frame_ms,
                }));
                let mut moved_any = false;
                let mut self_moved = false;
                for (b, a) in before_all.iter().zip(after_all.iter()) {
                    if (a.offset - b.offset).abs() > 0.1 {
                        moved_any = true;
                        let cname = if b.identity == target.identity {
                            self_moved = true;
                            selector.clone()
                        } else {
                            if let Some(p) = parent_idx
                                && containers[p].identity == b.identity
                            {
                                leaked_to_outer = true;
                            }
                            containers
                                .iter()
                                .position(|c| c.identity == b.identity)
                                .map_or_else(
                                    || format_identity(&b.identity),
                                    |idx| container_label(&containers[idx], idx, report),
                                )
                        };
                        if !consumed_containers.contains(&cname) {
                            consumed_containers.push(cname);
                        }
                    }
                }
                if !consumed || !moved_any {
                    if self_before + 0.5 < target.max_offset {
                        stalled_before_end = true;
                    }
                    break;
                }
                if !self_moved && self_before + 0.5 < target.max_offset {
                    stalled_before_end = true;
                    break;
                }
                steps_swept += 1;
                if let Some(dir) = resolved_sweep_dir.as_ref() {
                    let (offset_y, max_offset_y) =
                        harness.scroll_offset_at(cx, cy).unwrap_or((0.0, 0.0));
                    let image = harness
                        .capture_snapshot()
                        .map_err(|error| error.to_string())?;
                    let file_path = dir.join(format!(
                        "sweep_{}x{}_scale{}_r{}_step{:02}_y{:.0}.png",
                        viewport.width, viewport.height, scale, region_idx, step_idx, offset_y
                    ));
                    ame_ui::testing::save_snapshot_png(&image, &file_path)?;
                    sweep_snapshots.push(serde_json::json!({
                        "region": region_idx,
                        "container_selector": selector,
                        "step": step_idx,
                        "offset_y": offset_y,
                        "max_offset_y": max_offset_y,
                        "viewport": [viewport.width, viewport.height],
                        "scale_factor": scale,
                        "path": file_path.display().to_string(),
                    }));
                }
            }
        }

        // Audit deterministic top / middle / bottom stops for this container.
        let stops = [
            ("top", 0.0_f32),
            ("middle", target.max_offset.max(0.0) * 0.5),
            ("bottom", target.max_offset.max(0.0)),
        ];
        let mut position_reports = Vec::with_capacity(stops.len());
        for (pos_name, requested) in stops {
            let (actual, max_offset) = harness
                .set_scroll_offset(&target.identity, requested)
                .map_err(|error| error.to_string())?
                .unwrap_or((0.0, target.max_offset));
            let mut pos_overflows = 0usize;
            let mut pos_clipped = 0u64;
            let mut pos_missing = 0u64;
            if let Ok(step_report) = harness.measurement_report() {
                pos_overflows = step_report.overflows.len();
                pos_clipped = step_report
                    .text_rasters
                    .iter()
                    .fold(0u64, |acc, r| acc.saturating_add(r.clipped_pixels));
                pos_missing = step_report
                    .text_rasters
                    .iter()
                    .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
                sweep_overflows = sweep_overflows.max(pos_overflows);
                sweep_clipped_pixels += pos_clipped;
                sweep_missing_glyphs += pos_missing;
            }
            position_reports.push(serde_json::json!({
                "position": pos_name,
                "requested_offset": requested,
                "actual_offset": actual,
                "max_offset": max_offset,
                "overflows": pos_overflows,
                "clipped_text_pixels": pos_clipped,
                "missing_glyphs": pos_missing,
            }));
        }

        any_leaked_to_outer |= leaked_to_outer;
        any_stalled_before_end |= stalled_before_end;
        all_monotonic &= monotonic;

        container_reports.push(serde_json::json!({
            "container_selector": selector,
            "identity": target.identity,
            "viewport": [viewport.width, viewport.height],
            "scale_factor": scale,
            "horizontal": target.horizontal,
            "bounds": [target.x, target.y, target.width, target.height],
            "max_offset": target.max_offset,
            "is_nested": parent_idx.is_some(),
            "parent_selector": parent_selector,
            "consumed_containers": consumed_containers,
            "leaked_to_outer": leaked_to_outer,
            "stalled_before_end": stalled_before_end,
            "monotonic": monotonic,
            "steps": step_timings,
            "positions": position_reports,
        }));
    }

    // Restore original scroll offsets so downstream assertions see the pre-sweep state.
    for (id, offset) in &initial_offsets {
        let _ = harness.set_scroll_offset(id, *offset);
    }

    let (p50_frame_ms, p95_frame_ms, max_frame_ms) = if all_frame_ms.is_empty() {
        (0.0, 0.0, 0.0)
    } else {
        let mut sorted = all_frame_ms.clone();
        sorted.sort_by(f64::total_cmp);
        let p50 = sorted[((sorted.len() - 1) * 50) / 100];
        let p95 = sorted[((sorted.len() - 1) * 95) / 100];
        let max_v = sorted[sorted.len() - 1];
        (p50, p95, max_v)
    };
    let frame_budget_ok = max_p95_ms.is_none_or(|budget| p95_frame_ms <= budget);
    let layout_clean =
        sweep_overflows == 0 && sweep_clipped_pixels == 0 && sweep_missing_glyphs == 0;
    let isolation_clean = !assert_isolated || (!any_leaked_to_outer && !any_stalled_before_end);
    let passed = layout_clean && isolation_clean && all_monotonic && frame_budget_ok;

    let mut entry = serde_json::json!({
        "kind": "scroll_sweep",
        "steps_swept": steps_swept,
        "max_overflows": sweep_overflows,
        "clipped_text_pixels": sweep_clipped_pixels,
        "missing_glyphs": sweep_missing_glyphs,
        "leaked_to_outer": any_leaked_to_outer,
        "stalled_before_end": any_stalled_before_end,
        "monotonic": all_monotonic,
        "p50_frame_ms": p50_frame_ms,
        "p95_frame_ms": p95_frame_ms,
        "max_frame_ms": max_frame_ms,
        "max_p95_ms": max_p95_ms,
        "containers": container_reports,
        "passed": passed,
    });
    if let Some(dir) = resolved_sweep_dir.as_ref() {
        entry["snapshot_dir"] = serde_json::json!(dir.display().to_string());
        entry["snapshots"] = serde_json::json!(sweep_snapshots);
    }

    Ok((entry, passed))
}
