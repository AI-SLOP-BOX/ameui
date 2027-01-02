//! `amec snapshot` — make the pure `snapshot_policy` helpers reachable from the
//! CLI. The caller supplies real scene parameters (and optionally real frame
//! measurements) as JSON; `capture_digest`, `diff_report`, `snapshots_match`
//! and `PerfReport` turn them into a digest/perf report in the same pretty-JSON
//! style as `amec measure`.
//!
//! This command never invents a frame time or a cache counter: if no `perf`
//! object is supplied, no perf section is emitted at all. It does not capture
//! pixels or start a timer — that is the honest boundary of the policy module.

use std::path::PathBuf;

const MAX_SNAPSHOT_INPUT_BYTES: usize = 16 * 1024 * 1024;

use ame_ui::snapshot_policy::{
    DigestDiff, PerfRecord, PerfReport, SceneItem, SceneItemKind, SceneParams, capture_digest,
    diff_report, snapshots_match,
};
use serde_json::Value;

pub(super) fn usage() -> String {
    "usage: amec snapshot --scene SCENE.json [--baseline SCENE.json] [options]\n\nHashes caller-supplied scene parameters with the pure policy helpers and emits\na digest (and optional perf) report. Exits nonzero on a digest change or an\nexceeded frame budget.\n\nSCENE.json schema:\n  {\n    \"theme\": \"dark\", \"width\": 1280, \"height\": 720, \"scale\": 1.0,\n    \"items\": [\n      { \"id\": \"title\", \"kind\": \"text\", \"rect\": [8,12,200,24],\n        \"color\": 4278190080 }\n    ],\n    \"perf\": { \"label\": \"my-run\", \"records\": [\n      { \"frame_ms\": 8.25, \"cache_hits\": 9, \"cache_misses\": 1,\n        \"frame_budget_ms\": 16.67 }\n    ] }\n  }\n  `kind` is rect|text|image; `rect` is [x,y,w,h]; `color` is a packed RGBA u32.\n  `items`, `perf`, `frame_budget_ms` and `perf.label` are optional.\n\n  --scene PATH      scene parameters JSON (required)\n  --baseline PATH   second scene JSON; its digest becomes the expected baseline\n  --format json|text  stdout format (default json)\n  --output PATH     also write the JSON report to PATH\n  --help, -h        show this help"
        .to_owned()
}

/// Parsed `amec snapshot` arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SnapshotArgs {
    pub(super) scene: PathBuf,
    pub(super) baseline: Option<PathBuf>,
    pub(super) format: &'static str,
    pub(super) output: Option<PathBuf>,
}

pub(super) fn parse_snapshot_args(arguments: Vec<String>) -> Result<SnapshotArgs, String> {
    let mut scene = None;
    let mut baseline = None;
    let mut format = "json";
    let mut output = None;
    let mut iter = arguments.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => return Err(format!("__HELP__\n{}", usage())),
            "--scene" => {
                scene = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--scene",
                    "a JSON file path",
                )?));
            }
            "--baseline" => {
                baseline = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--baseline",
                    "a JSON file path",
                )?));
            }
            "--format" => {
                let value = crate::require_option_value(iter.next(), "--format", "json|text")?;
                format = match value.as_str() {
                    "json" => "json",
                    "text" => "text",
                    other => return Err(format!("unknown --format `{other}`; use json or text")),
                };
            }
            "--output" => {
                output = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--output",
                    "a file path",
                )?));
            }
            other => return Err(format!("unexpected snapshot argument `{other}`")),
        }
    }
    Ok(SnapshotArgs {
        scene: scene.ok_or("snapshot requires --scene SCENE.json")?,
        baseline,
        format,
        output,
    })
}

// ---- JSON -> pure policy inputs ------------------------------------------

fn required<'a>(object: &'a Value, key: &str, context: &str) -> Result<&'a Value, String> {
    object
        .get(key)
        .ok_or_else(|| format!("{context}: missing `{key}`"))
}

fn string_field(object: &Value, key: &str, context: &str) -> Result<String, String> {
    required(object, key, context)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{context}: `{key}` must be a string"))
}

fn u64_field(object: &Value, key: &str, context: &str) -> Result<u64, String> {
    required(object, key, context)?
        .as_u64()
        .ok_or_else(|| format!("{context}: `{key}` must be a non-negative integer"))
}

fn f64_field(object: &Value, key: &str, context: &str) -> Result<f64, String> {
    required(object, key, context)?
        .as_f64()
        .ok_or_else(|| format!("{context}: `{key}` must be a number"))
}

/// Build real `SceneParams` from caller JSON (no defaults for geometry: an
/// omitted field is an error, not a silently invented value).
pub(super) fn scene_from_json(value: &Value, context: &str) -> Result<SceneParams, String> {
    if !value.is_object() {
        return Err(format!("{context}: scene must be a JSON object"));
    }
    let theme = string_field(value, "theme", context)?;
    let width = u32::try_from(u64_field(value, "width", context)?)
        .map_err(|_| format!("{context}: `width` must fit in u32"))?;
    let height = u32::try_from(u64_field(value, "height", context)?)
        .map_err(|_| format!("{context}: `height` must fit in u32"))?;
    if width == 0 || height == 0 {
        return Err(format!(
            "{context}: `width` and `height` must be greater than zero"
        ));
    }
    let scale = f64_field(value, "scale", context)? as f32;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(format!(
            "{context}: `scale` must be a finite positive number"
        ));
    }
    let mut params = SceneParams::new(theme, width, height, scale);
    if let Some(items) = value.get("items") {
        let items = items
            .as_array()
            .ok_or_else(|| format!("{context}: `items` must be an array"))?;
        for (index, item) in items.iter().enumerate() {
            let where_ = format!("{context}: items[{index}]");
            let id = string_field(item, "id", &where_)?;
            let kind = match string_field(item, "kind", &where_)?.as_str() {
                "rect" => SceneItemKind::Rect,
                "text" => SceneItemKind::Text,
                "image" => SceneItemKind::Image,
                other => {
                    return Err(format!(
                        "{where_}: unknown `kind` `{other}` (use rect|text|image)"
                    ));
                }
            };
            let rect_value = required(item, "rect", &where_)?
                .as_array()
                .ok_or_else(|| format!("{where_}: `rect` must be a 4-number array"))?;
            if rect_value.len() != 4 {
                return Err(format!("{where_}: `rect` must have exactly 4 numbers"));
            }
            let mut rect = [0.0_f32; 4];
            for (slot, component) in rect.iter_mut().zip(rect_value) {
                *slot = component
                    .as_f64()
                    .ok_or_else(|| format!("{where_}: `rect` components must be numbers"))?
                    as f32;
            }
            let color = u32::try_from(u64_field(item, "color", &where_)?)
                .map_err(|_| format!("{where_}: `color` must fit in a u32"))?;
            params = params.with_item(SceneItem::new(id, kind, rect, color));
        }
    }
    Ok(params)
}

fn read_json(path: &PathBuf, label: &str) -> Result<Value, String> {
    let bytes = ame_ui::atomic_file::read_file_bounded(path, MAX_SNAPSHOT_INPUT_BYTES)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("{}: invalid {label} JSON: {error}", path.display()))
}

/// Build a `PerfReport` from caller JSON. `frame_ms`, `cache_hits` and
/// `cache_misses` are required per record; budgets are optional.
pub(super) fn perf_from_json(value: &Value, context: &str) -> Result<PerfReport, String> {
    let label = match value.get("label") {
        Some(_) => string_field(value, "label", context)?,
        None => context.to_owned(),
    };
    let records = required(value, "records", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: `records` must be an array"))?;
    let mut report = PerfReport::new(label);
    for (index, record) in records.iter().enumerate() {
        let where_ = format!("{context}: records[{index}]");
        let mut perf = PerfRecord::new(
            f64_field(record, "frame_ms", &where_)?,
            u64_field(record, "cache_hits", &where_)?,
            u64_field(record, "cache_misses", &where_)?,
        );
        if let Some(budget) = record.get("frame_budget_ms") {
            let budget = budget
                .as_f64()
                .ok_or_else(|| format!("{where_}: `frame_budget_ms` must be a number"))?;
            perf = perf.with_budget(budget);
        }
        report.push(perf);
    }
    Ok(report)
}

fn scene_echo(params: &SceneParams) -> Value {
    serde_json::json!({
        "theme": params.theme,
        "width": params.width,
        "height": params.height,
        "scale": params.scale,
        "items": params.items.iter().map(|item| serde_json::json!({
            "id": item.id,
            "kind": item.kind.as_str(),
            "rect": item.rect,
            "color": item.color,
        })).collect::<Vec<_>>(),
    })
}

/// The verdict derived from real digest/perf results supplied by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Verdict {
    pub(super) status: &'static str,
    pub(super) passed: bool,
    pub(super) reason: String,
}

pub(super) fn decide(diff: Option<&DigestDiff>, perf: Option<&PerfReport>) -> Verdict {
    let digest_ok = diff.is_none_or(|diff| diff.equal());
    let perf_ok = perf.is_none_or(|report| report.all_within_budget());
    let mut parts = Vec::new();
    if let Some(diff) = diff {
        parts.push(diff.summary());
    }
    if let Some(report) = perf {
        parts.push(format!(
            "{} ({} over budget)",
            report.summary(),
            report.exceeded_budgets()
        ));
    }
    if parts.is_empty() {
        parts.push("digest reported; no baseline or perf input supplied".to_owned());
    }
    let passed = digest_ok && perf_ok;
    Verdict {
        status: if passed { "PASS" } else { "FAIL" },
        passed,
        reason: parts.join("; "),
    }
}

pub(super) fn run(arguments: Vec<String>) -> Result<(), String> {
    let args = match parse_snapshot_args(arguments) {
        Ok(args) => args,
        Err(error) if error.starts_with("__HELP__\n") => {
            println!("{}", error.trim_start_matches("__HELP__\n"));
            return Ok(());
        }
        Err(error) => return Err(error),
    };

    let scene_json = read_json(&args.scene, "scene")?;
    let params = scene_from_json(&scene_json, &format!("{}", args.scene.display()))?;
    let actual = capture_digest(&params);
    let baseline_json = match &args.baseline {
        Some(path) => Some(read_json(path, "baseline scene")?),
        None => None,
    };
    let baseline = match (&args.baseline, baseline_json.as_ref()) {
        (Some(path), Some(value)) => {
            let context = format!("{}", path.display());
            Some(capture_digest(&scene_from_json(value, &context)?))
        }
        _ => None,
    };
    let diff = baseline.map(|expected| diff_report(expected, actual));
    let matched = diff.map(|diff| snapshots_match(diff.expected, diff.actual));

    let perf = scene_json
        .get("perf")
        .map(|value| perf_from_json(value, &format!("{}: perf", args.scene.display())))
        .transpose()?;
    let verdict = decide(diff.as_ref(), perf.as_ref());

    let report = serde_json::json!({
        "command": "snapshot",
        "scene": args.scene.display().to_string(),
        "baseline": args.baseline.as_ref().map(|path| path.display().to_string()),
        "scene_params": scene_echo(&params),
        "capture_digest": actual.to_hex(),
        "diff": diff.map(|diff| serde_json::json!({
            "expected": diff.expected.to_hex(),
            "actual": diff.actual.to_hex(),
            "differing_bits": diff.differing_bits,
            "equal": diff.equal(),
            "summary": diff.summary(),
        })),
        "snapshots_match": matched,
        "perf": perf.as_ref().map(serde_json::to_value)
            .transpose().map_err(|error| error.to_string())?,
        "perf_passed": perf.as_ref().is_none_or(|report| report.all_within_budget()),
        "status": verdict.status,
        "passed": verdict.passed,
        "reason": verdict.reason,
        "scope": "pure policy helpers on caller-supplied JSON; amec performs no capture or timing",
    });

    if args.format == "text" {
        println!("{}: {}", verdict.status, verdict.reason);
        println!("digest: {}", actual.to_hex());
        if let Some(report) = &perf {
            println!("perf: {}", report.summary());
        }
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
        );
    }
    if let Some(path) = &args.output {
        let json = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        ame_ui::atomic_file::atomic_write(path, format!("{json}\n").as_bytes())
            .map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("wrote snapshot report to {}", path.display());
    }

    if verdict.passed {
        Ok(())
    } else {
        Err(format!("snapshot check: {}", verdict.reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_snapshot_args_rejects_flag_value_swallowing() {
        let err = parse_snapshot_args(vec!["--scene".into(), "--baseline".into()]).unwrap_err();
        assert!(err.contains("--scene requires"), "{err}");
        let err = parse_snapshot_args(vec![
            "--scene".into(),
            "scene.json".into(),
            "--output".into(),
            "--baseline".into(),
        ])
        .unwrap_err();
        assert!(err.contains("--output requires"), "{err}");
    }

    #[test]
    fn scene_from_json_rejects_zero_dimensions_and_non_positive_scale() {
        let zero_w = serde_json::json!({
            "theme": "dark", "width": 0, "height": 720, "scale": 1.0
        });
        assert!(scene_from_json(&zero_w, "test").is_err());

        let zero_scale = serde_json::json!({
            "theme": "dark", "width": 1280, "height": 720, "scale": 0.0
        });
        assert!(scene_from_json(&zero_scale, "test").is_err());

        let neg_scale = serde_json::json!({
            "theme": "dark", "width": 1280, "height": 720, "scale": -1.0
        });
        assert!(scene_from_json(&neg_scale, "test").is_err());
    }
}
