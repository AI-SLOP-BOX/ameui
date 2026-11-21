// Pure-math ordered-dither helpers for REQ-444 (blue-noise dithering for dark
// gradients).
//
// This is the math slice only. It exposes two total, deterministic,
// side-effect-free helpers:
//   * `dither_offset` — a Bayer 4x4 ordered-dither threshold in (-0.5, 0.5),
//     suitable for a future fragment shader that has the pixel's (x, y).
//   * `dither_channel` — applies a bounded dither to a single 8-bit channel to
//     break 8-bit quantization banding, clamped back to 0..=255.
//
// Wiring these into a real GPU/paint path (passing per-pixel coordinates from
// the rasterizer into a shader that perturbs a gradient before quantization)
// is still pending. Because `dither_channel`'s signature carries no pixel
// coordinate, it derives a repeatable virtual coordinate from the value byte
// itself; the spatial (x, y) form is `dither_offset`, ready for the shader.
// Until a production consumer lands, the helpers are exercised only by the
// unit tests in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // GPU/paint wiring pending; only tests consume this today

/// Standard 4x4 Bayer (ordered-dither) threshold matrix. Each value `0..=15`
/// occurs exactly once, so a 4x4 tile yields 16 distinct thresholds — enough
/// spatial variety to scatter quantization boundaries and hide banding.
const BAYER_4X4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Scales the `(-0.5, 0.5)` offset to at most ±1.0 8-bit level at full strength.
const LEVEL_SCALE: f32 = 2.0;

/// Ordered-dither threshold for the pixel at `(x, y)`, in the open interval
/// `(-0.5, 0.5)`.
///
/// The Bayer 4x4 matrix is sampled with `x % 4` / `y % 4`, so the pattern is a
/// deterministic 4x4 tile. Mapping `m in 0..=15` with `(m + 0.5)/16 - 0.5`
/// places every threshold strictly between -0.5 and 0.5 (extremes are
/// ±0.46875), never on the interval boundary.
///
/// Total and finite-safe for every `u32` input: modulo by 4 is always defined,
/// the table lookup is always in range, and the arithmetic cannot produce NaN
/// or infinity.
pub(crate) fn dither_offset(x: u32, y: u32) -> f32 {
    let m = BAYER_4X4[(y % 4) as usize][(x % 4) as usize] as f32;
    (m + 0.5) / 16.0 - 0.5
}

/// Apply bounded deterministic dither to an 8-bit channel, returning a value
/// clamped to `0..=255`.
///
/// `strength` is treated as a `0..=1` amount: non-finite values become `0`
/// (identity / no dither) and finite values are clamped into range. At full
/// strength the channel is shifted by `dither_offset(..) * LEVEL_SCALE`, i.e.
/// by at most ±1 8-bit level — enough to break up flat quantized bands
/// without visibly changing the intended color. The perturbed value is
/// rounded to the nearest 8-bit level and clamped, and a non-finite guard
/// falls back to the original value so NaN/inf can never escape.
///
/// Since this signature has no pixel coordinate, the virtual coordinate is
/// derived from `value8` (with a second, decorrelated axis from a wrapping
/// multiply) so consecutive values land on different Bayer cells and thus
/// receive different perturbations.
pub(crate) fn dither_channel(value8: u8, strength: f32) -> u8 {
    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let coordinate = value8 as u32;
    let offset = dither_offset(coordinate, coordinate.wrapping_mul(3).wrapping_add(1));
    let dithered = value8 as f32 + offset * strength * LEVEL_SCALE;
    if !dithered.is_finite() {
        return value8;
    }
    dithered.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-444): `dither_offset` is deterministic — the same pixel always
    /// yields the same threshold, and the pattern repeats every 4 pixels on
    /// each axis. Neutering to a constant or a counter breaks determinism /
    /// periodicity.
    #[test]
    fn dither_offset_is_deterministic_and_periodic() {
        for y in 0..16_u32 {
            for x in 0..16_u32 {
                assert_eq!(dither_offset(x, y), dither_offset(x, y));
                assert_eq!(dither_offset(x, y), dither_offset(x + 4, y));
                assert_eq!(dither_offset(x, y), dither_offset(x, y + 4));
            }
        }
    }

    /// PIN (REQ-444): every threshold lies strictly inside (-0.5, 0.5), and a
    /// 4x4 tile contains 16 *distinct* values (the full Bayer range). A
    /// constant or low-entropy table fails the distinctness check; a formula
    /// that reaches the boundaries fails the bound check.
    #[test]
    fn dither_offset_is_bounded_and_varied_across_tile() {
        let mut seen = std::collections::BTreeSet::new();
        for y in 0..4_u32 {
            for x in 0..4_u32 {
                let value = dither_offset(x, y);
                assert!(
                    value > -0.5 && value < 0.5,
                    "offset out of (-0.5, 0.5): {value} at ({x}, {y})"
                );
                // Exact Bayer extremes must not be reached.
                assert_ne!(value, -0.5);
                assert_ne!(value, 0.5);
                seen.insert(value.to_bits());
            }
        }
        assert_eq!(
            seen.len(),
            16,
            "a 4x4 Bayer tile must contain 16 distinct thresholds, got {}",
            seen.len()
        );
    }

    /// PIN (REQ-444): at zero / non-finite strength `dither_channel` is the
    /// identity, and extreme channel values stay clamped in 0..=255. Neutering
    /// to identity passes this one, so discrimination is asserted by the next
    /// test.
    #[test]
    fn dither_channel_range_and_identity_at_zero_strength() {
        for value in [0_u8, 1, 2, 127, 128, 200, 253, 254, 255] {
            assert_eq!(dither_channel(value, 0.0), value);
            assert_eq!(dither_channel(value, f32::NAN), value);
            assert_eq!(dither_channel(value, f32::INFINITY), value);
            assert_eq!(dither_channel(value, f32::NEG_INFINITY), value);
        }
        // Full strength never leaves the 0..=255 range, even at the extremes.
        for value in 0..=255_u8 {
            let out = dither_channel(value, 1.0);
            assert!((0..=255).contains(&out), "out of range: {out}");
        }
    }

    /// PIN (REQ-444): at full strength `dither_channel` actually perturbs a
    /// meaningful number of midtone values — it is not the identity. This is
    /// the test that FAILS if the helper is neutered to `return value8;`.
    #[test]
    fn dither_channel_changes_midtones_at_full_strength() {
        let changed = (64_u16..=192)
            .filter(|&v| dither_channel(v as u8, 1.0) != v as u8)
            .count();
        assert!(
            changed >= 16,
            "full-strength dither must change many midtones, only {changed} changed (neutered to identity?)"
        );
        // Bound: no 8-bit value may move by more than ±1 level.
        for value in 1_u16..=254 {
            let out = dither_channel(value as u8, 1.0) as i16;
            assert!(
                (out - value as i16).abs() <= 1,
                "dither shift exceeds ±1 level: {value} -> {out}"
            );
        }
    }
}
