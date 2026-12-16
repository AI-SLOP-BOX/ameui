//! Dominant RGBA color palette extractor for adaptive UI theming (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteSwatch {
    pub rgb: [u8; 3],
    pub count: u32,
}

/// Extracts up to `max_colors` dominant opaque colors from raw RGBA8 pixel bytes.
pub fn extract_dominant_palette(rgba: &[u8], max_colors: usize) -> Vec<PaletteSwatch> {
    if max_colors == 0 || rgba.len() < 4 {
        return Vec::new();
    }
    let mut buckets: HashMap<[u8; 3], (u64, u64, u64, u32)> = HashMap::new();
    for px in rgba.as_chunks::<4>().0 {
        if px[3] < 32 {
            continue;
        }
        // Quantize to 5-bit per channel for fast histogram clustering.
        let key = [px[0] >> 3, px[1] >> 3, px[2] >> 3];
        let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += u64::from(px[0]);
        entry.1 += u64::from(px[1]);
        entry.2 += u64::from(px[2]);
        entry.3 += 1;
    }

    let mut swatches: Vec<PaletteSwatch> = buckets
        .into_values()
        .map(|(sr, sg, sb, count)| {
            let c = u64::from(count.max(1));
            PaletteSwatch {
                rgb: [(sr / c) as u8, (sg / c) as u8, (sb / c) as u8],
                count,
            }
        })
        .collect();
    swatches.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.rgb.cmp(&b.rgb)));
    swatches.truncate(max_colors);
    swatches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_palette_ranks_most_frequent_colors_first() {
        let mut rgba = Vec::new();
        for _ in 0..10 {
            rgba.extend_from_slice(&[20, 120, 240, 255]);
        }
        for _ in 0..3 {
            rgba.extend_from_slice(&[240, 40, 40, 255]);
        }
        rgba.extend_from_slice(&[0, 0, 0, 0]); // transparent ignored
        let pal = extract_dominant_palette(&rgba, 4);
        assert_eq!(pal.len(), 2);
        assert_eq!(pal[0].rgb, [20, 120, 240]);
        assert_eq!(pal[0].count, 10);
    }
}
