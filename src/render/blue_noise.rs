//! REQ-444 — pure deterministic ordered / blue-noise dither slice.
//!
//! This is the algorithm slice only: a fixed 8x8 ordered-dither (Bayer) matrix
//! plus total, side-effect-free helpers that turn a continuous sample and a
//! pixel coordinate into a dithered 8-bit level. No scene graph, Vello paint or
//! gradient call site lives here — the renderer adapter that consumes this is
//! `widgets/render/dither.rs`.
//!
//! Dithering is **opt-in by caller**: `strength == 0` (or any non-finite value)
//! is an exact identity, so an application that never opts in keeps its current
//! output. There is no Cargo feature gate.
//!
//! The matrix is the standard recursive Bayer construction, so every value
//! `0..=63` occurs exactly once. Sampling it at `(x % 8, y % 8)` gives 64
//! distinct, spatially stable thresholds per tile — enough to scatter 8-bit
//! quantization boundaries and break up the hard bands of a shallow dark
//! gradient. Determinism and spatial variation are what the pins below guard.

/// Side length of the square dither tile.
pub const TILE: u32 = 8;

/// Standard 8x8 Bayer ordered-dither matrix (`M8 = 4*M4 + [0,2;3,1]`).
///
/// Each level `0..=63` appears exactly once, so one tile yields 64 distinct
/// thresholds. Kept as a plain `const` so the whole slice stays allocation-free
/// and usable from a shader-like hot loop.
pub const BAYER_8X8: [[u8; TILE as usize]; TILE as usize] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// At full strength a threshold shifts the sample by at most ~1 8-bit level
/// (thresholds are strictly inside `(-0.5, 0.5)`, times this scale). That is
/// enough to hide banding without visibly moving the intended color.
const LEVEL_SCALE: f32 = 2.0;

/// Ordered-dither threshold for pixel `(x, y)`, strictly inside `(-0.5, 0.5)`.
///
/// The Bayer tile repeats every [`TILE`] pixels on each axis. Mapping a matrix
/// entry `m` with `(m + 0.5) / 64.0 - 0.5` places every threshold between
/// `-0.4921875` and `0.4921875`, never on the interval boundary. Total and
/// finite-safe for every `u32` coordinate (modulo by 8 is always defined and
/// the table lookup is always in range).
pub fn dither_threshold(x: u32, y: u32) -> f32 {
    let m = BAYER_8X8[(y % TILE) as usize][(x % TILE) as usize] as f32;
    (m + 0.5) / (TILE * TILE) as f32 - 0.5
}

/// Dither one continuous gradient sample and quantize it to an 8-bit level.
///
/// * `value` — continuous channel sample on the `0..=255` scale (the value a
///   gradient interpolates *before* quantization). Non-finite values collapse
///   to `0.0` so no NaN/infinity can escape.
/// * `x`, `y` — pixel coordinates selecting the dither threshold. Two pixels
///   with the same `value` therefore get different perturbations, which is the
///   spatial scattering that removes banding.
/// * `strength` — `0..=1` opt-in amount. `0.0` and non-finite values are an
///   exact identity (plain round-and-clamp); negative values clamp to `0`.
///
/// The result is always a finite `u8` in `0..=255`, and at full strength a
/// sample never moves by more than one 8-bit level.
pub fn dither_channel(value: f32, x: u32, y: u32, strength: f32) -> u8 {
    let value = if value.is_finite() { value } else { 0.0 };
    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shifted = value + dither_threshold(x, y) * strength * LEVEL_SCALE;
    if !shifted.is_finite() {
        return value.clamp(0.0, 255.0) as u8;
    }
    shifted.round().clamp(0.0, 255.0) as u8
}

/// Dithers an RGBA pixel on the `0..=255` scale while quantizing alpha
/// without spatial noise to avoid edge shimmer on translucent overlays.
pub fn dither_rgba(rgba: [f32; 4], x: u32, y: u32, strength: f32) -> [u8; 4] {
    let a = if rgba[3].is_finite() {
        rgba[3].round().clamp(0.0, 255.0) as u8
    } else {
        0
    };
    [
        dither_channel(rgba[0], x, y, strength),
        dither_channel(rgba[1], x, y, strength),
        dither_channel(rgba[2], x, y, strength),
        a,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// PIN (REQ-444): the matrix is a true permutation of `0..=63`. A constant
    /// or low-entropy table (the usual way to fake a dither) fails this.
    #[test]
    fn matrix_is_full_permutation() {
        let mut seen = BTreeSet::new();
        for row in BAYER_8X8 {
            for entry in row {
                assert!(seen.insert(entry), "duplicate matrix entry: {entry}");
            }
        }
        assert_eq!(seen.len(), (TILE * TILE) as usize);
        assert_eq!(seen.first(), Some(&0));
        assert_eq!(seen.last(), Some(&63));
    }

    /// PIN (REQ-444): thresholds are deterministic, tile-periodic, strictly
    /// bounded inside `(-0.5, 0.5)`, and number 64 distinct values.
    #[test]
    fn threshold_is_deterministic_bounded_and_periodic() {
        let mut distinct = BTreeSet::new();
        for y in 0..TILE {
            for x in 0..TILE {
                let t = dither_threshold(x, y);
                assert!(t > -0.5 && t < 0.5, "threshold out of bounds: {t}");
                assert_eq!(t, dither_threshold(x, y));
                assert_eq!(t, dither_threshold(x + TILE, y));
                assert_eq!(t, dither_threshold(x, y + TILE));
                distinct.insert(t.to_bits());
            }
        }
        assert_eq!(
            distinct.len(),
            64,
            "tile must expose 64 distinct thresholds"
        );
    }

    /// PIN (REQ-444): opt-in is real — zero / non-finite strength is an exact
    /// identity, and output is always a bounded 8-bit value.
    #[test]
    fn dither_channel_is_opt_in_and_bounded() {
        for value in [0.0_f32, 0.4, 1.0, 63.7, 128.0, 200.5, 254.9, 255.0, 300.0] {
            for (x, y) in [(0, 0), (3, 7), (11, 5)] {
                let plain = value.round().clamp(0.0, 255.0) as u8;
                assert_eq!(dither_channel(value, x, y, 0.0), plain);
                assert_eq!(dither_channel(value, x, y, f32::NAN), plain);
                assert_eq!(dither_channel(value, x, y, f32::INFINITY), plain);
                assert_eq!(dither_channel(value, x, y, -2.0), plain);
                let out = dither_channel(value, x, y, 1.0);
                assert!((0..=255).contains(&out));
            }
        }
        assert_eq!(dither_channel(f32::NAN, 0, 0, 1.0), 0);
        assert_eq!(dither_channel(f32::INFINITY, 0, 0, 1.0), 0);
    }

    /// PIN (REQ-444): the *same* sample at different pixels must land on
    /// different levels at full strength. This fails a value-only dither (one
    /// that ignores `x`/`y`) and proves the spatial component is consulted.
    #[test]
    fn dither_channel_uses_pixel_coordinates() {
        let samples = [63.5_f32, 64.0, 127.5, 200.25];
        for value in samples {
            let levels: BTreeSet<u8> = (0..TILE)
                .map(|x| dither_channel(value, x, 0, 1.0))
                .collect();
            assert!(
                levels.len() >= 2,
                "sample {value} must vary across the tile, got {levels:?}"
            );
        }
        // Strength scales the perturbation monotonically: a stronger dither
        // never moves a sample further than ±1 level at full strength.
        for value in [70.0_f32, 128.4, 219.9] {
            let plain = value.round() as i32;
            for x in 0..TILE {
                for strength in [0.25, 0.5, 1.0] {
                    let out = dither_channel(value, x, 2, strength) as i32;
                    assert!(
                        (out - plain).abs() <= 1,
                        "dither shifted more than one level: {value} -> {out}"
                    );
                }
            }
        }
    }

    #[test]
    fn dither_rgba_leaves_alpha_undithered() {
        let out = dither_rgba([127.5, 127.5, 127.5, 128.4], 1, 2, 1.0);
        assert_eq!(out[3], 128);
        assert_eq!(dither_rgba([0.0, 0.0, 0.0, f32::NAN], 0, 0, 1.0)[3], 0);
    }
}
