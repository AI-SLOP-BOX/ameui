use super::*;

pub(crate) fn usage() -> String {
    "usage: amec frames DIR [options]

Reads a PNG frame sequence from DIR (file names sorted lexicographically), or a
single PNG file, and prints a JSON report of real pixel metrics. Exits nonzero
when any threshold gate FAILS.

  DIR                        directory of frames, or one image file
  --format json|text         stdout format (default json)
  --output PATH              also write the JSON report to PATH
  --raw WxH                  treat the input files as raw RGBA8 buffers of size WxH
                             (use `-` as DIR to stream RGBA8 frames from stdin)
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
  --assert-pixel X,Y=R,G,B[±TOL]  pixel at X,Y must match RGB within TOL (default 0)
  --assert-region-centroid NAME=X,Y[±R]  bright-pixel centroid of region NAME must lie within R of X,Y
  --min-region-contrast NAME=VALUE       region luma p95-p5 contrast >= VALUE
  --max-region-color-distance NAME=R,G,B=VALUE  region mean colour within VALUE of R,G,B
  --help, -h                 show this help"
        .to_owned()
}

/// Parsed `amec frames` arguments.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FramesArgs {
    pub(crate) target: PathBuf,
    pub(crate) format: &'static str,
    pub(crate) output: Option<PathBuf>,
    pub(crate) raw_size: Option<(u32, u32)>,
    pub(crate) clip_white: u8,
    pub(crate) clip_black: u8,
    pub(crate) black_frame_luma: f64,
    pub(crate) color_tolerance: u8,
    pub(crate) regions: Vec<RegionSpec>,
    pub(crate) min_mean_luma: Option<f64>,
    pub(crate) max_mean_luma: Option<f64>,
    pub(crate) min_max_luma: Option<f64>,
    pub(crate) max_clipped_white_ratio: Option<f64>,
    pub(crate) max_clipped_black_ratio: Option<f64>,
    pub(crate) max_flicker: Option<f64>,
    pub(crate) min_motion: Option<f64>,
    pub(crate) max_static_frames: Option<usize>,
    pub(crate) max_black_frames: Option<usize>,
    pub(crate) max_single_color_ratio: Option<f64>,
    pub(crate) min_region_luma: Option<f64>,
    pub(crate) max_region_luma: Option<f64>,
    pub(crate) max_region_single_color_ratio: Option<f64>,
    pub(crate) assert_pixels: Vec<PixelAssertion>,
    pub(crate) region_centroids: Vec<RegionCentroidAssertion>,
    pub(crate) min_region_contrasts: Vec<RegionContrastGate>,
    pub(crate) max_region_color_distances: Vec<RegionColorDistanceGate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PixelAssertion {
    pub x: u32,
    pub y: u32,
    pub rgb: [u8; 3],
    pub tolerance: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionCentroidAssertion {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionContrastGate {
    pub name: String,
    pub min_contrast: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionColorDistanceGate {
    pub name: String,
    pub rgb: [u8; 3],
    pub max_distance: f64,
}

fn parse_rgb_triplet(flag: &str, raw: &str) -> Result<[u8; 3], String> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    let [r, g, b] = parts.as_slice() else {
        return Err(format!("{flag}: expected R,G,B"));
    };
    let parse_channel = |value: &str| {
        value
            .parse::<u8>()
            .map_err(|error| format!("{flag}: invalid channel `{value}`: {error}"))
    };
    Ok([parse_channel(r)?, parse_channel(g)?, parse_channel(b)?])
}

fn parse_pixel_assertion(value: &str) -> Result<PixelAssertion, String> {
    let (coord_raw, spec_raw) = value
        .split_once('=')
        .ok_or("--assert-pixel must be written `X,Y=R,G,B[±TOL]`")?;
    let coord_parts: Vec<&str> = coord_raw.split(',').map(str::trim).collect();
    let [x_raw, y_raw] = coord_parts.as_slice() else {
        return Err("--assert-pixel must be written `X,Y=R,G,B[±TOL]`".into());
    };
    let x = x_raw
        .parse::<u32>()
        .map_err(|error| format!("--assert-pixel invalid X `{x_raw}`: {error}"))?;
    let y = y_raw
        .parse::<u32>()
        .map_err(|error| format!("--assert-pixel invalid Y `{y_raw}`: {error}"))?;
    let (rgb_raw, tolerance_raw) = match spec_raw.split_once('±') {
        Some((rgb, tol)) => (rgb, Some(tol)),
        None => (spec_raw, None),
    };
    let rgb = parse_rgb_triplet("--assert-pixel", rgb_raw)?;
    let tolerance = match tolerance_raw {
        Some(tol) => tol
            .trim()
            .parse::<u8>()
            .map_err(|error| format!("--assert-pixel invalid tolerance `{tol}`: {error}"))?,
        None => 0,
    };
    Ok(PixelAssertion {
        x,
        y,
        rgb,
        tolerance,
    })
}

fn parse_region_centroid(value: &str) -> Result<RegionCentroidAssertion, String> {
    let (name, spec_raw) = value
        .split_once('=')
        .ok_or("--assert-region-centroid must be written `NAME=X,Y[±R]`")?;
    if name.is_empty() {
        return Err("--assert-region-centroid requires a region NAME".into());
    }
    let (coord_raw, radius_raw) = match spec_raw.split_once('±') {
        Some((coords, radius)) => (coords, Some(radius)),
        None => (spec_raw, None),
    };
    let coord_parts: Vec<&str> = coord_raw.split(',').map(str::trim).collect();
    let [x_raw, y_raw] = coord_parts.as_slice() else {
        return Err("--assert-region-centroid must be written `NAME=X,Y[±R]`".into());
    };
    let x = parse_f64("--assert-region-centroid X", x_raw)?;
    let y = parse_f64("--assert-region-centroid Y", y_raw)?;
    let radius = match radius_raw {
        Some(raw) => parse_f64("--assert-region-centroid radius", raw.trim())?,
        None => 0.0,
    };
    if radius < 0.0 {
        return Err("--assert-region-centroid radius must be non-negative".into());
    }
    Ok(RegionCentroidAssertion {
        name: name.to_owned(),
        x,
        y,
        radius,
    })
}

fn parse_region_contrast(value: &str) -> Result<RegionContrastGate, String> {
    let (name, threshold_raw) = value
        .split_once('=')
        .ok_or("--min-region-contrast must be written `NAME=VALUE`")?;
    if name.is_empty() {
        return Err("--min-region-contrast requires a region NAME".into());
    }
    let min_contrast = parse_f64("--min-region-contrast", threshold_raw.trim())?;
    if min_contrast < 0.0 {
        return Err("--min-region-contrast must be non-negative".into());
    }
    Ok(RegionContrastGate {
        name: name.to_owned(),
        min_contrast,
    })
}

fn parse_region_color_distance(value: &str) -> Result<RegionColorDistanceGate, String> {
    let (name, spec_raw) = value
        .split_once('=')
        .ok_or("--max-region-color-distance must be written `NAME=R,G,B=VALUE`")?;
    if name.is_empty() {
        return Err("--max-region-color-distance requires a region NAME".into());
    }
    let (rgb_raw, max_raw) = spec_raw
        .split_once('=')
        .ok_or("--max-region-color-distance must be written `NAME=R,G,B=VALUE`")?;
    let rgb = parse_rgb_triplet("--max-region-color-distance", rgb_raw)?;
    let max_distance = parse_f64("--max-region-color-distance", max_raw.trim())?;
    if max_distance < 0.0 {
        return Err("--max-region-color-distance must be non-negative".into());
    }
    Ok(RegionColorDistanceGate {
        name: name.to_owned(),
        rgb,
        max_distance,
    })
}

/// Pixel region within a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Named region requested with `--region`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RegionSpec {
    pub name: String,
    pub rect: Rect,
}

pub(crate) fn parse_f64(flag: &str, value: &str) -> Result<f64, String> {
    let parsed = value
        .parse::<f64>()
        .map_err(|error| format!("{flag} `{value}`: {error}"))?;
    if !parsed.is_finite() {
        return Err(format!("{flag} must be finite, got `{value}`"));
    }
    Ok(parsed)
}

pub(crate) fn parse_ratio(flag: &str, value: &str) -> Result<f64, String> {
    let parsed = parse_f64(flag, value)?;
    if !(0.0..=1.0).contains(&parsed) {
        return Err(format!("{flag} must be between 0 and 1, got `{value}`"));
    }
    Ok(parsed)
}

pub(crate) fn parse_raw_size(value: &str) -> Result<(u32, u32), String> {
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

pub(crate) fn parse_region_spec(spec: &str, index: usize) -> Result<RegionSpec, String> {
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
pub(crate) fn parse_frames_args(arguments: Vec<String>) -> Result<FramesArgs, String> {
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
    let mut assert_pixels = Vec::new();
    let mut region_centroids = Vec::new();
    let mut min_region_contrasts = Vec::new();
    let mut max_region_color_distances = Vec::new();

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
            "--assert-pixel" => {
                let value =
                    crate::require_option_value(iter.next(), "--assert-pixel", "X,Y=R,G,B[±TOL]")?;
                assert_pixels.push(parse_pixel_assertion(&value)?);
            }
            "--assert-region-centroid" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--assert-region-centroid",
                    "NAME=X,Y[±R]",
                )?;
                region_centroids.push(parse_region_centroid(&value)?);
            }
            "--min-region-contrast" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--min-region-contrast",
                    "NAME=VALUE",
                )?;
                min_region_contrasts.push(parse_region_contrast(&value)?);
            }
            "--max-region-color-distance" => {
                let value = crate::require_option_value(
                    iter.next(),
                    "--max-region-color-distance",
                    "NAME=R,G,B=VALUE",
                )?;
                max_region_color_distances.push(parse_region_color_distance(&value)?);
            }
            other if other.starts_with('-') && other != "-" => {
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
        assert_pixels,
        region_centroids,
        min_region_contrasts,
        max_region_color_distances,
    })
}
