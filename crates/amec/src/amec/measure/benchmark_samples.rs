pub(super) fn parse_click_point(point: &str) -> Option<(f64, f64)> {
    let (x, y) = point.split_once(',')?;
    let (x, y) = (x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

pub(super) fn collect_interaction_benchmark_samples(
    pointer_timings: &[serde_json::Value],
    drag_timings: &[serde_json::Value],
    gesture_timings: &[serde_json::Value],
    focus_timings: &[serde_json::Value],
    action_timings: &[serde_json::Value],
    click_timings: &[serde_json::Value],
    type_timings: &[serde_json::Value],
    key_press_timings: &[serde_json::Value],
    scale_change_timings: &[serde_json::Value],
    system_theme_timings: &[serde_json::Value],
    window_focus_timings: &[serde_json::Value],
    file_drop_timings: &[serde_json::Value],
) -> Vec<f64> {
    let mut samples = Vec::new();
    for entries in [
        pointer_timings,
        gesture_timings,
        focus_timings,
        action_timings,
        click_timings,
        type_timings,
        key_press_timings,
        scale_change_timings,
        system_theme_timings,
        window_focus_timings,
        file_drop_timings,
    ] {
        for entry in entries {
            if let Some(value) = entry
                .get("dispatch_and_rebuild_ms")
                .and_then(serde_json::Value::as_f64)
            {
                samples.push(value);
            } else {
                let dispatch = entry.get("dispatch_ms").and_then(serde_json::Value::as_f64);
                let rebuild = entry.get("rebuild_ms").and_then(serde_json::Value::as_f64);
                if let (Some(dispatch), Some(rebuild)) = (dispatch, rebuild) {
                    samples.push(dispatch + rebuild);
                }
            }
        }
    }
    for entry in drag_timings {
        if let Some(values) = entry
            .get("samples_ms")
            .and_then(serde_json::Value::as_array)
        {
            samples.extend(values.iter().filter_map(serde_json::Value::as_f64));
        } else if let Some(p95) = entry.get("p95_ms").and_then(serde_json::Value::as_f64) {
            samples.push(p95);
        }
    }
    samples.retain(|sample| sample.is_finite());
    samples
}
