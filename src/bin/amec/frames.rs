//! `amec frames` — temporal + histogram QC for a rendered VFX frame sequence.
//!
//! Reads a directory of PNG frames (or a single PNG, or raw RGBA8 buffers),
//! computes per-frame and aggregate image-quality metrics on the real pixels
//! (Rec.709 luma mean/max, clipped white/black ratios, luma histogram,
//! dominant-colour ratio, region statistics, consecutive-frame mean absolute
//! difference / flicker, static and black-frame detection), and gates the run
//! on caller-supplied thresholds. Exits nonzero when any gate FAILS.
//!
//! Like `amec visual`, every number comes from decoded pixels or caller flags;
//! nothing here does GPU capture, timing, or image synthesis.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

const MAX_IMAGE_DIMENSION: u32 = 8192;
const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;
const HISTOGRAM_BINS: usize = 16;

#[path = "frames/part01.rs"]
mod part01;
pub(crate) use part01::*;
#[path = "frames/part02.rs"]
mod part02;
pub(crate) use part02::*;
#[path = "frames/part03.rs"]
mod part03;
pub(crate) use part03::*;
/// Build the complete JSON report for a sequence and its gate failures.
pub(super) fn build_report(
    args: &FramesArgs,
    records: &[FrameRecord],
    failures: &[String],
) -> serde_json::Value {
    let frame_count = records.len();
    let width = records[0].width;
    let height = records[0].height;
    let mut histogram = [0u64; HISTOGRAM_BINS];
    let mut mean_luma_sum = 0.0f64;
    let mut mean_luma_min = f64::INFINITY;
    let mut mean_luma_max = f64::MIN;
    let mut max_luma_peak = f64::MIN;
    let mut clipped_white_max = 0.0f64;
    let mut clipped_black_max = 0.0f64;
    let mut dominant_max = 0.0f64;
    let mut static_pairs = 0usize;
    let mut black_files: Vec<String> = Vec::new();
    let mut flicker_sum = 0.0f64;
    let mut flicker_count = 0usize;
    for record in records {
        let metrics = &record.metrics;
        mean_luma_sum += metrics.mean_luma;
        mean_luma_min = mean_luma_min.min(metrics.mean_luma);
        mean_luma_max = mean_luma_max.max(metrics.mean_luma);
        max_luma_peak = max_luma_peak.max(metrics.max_luma);
        clipped_white_max = clipped_white_max.max(metrics.clipped_white_ratio);
        clipped_black_max = clipped_black_max.max(metrics.clipped_black_ratio);
        dominant_max = dominant_max.max(metrics.dominant_ratio);
        for (slot, count) in histogram.iter_mut().zip(metrics.histogram) {
            *slot += count;
        }
        if record.static_pair {
            static_pairs += 1;
        }
        if record.black {
            black_files.push(record.file.clone());
        }
        if let Some(diff) = &record.diff_prev {
            flicker_sum += diff.mean_abs_diff;
            flicker_count += 1;
        }
    }
    let motion_still = frame_count > 1 && static_pairs == frame_count - 1;
    let frames_json: Vec<serde_json::Value> = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let metrics = &record.metrics;
            let regions: Vec<serde_json::Value> = args
                .regions
                .iter()
                .zip(&metrics.regions)
                .map(|(spec, region)| {
                    serde_json::json!({
                        "name": spec.name,
                        "rect": [spec.rect.x, spec.rect.y, spec.rect.width, spec.rect.height],
                        "mean_luma": round3(region.mean_luma),
                        "max_luma": round3(region.max_luma),
                        "mean_rgb": [
                            round3(region.mean_rgb[0]),
                            round3(region.mean_rgb[1]),
                            round3(region.mean_rgb[2]),
                        ],
                        "dominant_color": region.dominant_color,
                        "dominant_ratio": round4(region.dominant_ratio),
                    })
                })
                .collect();
            serde_json::json!({
                "file": record.file,
                "index": index,
                "size": [record.width, record.height],
                "mean_luma": round3(metrics.mean_luma),
                "max_luma": round3(metrics.max_luma),
                "min_luma": round3(metrics.min_luma),
                "clipped_white_ratio": round4(metrics.clipped_white_ratio),
                "clipped_black_ratio": round4(metrics.clipped_black_ratio),
                "mean_rgb": [
                    round3(metrics.mean_rgb[0]),
                    round3(metrics.mean_rgb[1]),
                    round3(metrics.mean_rgb[2]),
                ],
                "histogram": metrics.histogram,
                "dominant_color": metrics.dominant_color,
                "dominant_ratio": round4(metrics.dominant_ratio),
                "black": record.black,
                "static": record.static_pair,
                "diff_prev": record.diff_prev.as_ref().map(diff_json),
                "regions": regions,
            })
        })
        .collect();
    let threshold_json = serde_json::json!({
        "clip_white": args.clip_white,
        "clip_black": args.clip_black,
        "black_frame_luma": args.black_frame_luma,
        "color_tolerance": args.color_tolerance,
        "min_mean_luma": args.min_mean_luma,
        "max_mean_luma": args.max_mean_luma,
        "min_max_luma": args.min_max_luma,
        "max_clipped_white_ratio": args.max_clipped_white_ratio,
        "max_clipped_black_ratio": args.max_clipped_black_ratio,
        "max_flicker": args.max_flicker,
        "min_motion": args.min_motion,
        "max_static_frames": args.max_static_frames,
        "max_black_frames": args.max_black_frames,
        "max_single_color_ratio": args.max_single_color_ratio,
        "min_region_luma": args.min_region_luma,
        "max_region_luma": args.max_region_luma,
        "max_region_single_color_ratio": args.max_region_single_color_ratio,
    });
    let passed = failures.is_empty();
    serde_json::json!({
        "command": "frames",
        "target": args.target.display().to_string(),
        "source": if args.raw_size.is_some() { "raw_rgba8" } else { "png" },
        "frame_count": frame_count,
        "size": [width, height],
        "frames": frames_json,
        "aggregate": {
            "frame_count": frame_count,
            "size": [width, height],
            "mean_luma": {
                "avg": round3(mean_luma_sum / frame_count as f64),
                "min": round3(mean_luma_min),
                "max": round3(mean_luma_max),
            },
            "max_luma": round3(max_luma_peak),
            "clipped_white_ratio_max": round4(clipped_white_max),
            "clipped_black_ratio_max": round4(clipped_black_max),
            "dominant_ratio_max": round4(dominant_max),
            "black_frames": {
                "count": black_files.len(),
                "files": black_files,
            },
            "flicker": if flicker_count == 0 {
                serde_json::Value::Null
            } else {
                serde_json::json!({
                    "mean": round3(flicker_sum / flicker_count as f64),
                    "max": round3(max_flicker_value(records).unwrap_or(0.0)),
                    "pairs": flicker_count,
                })
            },
            "static_pairs": static_pairs,
            "motion_still": motion_still,
            "histogram": histogram,
        },
        "thresholds": threshold_json,
        "failures": failures,
        "status": if passed { "PASS" } else { "FAIL" },
        "passed": passed,
        "scope": "RGBA8 CPU metrics over decoded frames; Rec.709 luma, alpha ignored; no GPU capture",
    })
}

fn emit(
    args: &FramesArgs,
    report: &serde_json::Value,
    records: &[FrameRecord],
    failures: &[String],
) -> Result<(), String> {
    if args.format == "text" {
        println!(
            "{}: {} ({} frame(s), {}x{})",
            report["status"].as_str().unwrap_or("?"),
            args.target.display(),
            records.len(),
            records[0].width,
            records[0].height
        );
        for record in records {
            let metrics = &record.metrics;
            let diff = match &record.diff_prev {
                Some(diff) => format!("{:.3}", diff.mean_abs_diff),
                None => "-".to_owned(),
            };
            println!(
                "  {} mean_luma={:.3} max_luma={:.3} clip_white={:.4} clip_black={:.4} dominant={:.4} diff_prev={} black={} static={}",
                record.file,
                metrics.mean_luma,
                metrics.max_luma,
                metrics.clipped_white_ratio,
                metrics.clipped_black_ratio,
                metrics.dominant_ratio,
                diff,
                record.black,
                record.static_pair
            );
            for (spec, region) in args.regions.iter().zip(&metrics.regions) {
                println!(
                    "    region {} ({},{},{},{}) mean_luma={:.3} max_luma={:.3} dominant={:.4}",
                    spec.name,
                    spec.rect.x,
                    spec.rect.y,
                    spec.rect.width,
                    spec.rect.height,
                    region.mean_luma,
                    region.max_luma,
                    region.dominant_ratio
                );
            }
        }
        let aggregate = &report["aggregate"];
        println!(
            "aggregate: mean_luma(avg/min/max)={}/{}/{} max_luma={} flicker_max={} static_pairs={} black_frames={} motion_still={}",
            aggregate["mean_luma"]["avg"],
            aggregate["mean_luma"]["min"],
            aggregate["mean_luma"]["max"],
            aggregate["max_luma"],
            aggregate["flicker"]["max"],
            aggregate["static_pairs"],
            aggregate["black_frames"]["count"],
            aggregate["motion_still"],
        );
        for failure in failures {
            println!("FAIL: {failure}");
        }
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
        eprintln!("wrote frames report to {}", path.display());
    }
    Ok(())
}

pub(super) fn run(arguments: Vec<String>) -> Result<(), String> {
    let args = match parse_frames_args(arguments) {
        Ok(args) => args,
        Err(error) if error.starts_with("__HELP__\n") => {
            println!("{}", error.trim_start_matches("__HELP__\n"));
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let paths = frame_paths(&args)?;
    let records = analyze_sequence(&args, paths.iter().map(|path| load_frame(&args, path)))?;
    let failures = gate_failures(&args, &records);
    let report = build_report(&args, &records, &failures);
    emit(&args, &report, &records, &failures)?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "frames QC failed ({} gate(s)): {}",
            failures.len(),
            failures.join("; ")
        ))
    }
}
