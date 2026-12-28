//! Pure OKLCH perceptual-color helpers for REQ-447 (perceptual color harmony).
//!
//! This module is intentionally dependency-free and holds only the math slice:
//! sRGB <-> OKLab/OKLCH conversion using the standard OKLab matrices
//! (Björn Ottosson), a `harmonize` API that derives a readable accent palette
//! with a guaranteed WCAG contrast floor, and a pure auto-fading scrollbar
//! opacity policy.
//!
//! H is expressed in degrees in `[0, 360)`. L is in `[0, 1]`, C is
//! non-negative. sRGB outputs are always finite and clamped to `[0, 1]`.
//!
//! Neither the theme system nor the ScrollView paint path is wired up yet;
//! these are the pure decisions those future call sites will use. See the
//! module-level docs on [`ScrollbarStyle`] for the exact integration gap.

// The algorithm slice is pinned by unit tests but not yet called from the
// theme/scrollbar paint paths (wiring is pending).
#![allow(dead_code)]

// The four standard OKLab matrices, kept as named consts so the tests pin
// real values (not merely round-trip identity).
// linear-sRGB -> LMS
const M1: [[f32; 3]; 3] = [
    [0.412_221_46, 0.536_332_55, 0.051_445_995],
    [0.211_903_5, 0.680_699_5, 0.107_396_96],
    [0.088_302_46, 0.281_718_85, 0.629_978_7],
];
// cbrt(LMS) -> Lab
const M2: [[f32; 3]; 3] = [
    [0.210_454_26, 0.793_617_8, -0.004_072_047],
    [1.977_998_5, -2.428_592_2, 0.450_593_7],
    [0.025_904_037, 0.782_771_77, -0.808_675_77],
];
// Lab -> cbrt(LMS)
const M3: [[f32; 3]; 3] = [
    [1.0, 0.396_337_78, 0.215_803_76],
    [1.0, -0.105_561_346, -0.063_854_17],
    [1.0, -0.089_484_18, -1.291_485_5],
];
// LMS -> linear-sRGB
const M4: [[f32; 3]; 3] = [
    [4.076_741_7, -3.307_711_6, 0.230_969_94],
    [-1.268_438, 2.609_757_4, -0.341_319_38],
    [-0.0041960863, -0.703_418_6, 1.707_614_7],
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
    if v.is_nan() || v <= 0.0 {
        0.0
    } else {
        v.min(1.0)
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
pub fn srgb_to_oklch(rgb: [f32; 3]) -> [f32; 3] {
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
    let raw_c = finite_nonneg((a * a + b * b).sqrt());
    if raw_c < 1e-6 {
        return [l, 0.0, 0.0];
    }
    let c = raw_c;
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
pub fn oklch_to_srgb(oklch: [f32; 3]) -> [f32; 3] {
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

/// WCAG 2.1 relative luminance of an sRGB triple (channels in `[0, 1]`).
///
/// Uses the sRGB transfer function and the standard `0.2126/0.7152/0.0722`
/// coefficients. Inputs are clamped/finite-safe; the result is in `[0, 1]`.
pub fn relative_luminance(rgb: [f32; 3]) -> f64 {
    let mut sum = 0.0_f64;
    for (channel, weight) in rgb.iter().zip([0.2126_f64, 0.7152, 0.0722]) {
        let c = f64::from(clamp01(*channel));
        let linear = if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        };
        sum += weight * linear;
    }
    sum
}

/// WCAG 2.1 contrast ratio between two sRGB colors (1.0 .. 21.0).
///
/// Symmetric: swapping the arguments yields the same value. Identical colors
/// yield `1.0`; pure black vs pure white yields `21.0`. This is the helper the
/// contrast guarantee in [`harmonize`] is measured with.
pub fn contrast_ratio(a: [f32; 3], b: [f32; 3]) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Minimum WCAG AA contrast ratio guaranteed for [`Harmony::background`] and
/// [`Harmony::foreground`], regardless of the supplied accent.
pub const MIN_CONTRAST: f64 = 4.5;

/// A readable accent-derived palette. Every field is an sRGB triple in
/// `[0, 1]`; `background`/`foreground` always meet [`MIN_CONTRAST`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harmony {
    pub background: [f32; 3],
    pub foreground: [f32; 3],
    pub hover: [f32; 3],
    pub pressed: [f32; 3],
    pub border: [f32; 3],
}

/// Push a derived background/foreground pair until it reaches `min_ratio`.
///
/// Lightness is adjusted in OKLCH (so the accent hue/chroma character is
/// preserved): darken the foreground first, then lift the background. The
/// loop is bounded and reaches at least ~21:1 (black on white) for any input,
/// including achromatic, clipped, and non-finite accents.
fn enforce_contrast(
    mut background: [f32; 3],
    mut foreground: [f32; 3],
    min_ratio: f64,
) -> ([f32; 3], [f32; 3]) {
    let [mut bl, bc, bh] = srgb_to_oklch(background);
    let [mut fl, fc, fh] = srgb_to_oklch(foreground);
    for _ in 0..128 {
        if contrast_ratio(background, foreground) >= min_ratio {
            break;
        }
        if fl > 0.0 {
            let lowered = (fl - 0.01).max(0.0);
            if lowered < fl {
                fl = lowered;
                foreground = oklch_to_srgb([fl, fc, fh]);
            }
        }
        if contrast_ratio(background, foreground) >= min_ratio {
            break;
        }
        if bl < 1.0 {
            let lifted = (bl + 0.01).min(1.0);
            if lifted > bl {
                bl = lifted;
                background = oklch_to_srgb([bl, bc, bh]);
            }
        }
    }
    (background, foreground)
}

/// Derive a perceptually harmonized palette from any accent color.
///
/// All variants are computed in OKLCH and share the accent's hue: a light
/// tinted `background`, a dark readable `foreground`, a lighter `hover`, a
/// darker `pressed`, and a subtle `border`. The background/foreground pair is
/// then adjusted until [`contrast_ratio`] reports at least [`MIN_CONTRAST`].
/// Non-finite or out-of-range accents are clamped by the conversions.
pub fn harmonize(accent: [f32; 3]) -> Harmony {
    let [l, c, h] = srgb_to_oklch(accent);
    let background = oklch_to_srgb([clamp01(l + 0.30), (c * 0.18).min(0.035), h]);
    let foreground = oklch_to_srgb([clamp01(l - 0.22), (c * 0.32).min(0.09), h]);
    let (background, foreground) = enforce_contrast(background, foreground, MIN_CONTRAST);
    Harmony {
        background,
        foreground,
        hover: oklch_to_srgb([clamp01(l + 0.08), c * 1.02, h]),
        pressed: oklch_to_srgb([clamp01(l - 0.08), c * 0.95, h]),
        border: oklch_to_srgb([clamp01(l + 0.12), (c * 0.35).min(0.06), h]),
    }
}

/// Derive a perceptually harmonized accent variant from an sRGB color.
///
/// Works in OKLCH and lightens `L` (with a small chroma lift) to produce a
/// hover/emphasis-like variant, then converts back to in-gamut sRGB. Output is
/// always finite and clamped to `[0, 1]`.
pub fn harmonize_accent(rgb: [f32; 3]) -> [f32; 3] {
    let [l, c, h] = srgb_to_oklch(rgb);
    let lifted_l = clamp01(l + 0.15);
    let lifted_c = finite_nonneg(c * 1.05);
    oklch_to_srgb([lifted_l, lifted_c, h])
}

/// Customizable auto-fading scrollbar style (pure data).
///
/// `thickness`, `radius` and `hover_growth` are logical pixels; `thickness` is
/// the resting width and `hover_growth` is added while the pointer hovers.
/// `hover_opacity` is the fully visible state while scrolling/hovering,
/// `idle_opacity` the resting state. `fade_start_ms` is the idle delay before
/// fading begins and `fade_duration_ms` the length of the fade.
///
/// **Integration gap:** this is currently a pure policy object only. It is
/// *not* wired into `ScrollView`'s scroll tracking or scrollbar painting; no
/// paint code reads these fields yet. [`scrollbar_opacity`] is likewise a pure
/// helper, not a value fed to the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarStyle {
    pub thickness: f32,
    pub radius: f32,
    pub hover_growth: f32,
    pub hover_opacity: f32,
    pub idle_opacity: f32,
    pub fade_start_ms: u64,
    pub fade_duration_ms: u64,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        Self {
            thickness: 10.0,
            radius: 5.0,
            hover_growth: 4.0,
            hover_opacity: 0.9,
            idle_opacity: 0.0,
            fade_start_ms: 400,
            fade_duration_ms: 600,
        }
    }
}

impl ScrollbarStyle {
    /// Width while the pointer hovers or scrolling is active.
    pub fn thickness_when_hovered(&self) -> f32 {
        (self.thickness.max(0.0) + self.hover_growth.max(0.0)).max(0.0)
    }

    /// Corner radius clamped to half the resting thickness (never a pill that
    /// is wider than the bar itself).
    pub fn effective_radius(&self) -> f32 {
        self.radius.max(0.0).min(self.thickness.max(0.0) * 0.5)
    }

    /// Opacity after `idle_ms` of no scrolling with this style.
    pub fn opacity_after(&self, idle_ms: u64) -> f32 {
        scrollbar_opacity_with(idle_ms, self)
    }
}

/// Smoothstep easing: `t*t*(3 - 2*t)`, clamped to `[0, 1]`.
fn smoothstep(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * (3.0 - 2.0 * t)
}

/// Scrollbar opacity after `idle_ms` with the default [`ScrollbarStyle`].
///
/// Holds `hover_opacity` through the idle delay, then eases down to
/// `idle_opacity` over `fade_duration_ms`. Pure policy; not wired into paint.
pub fn scrollbar_opacity(idle_ms: u64) -> f32 {
    scrollbar_opacity_with(idle_ms, &ScrollbarStyle::default())
}

/// Configurable form of [`scrollbar_opacity`].
///
/// Monotonically non-increasing in `idle_ms`. A zero `fade_duration_ms`
/// snaps straight to `idle_opacity` once the delay elapses.
pub fn scrollbar_opacity_with(idle_ms: u64, style: &ScrollbarStyle) -> f32 {
    let hover = clamp01(style.hover_opacity);
    let idle = clamp01(style.idle_opacity);
    if idle_ms <= style.fade_start_ms {
        return hover;
    }
    if style.fade_duration_ms == 0 {
        return idle;
    }
    let elapsed = idle_ms - style.fade_start_ms;
    let t = (elapsed as f64 / style.fade_duration_ms as f64).min(1.0) as f32;
    hover + (idle - hover) * smoothstep(t)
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

    /// REQ-447 discriminating pin: for *any* accent, the generated
    /// background/foreground pair must clear the WCAG AA contrast floor.
    /// Dark, light, saturated and non-finite accents are all exercised; the
    /// raw OKLCH-derived pair fails several of these without `enforce_contrast`.
    #[test]
    fn harmonized_pair_meets_minimum_contrast_for_many_accents() {
        let accents: [[f32; 3]; 10] = [
            [1.0, 0.0, 0.0],                              // pure red
            [0.0, 0.0, 0.0],                              // black
            [1.0, 1.0, 1.0],                              // white
            [0.5, 0.5, 0.5],                              // mid gray
            [0.1, 0.2, 0.9],                              // blue
            [0.0, 0.8, 0.3],                              // green
            [1.0, 0.9, 0.1],                              // yellow
            [0.9, 0.1, 0.7],                              // magenta
            [0.12, 0.55, 0.62],                           // muted teal
            [f32::NAN, f32::INFINITY, f32::NEG_INFINITY], // hostile input
        ];
        for accent in accents {
            let harmony = harmonize(accent);
            let ratio = contrast_ratio(harmony.background, harmony.foreground);
            assert!(
                ratio >= MIN_CONTRAST,
                "accent {accent:?}: contrast {ratio:.2} < {MIN_CONTRAST}; pair {:?}/{:?}",
                harmony.background,
                harmony.foreground
            );
            for channel in harmony.background.into_iter().chain(harmony.foreground) {
                assert!(
                    channel.is_finite() && (0.0..=1.0).contains(&channel),
                    "accent {accent:?} produced out-of-gamut channel {channel}"
                );
            }
        }
    }

    /// Pins the contrast helper's absolute anchors, so a stubbed constant
    /// ratio cannot satisfy the harmonize pin by accident.
    #[test]
    fn contrast_ratio_is_symmetric_with_known_extremes() {
        let black = [0.0_f32, 0.0, 0.0];
        let white = [1.0_f32, 1.0, 1.0];
        let mid = [0.18_f32, 0.42, 0.73];

        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(mid, mid) - 1.0).abs() < 1e-9);
        assert!(
            (contrast_ratio(mid, white) - contrast_ratio(white, mid)).abs() < 1e-9,
            "contrast ratio must be symmetric"
        );
    }

    /// The derived hover/pressed/border variants stay in gamut, inherit the
    /// accent hue's lightness ordering, and are not all identical.
    #[test]
    fn harmony_variants_are_distinct_and_ordered() {
        for accent in [
            [1.0_f32, 0.0, 0.0],
            [0.1, 0.2, 0.9],
            [0.9, 0.9, 0.2],
            [0.0, 0.0, 0.0],
        ] {
            let harmony = harmonize(accent);
            let hover_l = relative_luminance(harmony.hover);
            let pressed_l = relative_luminance(harmony.pressed);
            assert!(
                hover_l > pressed_l,
                "accent {accent:?}: hover {hover_l:.3} must be lighter than pressed {pressed_l:.3}"
            );
            for channel in harmony
                .hover
                .into_iter()
                .chain(harmony.pressed)
                .chain(harmony.border)
            {
                assert!(
                    channel.is_finite() && (0.0..=1.0).contains(&channel),
                    "accent {accent:?} produced out-of-gamut channel {channel}"
                );
            }
        }
        let navy = harmonize([0.05, 0.15, 0.55]);
        assert!(navy.hover != navy.pressed, "hover and pressed must differ");
        assert!(navy.border != navy.background, "border must be visible");
    }

    /// REQ-447 discriminating pin: scrollbar opacity holds at the hover value
    /// while scrolling is recent, then decays monotonically to the idle value
    /// as idle time grows. A no-op fade (constant opacity) fails this.
    #[test]
    fn scrollbar_opacity_decays_with_idle_time() {
        let style = ScrollbarStyle::default();
        assert_eq!(scrollbar_opacity(0), style.hover_opacity);
        assert_eq!(scrollbar_opacity(style.fade_start_ms), style.hover_opacity);

        let mid = scrollbar_opacity(style.fade_start_ms + style.fade_duration_ms / 2);
        assert!(
            mid > style.idle_opacity && mid < style.hover_opacity,
            "halfway opacity {mid} must be between idle and hover"
        );

        let settled = scrollbar_opacity(style.fade_start_ms + style.fade_duration_ms);
        assert_eq!(settled, style.idle_opacity);

        let samples: Vec<f32> = (0..=12).map(|step| scrollbar_opacity(step * 100)).collect();
        for pair in samples.windows(2) {
            assert!(
                pair[1] <= pair[0],
                "opacity must not increase with idle time: {:?}",
                samples
            );
        }
        assert!(
            samples.first() > samples.last(),
            "opacity must actually decay: {:?}",
            samples
        );
    }

    /// Thickness, radius, hover growth and fade timing are independently
    /// configurable, and a custom fade schedule yields a different curve.
    #[test]
    fn scrollbar_style_is_customizable() {
        let custom = ScrollbarStyle {
            thickness: 14.0,
            radius: 99.0,
            hover_growth: 6.0,
            hover_opacity: 0.6,
            idle_opacity: 0.15,
            fade_start_ms: 0,
            fade_duration_ms: 1000,
        };
        assert_eq!(custom.thickness_when_hovered(), 20.0);
        assert_eq!(custom.effective_radius(), 7.0);

        let halfway = custom.opacity_after(500);
        assert!(
            (halfway - 0.375).abs() < 1e-5,
            "custom halfway opacity was {halfway}"
        );
        assert!(
            (halfway - scrollbar_opacity(500)).abs() > 0.01,
            "custom style must produce a distinct fade curve"
        );
        assert_eq!(custom.opacity_after(1000), custom.idle_opacity);

        let instant = ScrollbarStyle {
            fade_start_ms: 10,
            fade_duration_ms: 0,
            ..ScrollbarStyle::default()
        };
        assert_eq!(instant.opacity_after(11), instant.idle_opacity);
    }
}

#[cfg(test)]
mod achromatic_hue_tests {
    use super::*;

    #[test]
    fn achromatic_colors_have_zero_chroma_and_hue() {
        for v in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let lch = srgb_to_oklch([v, v, v]);
            assert_eq!(lch[1], 0.0);
            assert_eq!(lch[2], 0.0);
        }
    }
}
