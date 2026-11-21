//! Pure OKLCH perceptual-color helpers for REQ-447 (perceptual color harmony).
//!
//! This module is intentionally dependency-free and holds only the math slice:
//! sRGB <-> OKLab/OKLCH conversion using the standard OKLab matrices
//! (Björn Ottosson) and a small perceptual "harmonize" adjustment used to
//! derive accented variants (e.g. a lighter hover tint).
//!
//! H is expressed in degrees in `[0, 360)`. L is in `[0, 1]`, C is
//! non-negative. sRGB outputs are always finite and clamped to `[0, 1]`.
//!
//! Theme call sites are not wired up yet; these are the pure decisions the
//! future theme/accent wiring will use.

// The algorithm slice is pinned by unit tests but not yet called from the
// theme system (accent/hover wiring is pending).
#![allow(dead_code)]

// The four standard OKLab matrices, kept as named consts so the tests pin
// real values (not merely round-trip identity).
// linear-sRGB -> LMS
const M1: [[f32; 3]; 3] = [
    [0.4122214708, 0.5363325363, 0.0514459929],
    [0.2119034982, 0.6806995451, 0.1073969566],
    [0.0883024619, 0.2817188376, 0.6299787005],
];
// cbrt(LMS) -> Lab
const M2: [[f32; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];
// Lab -> cbrt(LMS)
const M3: [[f32; 3]; 3] = [
    [1.0, 0.3963377774, 0.2158037573],
    [1.0, -0.1055613458, -0.0638541728],
    [1.0, -0.0894841775, -1.2914855480],
];
// LMS -> linear-sRGB
const M4: [[f32; 3]; 3] = [
    [4.0767416621, -3.3077115913, 0.2309699292],
    [-1.2684380046, 2.6097574011, -0.3413193965],
    [-0.0041960863, -0.7034186147, 1.7076147010],
];

/// Multiply a 3x3 row-major matrix by a column vector.
fn mul(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Finite-safe clamp into `[0, 1]`: NaN -> 0, -inf -> 0, +inf -> 1.
fn clamp01(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}

/// Finite-safe non-negative scalar (NaN/inf -> 0).
fn finite_nonneg(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Finite-safe angle in degrees (NaN/inf -> 0).
fn finite_angle(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Convert an sRGB color (each channel in `[0, 1]`) to OKLCH `[L, C, H]`.
///
/// Inputs are clamped/finite-safe. `L` is in `[0, 1]`, `C >= 0`, and `H` is in
/// `[0, 360)` degrees (achromatic colors get `H = 0`).
pub(crate) fn srgb_to_oklch(rgb: [f32; 3]) -> [f32; 3] {
    let lin = [
        srgb_to_linear(clamp01(rgb[0])),
        srgb_to_linear(clamp01(rgb[1])),
        srgb_to_linear(clamp01(rgb[2])),
    ];
    let lms = mul(&M1, lin);
    let lms_ = [lms[0].cbrt(), lms[1].cbrt(), lms[2].cbrt()];
    let lab = mul(&M2, lms_);

    let l = clamp01(lab[0]);
    let a = lab[1];
    let b = lab[2];
    let c = finite_nonneg((a * a + b * b).sqrt());
    let mut h = finite_angle(b.atan2(a).to_degrees());
    if h < 0.0 {
        h += 360.0;
    }
    [l, c, h]
}

/// Convert an OKLCH color `[L, C, H]` (H in degrees) back to sRGB.
///
/// `L` is clamped to `[0, 1]`, `C` to non-negative, and `H` is finite-safe.
/// Each output channel is finite and clamped to `[0, 1]` (in-gamut).
pub(crate) fn oklch_to_srgb(oklch: [f32; 3]) -> [f32; 3] {
    let l = clamp01(oklch[0]);
    let c = finite_nonneg(oklch[1]);
    let h = finite_angle(oklch[2]).to_radians();
    let a = c * h.cos();
    let b = c * h.sin();

    let lms_ = mul(&M3, [l, a, b]);
    let lms = [lms_[0].powi(3), lms_[1].powi(3), lms_[2].powi(3)];
    let lin = mul(&M4, lms);
    [
        clamp01(linear_to_srgb(lin[0])),
        clamp01(linear_to_srgb(lin[1])),
        clamp01(linear_to_srgb(lin[2])),
    ]
}

/// Derive a perceptually harmonized accent variant from an sRGB color.
///
/// Works in OKLCH and lightens `L` (with a small chroma lift) to produce a
/// hover/emphasis-like variant, then converts back to in-gamut sRGB. Output is
/// always finite and clamped to `[0, 1]`.
pub(crate) fn harmonize_accent(rgb: [f32; 3]) -> [f32; 3] {
    let [l, c, h] = srgb_to_oklch(rgb);
    let lifted_l = clamp01(l + 0.15);
    let lifted_c = finite_nonneg(c * 1.05);
    oklch_to_srgb([lifted_l, lifted_c, h])
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f32 = 1e-3;

    #[test]
    fn roundtrip_preserves_known_color() {
        let original = [0.25_f32, 0.5, 0.75];
        let back = oklch_to_srgb(srgb_to_oklch(original));
        for i in 0..3 {
            assert!(
                (back[i] - original[i]).abs() < TOL,
                "channel {i}: {original:?} -> {back:?}"
            );
        }
    }

    /// Pins absolute OKLCH values, not just the round trip. This is what
    /// fails if any of the matrices are replaced with the identity.
    #[test]
    fn oklch_pins_known_red() {
        let [l, c, h] = srgb_to_oklch([1.0, 0.0, 0.0]);
        assert!((l - 0.62796).abs() < 0.01, "L was {l}");
        assert!((c - 0.25768).abs() < 0.01, "C was {c}");
        assert!((h - 29.23).abs() < 1.0, "H was {h}");
    }

    #[test]
    fn harmonize_changes_color_and_stays_in_gamut() {
        let base = [0.2_f32, 0.4, 0.6];
        let variant = harmonize_accent(base);

        let delta: f32 = (0..3).map(|i| (variant[i] - base[i]).abs()).sum();
        assert!(
            delta > 0.01,
            "harmonize must change the color: {base:?} -> {variant:?}"
        );

        for v in variant {
            assert!(v.is_finite(), "harmonized channel must be finite: {v}");
            assert!((0.0..=1.0).contains(&v), "harmonized channel in gamut: {v}");
        }
    }

    #[test]
    fn nonfinite_inputs_are_safe() {
        let variant = harmonize_accent([f32::NAN, f32::INFINITY, f32::NEG_INFINITY]);
        for v in variant {
            assert!(
                v.is_finite() && (0.0..=1.0).contains(&v),
                "bad channel: {v}"
            );
        }
        let converted = oklch_to_srgb([f32::NAN, f32::INFINITY, f32::NAN]);
        for v in converted {
            assert!(
                v.is_finite() && (0.0..=1.0).contains(&v),
                "bad channel: {v}"
            );
        }
    }
}
