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

pub(super) fn usage() -> String {
    "usage: amec frames DIR [options]

Reads a PNG frame sequence from DIR (file names sorted lexicographically), or a
single PNG file, and prints a JSON report of real pixel metrics. Exits nonzero
when any threshold gate FAILS.

  DIR                        directory of frames, or one image file
  --format json|text         stdout format (default json)
  --output PATH              also write the JSON report to PATH
  --raw WxH                  treat the input files as raw RGBA8 buffers of size WxH
  --clip-white N             luma >= N counts as clipped white (default 250)
  --clip-black N             luma <= N counts as clipped black (default 5)
  --black-frame-luma F       frame mean luma below F is a black frame (default 2.0)
  --color-tolerance N        per-channel tolerance for single-colour bucketing (default 0)
  --region [NAME=]X,Y,W,H    add a region to measure; repeatable

Threshold gates:
  --min-mean-luma F          every frame mean luma >= F
  --max-mean-luma F          every frame mean luma <= F
  --min-max-luma F           every frame peak luma >= F
  --max-clipped-white-ratio F  every frame clipped-white pixel ratio <= F (0..1)
  --max-clipped-black-ratio F  every frame clipped-black pixel ratio <= F (0..1)
  --max-clipped-ratio F      apply the same clipped-pixel ratio budget to both
  --max-flicker F            max mean absolute luma diff between consecutive frames
  --min-motion F             require a consecutive diff >= F (fails a static sequence)
  --max-static-frames N      allow N consecutive identical frame pairs (default unlimited)
  --max-black-frames N       allow N black frames
  --max-single-color-ratio F dominant colour ratio per frame <= F (0..1)
  --min-region-luma F        every frame region mean luma >= F
  --max-region-luma F        every frame region mean luma <= F
  --max-region-single-color-ratio F  dominant colour ratio per region <= F (0..1)
  --help, -h                 show this help"
        .to_owned()
}

/// Parsed `amec frames` arguments.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FramesArgs {
    pub(super) target: PathBuf,
    pub(super) format: &'static str,
    pub(super) output: Option<PathBuf>,
    pub(super) raw_size: Option<(u32, u32)>,
    pub(super) clip_white: u8,
    pub(super) clip_black: u8,
    pub(super) black_frame_luma: f64,
    pub(super) color_tolerance: u8,
    pub(super) regions: Vec<RegionSpec>,
    pub(super) min_mean_luma: Option<f64>,
    pub(super) max_mean_luma: Option<f64>,
    pub(super) min_max_luma: Option<f64>,
    pub(super) max_clipped_white_ratio: Option<f64>,
    pub(super) max_clipped_black_ratio: Option<f64>,
    pub(super) max_flicker: Option<f64>,
    pub(super) min_motion: Option<f64>,
    pub(super) max_static_frames: Option<usize>,
    pub(super) max_black_frames: Option<usize>,
    pub(super) max_single_color_ratio: Option<f64>,
    pub(super) min_region_luma: Option<f64>,
    pub(super) max_region_luma: Option<f64>,
    pub(super) max_region_single_color_ratio: Option<f64>,
}

/// Pixel region within a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Named region requested with `--region`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RegionSpec {
    pub name: String,
    pub rect: Rect,
}

fn parse_f64(flag: &str, value: &str) -> Result<f64, String> {
    let parsed = value
        .parse::<f64>()
        .map_err(|error| format!("{flag} `{value}`: {error}"))?;
    if !parsed.is_finite() {
        return Err(format!("{flag} must be finite, got `{value}`"));
    }
    Ok(parsed)
}

fn parse_ratio(flag: &str, value: &str) -> Result<f64, String> {
    let parsed = parse_f64(flag, value)?;
    if !(0.0..=1.0).contains(&parsed) {
        return Err(format!("{flag} must be between 0 and 1, got `{value}`"));
    }
    Ok(parsed)
}

fn parse_raw_size(value: &str) -> Result<(u32, u32), String> {
    let (w, h) = value
        .split_once(['x', 'X', ','])
        .ok_or_else(|| format!("--raw `{value}`: expected WIDTHxHEIGHT"))?;
    let width = w
        .parse::<u32>()
        .map_err(|error| format!("--raw `{value}`: {error}"))?;
    let height = h
        .parse::<u32>()
        .map_err(|error| format!("--raw `{value}`: {error}"))?;
    if width == 0
        || height == 0
        || width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(format!(
            "--raw dimensions {width}x{height} must be positive and within {MAX_IMAGE_DIMENSION} per side and {MAX_IMAGE_PIXELS} pixels"
        ));
    }
    Ok((width, height))
}

fn parse_region_spec(spec: &str, index: usize) -> Result<RegionSpec, String> {
    let (name, rect_text) = match spec.split_once('=') {
        Some((name, rest)) if !name.is_empty() && !name.contains(',') => (name.to_owned(), rest),
        _ => (format!("region_{index}"), spec),
    };
    let parts: Vec<&str> = rect_text.split(',').collect();
    if parts.len() != 4 {
        return Err(format!("--region `{spec}`: expected [NAME=]X,Y,W,H"));
    }
    let mut values = [0u32; 4];
    for (slot, part) in values.iter_mut().zip(&parts) {
        *slot = part
            .parse::<u32>()
            .map_err(|error| format!("--region `{spec}`: {error}"))?;
    }
    if values[2] == 0 || values[3] == 0 {
        return Err(format!(
            "--region `{spec}`: width and height must be positive"
        ));
    }
    Ok(RegionSpec {
        name,
        rect: Rect {
            x: values[0],
            y: values[1],
            width: values[2],
            height: values[3],
        },
    })
}

/// Parse flags in any order; exactly one positional target (directory or file).
pub(super) fn parse_frames_args(arguments: Vec<String>) -> Result<FramesArgs, String> {
    let mut targets: Vec<PathBuf> = Vec::new();
    let mut format = "json";
    let mut output = None;
    let mut raw_size = None;
    let mut clip_white = 250u8;
    let mut clip_black = 5u8;
    let mut black_frame_luma = 2.0f64;
    let mut color_tolerance = 0u8;
    let mut regions = Vec::new();
    let mut min_mean_luma = None;
    let mut max_mean_luma = None;
    let mut min_max_luma = None;
    let mut max_clipped_white_ratio = None;
    let mut max_clipped_black_ratio = None;
    let mut max_flicker = None;
    let mut min_motion = None;
    let mut max_static_frames = None;
    let mut max_black_frames = None;
    let mut max_single_color_ratio = None;
    let mut min_region_luma = None;
    let mut max_region_luma = None;
    let mut max_region_single_color_ratio = None;

    let mut iter = arguments.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => return Err(format!("__HELP__\n{}", usage())),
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
            "--raw" => {
                let value = crate::require_option_value(iter.next(), "--raw", "WIDTHxHEIGHT")?;
                raw_size = Some(parse_raw_size(&value)?);
            }
            "--clip-white" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--clip-white",
                    "a luma value (0..255)",
                )?;
                clip_white = value
                    .parse::<u8>()
                    .map_err(|error| format!("--clip-white `{value}`: {error}"))?;
            }
            "--clip-black" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--clip-black",
                    "a luma value (0..255)",
                )?;
                clip_black = value
                    .parse::<u8>()
                    .map_err(|error| format!("--clip-black `{value}`: {error}"))?;
            }
            "--black-frame-luma" => {
                let value =
                    crate::require_option_value(iter.next(), "--black-frame-luma", "a luma value")?;
                black_frame_luma = parse_f64("--black-frame-luma", &value)?;
            }
            "--color-tolerance" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--color-tolerance",
                    "a value (0..255)",
                )?;
                color_tolerance = value
                    .parse::<u8>()
                    .map_err(|error| format!("--color-tolerance `{value}`: {error}"))?;
            }
            "--region" => {
                let value = crate::require_option_value(iter.next(), "--region", "[NAME=]X,Y,W,H")?;
                let spec = parse_region_spec(&value, regions.len())?;
                regions.push(spec);
            }
            "--min-mean-luma" => {
                let value = crate::require_option_value(iter.next(), "--min-mean-luma", "a value")?;
                min_mean_luma = Some(parse_f64("--min-mean-luma", &value)?);
            }
            "--max-mean-luma" => {
                let value = crate::require_option_value(iter.next(), "--max-mean-luma", "a value")?;
                max_mean_luma = Some(parse_f64("--max-mean-luma", &value)?);
            }
            "--min-max-luma" => {
                let value = crate::require_option_value(iter.next(), "--min-max-luma", "a value")?;
                min_max_luma = Some(parse_f64("--min-max-luma", &value)?);
            }
            "--max-clipped-white-ratio" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-clipped-white-ratio",
                    "a ratio (0..1)",
                )?;
                max_clipped_white_ratio = Some(parse_ratio("--max-clipped-white-ratio", &value)?);
            }
            "--max-clipped-black-ratio" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-clipped-black-ratio",
                    "a ratio (0..1)",
                )?;
                max_clipped_black_ratio = Some(parse_ratio("--max-clipped-black-ratio", &value)?);
            }
            "--max-clipped-ratio" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-clipped-ratio",
                    "a ratio (0..1)",
                )?;
                let ratio = parse_ratio("--max-clipped-ratio", &value)?;
                max_clipped_white_ratio = Some(ratio);
                max_clipped_black_ratio = Some(ratio);
            }
            "--max-flicker" => {
                let value = crate::require_option_value(iter.next(), "--max-flicker", "a value")?;
                max_flicker = Some(parse_f64("--max-flicker", &value)?);
            }
            "--min-motion" => {
                let value = crate::require_option_value(iter.next(), "--min-motion", "a value")?;
                min_motion = Some(parse_f64("--min-motion", &value)?);
            }
            "--max-static-frames" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-static-frames",
                    "a non-negative integer",
                )?;
                max_static_frames = Some(
                    value
                        .parse::<usize>()
                        .map_err(|error| format!("--max-static-frames `{value}`: {error}"))?,
                );
            }
            "--max-black-frames" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-black-frames",
                    "a non-negative integer",
                )?;
                max_black_frames = Some(
                    value
                        .parse::<usize>()
                        .map_err(|error| format!("--max-black-frames `{value}`: {error}"))?,
                );
            }
            "--max-single-color-ratio" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-single-color-ratio",
                    "a ratio (0..1)",
                )?;
                max_single_color_ratio = Some(parse_ratio("--max-single-color-ratio", &value)?);
            }
            "--min-region-luma" => {
                let value =
                    crate::require_option_value(iter.next(), "--min-region-luma", "a value")?;
                min_region_luma = Some(parse_f64("--min-region-luma", &value)?);
            }
            "--max-region-luma" => {
                let value =
                    crate::require_option_value(iter.next(), "--max-region-luma", "a value")?;
                max_region_luma = Some(parse_f64("--max-region-luma", &value)?);
            }
            "--max-region-single-color-ratio" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-region-single-color-ratio",
                    "a ratio (0..1)",
                )?;
                max_region_single_color_ratio =
                    Some(parse_ratio("--max-region-single-color-ratio", &value)?);
            }
            other if other.starts_with('-') => {
                return Err(format!("unexpected frames option `{other}`"));
            }
            other => {
                if !targets.is_empty() {
                    return Err(format!(
                        "unexpected frames argument `{other}` (expected one DIR or file)"
                    ));
                }
                targets.push(PathBuf::from(other));
            }
        }
    }
    if clip_black > clip_white {
        return Err(format!(
            "--clip-black {clip_black} must not exceed --clip-white {clip_white}"
        ));
    }
    let target = targets
        .pop()
        .ok_or_else(|| "frames requires DIR or a frame file".to_owned())?;
    Ok(FramesArgs {
        target,
        format,
        output,
        raw_size,
        clip_white,
        clip_black,
        black_frame_luma,
        color_tolerance,
        regions,
        min_mean_luma,
        max_mean_luma,
        min_max_luma,
        max_clipped_white_ratio,
        max_clipped_black_ratio,
        max_flicker,
        min_motion,
        max_static_frames,
        max_black_frames,
        max_single_color_ratio,
        min_region_luma,
        max_region_luma,
        max_region_single_color_ratio,
    })
}

/// Per-frame pixel statistics.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FrameMetrics {
    pub(super) mean_luma: f64,
    pub(super) max_luma: f64,
    pub(super) min_luma: f64,
    pub(super) clipped_white_ratio: f64,
    pub(super) clipped_black_ratio: f64,
    pub(super) mean_rgb: [f64; 3],
    pub(super) histogram: [u64; HISTOGRAM_BINS],
    pub(super) dominant_color: [u8; 3],
    pub(super) dominant_ratio: f64,
    pub(super) regions: Vec<RegionMetrics>,
}

/// Per-region pixel statistics.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RegionMetrics {
    pub(super) mean_luma: f64,
    pub(super) max_luma: f64,
    pub(super) mean_rgb: [f64; 3],
    pub(super) dominant_color: [u8; 3],
    pub(super) dominant_ratio: f64,
}

/// Consecutive-frame difference statistics.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct DiffMetrics {
    pub(super) mean_abs_diff: f64,
    pub(super) max_channel_diff: u8,
    pub(super) changed_pixels: u64,
    pub(super) changed_ratio: f64,
}

#[inline]
fn pixel_luma(r: u8, g: u8, b: u8) -> f64 {
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Dominant quantized colour of a rectangle: returns the mean RGB of the
/// dominant bucket and the fraction of pixels it covers.
fn dominant_color(rgba: &[u8], frame_width: u32, rect: Rect, tolerance: u8) -> ([u8; 3], f64) {
    let step = u32::from(tolerance) + 1;
    let mut counts: HashMap<u32, u64> = HashMap::new();
    let mut total = 0u64;
    for y in rect.y..rect.y + rect.height {
        for x in rect.x..rect.x + rect.width {
            let idx = (y as usize * frame_width as usize + x as usize) * 4;
            let key = ((u32::from(rgba[idx]) / step) << 16)
                | ((u32::from(rgba[idx + 1]) / step) << 8)
                | (u32::from(rgba[idx + 2]) / step);
            *counts.entry(key).or_insert(0) += 1;
            total += 1;
        }
    }
    let Some((&dominant_key, &dominant_count)) = counts
        .iter()
        .max_by_key(|(key, count)| (**count, std::cmp::Reverse(**key)))
    else {
        return ([0, 0, 0], 0.0);
    };
    let mut sums = [0u64; 3];
    for y in rect.y..rect.y + rect.height {
        for x in rect.x..rect.x + rect.width {
            let idx = (y as usize * frame_width as usize + x as usize) * 4;
            let key = ((u32::from(rgba[idx]) / step) << 16)
                | ((u32::from(rgba[idx + 1]) / step) << 8)
                | (u32::from(rgba[idx + 2]) / step);
            if key == dominant_key {
                sums[0] += u64::from(rgba[idx]);
                sums[1] += u64::from(rgba[idx + 1]);
                sums[2] += u64::from(rgba[idx + 2]);
            }
        }
    }
    let color = [
        ((sums[0] + dominant_count / 2) / dominant_count) as u8,
        ((sums[1] + dominant_count / 2) / dominant_count) as u8,
        ((sums[2] + dominant_count / 2) / dominant_count) as u8,
    ];
    let ratio = if total == 0 {
        0.0
    } else {
        dominant_count as f64 / total as f64
    };
    (color, ratio)
}

/// Compute every metric for one RGBA8 frame.
pub(super) fn analyze_frame(
    rgba: &[u8],
    width: u32,
    height: u32,
    args: &FramesArgs,
) -> Result<FrameMetrics, String> {
    if width == 0 || height == 0 {
        return Err(format!(
            "frame dimensions must be non-zero, got {width}x{height}"
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| format!("frame dimensions {width}x{height} overflow usize"))?;
    if rgba.len() != expected {
        return Err(format!(
            "frame buffer is {} bytes, expected {expected} for {width}x{height} RGBA8",
            rgba.len()
        ));
    }
    for spec in &args.regions {
        let rect = spec.rect;
        let end_x = rect
            .x
            .checked_add(rect.width)
            .ok_or_else(|| format!("region `{}` overflows", spec.name))?;
        let end_y = rect
            .y
            .checked_add(rect.height)
            .ok_or_else(|| format!("region `{}` overflows", spec.name))?;
        if end_x > width || end_y > height {
            return Err(format!(
                "region `{}` ({},{},{},{}) is outside the {width}x{height} frame",
                spec.name, rect.x, rect.y, rect.width, rect.height
            ));
        }
    }

    let total_pixels = u64::from(width) * u64::from(height);
    let mut luma_sum = 0.0f64;
    let mut luma_min = f64::INFINITY;
    let mut luma_max = f64::MIN;
    let mut clipped_white = 0u64;
    let mut clipped_black = 0u64;
    let mut rgb_sum = [0u64; 3];
    let mut histogram = [0u64; HISTOGRAM_BINS];
    for px in rgba.chunks_exact(4) {
        let (r, g, b) = (px[0], px[1], px[2]);
        let luma = pixel_luma(r, g, b);
        luma_sum += luma;
        if luma < luma_min {
            luma_min = luma;
        }
        if luma > luma_max {
            luma_max = luma;
        }
        rgb_sum[0] += u64::from(r);
        rgb_sum[1] += u64::from(g);
        rgb_sum[2] += u64::from(b);
        let rounded = luma.round().clamp(0.0, 255.0) as u8;
        histogram[usize::from(rounded) / (256 / HISTOGRAM_BINS)] += 1;
        if rounded >= args.clip_white {
            clipped_white += 1;
        }
        if rounded <= args.clip_black {
            clipped_black += 1;
        }
    }
    let denom = total_pixels.max(1) as f64;
    let frame_rect = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let (dominant, dominant_ratio) = dominant_color(rgba, width, frame_rect, args.color_tolerance);

    let mut regions = Vec::with_capacity(args.regions.len());
    for spec in &args.regions {
        let rect = spec.rect;
        let mut region_luma_sum = 0.0f64;
        let mut region_luma_max = f64::MIN;
        let mut region_rgb_sum = [0u64; 3];
        let mut region_pixels = 0u64;
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                let idx = (y as usize * width as usize + x as usize) * 4;
                let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
                let luma = pixel_luma(r, g, b);
                region_luma_sum += luma;
                if luma > region_luma_max {
                    region_luma_max = luma;
                }
                region_rgb_sum[0] += u64::from(r);
                region_rgb_sum[1] += u64::from(g);
                region_rgb_sum[2] += u64::from(b);
                region_pixels += 1;
            }
        }
        let region_denom = region_pixels.max(1) as f64;
        let (region_dominant, region_dominant_ratio) =
            dominant_color(rgba, width, rect, args.color_tolerance);
        regions.push(RegionMetrics {
            mean_luma: region_luma_sum / region_denom,
            max_luma: region_luma_max,
            mean_rgb: [
                region_rgb_sum[0] as f64 / region_denom,
                region_rgb_sum[1] as f64 / region_denom,
                region_rgb_sum[2] as f64 / region_denom,
            ],
            dominant_color: region_dominant,
            dominant_ratio: region_dominant_ratio,
        });
    }

    Ok(FrameMetrics {
        mean_luma: luma_sum / denom,
        max_luma: luma_max,
        min_luma: luma_min,
        clipped_white_ratio: clipped_white as f64 / denom,
        clipped_black_ratio: clipped_black as f64 / denom,
        mean_rgb: [
            rgb_sum[0] as f64 / denom,
            rgb_sum[1] as f64 / denom,
            rgb_sum[2] as f64 / denom,
        ],
        histogram,
        dominant_color: dominant,
        dominant_ratio,
        regions,
    })
}

/// Compare two RGBA8 frames of the same size: mean absolute luma difference,
/// maximum per-channel delta, and how many pixels changed at all.
pub(super) fn compare_frames(prev: &[u8], curr: &[u8], width: u32, height: u32) -> DiffMetrics {
    let pixel_count = u64::from(width) * u64::from(height);
    let mut luma_diff_sum = 0.0f64;
    let mut max_channel_diff = 0u8;
    let mut changed_pixels = 0u64;
    for (before, after) in prev.chunks_exact(4).zip(curr.chunks_exact(4)) {
        let delta = (pixel_luma(before[0], before[1], before[2])
            - pixel_luma(after[0], after[1], after[2]))
        .abs();
        luma_diff_sum += delta;
        let channel_max = (0..3)
            .map(|lane| before[lane].abs_diff(after[lane]))
            .max()
            .unwrap_or(0);
        if channel_max > max_channel_diff {
            max_channel_diff = channel_max;
        }
        if channel_max > 0 {
            changed_pixels += 1;
        }
    }
    let denom = pixel_count.max(1) as f64;
    DiffMetrics {
        mean_abs_diff: luma_diff_sum / denom,
        max_channel_diff,
        changed_pixels,
        changed_ratio: changed_pixels as f64 / denom,
    }
}

const NON_RAW_EXTENSIONS: &[&str] = &[
    "json", "md", "txt", "toml", "yaml", "yml", "log", "csv", "png", "jpg", "jpeg", "gif", "webp",
];

fn is_hidden_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

pub(super) fn frame_paths(args: &FramesArgs) -> Result<Vec<PathBuf>, String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let metadata = fs::metadata(&args.target)
        .map_err(|error| format!("{}: {error}", args.target.display()))?;
    if metadata.is_file() {
        paths.push(args.target.clone());
    } else if metadata.is_dir() {
        let mut entries: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(&args.target)
            .map_err(|error| format!("{}: {error}", args.target.display()))?
        {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            {
                continue;
            }
            if is_hidden_entry(&path) {
                continue;
            }
            let extension = path.extension().and_then(|ext| ext.to_str());
            if args.raw_size.is_some() {
                let is_non_raw = extension.is_some_and(|ext| {
                    NON_RAW_EXTENSIONS
                        .iter()
                        .any(|known| ext.eq_ignore_ascii_case(known))
                });
                if !is_non_raw {
                    entries.push(path);
                }
            } else if extension.is_some_and(|ext| ext.eq_ignore_ascii_case("png")) {
                entries.push(path);
            }
        }
        paths = entries;
        paths.sort();
    } else {
        return Err(format!(
            "{}: not a frame file or directory",
            args.target.display()
        ));
    }
    if paths.is_empty() {
        return Err(format!("no frame files found in {}", args.target.display()));
    }
    Ok(paths)
}

pub(super) fn load_frame(args: &FramesArgs, path: &Path) -> Result<LoadedFrame, String> {
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let (width, height, rgba) = if let Some((width, height)) = args.raw_size {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| format!("--raw dimensions {width}x{height} overflow usize"))?;
        let metadata =
            fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.len() != expected as u64 {
            return Err(format!(
                "{}: raw RGBA8 buffer is {} bytes, expected {expected} for {width}x{height}",
                path.display(),
                metadata.len()
            ));
        }
        let bytes = ame_ui::atomic_file::read_file_bounded(path, expected)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if bytes.len() != expected {
            return Err(format!(
                "{}: raw RGBA8 buffer is {} bytes, expected {expected} for {width}x{height}",
                path.display(),
                bytes.len()
            ));
        }
        (width, height, bytes)
    } else {
        crate::visual::decode_rgba_sized(path)?
    };
    Ok(LoadedFrame {
        file,
        width,
        height,
        rgba,
    })
}

/// A loaded frame buffer plus its file label and dimensions.
#[derive(Clone)]
pub(super) struct LoadedFrame {
    pub(super) file: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
}

/// One frame's metrics plus its relation to the previous frame.
pub(super) struct FrameRecord {
    pub(super) file: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) metrics: FrameMetrics,
    pub(super) diff_prev: Option<DiffMetrics>,
    pub(super) static_pair: bool,
    pub(super) black: bool,
}

/// Analyze every frame and the consecutive-frame diffs, streaming frames one
/// at a time so only the previous frame's buffer stays resident.
pub(super) fn analyze_sequence<I>(args: &FramesArgs, frames: I) -> Result<Vec<FrameRecord>, String>
where
    I: IntoIterator<Item = Result<LoadedFrame, String>>,
{
    let mut records = Vec::new();
    let mut prev: Option<LoadedFrame> = None;
    let mut first: Option<(String, u32, u32)> = None;
    for loaded in frames {
        let frame = loaded?;
        match &first {
            None => first = Some((frame.file.clone(), frame.width, frame.height)),
            Some((first_file, first_width, first_height)) => {
                if frame.width != *first_width || frame.height != *first_height {
                    return Err(format!(
                        "{}: frame is {}x{}, but {first_file} is {first_width}x{first_height}",
                        frame.file, frame.width, frame.height
                    ));
                }
            }
        }
        let metrics = analyze_frame(&frame.rgba, frame.width, frame.height, args)
            .map_err(|error| format!("{}: {error}", frame.file))?;
        let diff_prev = prev
            .as_ref()
            .map(|previous| compare_frames(&previous.rgba, &frame.rgba, frame.width, frame.height));
        let static_pair = diff_prev
            .as_ref()
            .is_some_and(|diff| diff.changed_pixels == 0);
        let black = metrics.mean_luma < args.black_frame_luma;
        records.push(FrameRecord {
            file: frame.file.clone(),
            width: frame.width,
            height: frame.height,
            metrics,
            diff_prev,
            static_pair,
            black,
        });
        prev = Some(frame);
    }
    if records.is_empty() {
        return Err("no frames to analyze".to_owned());
    }
    Ok(records)
}

fn max_flicker_value(records: &[FrameRecord]) -> Option<f64> {
    records
        .iter()
        .filter_map(|record| record.diff_prev.as_ref())
        .map(|diff| diff.mean_abs_diff)
        .fold(None, |acc: Option<f64>, value| {
            Some(acc.map_or(value, |existing| existing.max(value)))
        })
}

/// Collect every caller threshold violation as a human-readable line.
pub(super) fn gate_failures(args: &FramesArgs, records: &[FrameRecord]) -> Vec<String> {
    let mut failures = Vec::new();
    for record in records {
        let metrics = &record.metrics;
        if let Some(min) = args.min_mean_luma
            && metrics.mean_luma < min
        {
            failures.push(format!(
                "{}: mean_luma {:.3} < --min-mean-luma {min}",
                record.file, metrics.mean_luma
            ));
        }
        if let Some(max) = args.max_mean_luma
            && metrics.mean_luma > max
        {
            failures.push(format!(
                "{}: mean_luma {:.3} > --max-mean-luma {max}",
                record.file, metrics.mean_luma
            ));
        }
        if let Some(min) = args.min_max_luma
            && metrics.max_luma < min
        {
            failures.push(format!(
                "{}: max_luma {:.3} < --min-max-luma {min}",
                record.file, metrics.max_luma
            ));
        }
        if let Some(max) = args.max_clipped_white_ratio
            && metrics.clipped_white_ratio > max
        {
            failures.push(format!(
                "{}: clipped_white_ratio {:.4} > --max-clipped-white-ratio {max}",
                record.file, metrics.clipped_white_ratio
            ));
        }
        if let Some(max) = args.max_clipped_black_ratio
            && metrics.clipped_black_ratio > max
        {
            failures.push(format!(
                "{}: clipped_black_ratio {:.4} > --max-clipped-black-ratio {max}",
                record.file, metrics.clipped_black_ratio
            ));
        }
        if let Some(max) = args.max_single_color_ratio
            && metrics.dominant_ratio > max
        {
            failures.push(format!(
                "{}: single_color_ratio {:.4} > --max-single-color-ratio {max}",
                record.file, metrics.dominant_ratio
            ));
        }
        if let Some(diff) = &record.diff_prev {
            if let Some(max) = args.max_flicker
                && diff.mean_abs_diff > max
            {
                failures.push(format!(
                    "{}: diff_prev {:.3} > --max-flicker {max}",
                    record.file, diff.mean_abs_diff
                ));
            }
        }
        for (spec, region) in args.regions.iter().zip(&metrics.regions) {
            if let Some(min) = args.min_region_luma
                && region.mean_luma < min
            {
                failures.push(format!(
                    "{}: region `{}` mean_luma {:.3} < --min-region-luma {min}",
                    record.file, spec.name, region.mean_luma
                ));
            }
            if let Some(max) = args.max_region_luma
                && region.mean_luma > max
            {
                failures.push(format!(
                    "{}: region `{}` mean_luma {:.3} > --max-region-luma {max}",
                    record.file, spec.name, region.mean_luma
                ));
            }
            if let Some(max) = args.max_region_single_color_ratio
                && region.dominant_ratio > max
            {
                failures.push(format!(
                    "{}: region `{}` single_color_ratio {:.4} > --max-region-single-color-ratio {max}",
                    record.file, spec.name, region.dominant_ratio
                ));
            }
        }
    }
    let static_pairs = records.iter().filter(|record| record.static_pair).count();
    if let Some(max) = args.max_static_frames
        && static_pairs > max
    {
        failures.push(format!(
            "{static_pairs} identical consecutive frame pairs exceed --max-static-frames {max}"
        ));
    }
    if let Some(min) = args.min_motion {
        match max_flicker_value(records) {
            None => failures.push(format!(
                "--min-motion {min} requires at least two frames to measure motion"
            )),
            Some(max_diff) if max_diff < min => failures.push(format!(
                "max consecutive diff {max_diff:.3} < --min-motion {min} (sequence is static)"
            )),
            Some(_) => {}
        }
    }
    let black_frames: Vec<&str> = records
        .iter()
        .filter(|record| record.black)
        .map(|record| record.file.as_str())
        .collect();
    if let Some(max) = args.max_black_frames
        && black_frames.len() > max
    {
        failures.push(format!(
            "{} black frame(s) ({}) exceed --max-black-frames {max}",
            black_frames.len(),
            black_frames.join(", ")
        ));
    }
    failures
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn round3(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}

#[derive(serde::Serialize)]
struct DiffReport {
    mean_abs_diff: f64,
    max_channel_diff: u8,
    changed_pixels: u64,
    changed_ratio: f64,
}

fn diff_report(diff: &DiffMetrics) -> DiffReport {
    DiffReport {
        mean_abs_diff: round3(diff.mean_abs_diff),
        max_channel_diff: diff.max_channel_diff,
        changed_pixels: diff.changed_pixels,
        changed_ratio: round4(diff.changed_ratio),
    }
}

#[derive(serde::Serialize)]
struct RegionReport<'a> {
    name: &'a str,
    rect: [u32; 4],
    mean_luma: f64,
    max_luma: f64,
    mean_rgb: [f64; 3],
    dominant_color: [u8; 3],
    dominant_ratio: f64,
}

#[derive(serde::Serialize)]
struct FrameReport<'a> {
    file: &'a str,
    index: usize,
    size: [u32; 2],
    mean_luma: f64,
    max_luma: f64,
    min_luma: f64,
    clipped_white_ratio: f64,
    clipped_black_ratio: f64,
    mean_rgb: [f64; 3],
    histogram: [u64; HISTOGRAM_BINS],
    dominant_color: [u8; 3],
    dominant_ratio: f64,
    black: bool,
    #[serde(rename = "static")]
    static_pair: bool,
    diff_prev: Option<DiffReport>,
    regions: Vec<RegionReport<'a>>,
}

#[derive(serde::Serialize)]
struct ThresholdsReport {
    clip_white: u8,
    clip_black: u8,
    black_frame_luma: f64,
    color_tolerance: u8,
    min_mean_luma: Option<f64>,
    max_mean_luma: Option<f64>,
    min_max_luma: Option<f64>,
    max_clipped_white_ratio: Option<f64>,
    max_clipped_black_ratio: Option<f64>,
    max_flicker: Option<f64>,
    min_motion: Option<f64>,
    max_static_frames: Option<usize>,
    max_black_frames: Option<usize>,
    max_single_color_ratio: Option<f64>,
    min_region_luma: Option<f64>,
    max_region_luma: Option<f64>,
    max_region_single_color_ratio: Option<f64>,
}

impl ThresholdsReport {
    fn from_args(args: &FramesArgs) -> Self {
        Self {
            clip_white: args.clip_white,
            clip_black: args.clip_black,
            black_frame_luma: args.black_frame_luma,
            color_tolerance: args.color_tolerance,
            min_mean_luma: args.min_mean_luma,
            max_mean_luma: args.max_mean_luma,
            min_max_luma: args.min_max_luma,
            max_clipped_white_ratio: args.max_clipped_white_ratio,
            max_clipped_black_ratio: args.max_clipped_black_ratio,
            max_flicker: args.max_flicker,
            min_motion: args.min_motion,
            max_static_frames: args.max_static_frames,
            max_black_frames: args.max_black_frames,
            max_single_color_ratio: args.max_single_color_ratio,
            min_region_luma: args.min_region_luma,
            max_region_luma: args.max_region_luma,
            max_region_single_color_ratio: args.max_region_single_color_ratio,
        }
    }
}

#[derive(serde::Serialize)]
struct MeanLumaReport {
    avg: f64,
    min: f64,
    max: f64,
}

#[derive(serde::Serialize)]
struct BlackFramesReport {
    count: usize,
    files: Vec<String>,
}

#[derive(serde::Serialize)]
struct FlickerReport {
    mean: f64,
    max: f64,
    pairs: usize,
}

#[derive(serde::Serialize)]
struct AggregateReport {
    frame_count: usize,
    size: [u32; 2],
    mean_luma: MeanLumaReport,
    max_luma: f64,
    clipped_white_ratio_max: f64,
    clipped_black_ratio_max: f64,
    dominant_ratio_max: f64,
    black_frames: BlackFramesReport,
    flicker: Option<FlickerReport>,
    static_pairs: usize,
    motion_still: bool,
    histogram: [u64; HISTOGRAM_BINS],
}

#[derive(serde::Serialize)]
struct FramesReport<'a> {
    command: &'static str,
    target: String,
    source: &'static str,
    frame_count: usize,
    size: [u32; 2],
    frames: Vec<FrameReport<'a>>,
    aggregate: AggregateReport,
    thresholds: ThresholdsReport,
    failures: &'a [String],
    status: &'static str,
    passed: bool,
    scope: &'static str,
}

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
    let frames: Vec<FrameReport<'_>> = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let metrics = &record.metrics;
            let regions: Vec<RegionReport<'_>> = args
                .regions
                .iter()
                .zip(&metrics.regions)
                .map(|(spec, region)| RegionReport {
                    name: &spec.name,
                    rect: [spec.rect.x, spec.rect.y, spec.rect.width, spec.rect.height],
                    mean_luma: round3(region.mean_luma),
                    max_luma: round3(region.max_luma),
                    mean_rgb: [
                        round3(region.mean_rgb[0]),
                        round3(region.mean_rgb[1]),
                        round3(region.mean_rgb[2]),
                    ],
                    dominant_color: region.dominant_color,
                    dominant_ratio: round4(region.dominant_ratio),
                })
                .collect();
            FrameReport {
                file: &record.file,
                index,
                size: [record.width, record.height],
                mean_luma: round3(metrics.mean_luma),
                max_luma: round3(metrics.max_luma),
                min_luma: round3(metrics.min_luma),
                clipped_white_ratio: round4(metrics.clipped_white_ratio),
                clipped_black_ratio: round4(metrics.clipped_black_ratio),
                mean_rgb: [
                    round3(metrics.mean_rgb[0]),
                    round3(metrics.mean_rgb[1]),
                    round3(metrics.mean_rgb[2]),
                ],
                histogram: metrics.histogram,
                dominant_color: metrics.dominant_color,
                dominant_ratio: round4(metrics.dominant_ratio),
                black: record.black,
                static_pair: record.static_pair,
                diff_prev: record.diff_prev.as_ref().map(diff_report),
                regions,
            }
        })
        .collect();
    let passed = failures.is_empty();
    let report = FramesReport {
        command: "frames",
        target: args.target.display().to_string(),
        source: if args.raw_size.is_some() {
            "raw_rgba8"
        } else {
            "png"
        },
        frame_count,
        size: [width, height],
        frames,
        aggregate: AggregateReport {
            frame_count,
            size: [width, height],
            mean_luma: MeanLumaReport {
                avg: round3(mean_luma_sum / frame_count as f64),
                min: round3(mean_luma_min),
                max: round3(mean_luma_max),
            },
            max_luma: round3(max_luma_peak),
            clipped_white_ratio_max: round4(clipped_white_max),
            clipped_black_ratio_max: round4(clipped_black_max),
            dominant_ratio_max: round4(dominant_max),
            black_frames: BlackFramesReport {
                count: black_files.len(),
                files: black_files,
            },
            flicker: (flicker_count != 0).then(|| FlickerReport {
                mean: round3(flicker_sum / flicker_count as f64),
                max: round3(max_flicker_value(records).unwrap_or(0.0)),
                pairs: flicker_count,
            }),
            static_pairs,
            motion_still,
            histogram,
        },
        thresholds: ThresholdsReport::from_args(args),
        failures,
        status: if passed { "PASS" } else { "FAIL" },
        passed,
        scope: "RGBA8 CPU metrics over decoded frames; Rec.709 luma, alpha ignored; no GPU capture",
    };
    serde_json::to_value(&report).expect("frames report is serializable")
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
