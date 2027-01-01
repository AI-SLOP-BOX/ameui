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

use std::{path::Path, path::PathBuf};

pub(crate) const MAX_IMAGE_DIMENSION: u32 = 8192;
pub(crate) const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;

use ame_ui::visual_regression::{
    ImageSize, SnapshotCase, Tolerance, VisualDiff, case_digest, compare_snapshots_cpu,
};

pub(super) fn usage() -> String {
    "usage: amec visual BASELINE.png ACTUAL.png [options]\n\nDecodes two PNG files to RGBA8, compares them with the pure CPU policy, and\nprints a JSON report. Exits nonzero when the comparison FAILS, so CI can gate\non the verdict. A size mismatch is always a FAIL.\n\n  BASELINE.png      stored reference image\n  ACTUAL.png        freshly captured image to compare against it\n  --width PX        assert the decoded baseline width (default: PNG width)\n  --per-channel N   per-channel dead zone in RGBA8 units (default 0 = exact)\n  --max-changed-pixels N  residual change budget (default 0)\n  --ignore-alpha    skip the alpha lane when comparing\n  --case NAME       baseline case name (default: baseline file stem)\n  --theme THEME     baseline theme (default: default)\n  --format json|text  stdout format (default json)\n  --diff-image PATH write a red-highlighted diff overlay PNG to PATH\n  --mask SPEC       exclude rect:X,Y,W,H or a UI selector from the comparison\n  --scale FACTOR    logical-to-physical scale for selector masks (default 1.0)\n  --allow-missing-mask  do not fail when a mask selector is missing or out of bounds\n  --ame FILE.ame    source app used to resolve selector masks\n  --report-html PATH write an offline HTML report to PATH\n  --output PATH     also write the JSON report to PATH\n  --help, -h        show this help"
        .to_owned()
}

/// Parsed `amec visual` arguments.
#[derive(Debug, Clone, PartialEq)]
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
    pub(super) scale: f32,
    pub(super) allow_missing_mask: bool,
    pub(super) ame_path: Option<PathBuf>,
    pub(super) output: Option<PathBuf>,
    pub(super) report_html: Option<PathBuf>,
    pub(super) diff_image: Option<PathBuf>,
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
    let mut scale = 1.0f32;
    let mut allow_missing_mask = false;
    let mut ame_path = None;
    let mut output = None;
    let mut report_html = None;
    let mut diff_image = None;

    let mut iter = arguments.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => return Err(format!("__HELP__\n{}", usage())),
            "--width" => {
                let value =
                    crate::require_option_value(iter.next(), "--width", "a positive pixel value")?;
                width = Some(
                    value
                        .parse::<u32>()
                        .map_err(|error| format!("--width `{value}`: {error}"))?,
                );
            }
            "--per-channel" => {
                let value =
                    crate::require_option_value(iter.next(), "--per-channel", "a value (0..255)")?;
                per_channel = value
                    .parse::<u8>()
                    .map_err(|error| format!("--per-channel `{value}`: {error}"))?;
            }
            "--max-changed-pixels" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-changed-pixels",
                    "a non-negative integer",
                )?;
                max_changed_pixels = value
                    .parse::<u64>()
                    .map_err(|error| format!("--max-changed-pixels `{value}`: {error}"))?;
            }
            "--ignore-alpha" => ignore_alpha = true,
            "--case" => {
                case = Some(crate::require_option_value(
                    iter.next(),
                    "--case",
                    "a name",
                )?)
            }
            "--theme" => theme = crate::require_option_value(iter.next(), "--theme", "a name")?,
            "--format" => {
                let value = crate::require_option_value(iter.next(), "--format", "json|text")?;
                format = match value.as_str() {
                    "json" => "json",
                    "text" => "text",
                    other => {
                        return Err(format!("unknown --format `{other}`; use json or text"));
                    }
                };
            }
            "--mask" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--mask",
                    "`rect:X,Y,W,H` or a selector",
                )?;
                masks.push(value);
            }
            "--scale" => {
                let value =
                    crate::require_option_value(iter.next(), "--scale", "a positive number")?;
                scale = value
                    .parse::<f32>()
                    .map_err(|error| format!("--scale `{value}`: {error}"))?;
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(format!(
                        "--scale must be a finite positive number, got `{value}`"
                    ));
                }
            }
            "--allow-missing-mask" => allow_missing_mask = true,
            "--ame" => {
                let value = crate::require_option_value(iter.next(), "--ame", "a .ame file path")?;
                ame_path = Some(PathBuf::from(value));
            }
            "--report-html" => {
                report_html = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--report-html",
                    "a file path",
                )?));
            }
            "--output" => {
                output = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--output",
                    "a file path",
                )?));
            }
            "--diff-image" => {
                diff_image = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--diff-image",
                    "a file path",
                )?));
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
        scale,
        allow_missing_mask,
        ame_path,
        output,
        report_html,
        diff_image,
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

fn open_image_limited(path: &Path) -> Result<image::DynamicImage, String> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS.saturating_mul(8));
    let mut reader = image::ImageReader::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Decode a PNG (or any format enabled in the `image` crate) into tightly
/// packed RGBA8 bytes. Missing/unreadable files yield an honest `Err`.
pub(super) fn decode_rgba(path: &Path) -> Result<(u32, Vec<u8>), String> {
    let image = open_image_limited(path)?;
    Ok((image.width(), image.to_rgba8().into_raw()))
}

/// Decode an image to tightly packed RGBA8 bytes plus both dimensions.
pub(super) fn decode_rgba_sized(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let image = open_image_limited(path)?;
    Ok((image.width(), image.height(), image.to_rgba8().into_raw()))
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
    let total_pixels = u64::from(diff.expected_size.width) * u64::from(diff.expected_size.height);
    let changed_ratio = if total_pixels == 0 {
        0.0
    } else {
        diff.changed_pixels as f64 / total_pixels as f64
    };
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
            "total_pixels": total_pixels,
            "changed_ratio": changed_ratio,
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
        ame_ui::atomic_file::atomic_write(path, format!("{json}\n").as_bytes())
            .map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("wrote visual report to {}", path.display());
    }
    if let Some(html_path) = &args.report_html {
        write_html_report(html_path, args, report)?;
    }
    Ok(())
}

fn write_html_report(
    html_path: &Path,
    args: &VisualArgs,
    report: &serde_json::Value,
) -> Result<(), String> {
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
    )
}

pub(super) fn write_diff_overlay(
    path: &Path,
    baseline_rgba: &[u8],
    actual_rgba: &[u8],
    width: u32,
    height: u32,
    policy: &Tolerance,
) -> Result<u64, String> {
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "diff overlay dimensions overflow usize".to_owned())?;
    if baseline_rgba.len() != expected_len || actual_rgba.len() != expected_len {
        return Err(format!(
            "cannot write diff overlay {}: baseline/actual sizes do not match {width}x{height}",
            path.display()
        ));
    }
    let mut overlay = image::RgbaImage::new(width, height);
    let mut highlighted = 0u64;
    let lanes = if policy.ignore_alpha { 3 } else { 4 };
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            let b = &baseline_rgba[idx..idx + 4];
            let a = &actual_rgba[idx..idx + 4];
            let changed = (0..lanes).any(|c| b[c].abs_diff(a[c]) > policy.per_channel);
            let px = if changed {
                highlighted += 1;
                image::Rgba([255, 48, 48, 255])
            } else {
                image::Rgba([b[0] / 2, b[1] / 2, b[2] / 2, b[3]])
            };
            overlay.put_pixel(x, y, px);
        }
    }
    use image::ImageEncoder as _;
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(
            overlay.as_raw(),
            overlay.width(),
            overlay.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
    ame_ui::atomic_file::atomic_write(path, &bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(highlighted)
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
    let size = ImageSize::new(baseline_width, diff.expected_size.height);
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
    if let Some(diff_path) = &args.diff_image {
        if !diff.size_mismatch {
            write_diff_overlay(
                diff_path,
                &baseline_rgba,
                &actual_rgba,
                diff.expected_size.width,
                diff.expected_size.height,
                &policy,
            )?;
            eprintln!("wrote diff overlay to {}", diff_path.display());
        } else {
            eprintln!(
                "skipped diff overlay {}: size mismatch",
                diff_path.display()
            );
        }
    }
    emit(&report, &args, &diff)?;

    if verdict.passed {
        Ok(())
    } else {
        Err(format!("visual regression: {}", verdict.reason))
    }
}

fn run_masked(args: VisualArgs) -> Result<(), String> {
    let expected = open_image_limited(&args.baseline)?.to_rgba8();
    let actual = open_image_limited(&args.actual)?.to_rgba8();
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
        args.scale,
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

    let mask_diagnostics: Vec<String> = masked
        .diagnostics
        .iter()
        .filter(|d| d.starts_with("missing_target:") || d.starts_with("out_of_bounds:"))
        .cloned()
        .collect();
    let masks_ok = args.allow_missing_mask || mask_diagnostics.is_empty();
    let compared_ok = masked.compared_pixels > 0;
    let passed = compared_ok && masks_ok && masked.changed_pixels <= args.max_changed_pixels;
    let status = if passed { "PASS" } else { "FAIL" };
    let reason = if !compared_ok {
        "no pixels compared: every pixel is masked out".to_owned()
    } else if !masks_ok {
        format!(
            "mask resolution failed ({}); pass --allow-missing-mask to ignore",
            mask_diagnostics.join("; ")
        )
    } else if passed {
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
            "scale": args.scale,
            "allow_missing_mask": args.allow_missing_mask,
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
        "mask_diagnostics": mask_diagnostics,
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
        ame_ui::atomic_file::atomic_write(path, format!("{json}\n").as_bytes())
            .map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("wrote visual report to {}", path.display());
    }
    if let Some(html_path) = &args.report_html {
        write_html_report(html_path, &args, &report)?;
    }
    if let Some(diff_path) = &args.diff_image {
        let policy = Tolerance::new(args.per_channel, args.max_changed_pixels, args.ignore_alpha);
        write_diff_overlay(
            diff_path,
            expected.as_raw(),
            actual.as_raw(),
            baseline_width,
            baseline_height,
            &policy,
        )?;
        eprintln!("wrote diff overlay to {}", diff_path.display());
    }
    if passed { Ok(()) } else { Err(reason) }
}
