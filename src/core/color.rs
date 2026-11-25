//! Pure color/tone-map helpers for REQ-361 (wide-range surface + SDR mapping).
//!
//! This module is intentionally dependency-free (apart from the `wgpu` types
//! re-exported by `vello`, which the rest of the crate uses as well). It holds
//! only the algorithm slice: format selection and a scalar tone-map curve.
//!
//! GPU surface negotiation, texture creation, and compositing of wide-range
//! content live in `engine`/`app::canvas`; the types and functions here are the
//! pure decisions those call sites use. REQ-541 connects the `HdrWide` format
//! to Canvas texture registration: `Rgba16Float` is accepted and tone-mapped
//! into Vello's `Rgba8Unorm` atlas on the GPU (no CPU readback).

// The negotiation/tone-map helpers are still only consumed by unit tests;
// keep these declarations warning-free while their GPU call sites are wired up
// incrementally.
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

/// Whether `format` can be registered as a Canvas texture (REQ-541).
///
/// `Rgba8Unorm` is the SDR path Vello samples directly; `Rgba16Float` is the
/// wide-range HDR path Ame tone-maps into Vello's `Rgba8Unorm` atlas on the
/// GPU. This is a pure decision helper so the policy can be pinned without a
/// wgpu device.
pub fn canvas_format_is_supported(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba16Float
    )
}

/// Whether `format` needs the GPU tone-map copy before Vello can sample it.
/// Only `Rgba16Float` (HDR wide) does; `Rgba8Unorm` goes straight to the atlas.
pub fn canvas_format_needs_tone_map(format: wgpu::TextureFormat) -> bool {
    format == wgpu::TextureFormat::Rgba16Float
}

/// The honest resolution of a canvas texture registration (REQ-541).
///
/// Vello 0.11 copies every image into an `Rgba8Unorm` atlas at frame start and
/// exposes no external-texture reference API. A host that asks for zero-copy
/// must be told so instead of silently receiving a tone-mapped copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasTexturePlan {
    /// SDR source, registered directly into Vello's atlas (one copy).
    AtlasDirect,
    /// HDR source, tone-mapped GPU-to-GPU into an SDR staging texture first.
    /// No CPU readback, but still an atlas copy.
    ToneMapToAtlas,
    /// Wide-range source composited straight onto the frame target by the
    /// direct wgpu overlay pass — no Vello atlas copy, no CPU readback.
    DirectHdrOverlay,
    /// Requested zero-copy is impossible with the shipped Vello version.
    Unsupported(&'static str),
}

/// Zero-copy reason used by the public rejection path and by docs/tests.
pub const ZERO_COPY_UNSUPPORTED_REASON: &str =
    "Vello 0.11 has an Rgba8Unorm-only image atlas and no external texture \
     reference API; HDR canvas textures need a GPU tone-map into SDR staging";

/// Decide how a texture reaches the frame when the host opts into the direct
/// HDR overlay path. An `Rgba16Float` source is then composited by wgpu
/// straight onto the target; atlas zero-copy stays separately rejected.
pub fn canvas_texture_plan_with_direct(
    format: wgpu::TextureFormat,
    direct_hdr: bool,
) -> CanvasTexturePlan {
    if direct_hdr && canvas_format_needs_tone_map(format) {
        CanvasTexturePlan::DirectHdrOverlay
    } else {
        canvas_texture_plan(format, false)
    }
}

/// Decide how a texture of `format` reaches Vello. `zero_copy` is an explicit
/// host request; when true this always reports [`CanvasTexturePlan::Unsupported`]
/// rather than quietly falling back to a copy.
pub fn canvas_texture_plan(
    format: wgpu::TextureFormat,
    zero_copy: bool,
) -> CanvasTexturePlan {
    if zero_copy {
        return CanvasTexturePlan::Unsupported(ZERO_COPY_UNSUPPORTED_REASON);
    }
    if !canvas_format_is_supported(format) {
        return CanvasTexturePlan::Unsupported(
            "canvas texture format must be Rgba8Unorm (SDR) or Rgba16Float (HDR)",
        );
    }
    if canvas_format_needs_tone_map(format) {
        CanvasTexturePlan::ToneMapToAtlas
    } else {
        CanvasTexturePlan::AtlasDirect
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
    fn canvas_format_policy_accepts_sdr_and_hdr_only() {
        assert!(canvas_format_is_supported(
            wgpu::TextureFormat::Rgba8Unorm
        ));
        assert!(canvas_format_is_supported(
            wgpu::TextureFormat::Rgba16Float
        ));
        for unsupported in [
            wgpu::TextureFormat::Rgba8Uint,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba32Float,
        ] {
            assert!(
                !canvas_format_is_supported(unsupported),
                "{unsupported:?} must be rejected"
            );
        }
        assert!(!canvas_format_needs_tone_map(
            wgpu::TextureFormat::Rgba8Unorm
        ));
        assert!(canvas_format_needs_tone_map(
            wgpu::TextureFormat::Rgba16Float
        ));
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

#[cfg(test)]
mod canvas_texture_plan_tests {
    use super::*;

    #[test]
    fn sdr_and_hdr_choose_their_real_paths() {
        assert_eq!(
            canvas_texture_plan(wgpu::TextureFormat::Rgba8Unorm, false),
            CanvasTexturePlan::AtlasDirect
        );
        assert_eq!(
            canvas_texture_plan(wgpu::TextureFormat::Rgba16Float, false),
            CanvasTexturePlan::ToneMapToAtlas
        );
    }

    #[test]
    fn zero_copy_is_always_rejected_with_a_reason() {
        for format in [
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Rgba16Float,
        ] {
            assert_eq!(
                canvas_texture_plan(format, true),
                CanvasTexturePlan::Unsupported(ZERO_COPY_UNSUPPORTED_REASON)
            );
        }
        assert!(ZERO_COPY_UNSUPPORTED_REASON.contains("Vello 0.11"));
    }

    #[test]
    fn unsupported_formats_are_rejected_not_silently_accepted() {
        assert!(matches!(
            canvas_texture_plan(wgpu::TextureFormat::Rgba8UnormSrgb, false),
            CanvasTexturePlan::Unsupported(_)
        ));
    }
}

#[cfg(test)]
mod direct_plan_tests {
    use super::*;

    #[test]
    fn direct_hdr_plan_is_reported_for_wide_range_only() {
        assert_eq!(
            canvas_texture_plan_with_direct(wgpu::TextureFormat::Rgba16Float, true),
            CanvasTexturePlan::DirectHdrOverlay
        );
        assert_eq!(
            canvas_texture_plan_with_direct(wgpu::TextureFormat::Rgba8Unorm, true),
            CanvasTexturePlan::AtlasDirect
        );
        assert_eq!(
            canvas_texture_plan_with_direct(wgpu::TextureFormat::Rgba16Float, false),
            CanvasTexturePlan::ToneMapToAtlas
        );
    }
}
