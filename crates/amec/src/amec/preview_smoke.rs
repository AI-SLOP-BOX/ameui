use std::collections::HashSet;

use ame_ui::{
    core::window::{NATIVE_TIMING_SCOPE, SmokeFlow, SmokeReport, SmokeStep},
    lang::AmeRuntime,
};
use serde_json::{Value, json};

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PreviewArgs {
    pub(super) watch: bool,
    pub(super) metrics: bool,
    pub(super) inspect: bool,
    pub(super) layout_motion: bool,
    pub(super) smoke_path: Option<String>,
    pub(super) output_json: bool,
    pub(super) timeout_ms: Option<u64>,
}

pub(super) fn parse_preview_args(args: &[String]) -> Result<PreviewArgs, String> {
    let mut parsed = PreviewArgs::default();
    let mut seen_flags = HashSet::new();
    let mut idx = 0;
    while idx < args.len() {
        let flag = args[idx].as_str();
        if !seen_flags.insert(flag) {
            return Err(format!("duplicate preview flag `{flag}`"));
        }
        match flag {
            "--watch" => parsed.watch = true,
            "--metrics" => parsed.metrics = true,
            "--inspect" => parsed.inspect = true,
            "--layout-motion" => parsed.layout_motion = true,
            "--smoke" => {
                idx += 1;
                let path = args
                    .get(idx)
                    .filter(|value| !value.starts_with("--"))
                    .ok_or_else(|| "--smoke requires a FLOW.json path".to_owned())?;
                parsed.smoke_path = Some(path.clone());
            }
            "--output" => {
                idx += 1;
                let fmt = args
                    .get(idx)
                    .map(String::as_str)
                    .ok_or_else(|| "--output requires `json` or `text`".to_owned())?;
                match fmt {
                    "json" => parsed.output_json = true,
                    "text" => parsed.output_json = false,
                    other => {
                        return Err(format!(
                            "unsupported --output format `{other}`; expected `json` or `text`"
                        ));
                    }
                }
            }
            "--timeout-ms" => {
                idx += 1;
                let raw = args
                    .get(idx)
                    .ok_or_else(|| "--timeout-ms requires a positive integer".to_owned())?;
                let ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout-ms `{raw}`"))?;
                if ms == 0 {
                    return Err("--timeout-ms must be greater than 0".to_owned());
                }
                parsed.timeout_ms = Some(ms);
            }
            other => return Err(format!("unknown preview flag `{other}`")),
        }
        idx += 1;
    }
    if parsed.watch && parsed.smoke_path.is_some() {
        return Err("--watch cannot be combined with --smoke".to_owned());
    }
    Ok(parsed)
}

pub(super) fn parse_smoke_flow(
    raw: &str,
    timeout_override_ms: Option<u64>,
) -> Result<SmokeFlow, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid smoke flow JSON: {e}"))?;
    let (default_timeout, step_values) = match &value {
        Value::Array(items) => (10_000u64, items.as_slice()),
        Value::Object(map) => {
            let timeout = map
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(10_000);
            let steps = map
                .get("steps")
                .and_then(Value::as_array)
                .ok_or_else(|| "smoke flow object must contain a `steps` array".to_owned())?;
            (timeout, steps.as_slice())
        }
        _ => return Err("smoke flow JSON must be an array or object".to_owned()),
    };

    let mut steps = Vec::with_capacity(step_values.len());
    for (idx, step) in step_values.iter().enumerate() {
        let op = step
            .get("op")
            .or_else(|| step.get("type"))
            .or_else(|| step.get("action"))
            .and_then(Value::as_str)
            .ok_or_else(|| format!("smoke step {idx} is missing `op`"))?;
        let parsed = match op {
            "create" => SmokeStep::Create,
            "focus" => SmokeStep::Focus {
                focused: step.get("focused").and_then(Value::as_bool).unwrap_or(true),
            },
            "click" => {
                let x = step.get("x").and_then(Value::as_f64);
                let y = step.get("y").and_then(Value::as_f64);
                let target = step
                    .get("target")
                    .or_else(|| step.get("label"))
                    .or_else(|| step.get("selector"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if (x.is_none() || y.is_none()) && target.is_none() {
                    return Err(format!(
                        "smoke click step {idx} requires `x`/`y` or `target`"
                    ));
                }
                SmokeStep::Click { x, y, target }
            }
            "key" | "key_press" => {
                let key_spec = step
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("smoke key step {idx} requires `key`"))?;
                let (key, modifiers) =
                    super::measure::measure_helpers::key_parse::parse_key_press(key_spec)?;
                SmokeStep::Key { key, modifiers }
            }
            "resize" => {
                let (width, height) = if let Some(size) = step.get("size").and_then(Value::as_array)
                    && size.len() == 2
                {
                    let w = size[0].as_u64().and_then(|v| u32::try_from(v).ok());
                    let h = size[1].as_u64().and_then(|v| u32::try_from(v).ok());
                    match (w, h) {
                        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
                        _ => {
                            return Err(format!(
                                "smoke resize step {idx} `size` must be two positive integers"
                            ));
                        }
                    }
                } else {
                    let w = step
                        .get("width")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok());
                    let h = step
                        .get("height")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok());
                    match (w, h) {
                        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
                        _ => {
                            return Err(format!(
                                "smoke resize step {idx} requires positive `width` and `height`"
                            ));
                        }
                    }
                };
                SmokeStep::Resize { width, height }
            }
            "close" => SmokeStep::Close,
            other => return Err(format!("unknown smoke step op `{other}` at index {idx}")),
        };
        steps.push(parsed);
    }

    Ok(SmokeFlow {
        timeout_ms: timeout_override_ms.unwrap_or(default_timeout).max(1),
        steps,
    })
}

pub(super) fn run_preview_smoke(
    runtime: AmeRuntime,
    smoke_path: &str,
    output_json: bool,
    timeout_override_ms: Option<u64>,
) -> Result<(), String> {
    let raw = crate::io_guard::read_text_bounded(
        std::path::Path::new(smoke_path),
        crate::io_guard::MAX_TEXT_BYTES,
    )?;
    let flow = parse_smoke_flow(&raw, timeout_override_ms)?;
    match runtime.run_smoke(flow) {
        Ok(report) => {
            if output_json {
                let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
                println!("{text}");
            } else {
                println!(
                    "amec preview smoke passed (scope: {}, samples: {}, p50: {:?}ms, p95: {:?}ms, max: {:?}ms)",
                    report.timing_scope,
                    report.native_input_to_present_ms.sample_count,
                    report.native_input_to_present_ms.p50_ms,
                    report.native_input_to_present_ms.p95_ms,
                    report.native_input_to_present_ms.max_ms,
                );
            }
            Ok(())
        }
        Err((err, maybe_report)) => {
            if output_json {
                let payload = failure_json(&err, maybe_report.as_deref());
                if let Ok(text) = serde_json::to_string_pretty(&payload) {
                    println!("{text}");
                }
            }
            Err(format!("native smoke failed: {err}"))
        }
    }
}

fn failure_json(error: &str, report: Option<&SmokeReport>) -> Value {
    if let Some(report) = report {
        serde_json::to_value(report).unwrap_or_else(|_| {
            json!({
                "status": "failed",
                "timing_scope": NATIVE_TIMING_SCOPE,
                "error": error,
            })
        })
    } else {
        json!({
            "status": "failed",
            "timing_scope": NATIVE_TIMING_SCOPE,
            "error": error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_smoke_flow_with_all_ops_and_timeout() {
        let raw = r#"{
            "timeout_ms": 4000,
            "steps": [
                { "op": "create" },
                { "op": "focus", "focused": true },
                { "op": "click", "target": "Activate" },
                { "op": "key", "key": "Tab" },
                { "op": "resize", "width": 800, "height": 600 },
                { "op": "close" }
            ]
        }"#;
        let flow = parse_smoke_flow(raw, None).expect("valid flow");
        assert_eq!(flow.timeout_ms, 4000);
        assert_eq!(flow.steps.len(), 6);
        assert_eq!(flow.steps[0], SmokeStep::Create);
        assert_eq!(flow.steps[1], SmokeStep::Focus { focused: true });
        assert_eq!(
            flow.steps[2],
            SmokeStep::Click {
                x: None,
                y: None,
                target: Some("Activate".to_owned())
            }
        );
        assert_eq!(
            flow.steps[4],
            SmokeStep::Resize {
                width: 800,
                height: 600
            }
        );
        assert_eq!(flow.steps[5], SmokeStep::Close);
    }

    #[test]
    fn rejects_unknown_smoke_op_or_missing_args() {
        assert!(parse_smoke_flow(r#"[{"op":"warp"}]"#, None).is_err());
        assert!(parse_smoke_flow(r#"[{"op":"click"}]"#, None).is_err());
        assert!(parse_smoke_flow(r#"[{"op":"resize","width":0,"height":100}]"#, None).is_err());
    }

    #[test]
    fn parses_preview_args_for_smoke_and_rejects_watch_combo() {
        let args = vec![
            "--smoke".to_owned(),
            "flow.json".to_owned(),
            "--output".to_owned(),
            "json".to_owned(),
            "--timeout-ms".to_owned(),
            "2500".to_owned(),
        ];
        let parsed = parse_preview_args(&args).expect("valid args");
        assert_eq!(parsed.smoke_path.as_deref(), Some("flow.json"));
        assert!(parsed.output_json);
        assert_eq!(parsed.timeout_ms, Some(2500));

        let invalid = vec![
            "--watch".to_owned(),
            "--smoke".to_owned(),
            "flow.json".to_owned(),
        ];
        assert!(parse_preview_args(&invalid).is_err());
    }

    #[test]
    fn failure_json_preserves_native_timing_scope() {
        let payload = failure_json("window launch failed", None);
        assert_eq!(payload["status"], "failed");
        assert_eq!(payload["timing_scope"], NATIVE_TIMING_SCOPE);
        assert_eq!(payload["error"], "window launch failed");
    }
}
