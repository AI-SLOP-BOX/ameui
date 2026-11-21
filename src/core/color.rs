//! Pure color/tone-map helpers for REQ-361 (wide-range surface + SDR mapping).
//!
//! This module is intentionally dependency-free (apart from the `wgpu` types
//! re-exported by `vello`, which the rest of the crate uses as well). It holds
//! only the algorithm slice: format selection and a scalar tone-map curve.
//!
//! GPU surface negotiation, texture creation, and compositing of wide-range
//! content are not wired up yet; the types and functions here are the pure
//! decisions those future call sites will use.

// The algorithm slice is pinned by unit tests but not yet called from the GPU
// render path (HDR surface negotiation / compositing wiring is pending).
#![allow(dead_code)]

use vello::wgpu;

/// The color/tone range a surface can represent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SurfaceColorCapability {
    /// Standard dynamic range: 8-bit normalized channels, values clamped to
    /// `[0, 1]` by the texture format itself.
    Sdr,
    /// Wide (HDR) range: 16-bit float channels so linear values above `1.0`
    /// survive until they are tone-mapped for an SDR presentation path.
    HdrWide,
}

/// Select the surface texture format for a reported capability.
///
/// `Sdr` keeps the crate's existing `Rgba8Unorm` surface format. `HdrWide`
/// selects `Rgba16Float`, which can hold linear light values beyond `1.0`.
pub(crate) fn negotiate_surface_format(cap: SurfaceColorCapability) -> wgpu::TextureFormat {
    match cap {
        SurfaceColorCapability::Sdr => wgpu::TextureFormat::Rgba8Unorm,
        SurfaceColorCapability::HdrWide => wgpu::TextureFormat::Rgba16Float,
    }
}

/// Map one linear-light channel value into the displayable `[0, 1]` range.
///
/// Uses the classic Reinhard curve `v / (1 + v)`: it is monotonic for `v >= 0`,
/// maps `1.0` to `0.5`, and asymptotically approaches `1.0` so arbitrarily
/// bright HDR values (including `f32::INFINITY`) stay within SDR range.
/// Negative values (including `-inf`) and NaN are clamped to `0.0`.
///
/// This is a scalar placeholder curve per channel; future GPU wiring may use a
/// luminance-based, per-channel variant with a configurable white point.
pub(crate) fn tone_map_linear_to_sdr(v: f32) -> f32 {
    if !v.is_finite() {
        // NaN and -inf clamp to black; +inf saturates to the SDR ceiling.
        return if v.is_infinite() && v.is_sign_positive() {
            1.0
        } else {
            0.0
        };
    }
    if v <= 0.0 {
        return 0.0;
    }
    v / (1.0 + v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_capability_selects_wide_format_and_sdr_falls_back() {
        assert_eq!(
            negotiate_surface_format(SurfaceColorCapability::HdrWide),
            wgpu::TextureFormat::Rgba16Float,
            "HDR capability must select a wide (float) surface format"
        );
        assert_eq!(
            negotiate_surface_format(SurfaceColorCapability::Sdr),
            wgpu::TextureFormat::Rgba8Unorm,
            "SDR capability must keep the 8-bit fallback format"
        );
        assert_ne!(
            negotiate_surface_format(SurfaceColorCapability::HdrWide),
            negotiate_surface_format(SurfaceColorCapability::Sdr),
            "the two capabilities must not negotiate the same format"
        );
    }

    #[test]
    fn tone_map_compresses_above_one_and_clamps() {
        for hot in [1.5_f32, 4.0, 100.0, f32::INFINITY] {
            let mapped = tone_map_linear_to_sdr(hot);
            assert!(mapped.is_finite(), "{hot} must map to a finite value");
            assert!(mapped <= 1.0, "{hot} must map into the SDR ceiling");
            assert!(mapped < hot, "{hot} must be compressed");
        }

        assert_eq!(tone_map_linear_to_sdr(0.0), 0.0);
        assert_eq!(
            tone_map_linear_to_sdr(-1.0),
            0.0,
            "negatives clamp to black"
        );
        assert_eq!(
            tone_map_linear_to_sdr(f32::NEG_INFINITY),
            0.0,
            "negative infinity clamps to black"
        );
        assert_eq!(tone_map_linear_to_sdr(f32::NAN), 0.0, "NaN is safe");

        // The curve is monotonic over the SDR range.
        let mut prev = 0.0;
        for sample in [0.0_f32, 0.25, 0.5, 0.75, 1.0, 2.0, 4.0] {
            let mapped = tone_map_linear_to_sdr(sample);
            assert!(mapped >= prev, "tone map must be monotonic");
            prev = mapped;
        }
    }
}
