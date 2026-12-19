//! `amec visual` — make the pure `visual_regression` policy reachable from the
//! CLI. Two real PNG files are decoded to RGBA8 and compared by
//! [`ame_ui::visual_regression::compare_snapshots_cpu`]; a `SnapshotCase` digest
//! is derived from the decoded baseline so a CI baseline manifest has a stable
//! key. The command prints a JSON report and returns an error (hence a nonzero
//! `amec` exit code) when the comparison is outside the caller's policy.
//!
//! No pixels are invented here: every number in the report comes from the
//! decoded PNG bytes or from caller-supplied flags. Nothing in this module does
//! GPU capture, clock-based timing or image synthesis.

use std::{fs, path::Path, path::PathBuf};

use ame_ui::visual_regression::{
    ImageSize, SnapshotCase, Tolerance, VisualDiff, case_digest, compare_snapshots_cpu,
};

pub(super) fn usage() -> String {
    "usage: amec visual BASELINE.png ACTUAL.png [options]\n\nDecodes two PNG files to RGBA8, compares them with the pure CPU policy, and\nprints a JSON report. Exits nonzero when the comparison FAILS, so CI can gate\non the verdict. A size mismatch is always a FAIL.\n\n  BASELINE.png      stored reference image\n  ACTUAL.png        freshly captured image to compare against it\n  --width PX        assert the decoded baseline width (default: PNG width)\n  --per-channel N   per-channel dead zone in RGBA8 units (default 0 = exact)\n  --max-changed-pixels N  residual change budget (default 0)\n  --ignore-alpha    skip the alpha lane when comparing\n  --case NAME       baseline case name (default: baseline file stem)\n  --theme THEME     baseline theme (default: default)\n  --format json|text  stdout format (default json)\n  --output PATH     also write the JSON report to PATH\n  --help, -h        show this help"
        .to_owned()
}

/// Parsed `amec visual` arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VisualArgs {
    pub(super) baseline: PathBuf,
    pub(super) actual: PathBuf,
    pub(super) width: Option<u32>,
    pub(super) per_channel: u8,
    pub(super) max_changed_pixels: u64,
    pub(super) ignore_alpha: bool,
    pub(super) case: Option<String>,
    pub(super) theme: String,
    pub(super) format: &'static str,
    pub(super) masks: Vec<String>,
    pub(super) ame_path: Option<PathBuf>,
    pub(super) output: Option<PathBuf>,
    pub(super) report_html: Option<PathBuf>,
}

/// Parse flags in any order; the two positional paths must be PNG files.
/// `--help` is returned as the same `__HELP__` sentinel used by `amec trace`.
pub(super) fn parse_visual_args(arguments: Vec<String>) -> Result<VisualArgs, String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut width = None;
    let mut per_channel = 0u8;
    let mut max_changed_pixels = 0u64;
    let mut ignore_alpha = false;
    let mut case = None;
    let mut theme = "default".to_owned();
    let mut format = "json";
    let mut masks = Vec::new();
    let mut ame_path = None;
    let mut output = None;
    let mut report_html = None;

    let mut iter = arguments.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => return Err(format!("__HELP__\n{}", usage())),
            "--width" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--width requires a positive pixel value".to_owned())?;
                width = Some(
                    value
                        .parse::<u32>()
                        .map_err(|error| format!("--width `{value}`: {error}"))?,
                );
            }
            "--per-channel" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--per-channel requires a value (0..255)".to_owned())?;
                per_channel = value
                    .parse::<u8>()
                    .map_err(|error| format!("--per-channel `{value}`: {error}"))?;
            }
            "--max-changed-pixels" => {
                let value = iter.next().ok_or_else(|| {
                    "--max-changed-pixels requires a non-negative integer".to_owned()
                })?;
                max_changed_pixels = value
                    .parse::<u64>()
                    .map_err(|error| format!("--max-changed-pixels `{value}`: {error}"))?;
            }
            "--ignore-alpha" => ignore_alpha = true,
            "--case" => case = Some(iter.next().ok_or("--case requires a name".to_owned())?),
            "--theme" => theme = iter.next().ok_or("--theme requires a name".to_owned())?,
            "--format" => {
                let value = iter
                    .next()
                    .ok_or("--format requires json|text".to_owned())?;
                format = match value.as_str() {
                    "json" => "json",
                    "text" => "text",
                    other => {
                        return Err(format!("unknown --format `{other}`; use json or text"));
                    }
                };
            }
            "--mask" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--mask requires `rect:X,Y,W,H` or a selector".to_owned())?;
                masks.push(value);
            }
            "--ame" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--ame requires a .ame file path".to_owned())?;
                ame_path = Some(PathBuf::from(value));
            }
            "--report-html" => {
                report_html = Some(PathBuf::from(
                    iter.next()
                        .ok_or("--report-html requires a file path".to_owned())?,
                ));
            }
            "--output" => {
                output = Some(PathBuf::from(
                    iter.next()
                        .ok_or("--output requires a file path".to_owned())?,
                ));
            }
            other if other.starts_with('-') => {
                return Err(format!("unexpected visual option `{other}`"));
            }
            other => {
                if paths.len() == 2 {
                    return Err(format!(
                        "unexpected visual argument `{other}` (expected exactly two PNG paths)"
                    ));
                }
                paths.push(PathBuf::from(other));
            }
        }
    }
    if paths.len() != 2 {
        return Err("visual requires BASELINE.png and ACTUAL.png".to_owned());
    }
    if width == Some(0) {
        return Err("--width must be positive".to_owned());
    }
    Ok(VisualArgs {
        baseline: paths.remove(0),
        actual: paths.remove(0),
        width,
        per_channel,
        max_changed_pixels,
        ignore_alpha,
        case,
        theme,
        format,
        masks,
        ame_path,
        output,
        report_html,
    })
}

/// The verdict derived from a real comparison result and the caller's policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Verdict {
    pub(super) status: &'static str,
    pub(super) passed: bool,
    pub(super) reason: String,
}

/// Map a `compare_snapshots_cpu` result to PASS/FAIL. A size mismatch can never
/// pass; otherwise the residual must fit the policy's changed-pixel budget.
pub(super) fn decide(diff: &VisualDiff, policy: &Tolerance) -> Verdict {
    let passed = diff.within(policy);
    let reason = if passed {
        format!("within policy: {}", diff.summary())
    } else if diff.size_mismatch {
        format!("size mismatch: {}", diff.summary())
    } else {
        format!(
            "{} exceeds the {} changed-pixel budget",
            diff.summary(),
            policy.max_changed_pixels
        )
    };
    Verdict {
        status: if passed { "PASS" } else { "FAIL" },
        passed,
        reason,
    }
}

/// Decode a PNG (or any format enabled in the `image` crate) into tightly
/// packed RGBA8 bytes. Missing/unreadable files yield an honest `Err`.
pub(super) fn decode_rgba(path: &Path) -> Result<(u32, Vec<u8>), String> {
    let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((image.width(), image.to_rgba8().into_raw()))
}

struct VisualReportArgs<'a> {
    args: &'a VisualArgs,
    name: &'a str,
    theme: &'a str,
    size: ImageSize,
    digest: String,
    policy: &'a Tolerance,
    diff: &'a VisualDiff,
    verdict: &'a Verdict,
}

fn build_report(input: VisualReportArgs<'_>) -> serde_json::Value {
    let VisualReportArgs {
        args,
        name,
        theme,
        size,
        digest,
        policy,
        diff,
        verdict,
    } = input;
    let bbox = diff
        .bbox
        .map(|rect| serde_json::json!([rect.x, rect.y, rect.width, rect.height]));
    serde_json::json!({
        "command": "visual",
        "baseline": args.baseline.display().to_string(),
        "actual": args.actual.display().to_string(),
        "case": {
            "name": name,
            "theme": theme,
            "size": [size.width, size.height],
            "digest": digest,
        },
        "policy": {
            "per_channel": policy.per_channel,
            "max_changed_pixels": policy.max_changed_pixels,
            "ignore_alpha": policy.ignore_alpha,
        },
        "diff": {
            "expected_size": [diff.expected_size.width, diff.expected_size.height],
            "actual_size": [diff.actual_size.width, diff.actual_size.height],
            "changed_pixels": diff.changed_pixels,
            "max_channel_delta": diff.max_channel_delta,
            "bbox": bbox,
            "size_mismatch": diff.size_mismatch,
            "summary": diff.summary(),
        },
        "status": verdict.status,
        "passed": verdict.passed,
        "reason": verdict.reason,
        "scope": "PNG decode via the image crate; pure RGBA8 CPU comparison, no GPU capture",
    })
}

fn emit(report: &serde_json::Value, args: &VisualArgs, diff: &VisualDiff) -> Result<(), String> {
    if args.format == "text" {
        println!(
            "{}: {}",
            report["status"].as_str().unwrap_or("?"),
            report["reason"].as_str().unwrap_or("?")
        );
        println!("diff: {}", diff.summary());
        println!(
            "case digest: {}",
            report["case"]["digest"].as_str().unwrap_or("?")
        );
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(report).map_err(|error| error.to_string())?
        );
    }
    if let Some(path) = &args.output {
        let json = serde_json::to_string_pretty(report).map_err(|error| error.to_string())?;
        fs::write(path, format!("{json}\n"))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("wrote visual report to {}", path.display());
    }
    if let Some(html_path) = &args.report_html {
        let cmd = format!(
            "amec visual {} {}",
            args.baseline.display(),
            args.actual.display()
        );
        let images = vec![
            ("Baseline".to_owned(), args.baseline.clone()),
            ("Actual".to_owned(), args.actual.clone()),
        ];
        crate::html_report::write_offline_html_report(
            html_path,
            &cmd,
            report,
            report["passed"].as_bool().unwrap_or(false),
            &images,
        )?;
    }
    Ok(())
}

pub(super) fn run(arguments: Vec<String>) -> Result<(), String> {
    let args = match parse_visual_args(arguments) {
        Ok(args) => args,
        Err(error) if error.starts_with("__HELP__\n") => {
            println!("{}", error.trim_start_matches("__HELP__\n"));
            return Ok(());
        }
        Err(error) => return Err(error),
    };

    if !args.masks.is_empty() {
        return run_masked(args);
    }

    let (baseline_width, baseline_rgba) = decode_rgba(&args.baseline)?;
    let (_actual_width, actual_rgba) = decode_rgba(&args.actual)?;
    let width = args.width.unwrap_or(baseline_width);
    if width != baseline_width {
        return Err(format!(
            "--width {width} does not match the decoded baseline width {baseline_width} ({})",
            args.baseline.display()
        ));
    }

    let policy = Tolerance::new(args.per_channel, args.max_changed_pixels, args.ignore_alpha);
    let diff = compare_snapshots_cpu(&baseline_rgba, &actual_rgba, width, &policy);
    let verdict = decide(&diff, &policy);

    let name = args
        .case
        .clone()
        .or_else(|| {
            args.baseline
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "baseline".to_owned());
    let size = ImageSize::new(baseline_width, diff.actual_size.height);
    let digest = case_digest(&SnapshotCase::new(name.clone(), size, args.theme.clone())).to_hex();
    let report = build_report(VisualReportArgs {
        args: &args,
        name: &name,
        theme: &args.theme,
        size,
        digest,
        policy: &policy,
        diff: &diff,
        verdict: &verdict,
    });
    emit(&report, &args, &diff)?;

    if verdict.passed {
        Ok(())
    } else {
        Err(format!("visual regression: {}", verdict.reason))
    }
}

fn run_masked(args: VisualArgs) -> Result<(), String> {
    let expected = image::open(&args.baseline)
        .map_err(|error| format!("{}: {error}", args.baseline.display()))?
        .to_rgba8();
    let actual = image::open(&args.actual)
        .map_err(|error| format!("{}: {error}", args.actual.display()))?
        .to_rgba8();
    let (baseline_width, baseline_height) = expected.dimensions();
    let width = args.width.unwrap_or(baseline_width);
    if width != baseline_width {
        return Err(format!(
            "--width {width} does not match the decoded baseline width {baseline_width} ({})",
            args.baseline.display()
        ));
    }

    let ame_report = if let Some(path) = args.ame_path.as_ref() {
        let runtime = ame_ui::lang::compile_file(path).map_err(|e| e.to_string())?;
        let viewport = ame_ui::app::Viewport {
            width: baseline_width.max(1),
            height: baseline_height.max(1),
        };
        let mut harness =
            ame_ui::testing::UiTestHarness::new(runtime, viewport).map_err(|e| e.to_string())?;
        Some(harness.measurement_report().map_err(|e| e.to_string())?)
    } else {
        None
    };

    let masks = crate::baseline_mask::resolve_masks(
        &args.masks,
        ame_report.as_ref(),
        1.0,
        baseline_width,
        baseline_height,
    )?;
    let masked = crate::baseline_mask::compare_images_with_masks(
        &expected,
        &actual,
        args.per_channel,
        args.ignore_alpha,
        &masks,
    )?;

    let passed = masked.changed_pixels <= args.max_changed_pixels;
    let status = if passed { "PASS" } else { "FAIL" };
    let reason = if passed {
        format!(
            "within policy: {} changed pixels across {} compared pixels ({} masked)",
            masked.changed_pixels, masked.compared_pixels, masked.masked_pixels
        )
    } else {
        format!(
            "{} changed pixels across {} compared pixels exceeds budget {}",
            masked.changed_pixels, masked.compared_pixels, args.max_changed_pixels
        )
    };
    let name = args
        .case
        .clone()
        .or_else(|| {
            args.baseline
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "baseline".to_owned());
    let size = ImageSize::new(baseline_width, baseline_height);
    let digest = case_digest(&SnapshotCase::new(name.clone(), size, args.theme.clone())).to_hex();
    let report = serde_json::json!({
        "command": "visual",
        "baseline": args.baseline.display().to_string(),
        "actual": args.actual.display().to_string(),
        "case": {
            "name": name,
            "theme": args.theme,
            "size": [size.width, size.height],
            "digest": digest,
        },
        "policy": {
            "per_channel": args.per_channel,
            "max_changed_pixels": args.max_changed_pixels,
            "ignore_alpha": args.ignore_alpha,
        },
        "diff": {
            "expected_size": [baseline_width, baseline_height],
            "actual_size": [actual.width(), actual.height()],
            "changed_pixels": masked.changed_pixels,
            "total_pixels": masked.total_pixels,
            "masked_pixels": masked.masked_pixels,
            "compared_pixels": masked.compared_pixels,
            "changed_ratio": masked.changed_ratio,
            "bbox": masked.bounds,
            "size_mismatch": false,
        },
        "masks": {
            "excluded_regions": masked.excluded_regions,
            "diagnostics": masked.diagnostics,
            "masked_pixels": masked.masked_pixels,
            "compared_pixels": masked.compared_pixels,
        },
        "status": status,
        "passed": passed,
        "reason": reason,
        "scope": "PNG decode via the image crate; pure RGBA8 CPU comparison with baseline exclusion masks, no GPU capture",
    });

    if args.format == "text" {
        println!("{status}: {reason}");
        println!("case digest: {digest}");
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
        );
    }
    if let Some(path) = &args.output {
        let json = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        fs::write(
            path,
            format!(
                "{json}
"
            ),
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    if passed { Ok(()) } else { Err(reason) }
}
