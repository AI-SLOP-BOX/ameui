//! Pixel measurements over a real rendered RGBA8 frame (`UiTestHarness`
//! snapshots, offscreen readbacks) that feed the same [`super::VisualScore`]
//! dimensions as the token-level gate.
//!
//! The design-intent gate in [`super`] uses theme tokens; these helpers sample
//! the actual pixels a host painted so contrast and accent restraint can be
//! verified against the rendered frame. Spacing and type hierarchy remain
//! caller measurements (layout bounds / declared sizes).

use super::{AccentBudget, SpacingScale, TypeHierarchy, VisualScore, score_with_contrast};
use crate::oklch::contrast_ratio;

/// A rectangular region in physical pixels of a rendered RGBA8 frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelRegion {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

fn buffer_matches(rgba: &[u8], width: u32, height: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        == Some(rgba.len())
}

/// Average RGB (normalized to `0..=1`) of the non-transparent pixels in
/// `region`. Returns `None` when the buffer is malformed, the region is
/// out of bounds, or the region contains no visible pixels.
pub fn region_mean_rgb(
    rgba: &[u8],
    width: u32,
    height: u32,
    region: PixelRegion,
) -> Option<[f32; 3]> {
    if !buffer_matches(rgba, width, height) || region.is_empty() {
        return None;
    }
    let right = region.x.checked_add(region.width)?;
    let bottom = region.y.checked_add(region.height)?;
    if right > width || bottom > height {
        return None;
    }
    let mut sums = [0.0_f64; 3];
    let mut count = 0_u64;
    for y in region.y..bottom {
        for x in region.x..right {
            let index = ((y as usize * width as usize) + x as usize) * 4;
            let pixel = rgba.get(index..index + 4)?;
            if pixel[3] == 0 {
                continue;
            }
            for (sum, channel) in sums.iter_mut().zip(&pixel[..3]) {
                *sum += f64::from(*channel) / 255.0;
            }
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let count = count as f64;
    Some([
        (sums[0] / count) as f32,
        (sums[1] / count) as f32,
        (sums[2] / count) as f32,
    ])
}

/// WCAG contrast ratio between two rendered pixel regions.
pub fn measure_region_contrast(
    rgba: &[u8],
    width: u32,
    height: u32,
    foreground: PixelRegion,
    background: PixelRegion,
) -> Option<f64> {
    let foreground = region_mean_rgb(rgba, width, height, foreground)?;
    let background = region_mean_rgb(rgba, width, height, background)?;
    let ratio = contrast_ratio(foreground, background);
    ratio.is_finite().then_some(ratio)
}

/// Measure the fraction of visible pixels painted with `accent_rgb`
/// (each channel within `max_channel_delta`). This is the actual rendered
/// accent budget; transparent pixels are not counted.
pub fn measure_accent_budget(
    rgba: &[u8],
    width: u32,
    height: u32,
    accent_rgb: [u8; 3],
    max_channel_delta: u8,
) -> AccentBudget {
    if !buffer_matches(rgba, width, height) {
        return AccentBudget::new(0.0, 0.0);
    }
    let mut visible = 0_u64;
    let mut accent = 0_u64;
    for pixel in rgba.chunks_exact(4) {
        if pixel[3] == 0 {
            continue;
        }
        visible += 1;
        if pixel[..3]
            .iter()
            .zip(accent_rgb)
            .all(|(channel, target)| channel.abs_diff(target) <= max_channel_delta)
        {
            accent += 1;
        }
    }
    AccentBudget::new(accent as f64, visible as f64)
}

/// Fold caller-measured spacing/hierarchy and pixel-measured contrast/accent
/// into the same weighted [`VisualScore`] as the token gate.
pub fn score_measured_contrast(
    scale: &SpacingScale,
    typ: &TypeHierarchy,
    budget: &AccentBudget,
    measured_contrast: f64,
) -> VisualScore {
    score_with_contrast(scale, typ, budget, measured_contrast)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, pixel: [u8; 4]) -> Vec<u8> {
        let mut buf = vec![0u8; (width * height * 4) as usize];
        for chunk in buf.chunks_exact_mut(4) {
            chunk.copy_from_slice(&pixel);
        }
        buf
    }

    #[test]
    fn region_measurements_reject_malformed_and_empty_inputs() {
        let buffer = solid(2, 2, [255, 0, 0, 255]);
        assert!(region_mean_rgb(&buffer, 2, 2, PixelRegion::new(0, 0, 0, 1)).is_none());
        assert!(region_mean_rgb(&buffer, 2, 2, PixelRegion::new(1, 1, 2, 2)).is_none());
        assert!(region_mean_rgb(&buffer, 2, 3, PixelRegion::new(0, 0, 1, 1)).is_none());
        assert!(region_mean_rgb(&[0_u8; 15], 2, 2, PixelRegion::new(0, 0, 1, 1)).is_none());
        let transparent = solid(2, 2, [255, 0, 0, 0]);
        assert!(region_mean_rgb(&transparent, 2, 2, PixelRegion::new(0, 0, 1, 1)).is_none());
        let empty = measure_accent_budget(&[0_u8; 15], 2, 2, [255, 0, 0], 0);
        assert!(!empty.is_restrained());
    }

    #[test]
    fn measured_contrast_and_accent_come_from_real_pixels() {
        let mut buffer = solid(4, 2, [0, 0, 0, 255]);
        for y in 0..2 {
            for x in 0..2 {
                let index = ((y * 4 + x) * 4) as usize;
                buffer[index..index + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let contrast = measure_region_contrast(
            &buffer,
            4,
            2,
            PixelRegion::new(0, 0, 2, 2),
            PixelRegion::new(2, 0, 2, 2),
        )
        .expect("both halves are opaque");
        assert!(contrast > 20.0, "white vs black contrast: {contrast}");

        let budget = measure_accent_budget(&buffer, 4, 2, [255, 255, 255], 0);
        assert_eq!(budget.fraction(), 0.5);
        let score = score_measured_contrast(
            &SpacingScale::default_grid(),
            &TypeHierarchy::shipped(),
            &budget,
            contrast,
        );
        assert!(score.is_finite());
        assert_eq!(score.contrast, 1.0);
        assert!(
            score.accent < 1.0,
            "50% accent is over the restrained budget"
        );
    }
}
