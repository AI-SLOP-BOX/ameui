use super::*;

/// Per-frame pixel statistics.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrameMetrics {
    pub(crate) mean_luma: f64,
    pub(crate) max_luma: f64,
    pub(crate) min_luma: f64,
    pub(crate) clipped_white_ratio: f64,
    pub(crate) clipped_black_ratio: f64,
    pub(crate) mean_rgb: [f64; 3],
    pub(crate) histogram: [u64; HISTOGRAM_BINS],
    pub(crate) dominant_color: [u8; 3],
    pub(crate) dominant_ratio: f64,
    pub(crate) regions: Vec<RegionMetrics>,
}

/// Per-region pixel statistics.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionMetrics {
    pub(crate) mean_luma: f64,
    pub(crate) max_luma: f64,
    pub(crate) mean_rgb: [f64; 3],
    pub(crate) dominant_color: [u8; 3],
    pub(crate) dominant_ratio: f64,
}

/// Consecutive-frame difference statistics.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DiffMetrics {
    pub(crate) mean_abs_diff: f64,
    pub(crate) max_channel_diff: u8,
    pub(crate) changed_pixels: u64,
    pub(crate) changed_ratio: f64,
}

#[inline]
pub(crate) fn pixel_luma(r: u8, g: u8, b: u8) -> f64 {
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Dominant quantized colour of a rectangle: returns the mean RGB of the
/// dominant bucket and the fraction of pixels it covers.
pub(crate) fn dominant_color(
    rgba: &[u8],
    frame_width: u32,
    rect: Rect,
    tolerance: u8,
) -> ([u8; 3], f64) {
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
pub(crate) fn analyze_frame(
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
pub(crate) fn compare_frames(prev: &[u8], curr: &[u8], width: u32, height: u32) -> DiffMetrics {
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
