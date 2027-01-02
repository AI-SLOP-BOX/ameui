use super::*;

pub(super) fn run_probe_scenario(
    client: &mut ProbeClient,
    steps: &[Value],
    temp_dir: &Path,
    _viewport: ame_ui::app::Viewport,
    full_page: bool,
    pixel_threshold: u8,
    drag_timings: &mut Vec<Value>,
    during_snapshots: &mut Vec<(usize, f64, PathBuf)>,
) -> Result<(), String> {
    let scenario_undo_baseline = scenario_undo_snapshot(client)?;
    let mut drag_index = 0usize;
    for (index, step) in steps.iter().enumerate() {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("kind"))
            .and_then(Value::as_str)
            .ok_or_else(|| format!("scenario step {index} is missing `op`"))?;
        let undo_baseline = scenario_undo_snapshot(client)?;
        match op {
            "pointer" => {
                let x = step
                    .get("x")
                    .and_then(Value::as_f64)
                    .ok_or("pointer step requires `x`")?;
                let y = step
                    .get("y")
                    .and_then(Value::as_f64)
                    .ok_or("pointer step requires `y`")?;
                client.call(json!({ "op": "move_pointer", "x": x, "y": y }))?;
            }
            "click" => {
                let (Some(x), Some(y)) = (
                    step.get("x").and_then(Value::as_f64),
                    step.get("y").and_then(Value::as_f64),
                ) else {
                    return Err("unsupported step 'click' without x/y for --app-bin".into());
                };
                client.call(json!({ "op": "click", "x": x, "y": y }))?;
            }
            "scroll" => {
                let x = step.get("x").and_then(Value::as_f64).unwrap_or(640.0);
                let y = step.get("y").and_then(Value::as_f64).unwrap_or(400.0);
                let dx = step.get("delta_x").and_then(Value::as_f64).unwrap_or(0.0);
                let dy = step.get("delta_y").and_then(Value::as_f64).unwrap_or(0.0);
                client.call(json!({
                    "op": "scroll",
                    "x": x,
                    "y": y,
                    "dx": dx,
                    "dy": dy,
                }))?;
            }
            "wait" | "wait_for" | "advance_ms" => {
                let ms = step
                    .get("ms")
                    .or_else(|| step.get("duration_ms"))
                    .and_then(Value::as_u64)
                    .unwrap_or(16);
                client.call(json!({ "op": "advance_ms", "ms": ms }))?;
            }
            "snapshot" | "screenshot" => {
                let path = step
                    .get("path")
                    .or_else(|| step.get("snapshot"))
                    .or_else(|| step.get("screenshot"))
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| temp_dir.join(format!("scenario-snapshot-{index}.png")));
                client.call(json!({
                    "op": "snapshot",
                    "path": path.to_string_lossy(),
                    "full_page": full_page,
                }))?;
            }
            "canvas_pointer" => {
                let mut request = serde_json::Map::new();
                request.insert("op".into(), json!("canvas_pointer"));
                for key in [
                    "canvas_id",
                    "phase",
                    "x",
                    "y",
                    "button",
                    "click_count",
                    "modifiers",
                    "pressure",
                    "coalesced_samples",
                    "pointer_id",
                    "tilt",
                    "kind",
                    "delta_x",
                    "delta_y",
                    "space_pressed",
                    "locked",
                ] {
                    if let Some(value) = step.get(key) {
                        request.insert(key.to_owned(), value.clone());
                    }
                }
                client.call(Value::Object(request))?;
                scenario_undo_assert(client, &undo_baseline, step)?;
            }
            "drag" => {
                let (sx, sy) = if let Some(from) = step.get("from").and_then(Value::as_array)
                    && from.len() == 2
                {
                    (
                        from[0].as_f64().ok_or("invalid drag.from[0]")?,
                        from[1].as_f64().ok_or("invalid drag.from[1]")?,
                    )
                } else {
                    (
                        step.get("start_x")
                            .and_then(Value::as_f64)
                            .ok_or("drag requires `from` or `start_x`/`start_y`")?,
                        step.get("start_y")
                            .and_then(Value::as_f64)
                            .ok_or("drag requires `from` or `start_x`/`start_y`")?,
                    )
                };
                let (ex, ey) = if let Some(to) = step.get("to").and_then(Value::as_array)
                    && to.len() == 2
                {
                    (
                        to[0].as_f64().ok_or("invalid drag.to[0]")?,
                        to[1].as_f64().ok_or("invalid drag.to[1]")?,
                    )
                } else {
                    (
                        step.get("end_x")
                            .and_then(Value::as_f64)
                            .ok_or("drag requires `to` or `end_x`/`end_y`")?,
                        step.get("end_y")
                            .and_then(Value::as_f64)
                            .ok_or("drag requires `to` or `end_x`/`end_y`")?,
                    )
                };
                let steps = step
                    .get("steps")
                    .and_then(Value::as_u64)
                    .map_or(16u64, |s| s.clamp(1, 500));
                let modifiers = scenario_string_list(step, "modifiers")?.unwrap_or_default();
                let modifiers_at = step
                    .get("modifiers_at")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let snapshot_at = step.get("snapshot_at").cloned();
                let trace = client.call(json!({
                    "op": "drag",
                    "x1": sx,
                    "y1": sy,
                    "x2": ex,
                    "y2": ey,
                    "steps": steps,
                    "modifiers": modifiers,
                    "modifiers_at": modifiers_at,
                    "snapshot_at": snapshot_at,
                    "full_page": full_page,
                }))?;
                drag_index += 1;
                if let Some(snapshot_at) = step.get("snapshot_at").and_then(Value::as_object) {
                    let mut entries: Vec<(f64, PathBuf)> = Vec::new();
                    for (key, value) in snapshot_at {
                        if let Ok(fraction) = key.parse::<f64>()
                            && let Some(path) = value.as_str()
                        {
                            entries.push((fraction, PathBuf::from(path)));
                        }
                    }
                    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for (fraction, path) in entries {
                        during_snapshots.push((drag_index, fraction, path));
                    }
                }
                if let Some(max_px) = step.get("assert_no_jump").and_then(Value::as_f64) {
                    scenario_assert_no_jump(&trace, max_px)?;
                }
                drag_timings.push(trace);
                scenario_undo_assert(client, &undo_baseline, step)?;
            }
            "assert_snap_stable" => {
                let frames = step
                    .get("frames")
                    .and_then(Value::as_u64)
                    .unwrap_or(3)
                    .clamp(1, 600) as usize;
                let interval_ms = step
                    .get("interval_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(16);
                let threshold = step
                    .get("pixel_threshold")
                    .and_then(Value::as_u64)
                    .unwrap_or(2)
                    .min(255) as u8;
                let mut previous: Option<image::RgbaImage> = None;
                for frame in 0..frames {
                    if frame > 0 && interval_ms > 0 {
                        client.call(json!({ "op": "advance_ms", "ms": interval_ms }))?;
                    }
                    let path = temp_dir.join(format!("scenario-stable-{index}-{frame}.png"));
                    client.call(json!({
                        "op": "snapshot",
                        "path": path.to_string_lossy(),
                        "full_page": full_page,
                    }))?;
                    let image = decode_snapshot(&path, "scenario-stability")?;
                    if let Some(prev) = &previous {
                        let diff =
                            ame_ui::testing::compare_snapshots(prev, &image, pixel_threshold)?;
                        if diff.changed_pixels > 0 {
                            return Err(format!(
                                "assert_snap_stable failed at frame {frame}: {} px changed",
                                diff.changed_pixels
                            ));
                        }
                    }
                    previous = Some(image);
                }
                let _ = threshold;
            }
            "assert_undo_coalesced" | "assert_undo_label" | "assert_undo_unchanged" => {
                let mut synthetic = serde_json::Map::new();
                let value = match op {
                    "assert_undo_coalesced" => step
                        .get("count")
                        .or_else(|| step.get("value"))
                        .cloned()
                        .unwrap_or_else(|| json!(1)),
                    "assert_undo_label" => step
                        .get("prefix")
                        .or_else(|| step.get("label"))
                        .cloned()
                        .unwrap_or_else(|| json!("")),
                    _ => json!(true),
                };
                synthetic.insert(op.to_owned(), value);
                scenario_undo_assert(client, &scenario_undo_baseline, &Value::Object(synthetic))?;
            }
            other => {
                return Err(format!("unsupported step '{other}' for --app-bin"));
            }
        }
    }
    Ok(())
}

pub(super) fn evaluate_no_jump(drag_timings: &[Value], max_px: f64) -> Result<(Value, bool), String> {
    let mut target_observed = 0.0f64;
    let mut target_checked = 0usize;
    let mut pointer_observed = 0.0f64;
    let mut pointer_checked = 0usize;
    for entry in drag_timings {
        if let Some(step_max) = entry["max_target_step_delta_px"].as_f64() {
            target_observed = target_observed.max(step_max);
            target_checked += 1;
        }
        if let Some(step_max) = entry["max_step_delta_px"].as_f64() {
            pointer_observed = pointer_observed.max(step_max);
            pointer_checked += 1;
        }
    }
    let (observed, checked, source) = if target_checked > 0 {
        (target_observed, target_checked, "target_position")
    } else if pointer_checked > 0 {
        (pointer_observed, pointer_checked, "pointer_interpolation")
    } else {
        return Err(
            "--assert-no-jump requires at least one drag interaction with step metadata".into(),
        );
    };
    let failed = observed > max_px;
    let report = json!({
        "max_px": max_px,
        "max_step_delta_px": observed,
        "source": source,
        "checked_drags": checked,
        "passed": !failed,
    });
    Ok((report, failed))
}
