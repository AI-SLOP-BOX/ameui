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

fn pick_unobscured_point(
    containers: &[ame_ui::widgets::ScrollContainerSnapshot],
    target: &ame_ui::widgets::ScrollContainerSnapshot,
) -> (f64, f64) {
    let default = (
        f64::from(target.x + target.width * 0.5),
        f64::from(target.y + target.height * 0.5),
    );
    let obscured_by_child = |px: f64, py: f64| {
        containers.iter().any(|other| {
            other.identity != target.identity
                && ame_ui::dsl_runtime_parity::scope_contains(&other.identity, &target.identity)
                && px >= f64::from(other.x)
                && px < f64::from(other.x + other.width)
                && py >= f64::from(other.y)
                && py < f64::from(other.y + other.height)
        })
    };
    if !obscured_by_child(default.0, default.1) {
        return default;
    }
    for yi in [0.1, 0.9, 0.25, 0.75, 0.5] {
        for xi in [0.5, 0.1, 0.9, 0.25, 0.75] {
            let px = f64::from(target.x + target.width * xi);
            let py = f64::from(target.y + target.height * yi);
            if !obscured_by_child(px, py) {
                return (px, py);
            }
        }
    }
    default
}

fn propagate_probe_error<T, E: std::fmt::Display>(
    result: Result<T, E>,
    context: &str,
) -> Result<T, String> {
    result.map_err(|error| format!("{context}: {error}"))
}

pub(crate) struct SweepScrollAuditConfig<'a> {
    pub(crate) selectors: &'a [String],
    pub(crate) assert_isolated: bool,
    pub(crate) max_p95_ms: Option<f64>,
    pub(crate) viewport: ame_ui::app::Viewport,
    pub(crate) scale: f32,
    pub(crate) sweep_scroll_dir: Option<&'a std::path::Path>,
}

struct SweepWheelOutcome {
    steps_swept: usize,
    leaked_to_outer: bool,
    stalled_before_end: bool,
    consumed_containers: Vec<String>,
    samples_ms: Vec<f64>,
}

struct SweepStopsOutcome {
    max_overflows: usize,
    clipped_pixels: u64,
    missing_glyphs: u64,
    reports: Vec<serde_json::Value>,
    samples_ms: Vec<f64>,
}

struct SweepSnapshotContext<'a> {
    dir: &'a std::path::Path,
    viewport: ame_ui::app::Viewport,
    scale: f32,
    region_idx: usize,
    selector: &'a str,
}

fn save_sweep_snapshot(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    ctx: &SweepSnapshotContext<'_>,
    point: (f64, f64),
    step_idx: usize,
) -> Result<serde_json::Value, String> {
    let (offset_y, max_offset_y) = harness
        .scroll_offset_at(point.0, point.1)
        .unwrap_or((0.0, 0.0));
    let image = harness
        .capture_snapshot()
        .map_err(|error| error.to_string())?;
    let file_path = ctx.dir.join(format!(
        "sweep_{}x{}_scale{}_r{}_step{:02}_y{:.0}.png",
        ctx.viewport.width, ctx.viewport.height, ctx.scale, ctx.region_idx, step_idx, offset_y
    ));
    ame_ui::testing::save_snapshot_png(&image, &file_path)?;
    Ok(serde_json::json!({
        "region": ctx.region_idx,
        "container_selector": ctx.selector,
        "step": step_idx,
        "offset_y": offset_y,
        "max_offset_y": max_offset_y,
        "viewport": [ctx.viewport.width, ctx.viewport.height],
        "scale_factor": ctx.scale,
        "path": file_path.display().to_string(),
    }))
}

struct SweepTarget<'a> {
    containers: &'a [ame_ui::widgets::ScrollContainerSnapshot],
    report: &'a HeadlessMeasurementReport,
    target: &'a ame_ui::widgets::ScrollContainerSnapshot,
    parent_idx: Option<usize>,
    selector: &'a str,
}

fn sweep_container_wheel(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    info: &SweepTarget<'_>,
    snapshot_ctx: Option<&SweepSnapshotContext<'_>>,
    sweep_snapshots: &mut Vec<serde_json::Value>,
) -> Result<SweepWheelOutcome, String> {
    let SweepTarget {
        containers,
        report,
        target,
        parent_idx,
        selector,
    } = *info;
    let mut outcome = SweepWheelOutcome {
        steps_swept: 0,
        leaked_to_outer: false,
        stalled_before_end: false,
        consumed_containers: Vec::new(),
        samples_ms: Vec::new(),
    };
    if target.max_offset <= 0.5 || target.width <= 0.0 || target.height <= 0.0 {
        return Ok(outcome);
    }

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
        let (cx, cy) = pick_unobscured_point(&before_all, target);
        let step_started = std::time::Instant::now();
        let consumed = propagate_probe_error(
            harness.scroll_at(cx, cy, dx, dy, true),
            "scroll_at failed",
        )?;
        outcome
            .samples_ms
            .push(step_started.elapsed().as_secs_f64() * 1000.0);
        let after_all = harness.scroll_containers();
        let mut moved_any = false;
        let mut self_moved = false;
        for (b, a) in before_all.iter().zip(after_all.iter()) {
            if (a.offset - b.offset).abs() <= 0.1 {
                continue;
            }
            moved_any = true;
            let cname = if b.identity == target.identity {
                self_moved = true;
                selector.to_owned()
            } else {
                if let Some(p) = parent_idx
                    && containers[p].identity == b.identity
                {
                    outcome.leaked_to_outer = true;
                }
                containers
                    .iter()
                    .position(|c| c.identity == b.identity)
                    .map_or_else(
                        || format_identity(&b.identity),
                        |idx| container_label(&containers[idx], idx, report),
                    )
            };
            if !outcome.consumed_containers.contains(&cname) {
                outcome.consumed_containers.push(cname);
            }
        }
        if !consumed || !moved_any || !self_moved {
            if self_before + 0.5 < target.max_offset {
                outcome.stalled_before_end = true;
            }
            break;
        }
        outcome.steps_swept += 1;
        if let Some(ctx) = snapshot_ctx {
            sweep_snapshots.push(save_sweep_snapshot(harness, ctx, (cx, cy), step_idx)?);
        }
    }

    Ok(outcome)
}

fn audit_container_stops(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    target: &ame_ui::widgets::ScrollContainerSnapshot,
) -> Result<SweepStopsOutcome, String> {
    let stops = [
        ("top", 0.0_f32),
        ("middle", target.max_offset.max(0.0) * 0.5),
        ("bottom", target.max_offset.max(0.0)),
    ];
    let mut outcome = SweepStopsOutcome {
        max_overflows: 0,
        clipped_pixels: 0,
        missing_glyphs: 0,
        reports: Vec::with_capacity(stops.len()),
        samples_ms: Vec::new(),
    };
    for (pos_name, requested) in stops {
        let stop_started = std::time::Instant::now();
        let (actual, max_offset) = harness
            .set_scroll_offset(&target.identity, requested)
            .map_err(|error| error.to_string())?
            .unwrap_or((0.0, target.max_offset));
        outcome
            .samples_ms
            .push(stop_started.elapsed().as_secs_f64() * 1000.0);
        let step_report = propagate_probe_error(
            harness.measurement_report(),
            "measurement_report failed during scroll sweep",
        )?;
        let pos_overflows = step_report.overflows.len();
        let pos_clipped = step_report
            .text_rasters
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.clipped_pixels));
        let pos_missing = step_report
            .text_rasters
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
        outcome.max_overflows = outcome.max_overflows.max(pos_overflows);
        outcome.clipped_pixels = outcome
            .clipped_pixels
            .saturating_add(pos_clipped);
        outcome.missing_glyphs = outcome
            .missing_glyphs
            .saturating_add(pos_missing);
        outcome.reports.push(serde_json::json!({
            "position": pos_name,
            "requested_offset": requested,
            "actual_offset": actual,
            "max_offset": max_offset,
            "overflows": pos_overflows,
            "clipped_text_pixels": pos_clipped,
            "missing_glyphs": pos_missing,
        }));
    }
    Ok(outcome)
}

fn sweep_percentile(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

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
    let mut sweep_samples_ms = Vec::new();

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

        let snapshot_ctx = resolved_sweep_dir
            .as_deref()
            .map(|dir| SweepSnapshotContext {
                dir,
                viewport,
                scale,
                region_idx,
                selector,
            });
        if let Some(ctx) = snapshot_ctx.as_ref() {
            let point = pick_unobscured_point(&containers, target);
            sweep_snapshots.push(save_sweep_snapshot(harness, ctx, point, 0)?);
        }

        let sweep_target = SweepTarget {
            containers: &containers,
            report,
            target,
            parent_idx,
            selector,
        };
        let wheel = sweep_container_wheel(
            harness,
            &sweep_target,
            snapshot_ctx.as_ref(),
            &mut sweep_snapshots,
        )?;
        let stops = audit_container_stops(harness, target)?;

        steps_swept += wheel.steps_swept;
        sweep_overflows = sweep_overflows.max(stops.max_overflows);
        sweep_clipped_pixels += stops.clipped_pixels;
        sweep_missing_glyphs += stops.missing_glyphs;
        any_leaked_to_outer |= wheel.leaked_to_outer;
        any_stalled_before_end |= wheel.stalled_before_end;
        sweep_samples_ms.extend(wheel.samples_ms);
        sweep_samples_ms.extend(stops.samples_ms);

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
            "consumed_containers": wheel.consumed_containers,
            "leaked_to_outer": wheel.leaked_to_outer,
            "stalled_before_end": wheel.stalled_before_end,
            "positions": stops.reports,
        }));
    }

    // Restore original scroll offsets and clear hover/pointer state left by
    // wheel dispatch so downstream probes (e.g. render_parity) see the clean
    // pre-sweep frame.
    let _ = harness.pointer_leave();
    for (id, offset) in &initial_offsets {
        let _ = harness.set_scroll_offset(id, *offset);
    }

    let layout_clean =
        sweep_overflows == 0 && sweep_clipped_pixels == 0 && sweep_missing_glyphs == 0;
    let isolation_clean = !assert_isolated || (!any_leaked_to_outer && !any_stalled_before_end);
    sweep_samples_ms.sort_by(f64::total_cmp);
    let p50_ms = sweep_percentile(&sweep_samples_ms, 0.50);
    let p95_ms = sweep_percentile(&sweep_samples_ms, 0.95);
    let max_ms = sweep_samples_ms.last().copied().unwrap_or(0.0);
    let timing_ok =
        !sweep_samples_ms.is_empty() && max_p95_ms.is_none_or(|budget| p95_ms <= budget);
    let passed = layout_clean && isolation_clean && timing_ok;

    let mut entry = serde_json::json!({
        "kind": "scroll_sweep",
        "steps_swept": steps_swept,
        "max_overflows": sweep_overflows,
        "clipped_text_pixels": sweep_clipped_pixels,
        "missing_glyphs": sweep_missing_glyphs,
        "leaked_to_outer": any_leaked_to_outer,
        "stalled_before_end": any_stalled_before_end,
        "interaction_samples": sweep_samples_ms.len(),
        "p50_ms": p50_ms,
        "p95_ms": p95_ms,
        "max_ms": max_ms,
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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_errors_propagate_instead_of_defaulting_to_clean() {
        let scroll_err = propagate_probe_error(Err::<bool, _>("boom"), "scroll_at failed")
            .expect_err("scroll_at errors must fail the sweep");
        assert!(scroll_err.contains("scroll_at failed: boom"), "{scroll_err}");

        let report_err = propagate_probe_error(
            Err::<HeadlessMeasurementReport, _>("measure boom"),
            "measurement_report failed during scroll sweep",
        )
        .expect_err("measurement_report errors must fail the sweep");
        assert!(
            report_err.contains("measurement_report failed during scroll sweep: measure boom"),
            "{report_err}"
        );

        assert_eq!(
            propagate_probe_error(Ok::<bool, &str>(true), "scroll_at failed").unwrap(),
            true
        );
    }
}
