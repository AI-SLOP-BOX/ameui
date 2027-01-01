//! Raycast-grade visual theme presets for application UI / filer surfaces.
//!
//! A filer panel is a small, glassy, always-on-top surface. Its look is
//! described here by one [`DesignTheme`] value that folds the translucent
//! palette (panel fill, border, selection pill, accent, primary/muted text),
//! geometry (radii, shadow, glass blur) and density into a single object.
//!
//! [`DesignTheme::resolve`] turns that declarative config into a fully
//! sanitized, concrete [`ResolvedTheme`] token set. The resolved tokens are
//! `serde::Serialize` (so they double as a JSON spec via
//! [`DesignTheme::resolve_json`]) and [`ResolvedTheme::to_ame_theme`] maps
//! the key tokens onto a real AmeUI [`crate::Theme`].
//!
//! Contrast is deliberately measured with the shared
//! [`crate::oklch::contrast_ratio`] helper: text, muted text, accent and
//! accent-text each clear the [`MIN_TEXT_CONTRAST`] floor against the panel /
//! accent they sit on. A deterministic, dependency-free [`ThemeDigest`]
//! identifies a resolved spec so a preset change is visible to baselines.
//!
//! This is a pure policy/token slice. There is no Vello paint, `View` variant,
//! `.ame` DSL node, real backdrop-blur capture or OS window wiring here; hosts
//! feed the resolved tokens into their own application render path. Residuals
//! are documented in the module docs of [`ResolvedTheme::to_ame_theme`].

use serde::Serialize;

use crate::oklch::contrast_ratio;

/// WCAG AA contrast floor shared with the OKLCH palette helper. Text, muted
/// text, accent and accent-text all clear this in every shipped preset.
pub const MIN_TEXT_CONTRAST: f64 = crate::oklch::MIN_CONTRAST;

const MAX_RADIUS: f32 = 64.0;
const MAX_BORDER: f32 = 16.0;
const MAX_BLUR: f32 = 128.0;
const MAX_SHADOW: f32 = 128.0;
const MAX_PADDING: f32 = 128.0;

/// Finite-safe clamp of a `0..=1` (color channel / alpha / strength) value.
/// Non-finite inputs collapse to `0.0` so no NaN/infinity reaches paint.
fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Finite-safe clamp of a length-like value into `0..=max`.
fn len(v: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, max)
    } else {
        0.0
    }
}

/// A finite-safe sRGBA color. Channels are clamped to `0..=1` on resolve;
/// `a == 1.0` means opaque. Contrast is measured on the opaque RGB base
/// (alpha is intentionally excluded, matching `oklch::contrast_ratio`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// Construct an sRGBA color. Values are stored as given; [`Self::sanitized`]
    /// (called by `resolve`) clamps them into range.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// The opaque RGB triple consumed by [`crate::oklch::contrast_ratio`].
    pub const fn rgb(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    /// Finite-safe, in-gamut copy of this color.
    pub fn sanitized(self) -> Self {
        Self {
            r: unit(self.r),
            g: unit(self.g),
            b: unit(self.b),
            a: unit(self.a),
        }
    }

    /// Converts this color to [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        let clean = self.sanitized();
        vello::peniko::Color::from_rgba8(
            (clean.r * 255.0).round() as u8,
            (clean.g * 255.0).round() as u8,
            (clean.b * 255.0).round() as u8,
            (clean.a * 255.0).round() as u8,
        )
    }

    /// Composite this translucent color over opaque black, yielding an opaque
    /// color suitable for a renderer that cannot blend (e.g. `Theme::background`).
    pub fn over_black(self) -> Self {
        let s = self.sanitized();
        Self {
            r: unit(s.r * s.a),
            g: unit(s.g * s.a),
            b: unit(s.b * s.a),
            a: 1.0,
        }
    }

    /// All channels finite and within `0..=1`.
    pub fn is_finite(self) -> bool {
        [self.r, self.g, self.b, self.a]
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    }
}

/// Application control/layout density. Compact tightens inset and radii; Spacious
/// opens them up. Text sizes are unchanged so density never hurts readability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DesignDensity {
    Compact,
    Spacious,
}

impl DesignDensity {
    /// Multiplier applied to radii and padding at resolve time.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Compact => 0.82,
            Self::Spacious => 1.18,
        }
    }

    /// Stable digest tag (kept distinct from the scale so a scale tweak alone
    /// does not silently alias two densities in the digest).
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Spacious => "spacious",
        }
    }
}

/// Declarative configuration of an application UI panel theme.
///
/// Every numeric field is sanitized by [`Self::resolve`], so hostile values
/// (NaN/infinity/over-range) are safe to store here. Presets are provided as
/// associated constructors; hosts may also build a custom theme directly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignTheme {
    /// Stable preset name; included in the digest and the resolved spec.
    pub name: &'static str,
    /// Translucent panel background fill.
    pub panel: Rgba,
    /// Panel border stroke.
    pub border: Rgba,
    pub border_width: f32,
    /// Selected-row "pill" fill.
    pub selection: Rgba,
    /// Accent used for focus/highlight/keyboard hints.
    pub accent: Rgba,
    /// Text drawn on top of the accent.
    pub accent_text: Rgba,
    /// Primary text color.
    pub text: Rgba,
    /// Muted/secondary text color.
    pub muted_text: Rgba,
    pub panel_radius: f32,
    pub pill_radius: f32,
    pub shadow_blur: f32,
    pub shadow_opacity: f32,
    /// Backdrop glass blur radius in logical pixels.
    pub glass_blur: f32,
    pub density: DesignDensity,
}

impl DesignTheme {
    /// macOS Spotlight-like frosted charcoal panel with a system-blue accent.
    pub const fn spotlight_dark() -> Self {
        Self {
            name: "spotlight_dark",
            panel: Rgba::new(0.11, 0.11, 0.13, 0.72),
            border: Rgba::new(0.35, 0.36, 0.40, 0.90),
            border_width: 1.0,
            selection: Rgba::new(0.20, 0.42, 0.85, 0.45),
            accent: Rgba::new(0.30, 0.58, 1.00, 1.0),
            accent_text: Rgba::new(0.04, 0.05, 0.08, 1.0),
            text: Rgba::new(0.96, 0.96, 0.98, 1.0),
            muted_text: Rgba::new(0.66, 0.67, 0.72, 1.0),
            panel_radius: 12.0,
            pill_radius: 8.0,
            shadow_blur: 32.0,
            shadow_opacity: 0.50,
            glass_blur: 24.0,
            density: DesignDensity::Spacious,
        }
    }

    /// Raycast-like deep charcoal panel with a violet accent and tighter rows.
    pub const fn raycast_dark() -> Self {
        Self {
            name: "raycast_dark",
            panel: Rgba::new(0.09, 0.09, 0.11, 0.80),
            border: Rgba::new(0.30, 0.28, 0.36, 0.85),
            border_width: 1.0,
            selection: Rgba::new(0.45, 0.28, 0.75, 0.50),
            accent: Rgba::new(0.72, 0.45, 0.95, 1.0),
            accent_text: Rgba::new(0.06, 0.04, 0.10, 1.0),
            text: Rgba::new(0.97, 0.97, 0.99, 1.0),
            muted_text: Rgba::new(0.68, 0.68, 0.75, 1.0),
            panel_radius: 10.0,
            pill_radius: 6.0,
            shadow_blur: 40.0,
            shadow_opacity: 0.55,
            glass_blur: 30.0,
            density: DesignDensity::Compact,
        }
    }

    /// Accessibility-first preset: opaque black panel, pure white text and a
    /// bright yellow accent, heavy border and no translucent/blur effects.
    pub const fn high_contrast() -> Self {
        Self {
            name: "high_contrast",
            panel: Rgba::new(0.0, 0.0, 0.0, 1.0),
            border: Rgba::new(1.0, 1.0, 1.0, 1.0),
            border_width: 2.0,
            selection: Rgba::new(1.0, 0.85, 0.20, 1.0),
            accent: Rgba::new(1.0, 0.85, 0.20, 1.0),
            accent_text: Rgba::new(0.0, 0.0, 0.0, 1.0),
            text: Rgba::new(1.0, 1.0, 1.0, 1.0),
            muted_text: Rgba::new(0.85, 0.85, 0.85, 1.0),
            panel_radius: 4.0,
            pill_radius: 2.0,
            shadow_blur: 0.0,
            shadow_opacity: 0.0,
            glass_blur: 0.0,
            density: DesignDensity::Spacious,
        }
    }

    /// All shipped presets, in a stable order useful for enumeration/baselines.
    pub const fn all() -> [Self; 3] {
        [
            Self::spotlight_dark(),
            Self::raycast_dark(),
            Self::high_contrast(),
        ]
    }

    /// Sanitize every field and fold density into concrete geometry tokens.
    ///
    /// Pure: no allocation, no clock, no global state. The returned tokens are
    /// always finite and in range, regardless of the input values.
    pub fn resolve(self) -> ResolvedTheme {
        let scale = self.density.scale();
        let panel_radius = len(self.panel_radius * scale, MAX_RADIUS);
        let pill_radius = len(self.pill_radius * scale, MAX_RADIUS);
        ResolvedTheme {
            name: self.name,
            panel: self.panel.sanitized(),
            border: self.border.sanitized(),
            border_width: len(self.border_width, MAX_BORDER),
            selection: self.selection.sanitized(),
            accent: self.accent.sanitized(),
            accent_text: self.accent_text.sanitized(),
            text: self.text.sanitized(),
            muted_text: self.muted_text.sanitized(),
            panel_radius,
            pill_radius,
            // Control inset/radius are small variations of the pill radius.
            control_radius: len(pill_radius * 0.75, MAX_RADIUS),
            panel_padding_x: len(16.0 * scale, MAX_PADDING),
            panel_padding_y: len(10.0 * scale, MAX_PADDING),
            shadow_blur: len(self.shadow_blur, MAX_SHADOW),
            shadow_opacity: unit(self.shadow_opacity),
            glass_blur: len(self.glass_blur, MAX_BLUR),
            density: self.density,
            density_scale: if scale.is_finite() { scale } else { 1.0 },
        }
    }

    /// Serializable JSON spec form of the resolved tokens.
    pub fn resolve_json(self) -> serde_json::Value {
        serde_json::to_value(self.resolve()).expect("ResolvedTheme is serializable")
    }

    /// Deterministic identity of this theme's resolved tokens.
    pub fn digest(self) -> ThemeDigest {
        self.resolve().digest()
    }
}

/// Fully sanitized, concrete design tokens produced by [`DesignTheme::resolve`].
///
/// `Serialize` makes this both a token struct and a portable JSON spec.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ResolvedTheme {
    pub name: &'static str,
    pub panel: Rgba,
    pub border: Rgba,
    pub border_width: f32,
    pub selection: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub text: Rgba,
    pub muted_text: Rgba,
    pub panel_radius: f32,
    pub pill_radius: f32,
    pub control_radius: f32,
    pub panel_padding_x: f32,
    pub panel_padding_y: f32,
    pub shadow_blur: f32,
    pub shadow_opacity: f32,
    pub glass_blur: f32,
    pub density: DesignDensity,
    pub density_scale: f32,
}

impl ResolvedTheme {
    /// Contrast of primary text against the panel base.
    pub fn text_contrast(&self) -> f64 {
        contrast_ratio(self.panel.rgb(), self.text.rgb())
    }

    /// Contrast of muted text against the panel base.
    pub fn muted_contrast(&self) -> f64 {
        contrast_ratio(self.panel.rgb(), self.muted_text.rgb())
    }

    /// Contrast of the accent against the panel base.
    pub fn accent_contrast(&self) -> f64 {
        contrast_ratio(self.panel.rgb(), self.accent.rgb())
    }

    /// Contrast of text drawn on the accent.
    pub fn accent_text_contrast(&self) -> f64 {
        contrast_ratio(self.accent.rgb(), self.accent_text.rgb())
    }

    /// All four readability pairs clear the WCAG AA floor.
    pub fn is_readable(&self) -> bool {
        self.text_contrast() >= MIN_TEXT_CONTRAST
            && self.muted_contrast() >= MIN_TEXT_CONTRAST
            && self.accent_contrast() >= MIN_TEXT_CONTRAST
            && self.accent_text_contrast() >= MIN_TEXT_CONTRAST
    }

    /// Every field is finite, in range and non-negative where required.
    pub fn is_finite(&self) -> bool {
        let colors = [
            self.panel,
            self.border,
            self.selection,
            self.accent,
            self.accent_text,
            self.text,
            self.muted_text,
        ];
        colors.iter().all(|c| c.is_finite())
            && [
                self.border_width,
                self.panel_radius,
                self.pill_radius,
                self.control_radius,
                self.panel_padding_x,
                self.panel_padding_y,
                self.shadow_blur,
                self.shadow_opacity,
                self.glass_blur,
                self.density_scale,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
    }

    /// Mountable: finite geometry and all readability floors met.
    pub fn is_valid(&self) -> bool {
        self.is_finite() && self.is_readable()
    }

    /// Map the key tokens onto a concrete AmeUI [`crate::Theme`].
    ///
    /// Residual: the destructive/disabled/secondary-button token families keep
    /// the `Theme::dark()` defaults and are not derived from this preset; there
    /// is no real backdrop-blur capture, dedicated `View` variant or `.ame`
    /// modifier, and hosts must wire these tokens into their own paint path.
    pub fn to_ame_theme(&self) -> crate::Theme {
        let rgba = Rgba::to_peniko;
        let mut theme = crate::Theme::dark();
        theme.density = match self.density {
            DesignDensity::Compact => crate::theme::UiDensity::Compact,
            DesignDensity::Spacious => crate::theme::UiDensity::Comfortable,
        };
        theme.panel_radius = self.panel_radius as f64;
        theme.control_radius = self.control_radius as f64;
        theme.input_radius = self.control_radius as f64;
        theme.panel_padding_x = self.panel_padding_x as f64;
        theme.panel_padding_y = self.panel_padding_y as f64;
        theme.background = rgba(self.panel.over_black());
        theme.surface = rgba(self.panel);
        theme.surface_border = rgba(self.border);
        theme.text = rgba(self.text);
        theme.secondary_text = rgba(self.muted_text);
        theme.placeholder_text = rgba(self.muted_text);
        theme.accent = rgba(self.accent);
        theme.accent_text = rgba(self.accent_text);
        let accent = rgba(self.accent);
        let accent_luminance = {
            let luma = |channel: u8| {
                let value = f64::from(channel) / 255.0;
                if value <= 0.03928 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            let c = accent.to_rgba8();
            0.2126 * luma(c.r) + 0.7152 * luma(c.g) + 0.0722 * luma(c.b)
        };
        let contrast_with_white = 1.05 / (accent_luminance + 0.05);
        let contrast_with_black = (accent_luminance + 0.05) / 0.05;
        let dark_ink = contrast_with_black >= contrast_with_white;
        let shift = |delta: u8, lighten: bool| {
            let c = accent.to_rgba8();
            if lighten {
                vello::peniko::Color::from_rgb8(
                    c.r.saturating_add(delta),
                    c.g.saturating_add(delta),
                    c.b.saturating_add(delta),
                )
            } else {
                vello::peniko::Color::from_rgb8(
                    c.r.saturating_sub(delta),
                    c.g.saturating_sub(delta),
                    c.b.saturating_sub(delta),
                )
            }
        };
        if dark_ink {
            theme.accent_hover = shift(14, true);
            theme.accent_pressed = shift(18, false);
        } else {
            theme.accent_hover = shift(16, false);
            theme.accent_pressed = shift(32, false);
        }
        theme.selection = rgba(self.selection);
        theme.focus_ring = accent;
        theme
    }

    /// Deterministic identity of these resolved tokens.
    pub fn digest(self) -> ThemeDigest {
        let mut h = ThemeHasher::new();
        h.str("format", "ameui.design_theme.v1");
        h.str("name", self.name);
        h.color("panel", self.panel);
        h.color("border", self.border);
        h.f32("border_width", self.border_width);
        h.color("selection", self.selection);
        h.color("accent", self.accent);
        h.color("accent_text", self.accent_text);
        h.color("text", self.text);
        h.color("muted_text", self.muted_text);
        h.f32("panel_radius", self.panel_radius);
        h.f32("pill_radius", self.pill_radius);
        h.f32("control_radius", self.control_radius);
        h.f32("panel_padding_x", self.panel_padding_x);
        h.f32("panel_padding_y", self.panel_padding_y);
        h.f32("shadow_blur", self.shadow_blur);
        h.f32("shadow_opacity", self.shadow_opacity);
        h.f32("glass_blur", self.glass_blur);
        h.str("density", self.density.tag());
        h.f32("density_scale", self.density_scale);
        h.finish()
    }
}

// ---- deterministic digest ------------------------------------------------

/// FNV-1a 64-bit offset basis and prime (public domain constants).
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const LANE_B_OFFSET: u64 = 0x9e37_79b9_7f4a_7c15;
const LANE_B_PRIME: u64 = 0x0000_0100_0000_01b5;

/// Canonical `f32` bits: all NaNs and both zeros share one representation so
/// "same input" is never defeated by a platform NaN payload or `-0.0`.
fn canonical_f32_bits(v: f32) -> u64 {
    if v.is_nan() || v == 0.0 {
        u64::from(0.0_f32.to_bits())
    } else {
        u64::from(v.to_bits())
    }
}

/// Avalanche mixer applied to each hash lane before emitting the digest.
fn mix(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^= value >> 33;
    value
}

/// Two-lane FNV-1a hasher with length-prefixed, domain-tagged fields.
struct ThemeHasher {
    lane_a: u64,
    lane_b: u64,
}

impl ThemeHasher {
    fn new() -> Self {
        Self {
            lane_a: FNV_OFFSET,
            lane_b: LANE_B_OFFSET,
        }
    }

    fn raw(&mut self, data: &[u8]) {
        for &byte in data {
            self.lane_a = (self.lane_a ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
            self.lane_b = (self.lane_b ^ u64::from(byte)).wrapping_mul(LANE_B_PRIME);
        }
    }

    fn field(&mut self, label: &str, data: &[u8]) {
        self.raw(label.as_bytes());
        self.raw(&[0xff]);
        self.raw(&(data.len() as u64).to_le_bytes());
        self.raw(data);
    }

    fn str(&mut self, label: &str, value: &str) {
        self.field(label, value.as_bytes());
    }

    fn f32(&mut self, label: &str, value: f32) {
        self.field(label, &canonical_f32_bits(value).to_le_bytes());
    }

    fn color(&mut self, label: &str, value: Rgba) {
        for (suffix, channel) in [
            ("r", value.r),
            ("g", value.g),
            ("b", value.b),
            ("a", value.a),
        ] {
            let key = format!("{label}.{suffix}");
            self.f32(&key, channel);
        }
    }

    fn finish(self) -> ThemeDigest {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&mix(self.lane_a).to_le_bytes());
        bytes[8..].copy_from_slice(&mix(self.lane_b).to_le_bytes());
        ThemeDigest(bytes)
    }
}

/// 128-bit deterministic identity of a resolved design theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThemeDigest([u8; 16]);

impl ThemeDigest {
    /// Raw 16 digest bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Lowercase 32-character hex form for baseline manifests.
    pub fn to_hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            out.push(char::from_digit((byte >> 4) as u32, 16).expect("hex nibble"));
            out.push(char::from_digit((byte & 0x0f) as u32, 16).expect("hex nibble"));
        }
        out
    }

    /// Number of differing bits between two digests (`0..=128`).
    pub fn bit_distance(self, other: Self) -> u16 {
        self.0
            .iter()
            .zip(other.0.iter())
            .map(|(&a, &b)| (a ^ b).count_ones() as u16)
            .sum()
    }
}

impl std::fmt::Display for ThemeDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl From<Rgba> for vello::peniko::Color {
    fn from(color: Rgba) -> Self {
        color.to_peniko()
    }
}

#[cfg(test)]
mod accent_derivation_tests {
    use super::*;

    /// The accent hover/pressed ramp must pick the same branch as
    /// [`crate::Theme::with_accent`]: bright accents take dark ink and lighten
    /// on hover, dark accents take white ink and darken on hover.
    #[test]
    fn to_ame_theme_derives_the_same_accent_ramp_as_with_accent() {
        for theme in DesignTheme::all() {
            let applied = theme.resolve().to_ame_theme();
            let expected = crate::Theme::dark().with_accent(applied.accent);
            assert_eq!(
                applied.accent_hover, expected.accent_hover,
                "{} accent_hover must match with_accent's branch",
                theme.name
            );
            assert_eq!(
                applied.accent_pressed, expected.accent_pressed,
                "{} accent_pressed must match with_accent's branch",
                theme.name
            );
        }
    }
}
