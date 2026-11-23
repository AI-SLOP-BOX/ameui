//! Semantic color palettes shared by the built-in renderer.
//!
//! The standard dark palette ([`Theme::dark`]) is derived from the **Linear
//! design system**, not from any of our own projects. Attribution:
//!
//! - Linear's redesign write-ups, "How we redesigned the Linear UI (part II)"
//!   (2024-03-28, <https://linear.app/blog/how-we-redesigned-the-linear-ui>)
//!   and "A calmer interface for a product in motion" (2026-03-12,
//!   <https://linear.app/now/behind-the-latest-design-refresh>): limit the
//!   blue "chrome" in the neutral calculations, generate surfaces in LCH with
//!   a contrast input, and let supporting UI recede so hierarchy comes from
//!   brightness rather than size or saturation.
//! - The measured token ladder transcribed into `DESIGN.md` (V1–V4):
//!   Canvas/Void `#08090a`, Carbon `#0f1011`, Surface 2–4 `#141516` /
//!   `#18191a` / `#191a1b`, Hairline `#23252a`, Hairline Strong `#34343a`,
//!   Tertiary `#3e3e44`, Ink `#f7f8f8`, muted `#8a8f98`, and the restrained
//!   lavender-blue accent `#5e6ad2`.
//!
//! No pure `#000`/`#fff` literals, no brand orange, no loud macOS blue.

use vello::peniko::Color;

/// Overall control and layout density. Text sizes remain unchanged so density
/// adjustments do not silently make content harder to read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiDensity {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

impl UiDensity {
    pub const fn scale(self) -> f64 {
        match self {
            Self::Compact => 0.85,
            Self::Standard => 1.0,
            Self::Comfortable => 1.2,
        }
    }
}

/// Semantic colors for Ame's built-in widgets. Apps may return a customized
/// palette from [`crate::app::App::theme`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Density applied to built-in control dimensions and spacing.
    pub density: UiDensity,
    /// Corner radii are theme tokens so dense desktop apps can use compact panels.
    pub panel_radius: f64,
    /// Horizontal inset inside cards and dock panels.
    pub panel_padding_x: f64,
    /// Vertical inset inside cards and dock panels.
    pub panel_padding_y: f64,
    pub control_radius: f64,
    pub input_radius: f64,
    /// Default text sizes in logical pixels, overridable by an Ame theme block.
    pub body_font_size: f32,
    pub title_font_size: f32,
    pub caption_font_size: f32,
    pub background: Color,
    pub surface: Color,
    pub surface_border: Color,
    pub text: Color,
    pub secondary_text: Color,
    pub placeholder_text: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub accent_text: Color,
    pub secondary_button: Color,
    pub secondary_button_hover: Color,
    pub secondary_button_pressed: Color,
    pub secondary_button_text: Color,
    pub destructive_button: Color,
    pub destructive_button_hover: Color,
    pub destructive_button_pressed: Color,
    pub destructive_text: Color,
    pub disabled_button: Color,
    pub disabled_text: Color,
    pub input_background: Color,
    pub input_border: Color,
    pub selection: Color,
    pub focus_ring: Color,
}

impl Theme {
    /// Applies a shared density scale to control insets and corner radii.
    /// Reapplying adjusts from the current density rather than compounding
    /// the scale. Typography is intentionally unchanged.
    pub fn with_density(mut self, density: UiDensity) -> Self {
        let factor = density.scale() / self.density.scale();
        self.panel_padding_x *= factor;
        self.panel_padding_y *= factor;
        self.panel_radius *= factor;
        self.control_radius *= factor;
        self.input_radius *= factor;
        self.density = density;
        self
    }

    /// Calm, light palette for productivity apps and the Ame starter app.
    pub const fn light() -> Self {
        Self {
            density: UiDensity::Standard,
            panel_radius: 12.0,
            panel_padding_x: 24.0,
            panel_padding_y: 18.0,
            control_radius: 8.0,
            input_radius: 8.0,
            body_font_size: 16.0,
            title_font_size: 28.0,
            caption_font_size: 13.0,
            // REQ-528: neutral grays + system blue replace the old warm
            // orange/teal defaults so general-purpose apps stay quiet.
            background: Color::from_rgb8(246, 246, 248),
            surface: Color::from_rgb8(255, 255, 255),
            surface_border: Color::from_rgb8(225, 226, 230),
            text: Color::from_rgb8(28, 30, 36),
            secondary_text: Color::from_rgb8(92, 96, 104),
            placeholder_text: Color::from_rgb8(132, 136, 144),
            accent: Color::from_rgb8(0, 102, 220),
            accent_hover: Color::from_rgb8(0, 88, 192),
            accent_pressed: Color::from_rgb8(0, 72, 160),
            accent_text: Color::from_rgb8(255, 255, 255),
            secondary_button: Color::from_rgb8(238, 240, 244),
            secondary_button_hover: Color::from_rgb8(226, 230, 238),
            secondary_button_pressed: Color::from_rgb8(212, 218, 228),
            secondary_button_text: Color::from_rgb8(38, 48, 66),
            destructive_button: Color::from_rgb8(250, 239, 232),
            destructive_button_hover: Color::from_rgb8(243, 222, 210),
            destructive_button_pressed: Color::from_rgb8(233, 204, 188),
            destructive_text: Color::from_rgb8(160, 77, 54),
            disabled_button: Color::from_rgb8(235, 235, 238),
            disabled_text: Color::from_rgb8(148, 150, 156),
            input_background: Color::from_rgb8(255, 255, 255),
            input_border: Color::from_rgb8(212, 214, 220),
            selection: Color::from_rgba8(0, 102, 220, 60),
            focus_ring: Color::from_rgb8(0, 102, 220),
        }
    }

    /// A restrained dark palette derived from Linear's design-system tokens.
    ///
    /// The neutral ladder is near-black with only a faint blue tint (Linear's
    /// "less chrome in the neutrals" rule) and hierarchy comes from brightness:
    /// Canvas Void `#08090a` → Carbon `#0f1011` → hairline `#23252a` → Ink
    /// `#f7f8f8`. Hairline-thin borders and a four-step surface ladder carry
    /// depth; the single accent is Linear's lavender-blue `#5e6ad2`, quieter
    /// than the rejected macOS `#0a84ff` and never a brand orange. Shells are
    /// softly rounded (12px) while controls stay at 6px.
    pub const fn dark() -> Self {
        Self {
            density: UiDensity::Standard,
            panel_radius: 12.0,
            panel_padding_x: 20.0,
            panel_padding_y: 16.0,
            control_radius: 6.0,
            input_radius: 6.0,
            body_font_size: 13.0,
            title_font_size: 20.0,
            caption_font_size: 11.0,
            // Linear token ladder: tinted near-black neutrals, never #000.
            background: Color::from_rgb8(8, 9, 10),       // #08090a Canvas/Void
            surface: Color::from_rgb8(15, 16, 17),       // #0f1011 Carbon / Surface 1
            surface_border: Color::from_rgb8(35, 37, 42), // #23252a Hairline
            text: Color::from_rgb8(247, 248, 248),       // #f7f8f8 Ink
            secondary_text: Color::from_rgb8(208, 214, 224), // #d0d6e0 secondary
            placeholder_text: Color::from_rgb8(138, 143, 152), // #8a8f98 muted
            accent: Color::from_rgb8(94, 106, 210),      // #5e6ad2 Linear accent
            accent_hover: Color::from_rgb8(111, 123, 221), // #6f7bdd
            accent_pressed: Color::from_rgb8(77, 88, 184), // #4d58b8
            accent_text: Color::from_rgb8(255, 255, 255), // white on #5e6ad2 is 4.7:1
            secondary_button: Color::from_rgb8(25, 26, 27), // #191a1b Surface 4
            secondary_button_hover: Color::from_rgb8(35, 37, 42), // #23252a Hairline
            secondary_button_pressed: Color::from_rgb8(62, 62, 68), // #3e3e44 Tertiary
            secondary_button_text: Color::from_rgb8(208, 214, 224), // #d0d6e0
            // Linear Negative #f34e52 as ink over a restrained dark red fill.
            destructive_button: Color::from_rgb8(59, 35, 38), // #3b2326
            destructive_button_hover: Color::from_rgb8(77, 45, 49), // #4d2d31
            destructive_button_pressed: Color::from_rgb8(94, 55, 59), // #5e373b
            destructive_text: Color::from_rgb8(243, 78, 82), // #f34e52 Negative
            disabled_button: Color::from_rgb8(20, 21, 22), // #141516 Surface 2
            disabled_text: Color::from_rgb8(98, 102, 109), // #62666d tertiary
            input_background: Color::from_rgb8(15, 16, 17), // #0f1011 Carbon
            input_border: Color::from_rgb8(52, 52, 58),   // #34343a Hairline Strong
            selection: Color::from_rgba8(94, 106, 210, 70),
            focus_ring: Color::from_rgb8(94, 106, 210), // #5e6ad2
        }
    }

    /// Creates a palette tuned with a lighter, softer orange accent that
    /// balances vibrancy with contrast, suitable for Kagari and creative apps.
    pub const fn orange_soft() -> Self {
        let mut theme = Self::dark();
        // Softer, balanced coral-orange with high readability
        theme.accent = Color::from_rgb8(245, 130, 68);
        theme.accent_hover = Color::from_rgb8(250, 150, 95);
        theme.accent_pressed = Color::from_rgb8(220, 110, 50);
        theme.accent_text = Color::from_rgb8(20, 20, 24);
        theme.selection = Color::from_rgba8(245, 130, 68, 65);
        theme.focus_ring = Color::from_rgb8(250, 160, 110);
        theme
    }

    /// Reconfigures this theme with a custom accent color, automatically
    /// generating harmonious hover, pressed, selection, and focus states.
    pub fn with_accent(mut self, accent: Color) -> Self {
        let rgba = accent.to_rgba8();
        // Lighten slightly for hover
        let hover_r = rgba.r.saturating_add(22);
        let hover_g = rgba.g.saturating_add(22);
        let hover_b = rgba.b.saturating_add(22);
        // Darken slightly for pressed
        let press_r = rgba.r.saturating_sub(25);
        let press_g = rgba.g.saturating_sub(25);
        let press_b = rgba.b.saturating_sub(25);

        self.accent = accent;
        self.accent_hover = Color::from_rgb8(hover_r, hover_g, hover_b);
        self.accent_pressed = Color::from_rgb8(press_r, press_g, press_b);
        self.selection = Color::from_rgba8(rgba.r, rgba.g, rgba.b, 70);
        self.focus_ring = Color::from_rgb8(hover_r, hover_g, hover_b);

        // Adjust text contrast against the accent
        let luminance = 0.299 * (rgba.r as f64) + 0.587 * (rgba.g as f64) + 0.114 * (rgba.b as f64);
        self.accent_text = if luminance > 140.0 {
            Color::from_rgb8(20, 24, 28)
        } else {
            Color::from_rgb8(255, 255, 255)
        };
        self
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

#[cfg(test)]
mod default_palette_tests {
    use super::*;

    /// REQ-528 + Linear-derived dark palette: the shipped dark palette is a
    /// tinted near-black neutral ladder with one restrained lavender-blue
    /// accent; light stays unchanged. Brand oranges remain available via
    /// `orange_soft()` and `.with_accent(...)`, so this only pins the shipped
    /// defaults.
    #[test]
    fn default_themes_use_tinted_surfaces_and_linear_accent() {
        for theme in [Theme::dark(), Theme::light()] {
            let accent = theme.accent;
            // Blue-dominant accent: blue channel clearly exceeds red.
            let [red, _, blue, _] = accent.components;
            assert!(blue > red + 0.3, "accent must be blue-family: {accent:?}");
            assert!(theme.accent != theme.background);
            assert!(theme.surface != theme.accent);
            assert!(theme.accent_text != theme.accent);
        }

        let dark = Theme::dark();
        assert_eq!(dark.background, Color::from_rgb8(8, 9, 10));
        assert_eq!(dark.surface, Color::from_rgb8(15, 16, 17));
        assert_eq!(dark.surface_border, Color::from_rgb8(35, 37, 42));
        assert_eq!(dark.text, Color::from_rgb8(247, 248, 248));
        assert_eq!(dark.secondary_text, Color::from_rgb8(208, 214, 224));
        assert_eq!(dark.accent, Color::from_rgb8(94, 106, 210));
        assert_eq!(dark.input_border, Color::from_rgb8(52, 52, 58));
        assert_eq!(dark.panel_radius, 12.0);
        assert_eq!(dark.control_radius, 6.0);
        assert_eq!(dark.input_radius, 6.0);
        assert_eq!(Theme::orange_soft().accent, Color::from_rgb8(245, 130, 68));
    }
}
