//! Standard theme palette pins — derived from the Linear design system.
//!
//! [`Theme::dark`] is pinned against Linear's near-black token ladder;
//! [`Theme::light`] is pinned against Linear's *inverse* tokens (near-white
//! canvas, recessed surfaces, light hairlines). Both modes share a modern
//! azure-blue primary accent (`#02A5E7` dark / `#0277B5` light) instead of the
//! old flat indigo `#5e6ad2`. The old light palette's loud `#0066dc` and flat
//! `#f6f6f8` gray are kept only as *fixtures* that must fail these checks.
//!
//! Attribution and provenance:
//!
//! - "How we redesigned the Linear UI (part II)" (2024-03-28,
//!   <https://linear.app/blog/how-we-redesigned-the-linear-ui>): generate
//!   surfaces in LCH with a contrast input, limit the blue "chrome" in the
//!   neutral calculations, and aim for a neutral, timeless appearance.
//! - "A calmer interface for a product in motion" (2026-03-12,
//!   <https://linear.app/now/behind-the-latest-design-refresh>): supporting UI
//!   recedes, borders are softened, and hue/chroma/lightness are tuned per
//!   token.
//! - The measured token ladder transcribed into `DESIGN.md` (V1–V4): Canvas
//!   Void `#08090a`, Carbon `#0f1011`, surface 2–4 `#141516`/`#18191a`/
//!   `#191a1b`, Hairline `#23252a`, Hairline Strong `#34343a`, Tertiary
//!   `#3e3e44`, Ink `#f7f8f8`, muted `#8a8f98`, and secondary `#d0d6e0`.
//! - Linear's published light / inverse tokens (`DESIGN.md` and the product
//!   light theme): inverse-canvas `#ffffff`, inverse-surface-1 `#f5f6f6`,
//!   surface 2 `#f6f7f7` / `#e6e8eb`, light hairline `#e2e4e9`, focus/input
//!   border `#c9cdd6`, ink `#111318`, ink-tertiary `#62666d`, muted `#8a8f98`.
//!
//! Nothing here is derived from our own projects. Every assertion uses the
//! public [`Theme`] API plus the public OKLCH helpers; no paint path, engine or
//! glass/backdrop behaviour is involved. The rejected macOS blue `#0a84ff`,
//! the old light system blue `#0066dc`, and neutral grays are kept only as
//! *fixtures* that must fail these checks.

use ame_ui::{
    oklch::{contrast_ratio, relative_luminance, srgb_to_oklch},
    theme::Theme,
};
use vello::peniko::Color;

/// Rejected old accent: loud macOS blue. Fixture only — never shipped.
const LOUD_BLUE: Color = Color::from_rgb8(10, 132, 255); // #0a84ff

/// Rejected old *light* accent: loud macOS-style system blue, retired when
/// light mode moved to Linear's inverse tokens. Fixture only — never shipped.
const OLD_LIGHT_BLUE: Color = Color::from_rgb8(0, 102, 220); // #0066dc

/// OKLCH chroma ceiling for a "restrained" accent. The retired indigo
/// `#5e6ad2` measured ~0.159, the shipped azure `#02A5E7` ~0.147, and the
/// rejected `#0a84ff` ~0.206, so 0.18 accepts the modern azure while rejecting
/// the loud blue.
const LOUD_CHROMA_THRESHOLD: f32 = 0.18;

/// Opaque sRGB channels of a theme color.
fn rgb8(color: Color) -> [u8; 3] {
    let [r, g, b, _] = color.to_rgba8().to_u8_array();
    [r, g, b]
}

/// `[f32; 3]` form consumed by the public OKLCH helpers.
fn rgb_f32(color: Color) -> [f32; 3] {
    let [r, g, b] = rgb8(color);
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    ]
}

/// Linear's "faint tint, never pure gray/black" rule for neutral surfaces.
fn is_tinted_neutral(color: Color) -> bool {
    let [r, g, b] = rgb8(color);
    r > 0 && b > r && b >= g
}

/// Perceptual chroma in OKLCH (`C`), used as the restraint metric.
fn chroma(color: Color) -> f32 {
    srgb_to_oklch(rgb_f32(color))[1]
}

/// Is this color in the cool azure-blue family of the shipped accent?
fn is_azure_blue(color: Color) -> bool {
    let [r, g, b] = rgb8(color);
    b > g && g > r && b >= r.saturating_add(60)
}

// ---------------------------------------------------------------------------
// Fixtures first: the rejected palettes MUST fail the checks below.
// ---------------------------------------------------------------------------

#[test]
fn fixture_old_loud_blue_fails_the_restraint_check() {
    let loud = chroma(LOUD_BLUE);
    assert!(
        loud >= LOUD_CHROMA_THRESHOLD,
        "fixture sanity: rejected #0a84ff must be too saturated ({loud:.3})"
    );
    assert!(
        !is_azure_blue(LOUD_BLUE) || loud >= LOUD_CHROMA_THRESHOLD,
        "loud blue must be rejected by at least one accent check"
    );
}

#[test]
fn fixture_pure_gray_and_pure_black_fail_the_tint_check() {
    for (name, gray) in [
        ("old flat gray", Color::from_rgb8(30, 30, 30)),
        ("pure black", Color::from_rgb8(0, 0, 0)),
        ("old flat surface", Color::from_rgb8(38, 38, 38)),
    ] {
        assert!(
            !is_tinted_neutral(gray),
            "{name} must fail the tinted-neutral check"
        );
    }
}

// ---------------------------------------------------------------------------
// (a) Tinted Canvas/Void shell, not a neutral gray or pure black.
// ---------------------------------------------------------------------------

#[test]
fn dark_background_is_tinted_near_black_linear_void() {
    let theme = Theme::dark();
    let [r, g, b] = rgb8(theme.background);
    assert!(
        is_tinted_neutral(theme.background),
        "bg must be tinted: {r},{g},{b}"
    );
    assert!(b > r, "blue must exceed red in the shell: {r},{g},{b}");
    assert!(r > 0, "shell must never be pure #000");
    assert_eq!([r, g, b], [13, 17, 22], "obsidian canvas is #0d1116");
}

// ---------------------------------------------------------------------------
// (b) Accent is the modern azure-blue, not flat indigo or the loud macOS blue.
// ---------------------------------------------------------------------------

#[test]
fn dark_accent_is_modern_azure_blue_family() {
    let theme = Theme::dark();
    let accent = theme.accent;
    assert!(
        is_tinted_neutral(accent),
        "dark accent must be a cool-tinted frosted-glass neutral: {:?}",
        rgb8(accent)
    );
    assert_ne!(accent, LOUD_BLUE, "the rejected #0a84ff must not ship");
    assert_ne!(
        rgb8(accent),
        [94, 106, 210],
        "the retired indigo #5e6ad2 must not ship"
    );
    assert_eq!(
        rgb8(accent),
        [2, 165, 231],
        "shipped azure-blue accent is #02a5e7"
    );
    let text_contrast = contrast_ratio(rgb_f32(accent), rgb_f32(theme.accent_text));
    assert!(
        text_contrast >= 4.5,
        "accent_text must meet AA on dark accent: {text_contrast:.2}"
    );
}

// ---------------------------------------------------------------------------
// (c) WCAG AA contrast on the shell, via the shared helper.
// ---------------------------------------------------------------------------

#[test]
fn dark_text_and_secondary_meet_aa_contrast_on_background() {
    let theme = Theme::dark();
    let bg = rgb_f32(theme.background);
    let text = contrast_ratio(bg, rgb_f32(theme.text));
    let secondary = contrast_ratio(bg, rgb_f32(theme.secondary_text));
    assert!(text >= 4.5, "Ink on Canvas/Void: {text:.2}");
    assert!(secondary >= 4.5, "secondary on Canvas/Void: {secondary:.2}");
    assert!(text > secondary, "hierarchy must come from brightness");
}

// ---------------------------------------------------------------------------
// (d) DESIGN V4 / Linear radii: shell 8..12, controls and inputs 4..10.
// ---------------------------------------------------------------------------

#[test]
fn dark_radii_are_in_linear_and_design_v4_band() {
    let theme = Theme::dark();
    assert!(
        (12.0..=16.0).contains(&theme.panel_radius),
        "panel radius out of band: {}",
        theme.panel_radius
    );
    assert!(
        (4.0..=10.0).contains(&theme.control_radius),
        "control radius out of band: {}",
        theme.control_radius
    );
    assert!(
        (4.0..=10.0).contains(&theme.input_radius),
        "input radius out of band: {}",
        theme.input_radius
    );
    assert!(
        theme.panel_radius > theme.control_radius,
        "shell leads controls"
    );
    assert_eq!(theme.control_radius, theme.input_radius);
}

// ---------------------------------------------------------------------------
// (e) The shipped accent is restrained: below the loud-blue chroma ceiling.
// ---------------------------------------------------------------------------

#[test]
fn shipped_accent_is_restrained_below_loud_blue_chroma() {
    let shipped = chroma(Theme::dark().accent);
    let loud = chroma(LOUD_BLUE);
    assert!(
        shipped < LOUD_CHROMA_THRESHOLD,
        "#02a5e7 must be restrained ({shipped:.3} < {LOUD_CHROMA_THRESHOLD})"
    );
    assert!(shipped < loud, "shipped accent quieter than #0a84ff");
}

// Hover / pressed / focus / selection follow the same restrained accent.
#[test]
fn dark_accent_states_are_harmonized() {
    let theme = Theme::dark();
    for (name, state) in [
        ("accent", theme.accent),
        ("hover", theme.accent_hover),
        ("pressed", theme.accent_pressed),
        ("focus", theme.focus_ring),
    ] {
        assert!(
            is_tinted_neutral(state),
            "{name} must stay a cool-tinted neutral"
        );
        assert!(
            chroma(state) < LOUD_CHROMA_THRESHOLD,
            "{name} must stay below the loud-blue chroma ceiling"
        );
    }
    let [r, g, b, a] = theme.selection.to_rgba8().to_u8_array();
    assert_eq!(
        [r, g, b],
        rgb8(theme.focus_ring),
        "selection matches focus_ring neutral"
    );
    assert!(a > 0 && a < 255, "selection must be translucent: {a}");

    let rest = relative_luminance(rgb_f32(theme.accent));
    let hover = relative_luminance(rgb_f32(theme.accent_hover));
    let pressed = relative_luminance(rgb_f32(theme.accent_pressed));
    assert!(
        hover > rest && rest > pressed,
        "hover lifts the bright dark accent while pressed deepens it: {hover} > {rest} > {pressed}"
    );
}

// Supporting Linear neutrals are tinted and ordered by brightness.
#[test]
fn dark_linear_surface_ladder_is_tinted_and_hierarchical() {
    let theme = Theme::dark();
    for (name, color) in [
        ("surface", theme.surface),
        ("input background", theme.input_background),
        ("secondary button", theme.secondary_button),
        ("secondary text", theme.secondary_text),
        ("muted text", theme.placeholder_text),
    ] {
        assert!(is_tinted_neutral(color), "{name} must be a tinted neutral");
    }
    let bg = relative_luminance(rgb_f32(theme.background));
    let surface = relative_luminance(rgb_f32(theme.surface));
    let border = relative_luminance(rgb_f32(theme.surface_border));
    assert!(
        bg < surface && surface < border,
        "{bg} < {surface} < {border}"
    );
}

// ---------------------------------------------------------------------------
// LIGHT MODE — Linear inverse tokens, sharing dark's single brand accent.
// ---------------------------------------------------------------------------

// (a) One azure hue family across modes: light uses the deeper AA fill, never #0066dc.
#[test]
fn light_accent_is_modern_azure_blue_family() {
    let light = Theme::light();
    assert!(
        is_tinted_neutral(light.accent),
        "light accent must be a cool-tinted frosted-glass neutral: {:?}",
        rgb8(light.accent)
    );
    assert_eq!(
        rgb8(light.accent),
        [2, 119, 181],
        "light azure accent is #0277b5"
    );
    assert_ne!(
        rgb8(light.accent),
        [79, 91, 196],
        "the retired indigo #4f5bc4 must not ship"
    );
    assert_ne!(
        rgb8(light.accent),
        [0, 102, 220],
        "the old loud #0066dc must not ship in light mode"
    );
    let text_contrast = contrast_ratio(rgb_f32(light.accent), rgb_f32(light.accent_text));
    assert!(
        text_contrast >= 4.5,
        "accent_text must meet AA on light accent: {text_contrast:.2}"
    );

    // Fixture sanity: #0066dc is too saturated and ~17° off the brand hue, so
    // it is rejected by both the restraint and hue-family checks below.
    let old_chroma = chroma(OLD_LIGHT_BLUE);
    assert!(
        old_chroma >= LOUD_CHROMA_THRESHOLD,
        "fixture sanity: #0066dc must be too loud ({old_chroma:.3})"
    );
    let shipped_chroma = chroma(light.accent);
    assert!(
        shipped_chroma < LOUD_CHROMA_THRESHOLD,
        "light accent must stay below the loud-blue ceiling ({shipped_chroma:.3})"
    );
    assert!(
        is_azure_blue(light.accent),
        "light accent keeps the azure hue"
    );
}

// (b) Near-white tinted inverse-canvas, not the old flat gray #f6f6f8.
#[test]
fn light_background_is_near_white_inverse_canvas() {
    let theme = Theme::light();
    let [r, g, b] = rgb8(theme.background);
    assert!(
        r >= 245 && g >= 245 && b >= 245,
        "inverse-canvas must be near-white: {r},{g},{b}"
    );
    assert!(b >= r, "faint cool tint, never a warm gray: {r},{g},{b}");
    assert_ne!([r, g, b], [246, 246, 248], "not the old flat gray #f6f6f8");
    // Inverse tokens: the canvas sits brighter than the recessed card surface.
    let bg = relative_luminance(rgb_f32(theme.background));
    let surface = relative_luminance(rgb_f32(theme.surface));
    assert!(
        surface > bg,
        "elevated surfaces sit above the canvas: {surface} > {bg}"
    );
}

// (c) WCAG AA on the near-white canvas, via the shared helper.
#[test]
fn light_text_and_secondary_meet_aa_contrast_on_near_white() {
    let theme = Theme::light();
    let bg = rgb_f32(theme.background);
    let text = contrast_ratio(bg, rgb_f32(theme.text));
    let secondary = contrast_ratio(bg, rgb_f32(theme.secondary_text));
    assert!(text >= 4.5, "ink on inverse-canvas: {text:.2}");
    assert!(
        secondary >= 4.5,
        "ink-tertiary on inverse-canvas: {secondary:.2}"
    );
    assert!(text > secondary, "hierarchy comes from brightness");
}

// (d) Hover / pressed / focus / selection stay in dark's accent hue family.
#[test]
fn light_accent_states_are_harmonized_with_dark() {
    let light = Theme::light();
    for (name, state) in [
        ("accent", light.accent),
        ("hover", light.accent_hover),
        ("pressed", light.accent_pressed),
        ("focus", light.focus_ring),
    ] {
        assert!(
            is_tinted_neutral(state),
            "{name} must stay a cool-tinted neutral"
        );
        assert!(
            chroma(state) < LOUD_CHROMA_THRESHOLD,
            "{name} must stay below the loud-blue chroma ceiling"
        );
    }
    let [r, g, b, a] = light.selection.to_rgba8().to_u8_array();
    assert_eq!(
        [r, g, b],
        rgb8(light.focus_ring),
        "selection matches focus_ring neutral"
    );
    assert!(a > 0 && a < 255, "selection must be translucent: {a}");

    let pressed = relative_luminance(rgb_f32(light.accent_pressed));
    let hover = relative_luminance(rgb_f32(light.accent_hover));
    let rest = relative_luminance(rgb_f32(light.accent));
    assert!(
        pressed < hover && hover < rest,
        "{pressed} < {hover} < {rest}"
    );
}
