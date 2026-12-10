//! REQ-444 renderer-side blue-noise / ordered dithering for gradients.
//!
//! The pure matrix and channel math live in [`crate::blue_noise`]; this module
//! is the adapter that applies them to a *gradient sample buffer* — either a
//! row-major buffer of continuous samples (what a gradient interpolates before
//! 8-bit quantization), or the RGB channels of a recorded RGBA8 surface.
//!
//! Everything here is opt-in: the caller passes `strength > 0` only for the
//! dark-theme gradients / soft shadows / glows that need banding removed.
//! `strength == 0` reproduces the plain round-and-clamp result exactly.
//!
//! Vello gradient paint call sites are deliberately not modified in this slice
//! (see the task report residual); until one is, the helpers below are consumed
//! by the pinned unit tests, so silence `dead_code` for non-test builds.

#![allow(dead_code)]

use crate::blue_noise::dither_channel;

/// Quantize a row-major buffer of continuous gradient samples into 8-bit
/// levels, applying ordered/blue-noise dither when `strength > 0`.
///
/// `samples` holds continuous values on the `0..=255` scale, `width` is the
/// row stride in pixels. The flat index is mapped back to `(x, y)` so the
/// dither pattern is spatially stable across rows. Returns a `Vec<u8>` of the
/// same length. At `strength == 0` (or a non-finite strength) the result is the
/// undithered round-and-clamp of every sample.
pub(crate) fn dither_gradient_samples(samples: &[f32], width: u32, strength: f32) -> Vec<u8> {
    let width = width.max(1);
    let mut out = Vec::with_capacity(samples.len());
    for (index, &sample) in samples.iter().enumerate() {
        let index = index as u32;
        let x = index % width;
        let y = index / width;
        out.push(dither_channel(sample, x, y, strength));
    }
    out
}

/// Apply the same dither to the RGB channels of a tightly packed row-major
/// RGBA8 gradient buffer in place. Alpha is left untouched so compositing is
/// unaffected. `strength == 0` (or non-finite) is a true no-op.
pub(crate) fn dither_rgba_gradient(pixels: &mut [u8], width: u32, strength: f32) {
    if strength.is_nan() || strength <= 0.0 || width == 0 {
        return;
    }
    let width = width.max(1);
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let index = index as u32;
        let x = index % width;
        let y = index / width;
        for channel in &mut pixel[..3] {
            *channel = dither_channel(f32::from(*channel), x, y, strength);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const WIDTH: u32 = 1024;

    /// A shallow dark-theme gradient: 96 -> 104 across 1024 pixels, i.e. ~128
    /// pixels per quantized 8-bit level. That is exactly the case that shows
    /// hard banding when left undithered.
    fn dark_gradient() -> Vec<f32> {
        (0..WIDTH)
            .map(|x| 96.0 + (x as f32) * 8.0 / (WIDTH as f32))
            .collect()
    }

    /// Plain round-and-clamp — what an undithered 8-bit renderer produces.
    fn undithered(samples: &[f32]) -> Vec<u8> {
        samples
            .iter()
            .map(|&v| v.round().clamp(0.0, 255.0) as u8)
            .collect()
    }

    fn distinct(values: &[u8]) -> usize {
        values.iter().copied().collect::<BTreeSet<_>>().len()
    }

    /// Number of runs of identical consecutive levels (a "band count") and
    /// the longest single run — both direct measures of visible banding.
    fn runs(values: &[u8]) -> (usize, usize) {
        let mut count = 0;
        let mut longest = 0;
        let mut current = 0;
        let mut previous = None;
        for &value in values {
            if previous == Some(value) {
                current += 1;
            } else {
                count += 1;
                longest = longest.max(current);
                current = 1;
                previous = Some(value);
            }
        }
        longest = longest.max(current);
        (count, longest)
    }

    /// PIN (REQ-444 / completion condition): on a shallow dark gradient the
    /// dithered output has MORE distinct pixel values and markedly LESS banding
    /// than the undithered one. A no-op dither, a value-only (non-spatial)
    /// dither, or a table with too few thresholds fails this pin.
    #[test]
    fn dithered_gradient_has_more_levels_and_less_banding() {
        let samples = dark_gradient();
        let plain = undithered(&samples);
        let dithered = dither_gradient_samples(&samples, WIDTH, 1.0);

        assert_eq!(dithered.len(), plain.len());

        let distinct_plain = distinct(&plain);
        let distinct_dithered = distinct(&dithered);
        assert!(
            distinct_dithered > distinct_plain,
            "dither must introduce more distinct levels: plain={distinct_plain}, dithered={distinct_dithered}"
        );

        let (bands_plain, longest_plain) = runs(&plain);
        let (bands_dithered, longest_dithered) = runs(&dithered);
        assert!(
            bands_dithered > bands_plain * 4,
            "dither must break bands into many small runs: plain={bands_plain}, dithered={bands_dithered}"
        );
        assert!(
            longest_dithered * 4 < longest_plain,
            "longest flat band must shrink: plain={longest_plain}, dithered={longest_dithered}"
        );
    }

    /// PIN (REQ-444): opt-in is respected at the buffer level — zero / NaN /
    /// infinite strength reproduces the undithered buffer byte for byte.
    #[test]
    fn zero_strength_is_an_exact_identity() {
        let samples = dark_gradient();
        let plain = undithered(&samples);
        for strength in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            assert_eq!(
                dither_gradient_samples(&samples, WIDTH, strength),
                plain,
                "strength {strength} must be a no-op"
            );
        }
    }

    /// PIN (REQ-444): partial strength sits between the plain and full-dither
    /// results, so the knob actually controls how much noise is injected.
    #[test]
    fn strength_controls_dither_amount() {
        let samples = dark_gradient();
        let plain = undithered(&samples);
        let weak = dither_gradient_samples(&samples, WIDTH, 0.25);
        let full = dither_gradient_samples(&samples, WIDTH, 1.0);

        let changed_weak = weak.iter().zip(&plain).filter(|(a, b)| a != b).count();
        let changed_full = full.iter().zip(&plain).filter(|(a, b)| a != b).count();
        assert!(changed_weak > 0, "weak dither must still perturb something");
        assert!(
            changed_full > changed_weak,
            "full strength must perturb more pixels: weak={changed_weak}, full={changed_full}"
        );
    }

    /// PIN (REQ-444): the RGBA adapter breaks flat bands in a recorded surface
    /// while leaving alpha untouched; zero strength leaves every byte intact.
    #[test]
    fn rgba_adapter_dithers_rgb_and_keeps_alpha() {
        let width = 64_u32;
        let height = 8_u32;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _y in 0..height {
            for x in 0..width {
                let level = 96_u8 + (x as u8 / 8); // ~8 px per level: banded
                pixels.extend_from_slice(&[level, level, level, 200]);
            }
        }
        let before = pixels.clone();
        dither_rgba_gradient(&mut pixels, width, 1.0);
        assert_eq!(pixels.len(), before.len());
        let changed = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(before.as_chunks::<4>().0.iter())
            .filter(|(after, before)| after[..3] != before[..3])
            .count();
        assert!(
            changed > 64,
            "RGB dither must perturb many pixels, got {changed}"
        );
        assert!(
            pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 200),
            "alpha must never be dithered"
        );

        let mut untouched = before.clone();
        dither_rgba_gradient(&mut untouched, width, 0.0);
        assert_eq!(untouched, before, "zero strength must be a true no-op");
    }
}
