//! REQ-553 — connect HDR/color management to theme palettes and the composite
//! path.
//!
//! This is the *pure integration* slice. It does not touch a GPU surface, a
//! widget, Vello paint calls or the `.ame` DSL. It only binds two existing
//! slices together:
//!
//! - [`crate::theme::Theme`] supplies semantic, gamma-encoded sRGB colors
//!   (`vello::peniko::Color`, straight alpha).
//! - [`crate::hdr`] supplies linear-light [`HdrColor`](crate::hdr::HdrColor),
//!   [`HdrSupport`](crate::hdr::HdrSupport), and the monotonic
//!   [`ToneMapper`](crate::hdr::ToneMapper) / [`composite`](crate::hdr::composite)
//!   helpers.
//!
//! [`CompositeProfile`] carries the two decisions a compositor needs — what
//! the display can do ([`HdrSupport`]) and which semantic palette to start from
//! ([`ThemeMode`]). [`resolve_palette`] feeds that profile through the HDR
//! slice and returns a `Theme` whose colors are ready for that display:
//!
//! * On an **HDR** surface the palette's linear light is scaled by the display
//!   [`peak_luminance`](HdrSupport::peak_luminance) headroom, so colors land in
//!   the wide range (components `> 1.0`). Alpha is never boosted.
//! * On an **SDR-only** host there is no headroom; the linear light goes
//!   through [`HdrSupport::resolve`] / the tone mapper, yielding a *valid* SDR
//!   color (every component in `0.0..=1.0`) whose contrast ordering is kept.
//!
//! [`composite_frame`] is the single-frame entry point: it delegates the
//! base + bloom + specular accumulation and the wide/SDR resolution straight
//! to [`crate::hdr::composite`], so the two slices cannot disagree.

use vello::peniko::Color;

use crate::hdr::{HdrColor, HdrSupport, ToneMapper, composite};
use crate::theme::Theme;

/// The tone curve used by this slice. Kept in one place so palette resolution
/// and frame compositing always agree on the SDR fallback.
const DEFAULT_MAPPER: ToneMapper = ToneMapper::new();

/// Which built-in semantic palette a [`CompositeProfile`] starts from.
///
/// This is deliberately local to the integration slice: the DSL has its own
/// crate-private `lang::ThemeMode`, and a public profile field cannot expose a
/// private type. `Light` / `Dark` mirror the two shipped themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// The unmodified semantic palette for this mode.
    pub fn theme(self) -> Theme {
        match self {
            Self::Light => Theme::light(),
            Self::Dark => Theme::dark(),
        }
    }
}

/// Declarative input to palette resolution: the output display capability and
/// the semantic palette to adapt to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositeProfile {
    /// What the current environment can display.
    pub hdr_support: HdrSupport,
    /// Which built-in semantic palette to adapt.
    pub theme_mode: ThemeMode,
}

impl CompositeProfile {
    pub const fn new(hdr_support: HdrSupport, theme_mode: ThemeMode) -> Self {
        Self {
            hdr_support,
            theme_mode,
        }
    }

    /// Convenience profile for an SDR-only host and a light palette.
    pub const fn sdr_light() -> Self {
        Self::new(HdrSupport::sdr(), ThemeMode::Light)
    }

    /// Convenience profile for a wide-range host with the given peak headroom.
    pub const fn hdr_dark(peak_luminance: f32) -> Self {
        Self::new(HdrSupport::hdr(peak_luminance), ThemeMode::Dark)
    }
}

/// sRGB electro-optical transfer function: encoded `0.0..=1.0` → linear light.
///
/// Non-finite / negative inputs fail closed to black; the result is clamped to
/// a finite value so a hot source can never poison the HDR helpers downstream.
fn srgb_to_linear(v: f32) -> f32 {
    let v = if v.is_nan() { 0.0 } else { v.max(0.0) };
    let linear = if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    };
    if linear.is_finite() {
        linear.min(f32::MAX)
    } else {
        f32::MAX
    }
}

/// Inverse sRGB transfer function: linear light → encoded component.
///
/// Values above SDR white stay above `1.0` (wide-range output), so an HDR
/// palette is representable in `Color`'s `f32` components. Non-finite inputs
/// fail closed to black.
fn linear_to_srgb(v: f32) -> f32 {
    let v = if v.is_nan() { 0.0 } else { v.max(0.0) };
    let encoded = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    if encoded.is_finite() {
        encoded.min(f32::MAX)
    } else {
        f32::MAX
    }
}

/// Decode a gamma-encoded `Color` into linear-light `HdrColor`.
///
/// Alpha is copied unchanged (never wide-range), matching the HDR slice's
/// convention that alpha is coverage only.
pub fn color_to_linear(color: Color) -> HdrColor {
    let [r, g, b, a] = color.components;
    HdrColor::new(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a)
}

/// Encode a resolved linear-light color back into a gamma-encoded `Color`.
pub fn linear_to_color(color: HdrColor) -> Color {
    let c = color.sanitized();
    Color::new([
        linear_to_srgb(c.r),
        linear_to_srgb(c.g),
        linear_to_srgb(c.b),
        c.a.clamp(0.0, 1.0),
    ])
}

/// Adapt one semantic color for the given display support.
///
/// HDR headroom scales linear light into the wide range; SDR keeps headroom at
/// `1.0` and lets [`HdrSupport::resolve`] tone-map into a valid SDR color.
pub fn resolve_color(color: Color, support: HdrSupport, mapper: &ToneMapper) -> Color {
    let linear = color_to_linear(color);
    // `peak_luminance()` is 1.0 on SDR (and for an invalid HDR peak), so the
    // single path below boosts only where a wide surface actually exists.
    let boosted = linear.scale(support.peak_luminance());
    linear_to_color(support.resolve(boosted, mapper))
}

/// Adapt every semantic color of an arbitrary `Theme` for a display.
///
/// Non-color tokens (density, radii, font sizes) pass through untouched, so
/// the returned palette is layout-identical to the input theme.
pub fn resolve_theme(theme: Theme, support: HdrSupport, mapper: &ToneMapper) -> Theme {
    let map = |c: Color| resolve_color(c, support, mapper);
    Theme {
        background: map(theme.background),
        surface: map(theme.surface),
        surface_border: map(theme.surface_border),
        text: map(theme.text),
        secondary_text: map(theme.secondary_text),
        placeholder_text: map(theme.placeholder_text),
        accent: map(theme.accent),
        accent_hover: map(theme.accent_hover),
        accent_pressed: map(theme.accent_pressed),
        accent_text: map(theme.accent_text),
        secondary_button: map(theme.secondary_button),
        secondary_button_hover: map(theme.secondary_button_hover),
        secondary_button_pressed: map(theme.secondary_button_pressed),
        secondary_button_text: map(theme.secondary_button_text),
        destructive_button: map(theme.destructive_button),
        destructive_button_hover: map(theme.destructive_button_hover),
        destructive_button_pressed: map(theme.destructive_button_pressed),
        destructive_text: map(theme.destructive_text),
        disabled_button: map(theme.disabled_button),
        disabled_text: map(theme.disabled_text),
        input_background: map(theme.input_background),
        input_border: map(theme.input_border),
        selection: map(theme.selection),
        focus_ring: map(theme.focus_ring),
        ime_underline: map(theme.ime_underline),
        ..theme
    }
}

/// Resolve a [`CompositeProfile`] into a display-ready `Theme`.
///
/// The profile selects the base palette via [`ThemeMode`] and adapts it via
/// [`HdrSupport`]; see the module docs for the wide-range vs SDR behavior.
pub fn resolve_palette(profile: CompositeProfile) -> Theme {
    resolve_theme(
        profile.theme_mode.theme(),
        profile.hdr_support,
        &DEFAULT_MAPPER,
    )
}

/// Compose one frame's linear light and resolve it for the display.
///
/// `base` is the accumulated surface light, `bloom` the glow contribution and
/// `spec` the specular highlight color (hosts build one with
/// [`Specular::highlight_color`](crate::hdr::Specular::highlight_color)). All
/// accumulation and the wide/SDR decision are delegated to
/// [`crate::hdr::composite`] so the composite path and palette resolution share
/// one source of truth.
pub fn composite_frame(
    base: HdrColor,
    bloom: HdrColor,
    spec: HdrColor,
    support: HdrSupport,
) -> HdrColor {
    composite(support, &DEFAULT_MAPPER, base, bloom, spec)
}

/// All 24 semantic colors of a theme, in declaration order. Handy for hosts
/// that need to inspect or upload the whole resolved palette at once.
pub fn theme_colors(theme: &Theme) -> [Color; 24] {
    [
        theme.background,
        theme.surface,
        theme.surface_border,
        theme.text,
        theme.secondary_text,
        theme.placeholder_text,
        theme.accent,
        theme.accent_hover,
        theme.accent_pressed,
        theme.accent_text,
        theme.secondary_button,
        theme.secondary_button_hover,
        theme.secondary_button_pressed,
        theme.secondary_button_text,
        theme.destructive_button,
        theme.destructive_button_hover,
        theme.destructive_button_pressed,
        theme.destructive_text,
        theme.disabled_button,
        theme.disabled_text,
        theme.input_background,
        theme.input_border,
        theme.selection,
        theme.focus_ring,
    ]
}

/// WCAG-style contrast ratio over the linear luminance of two colors.
#[allow(dead_code)] // reusable contrast helper for host palette checks
fn contrast_ratio(a: HdrColor, b: HdrColor) -> f32 {
    let la = a.luminance();
    let lb = b.luminance();
    let (hi, lo) = (la.max(lb), la.min(lb));
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    #[test]
    fn theme_mode_selects_the_built_in_palette() {
        assert_eq!(ThemeMode::Light.theme(), Theme::light());
        assert_eq!(ThemeMode::Dark.theme(), Theme::dark());
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
        assert_eq!(CompositeProfile::sdr_light().theme_mode, ThemeMode::Light);
        assert_eq!(
            CompositeProfile::hdr_dark(4.0).hdr_support,
            HdrSupport::hdr(4.0)
        );
    }

    #[test]
    fn hdr_profile_boosts_theme_colors_into_wide_range() {
        let base = Theme::dark();
        // The shipped palette is ordinary SDR sRGB to begin with.
        assert!(
            theme_colors(&base)
                .iter()
                .all(|c| c.components[..3].iter().all(|v| (0.0..=1.0).contains(v))),
            "source palette must be SDR-range"
        );

        let resolved = resolve_palette(CompositeProfile::hdr_dark(8.0));
        // The HDR path keeps headroom-scaled linear light in the Color's f32
        // components: at least one channel must exceed SDR white.
        assert!(
            resolved.accent_text.components[2] > 1.0,
            "HDR accent_text must be wide-range, got {:?}",
            resolved.accent_text
        );
        assert!(
            theme_colors(&resolved)
                .iter()
                .any(|c| c.components[..3].iter().any(|v| *v > 1.0)),
            "HDR palette must expose wide-range colors"
        );

        // More reported headroom must produce a wider palette (monotonic).
        let hotter = resolve_palette(CompositeProfile::hdr_dark(16.0));
        assert!(
            hotter.accent.components[2] > resolved.accent.components[2] + EPS
                && hotter.accent_text.components[2] > resolved.accent_text.components[2] + EPS,
            "higher HDR peak must widen colors further"
        );

        // Alpha is coverage, not light: it is never boosted.
        assert!(
            (resolved.selection.components[3] - base.selection.components[3]).abs() < EPS,
            "HDR boost must not scale alpha"
        );
        // Layout tokens survive the palette resolution unchanged.
        assert_eq!(resolved.density, base.density);
        assert_eq!(resolved.panel_radius, base.panel_radius);
        assert_eq!(resolved.body_font_size, base.body_font_size);
    }

    #[test]
    fn sdr_only_host_gets_a_valid_tone_mapped_fallback_with_contrast_preserved() {
        let base = Theme::dark();
        let resolved = resolve_palette(CompositeProfile::new(HdrSupport::sdr(), ThemeMode::Dark));

        // 1. Every emitted color is a valid SDR color.
        for (i, c) in theme_colors(&resolved).iter().enumerate() {
            assert!(
                c.components
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
                "color {i} must be valid SDR, got {c:?}"
            );
        }

        // 2. Tone mapping really happened: a bright linear color is compressed
        //    below its original luminance, not passed through or clipped.
        let accent_before = color_to_linear(base.accent);
        let accent_after = color_to_linear(resolved.accent);
        assert!(
            accent_after.luminance() < accent_before.luminance() - EPS,
            "SDR fallback must tone-map bright colors"
        );
        assert!(accent_after.luminance() > EPS, "fallback must not go black");

        // 3. Contrast between text and background is preserved: ordering holds,
        //    readability threshold is met, and the monotonic curve does not
        //    invent contrast that was not in the source palette.
        let original_contrast =
            contrast_ratio(color_to_linear(base.text), color_to_linear(base.background));
        let fallback_contrast = contrast_ratio(
            color_to_linear(resolved.text),
            color_to_linear(resolved.background),
        );
        assert!(
            color_to_linear(resolved.text).luminance()
                > color_to_linear(resolved.background).luminance(),
            "text must stay lighter than the background"
        );
        assert!(
            fallback_contrast >= 4.5,
            "fallback must keep readable contrast, got {fallback_contrast}"
        );
        assert!(
            fallback_contrast <= original_contrast + EPS,
            "tone mapping must not increase contrast"
        );

        // 4. A wide/hot color injected into a palette is tone-mapped into SDR
        //    (strictly inside the range, so clipping-to-white cannot pass),
        //    stays finite, and still contrasts with the dark background.
        let mut hot_theme = Theme::dark();
        hot_theme.accent = Color::new([6.0, 0.4, 0.1, 1.0]);
        let mapped = resolve_theme(hot_theme, HdrSupport::sdr(), &ToneMapper::new());
        let mapped_components = mapped.accent.components;
        assert!(
            mapped_components[0] < 1.0 && mapped_components[0] > 0.5,
            "hot accent must be tone-mapped, not clipped: {mapped_components:?}"
        );
        assert!(
            contrast_ratio(
                color_to_linear(mapped.accent),
                color_to_linear(mapped.background),
            ) >= 4.5,
            "hot accent must remain distinguishable after fallback"
        );

        // 5. Poisoned colors fail closed to valid SDR, never NaN/∞.
        let mut poisoned = Theme::dark();
        poisoned.accent = Color::new([f32::NAN, f32::INFINITY, -2.0, f32::NAN]);
        let safe = resolve_theme(poisoned, HdrSupport::sdr(), &ToneMapper::new());
        assert!(
            theme_colors(&safe).iter().all(|c| c
                .components
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))),
            "poisoned palette must still resolve to valid SDR"
        );
    }

    #[test]
    fn composite_frame_delegates_to_hdr_and_falls_back() {
        let base = HdrColor::rgb(0.9, 0.4, 0.2);
        let bloom = HdrColor::hot(2.0);
        let spec = HdrColor::rgb(0.5, 0.5, 1.0);

        let hdr = composite_frame(base, bloom, spec, HdrSupport::hdr(8.0));
        assert_eq!(
            hdr,
            composite(HdrSupport::hdr(8.0), &DEFAULT_MAPPER, base, bloom, spec),
            "composite_frame must delegate to hdr::composite"
        );
        assert!(hdr.r > 1.0, "HDR composite must stay wide-range");

        let sdr = composite_frame(base, bloom, spec, HdrSupport::sdr());
        assert_eq!(
            sdr,
            composite(HdrSupport::sdr(), &DEFAULT_MAPPER, base, bloom, spec)
        );
        assert!(
            sdr.is_valid_sdr(),
            "SDR composite must be a valid SDR color"
        );
        assert!(sdr.r < hdr.r, "fallback must compress the wide highlight");
    }

    #[test]
    fn wide_palette_input_tone_maps_to_valid_sdr_on_an_sdr_host() {
        // A palette resolved for a wide surface carries headroom-boosted
        // linear light; feeding that light back through the SDR composite path
        // must still yield a valid, finite SDR color.
        let palette = resolve_palette(CompositeProfile::hdr_dark(8.0));
        let wide_light = color_to_linear(palette.accent_text);
        assert!(wide_light.r > 1.0 || wide_light.g > 1.0 || wide_light.b > 1.0);

        let fallback = composite_frame(
            wide_light,
            HdrColor::black(),
            HdrColor::black(),
            HdrSupport::sdr(),
        );
        assert!(
            fallback.is_valid_sdr(),
            "wide input must tone-map to a valid SDR color on an SDR host"
        );
        assert!(
            fallback.luminance() > EPS,
            "fallback must not collapse to black"
        );
    }
}
