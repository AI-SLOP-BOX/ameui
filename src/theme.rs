//! Semantic color palettes shared by the built-in renderer.
//!
//! Both built-in palettes derive their neutral ladders from the **Linear design
//! system**, not from any of our own projects, while the default accent is a
//! modern azure-blue (`#02A5E7` dark, `#0277B5` light) that moves beyond the
//! flat indigo primary buttons. [`Theme::dark`] uses Linear's near-black token
//! ladder; [`Theme::light`] uses Linear's *inverse* tokens — a near-white
//! canvas, surfaces one step down in brightness, light hairlines. Attribution:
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
//!   Tertiary `#3e3e44`, Ink `#f7f8f8`, muted `#8a8f98`.
//! - Linear's published light / inverse tokens (`DESIGN.md` and the product
//!   light theme): inverse-canvas `#ffffff`, inverse-surface-1 `#f5f6f6`,
//!   surface 2 `#f6f7f7` / `#e6e8eb`, light hairline `#e2e4e9`, focus/input
//!   border `#c9cdd6`, ink `#111318`, ink-tertiary `#62666d`, muted `#8a8f98`.
//!
//! The dark ladder avoids pure `#000`; the light inverse-canvas is intentionally
//! near-white `#ffffff`. Neither mode uses a brand orange or a loud macOS blue.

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

#[path = "theme_typography.rs"]
pub mod typography;
pub use typography::{OpticalTypography, TABULAR_NUMS_TAG, contains_cjk, is_numeric_readout};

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
    /// Underline color for active/default IME preedit text.
    pub ime_underline: Color,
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

    /// Extracts a dominant accent color from `rgba` pixel bytes and sets
    /// `accent`, `accent_hover`, `accent_pressed`, `focus_ring`, and WCAG-readable
    /// `accent_text`.
    pub fn with_adaptive_accent_from_rgba(mut self, rgba: &[u8]) -> Self {
        let swatches = crate::color_quantize::extract_dominant_palette(rgba, 4);
        let Some(top) = swatches.first() else {
            return self;
        };
        let [r, g, b] = top.rgb;
        self.accent = Color::from_rgb8(r, g, b);
        self.accent_hover = Color::from_rgb8(
            r.saturating_add(16),
            g.saturating_add(16),
            b.saturating_add(16),
        );
        self.accent_pressed = Color::from_rgb8(
            r.saturating_sub(18),
            g.saturating_sub(18),
            b.saturating_sub(18),
        );
        self.focus_ring = Color::from_rgba8(r, g, b, 180);
        self.selection = Color::from_rgba8(r, g, b, 72);
        let fg = crate::color_wheel::best_readable_foreground(
            crate::color_wheel::RgbColor::from_u8(r, g, b),
        )
        .to_u8();
        self.accent_text = Color::from_rgb8(fg[0], fg[1], fg[2]);
        self
    }

    /// Calm, light palette for productivity apps and the Ame starter app.
    ///
    /// Linear's inverse tokens: a near-white canvas with surfaces one step
    /// down in brightness, light hairlines, and a modern azure-blue accent
    /// matching [`Theme::dark`]'s hue family.
    /// Typography, radii, and panel padding are shared with the dark preset so
    /// toggling themes never changes layout; only colour changes with mode.
    pub const fn light() -> Self {
        Self {
            density: UiDensity::Standard,
            // Same 14/8/8 radius ladder and padding as dark for cross-mode consistency.
            panel_radius: 14.0,
            panel_padding_x: crate::design_defaults::PANEL_PADDING.0,
            panel_padding_y: crate::design_defaults::PANEL_PADDING.1,
            control_radius: 8.0,
            input_radius: 8.0,
            body_font_size: crate::design_defaults::BODY_FONT_SIZE,
            title_font_size: crate::design_defaults::TITLE_FONT_SIZE,
            caption_font_size: crate::design_defaults::CAPTION_FONT_SIZE,
            // OpenCode-inspired alabaster light ladder: soft off-white canvas,
            // crisp elevated white surfaces, and quiet hairlines.
            background: Color::from_rgb8(248, 249, 250), // #f8f9fa soft canvas
            surface: Color::from_rgb8(255, 255, 255),    // #ffffff elevated surface
            surface_border: Color::from_rgba8(0, 0, 0, 23), // black @ ~9% translucent hairline (#600)
            text: Color::from_rgb8(20, 24, 31),             // #14181f obsidian ink
            secondary_text: Color::from_rgb8(95, 102, 114), // #5f6672 muted secondary
            placeholder_text: Color::from_rgb8(111, 118, 129), // #6f7681 (4.58:1 AA on white)
            accent: Color::from_rgb8(2, 119, 181), // #0277b5 azure-blue accent fill (4.87:1 AA)
            accent_hover: Color::from_rgb8(1, 103, 158), // #01679e (6.11:1)
            accent_pressed: Color::from_rgb8(1, 87, 135), // #015787 (7.74:1)
            accent_text: Color::from_rgb8(255, 255, 255), // #ffffff crisp ink on accent
            secondary_button: Color::from_rgb8(216, 220, 226), // #d8dce2 separates from white surface (1.38:1)
            secondary_button_hover: Color::from_rgb8(203, 208, 216), // #cbd0d8 (1.55:1)
            secondary_button_pressed: Color::from_rgb8(190, 197, 207), // #bec5cf (1.74:1)
            secondary_button_text: Color::from_rgb8(29, 32, 38), // #1d2026
            destructive_button: Color::from_rgb8(253, 236, 238), // #fdecee faint red wash
            destructive_button_hover: Color::from_rgb8(251, 220, 224), // #fbdce0
            destructive_button_pressed: Color::from_rgb8(247, 201, 207), // #f7c9cf
            destructive_text: Color::from_rgb8(176, 31, 40), // #b01f28 (>= 4.5:1 AA across states)
            disabled_button: Color::from_rgb8(238, 240, 242), // #eef0f2
            disabled_text: Color::from_rgb8(138, 143, 152),  // #8a8f98 muted
            input_background: Color::from_rgb8(255, 255, 255), // #ffffff on canvas
            input_border: Color::from_rgba8(0, 0, 0, 48),    // black @ ~19% translucent input edge
            selection: Color::from_rgba8(2, 119, 181, 51),
            focus_ring: Color::from_rgb8(2, 119, 181), // #0277b5 matches primary accent
            ime_underline: Color::from_rgb8(82, 88, 102), // #525866 neutral slate
        }
    }

    /// A restrained dark palette derived from Linear's design-system tokens.
    ///
    /// The neutral ladder is near-black with only a faint blue tint (Linear's
    /// "less chrome in the neutrals" rule) and hierarchy comes from brightness:
    /// Canvas Void `#08090a` → Carbon `#0f1011` → hairline `#23252a` → Ink
    /// `#f7f8f8`. Hairline-thin borders and a four-step surface ladder carry
    /// depth; the default accent is a crisp azure-blue `#02A5E7` with dark ink,
    /// quieter than the rejected macOS `#0a84ff` and never a brand orange.
    /// Shells are softly rounded (14px) while controls stay at 8px.
    pub const fn dark() -> Self {
        Self {
            density: UiDensity::Standard,
            panel_radius: 14.0,
            panel_padding_x: crate::design_defaults::PANEL_PADDING.0,
            panel_padding_y: crate::design_defaults::PANEL_PADDING.1,
            control_radius: 8.0,
            input_radius: 8.0,
            body_font_size: crate::design_defaults::BODY_FONT_SIZE,
            title_font_size: crate::design_defaults::TITLE_FONT_SIZE,
            caption_font_size: crate::design_defaults::CAPTION_FONT_SIZE,
            // OpenCode-inspired obsidian token ladder: near-black cool charcoal,
            // clear surface elevation, and whisper-quiet hairlines.
            background: Color::from_rgb8(13, 17, 22), // #0d1116 canvas
            surface: Color::from_rgb8(26, 30, 37),    // #1a1e25 lifted surface
            surface_border: Color::from_rgba8(255, 255, 255, 33), // white @ ~13% translucent hairline (#600)
            text: Color::from_rgb8(230, 232, 236),                // #e6e8ec crisp ink
            secondary_text: Color::from_rgb8(155, 161, 169),      // #9ba1a9 muted secondary
            placeholder_text: Color::from_rgb8(130, 133, 143), // #82858f (4.74:1 AA on input field)
            accent: Color::from_rgb8(2, 165, 231), // #02a5e7 azure-blue accent (6.74:1 AA with dark ink)
            accent_hover: Color::from_rgb8(47, 184, 238), // #2fb8ee (8.24:1 AA)
            accent_pressed: Color::from_rgb8(1, 142, 197), // #018ec5 (5.09:1 AA)
            accent_text: Color::from_rgb8(6, 19, 28), // #06131c crisp dark ink on bright accent
            secondary_button: Color::from_rgb8(50, 54, 64), // #323640 distinct from surface #1a1e25
            secondary_button_hover: Color::from_rgb8(59, 64, 75), // #3b404b
            secondary_button_pressed: Color::from_rgb8(69, 74, 87), // #454a57
            secondary_button_text: Color::from_rgb8(230, 234, 240), // #e6eaf0
            // Restrained dark red fill with AA-compliant coral-red ink across all states.
            destructive_button: Color::from_rgb8(59, 35, 38), // #3b2326
            destructive_button_hover: Color::from_rgb8(77, 45, 49), // #4d2d31
            destructive_button_pressed: Color::from_rgb8(94, 55, 59), // #5e373b
            destructive_text: Color::from_rgb8(255, 148, 152), // #ff9498 (>= 4.5:1 AA across states)
            disabled_button: Color::from_rgb8(20, 21, 22),     // #141516 Surface 2
            disabled_text: Color::from_rgb8(98, 102, 109),     // #62666d tertiary
            input_background: Color::from_rgb8(22, 26, 32),    // #161a20 inset field
            input_border: Color::from_rgba8(255, 255, 255, 64), // white @ ~25% translucent input edge
            selection: Color::from_rgba8(2, 165, 231, 72),
            focus_ring: Color::from_rgb8(2, 165, 231), // #02a5e7 matches primary accent
            ime_underline: Color::from_rgb8(180, 186, 198), // #b4bac6 neutral slate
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
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        let luminance =
            0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b);
        let contrast_with_white = 1.05 / (luminance + 0.05);
        let contrast_with_black = (luminance + 0.05) / 0.05;
        let dark_text = contrast_with_black >= contrast_with_white;
        // Shift hover/pressed away from the foreground text so AA contrast holds.
        let (hover_r, hover_g, hover_b, press_r, press_g, press_b) = if dark_text {
            (
                rgba.r.saturating_add(14),
                rgba.g.saturating_add(14),
                rgba.b.saturating_add(14),
                rgba.r.saturating_sub(18),
                rgba.g.saturating_sub(18),
                rgba.b.saturating_sub(18),
            )
        } else {
            (
                rgba.r.saturating_sub(16),
                rgba.g.saturating_sub(16),
                rgba.b.saturating_sub(16),
                rgba.r.saturating_sub(32),
                rgba.g.saturating_sub(32),
                rgba.b.saturating_sub(32),
            )
        };

        self.accent = accent;
        self.accent_hover = Color::from_rgb8(hover_r, hover_g, hover_b);
        self.accent_pressed = Color::from_rgb8(press_r, press_g, press_b);
        self.selection = Color::from_rgba8(rgba.r, rgba.g, rgba.b, 70);
        self.focus_ring = accent;
        self.accent_text = if dark_text {
            Color::from_rgb8(20, 24, 28)
        } else {
            Color::from_rgb8(255, 255, 255)
        };
        self
    }

    /// Adapts a light-mode (possibly customized) theme to dark mode while
    /// preserving mode-independent tokens (density, radii, paddings, font
    /// sizes) and any customized accent/selection/focus_ring overrides.
    pub fn adapt_light_to_dark(&self) -> Self {
        let mut dark = Self::dark().with_density(self.density);
        let mut light_ref = Self::light().with_density(self.density);
        dark.body_font_size = self.body_font_size;
        dark.title_font_size = self.title_font_size;
        dark.caption_font_size = self.caption_font_size;
        if self.panel_radius != light_ref.panel_radius {
            dark.panel_radius = self.panel_radius;
        }
        if self.panel_padding_x != light_ref.panel_padding_x {
            dark.panel_padding_x = self.panel_padding_x;
        }
        if self.panel_padding_y != light_ref.panel_padding_y {
            dark.panel_padding_y = self.panel_padding_y;
        }
        if self.control_radius != light_ref.control_radius {
            dark.control_radius = self.control_radius;
        }
        if self.input_radius != light_ref.input_radius {
            dark.input_radius = self.input_radius;
        }
        if self.accent != light_ref.accent {
            dark = dark.with_accent(self.accent);
            light_ref = light_ref.with_accent(self.accent);
        }
        if self.accent_hover != light_ref.accent_hover {
            dark.accent_hover = self.accent_hover;
        }
        if self.accent_pressed != light_ref.accent_pressed {
            dark.accent_pressed = self.accent_pressed;
        }
        if self.accent_text != light_ref.accent_text {
            dark.accent_text = self.accent_text;
        }
        if self.selection != light_ref.selection {
            dark.selection = self.selection;
        }
        if self.focus_ring != light_ref.focus_ring {
            dark.focus_ring = self.focus_ring;
        }
        dark
    }
    pub fn to_json(&self) -> serde_json::Value {
        let density = match self.density {
            UiDensity::Compact => "compact",
            UiDensity::Standard => "standard",
            UiDensity::Comfortable => "comfortable",
        };
        serde_json::json!({
            "density": density,
            "panel_radius": self.panel_radius,
            "panel_padding_x": self.panel_padding_x,
            "panel_padding_y": self.panel_padding_y,
            "control_radius": self.control_radius,
            "input_radius": self.input_radius,
            "body_font_size": self.body_font_size,
            "title_font_size": self.title_font_size,
            "caption_font_size": self.caption_font_size,
            "background": color_to_json(self.background),
            "surface": color_to_json(self.surface),
            "surface_border": color_to_json(self.surface_border),
            "text": color_to_json(self.text),
            "secondary_text": color_to_json(self.secondary_text),
            "placeholder_text": color_to_json(self.placeholder_text),
            "accent": color_to_json(self.accent),
            "accent_hover": color_to_json(self.accent_hover),
            "accent_pressed": color_to_json(self.accent_pressed),
            "accent_text": color_to_json(self.accent_text),
            "secondary_button": color_to_json(self.secondary_button),
            "secondary_button_hover": color_to_json(self.secondary_button_hover),
            "secondary_button_pressed": color_to_json(self.secondary_button_pressed),
            "secondary_button_text": color_to_json(self.secondary_button_text),
            "destructive_button": color_to_json(self.destructive_button),
            "destructive_button_hover": color_to_json(self.destructive_button_hover),
            "destructive_button_pressed": color_to_json(self.destructive_button_pressed),
            "destructive_text": color_to_json(self.destructive_text),
            "disabled_button": color_to_json(self.disabled_button),
            "disabled_text": color_to_json(self.disabled_text),
            "input_background": color_to_json(self.input_background),
            "input_border": color_to_json(self.input_border),
            "selection": color_to_json(self.selection),
            "focus_ring": color_to_json(self.focus_ring),
            "ime_underline": color_to_json(self.ime_underline),
        })
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let density = match v.get("density")?.as_str()? {
            "compact" => UiDensity::Compact,
            "comfortable" => UiDensity::Comfortable,
            _ => UiDensity::Standard,
        };
        Some(Self {
            density,
            panel_radius: v.get("panel_radius")?.as_f64()?,
            panel_padding_x: v.get("panel_padding_x")?.as_f64()?,
            panel_padding_y: v.get("panel_padding_y")?.as_f64()?,
            control_radius: v.get("control_radius")?.as_f64()?,
            input_radius: v.get("input_radius")?.as_f64()?,
            body_font_size: v.get("body_font_size")?.as_f64()? as f32,
            title_font_size: v.get("title_font_size")?.as_f64()? as f32,
            caption_font_size: v.get("caption_font_size")?.as_f64()? as f32,
            background: color_from_json(v.get("background")?)?,
            surface: color_from_json(v.get("surface")?)?,
            surface_border: color_from_json(v.get("surface_border")?)?,
            text: color_from_json(v.get("text")?)?,
            secondary_text: color_from_json(v.get("secondary_text")?)?,
            placeholder_text: color_from_json(v.get("placeholder_text")?)?,
            accent: color_from_json(v.get("accent")?)?,
            accent_hover: color_from_json(v.get("accent_hover")?)?,
            accent_pressed: color_from_json(v.get("accent_pressed")?)?,
            accent_text: color_from_json(v.get("accent_text")?)?,
            secondary_button: color_from_json(v.get("secondary_button")?)?,
            secondary_button_hover: color_from_json(v.get("secondary_button_hover")?)?,
            secondary_button_pressed: color_from_json(v.get("secondary_button_pressed")?)?,
            secondary_button_text: color_from_json(v.get("secondary_button_text")?)?,
            destructive_button: color_from_json(v.get("destructive_button")?)?,
            destructive_button_hover: color_from_json(v.get("destructive_button_hover")?)?,
            destructive_button_pressed: color_from_json(v.get("destructive_button_pressed")?)?,
            destructive_text: color_from_json(v.get("destructive_text")?)?,
            disabled_button: color_from_json(v.get("disabled_button")?)?,
            disabled_text: color_from_json(v.get("disabled_text")?)?,
            input_background: color_from_json(v.get("input_background")?)?,
            input_border: color_from_json(v.get("input_border")?)?,
            selection: color_from_json(v.get("selection")?)?,
            focus_ring: color_from_json(v.get("focus_ring")?)?,
            ime_underline: v
                .get("ime_underline")
                .and_then(color_from_json)
                .unwrap_or(color_from_json(v.get("text")?)?),
        })
    }

    /// Read a semantic color by its design-token name.
    ///
    /// Token names are the same lowercase snake_case field names exposed by
    /// [`Theme::to_json`], so a token set can bind `"accent"` or `"surface"`
    /// without a second lookup table.
    pub fn token_color(&self, name: &str) -> Option<Color> {
        Some(match name {
            "background" => self.background,
            "surface" => self.surface,
            "surface_border" => self.surface_border,
            "text" => self.text,
            "secondary_text" => self.secondary_text,
            "placeholder_text" => self.placeholder_text,
            "accent" => self.accent,
            "accent_hover" => self.accent_hover,
            "accent_pressed" => self.accent_pressed,
            "accent_text" => self.accent_text,
            "secondary_button" => self.secondary_button,
            "secondary_button_hover" => self.secondary_button_hover,
            "secondary_button_pressed" => self.secondary_button_pressed,
            "secondary_button_text" => self.secondary_button_text,
            "destructive_button" => self.destructive_button,
            "destructive_button_hover" => self.destructive_button_hover,
            "destructive_button_pressed" => self.destructive_button_pressed,
            "destructive_text" => self.destructive_text,
            "disabled_button" => self.disabled_button,
            "disabled_text" => self.disabled_text,
            "input_background" => self.input_background,
            "input_border" => self.input_border,
            "selection" => self.selection,
            "focus_ring" => self.focus_ring,
            "ime_underline" => self.ime_underline,
            _ => return None,
        })
    }

    /// Override a semantic color by design-token name. Returns `false` when
    /// `name` is not a color token.
    pub fn set_token_color(&mut self, name: &str, color: Color) -> bool {
        let field = match name {
            "background" => &mut self.background,
            "surface" => &mut self.surface,
            "surface_border" => &mut self.surface_border,
            "text" => &mut self.text,
            "secondary_text" => &mut self.secondary_text,
            "placeholder_text" => &mut self.placeholder_text,
            "accent" => &mut self.accent,
            "accent_hover" => &mut self.accent_hover,
            "accent_pressed" => &mut self.accent_pressed,
            "accent_text" => &mut self.accent_text,
            "secondary_button" => &mut self.secondary_button,
            "secondary_button_hover" => &mut self.secondary_button_hover,
            "secondary_button_pressed" => &mut self.secondary_button_pressed,
            "secondary_button_text" => &mut self.secondary_button_text,
            "destructive_button" => &mut self.destructive_button,
            "destructive_button_hover" => &mut self.destructive_button_hover,
            "destructive_button_pressed" => &mut self.destructive_button_pressed,
            "destructive_text" => &mut self.destructive_text,
            "disabled_button" => &mut self.disabled_button,
            "disabled_text" => &mut self.disabled_text,
            "input_background" => &mut self.input_background,
            "input_border" => &mut self.input_border,
            "selection" => &mut self.selection,
            "focus_ring" => &mut self.focus_ring,
            "ime_underline" => &mut self.ime_underline,
            _ => return false,
        };
        *field = color;
        true
    }

    /// Read a numeric design token (radius, padding, or font size).
    pub fn token_number(&self, name: &str) -> Option<f64> {
        Some(match name {
            "panel_radius" => self.panel_radius,
            "panel_padding_x" => self.panel_padding_x,
            "panel_padding_y" => self.panel_padding_y,
            "control_radius" => self.control_radius,
            "input_radius" => self.input_radius,
            "body_font_size" => f64::from(self.body_font_size),
            "title_font_size" => f64::from(self.title_font_size),
            "caption_font_size" => f64::from(self.caption_font_size),
            _ => return None,
        })
    }

    /// Override a numeric design token. Returns `false` for unknown names.
    pub fn set_token_number(&mut self, name: &str, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let value = value.max(0.0);
        let field = match name {
            "panel_radius" => &mut self.panel_radius,
            "panel_padding_x" => &mut self.panel_padding_x,
            "panel_padding_y" => &mut self.panel_padding_y,
            "control_radius" => &mut self.control_radius,
            "input_radius" => &mut self.input_radius,
            "body_font_size" => {
                self.body_font_size = value as f32;
                return true;
            }
            "title_font_size" => {
                self.title_font_size = value as f32;
                return true;
            }
            "caption_font_size" => {
                self.caption_font_size = value as f32;
                return true;
            }
            _ => return false,
        };
        *field = value;
        true
    }

    /// Names of every semantic color token in declaration order.
    pub const COLOR_TOKEN_NAMES: &'static [&'static str] = &[
        "background",
        "surface",
        "surface_border",
        "text",
        "secondary_text",
        "placeholder_text",
        "accent",
        "accent_hover",
        "accent_pressed",
        "accent_text",
        "secondary_button",
        "secondary_button_hover",
        "secondary_button_pressed",
        "secondary_button_text",
        "destructive_button",
        "destructive_button_hover",
        "destructive_button_pressed",
        "destructive_text",
        "disabled_button",
        "disabled_text",
        "input_background",
        "input_border",
        "selection",
        "focus_ring",
        "ime_underline",
    ];

    /// Names of every numeric design token in declaration order.
    pub const NUMBER_TOKEN_NAMES: &'static [&'static str] = &[
        "panel_radius",
        "panel_padding_x",
        "panel_padding_y",
        "control_radius",
        "input_radius",
        "body_font_size",
        "title_font_size",
        "caption_font_size",
    ];
}

fn color_to_json(c: Color) -> serde_json::Value {
    let rgba = c.to_rgba8();
    serde_json::json!([rgba.r, rgba.g, rgba.b, rgba.a])
}

fn color_from_json(v: &serde_json::Value) -> Option<Color> {
    let arr = v.as_array()?;
    if arr.len() != 4 {
        return None;
    }
    Some(Color::from_rgba8(
        u8::try_from(arr[0].as_u64()?).ok()?,
        u8::try_from(arr[1].as_u64()?).ok()?,
        u8::try_from(arr[2].as_u64()?).ok()?,
        u8::try_from(arr[3].as_u64()?).ok()?,
    ))
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

#[cfg(test)]
mod default_palette_tests {
    use super::*;

    /// REQ-528 + Linear-derived neutral ladders: dark is a tinted near-black
    /// ladder and light is its inverse-token near-white counterpart, both with
    /// the modern azure-blue primary accent. Brand oranges remain available
    /// via `orange_soft()` and `.with_accent(...)`, so this only pins the
    /// shipped defaults.
    #[test]
    fn default_themes_use_tinted_surfaces_and_modern_accent() {
        for theme in [Theme::dark(), Theme::light()] {
            assert!(theme.accent != theme.background);
            assert!(theme.surface != theme.accent);
            assert!(theme.accent_text != theme.accent);
        }

        let dark = Theme::dark();
        assert_eq!(dark.background, Color::from_rgb8(13, 17, 22));
        assert_eq!(dark.surface, Color::from_rgb8(26, 30, 37));
        assert_eq!(dark.surface_border, Color::from_rgba8(255, 255, 255, 33));
        assert_eq!(dark.text, Color::from_rgb8(230, 232, 236));
        assert_eq!(dark.secondary_text, Color::from_rgb8(155, 161, 169));
        assert_eq!(dark.accent, Color::from_rgb8(2, 165, 231));
        assert_eq!(dark.accent_text, Color::from_rgb8(6, 19, 28));
        assert_eq!(Theme::light().accent, Color::from_rgb8(2, 119, 181));
        assert_eq!(Theme::light().background, Color::from_rgb8(248, 249, 250));
        assert_eq!(Theme::light().surface, Color::from_rgb8(255, 255, 255));
        assert_eq!(
            Theme::light().surface_border,
            Color::from_rgba8(0, 0, 0, 23)
        );
        assert_eq!(Theme::light().input_border, Color::from_rgba8(0, 0, 0, 48));
        assert_eq!(dark.input_border, Color::from_rgba8(255, 255, 255, 64));
        assert_eq!(dark.panel_radius, 14.0);
        assert_eq!(dark.control_radius, 8.0);
        assert_eq!(dark.input_radius, 8.0);
        assert_eq!(Theme::orange_soft().accent, Color::from_rgb8(245, 130, 68));
    }

    #[test]
    fn light_and_dark_share_layout_metrics() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_eq!(light.panel_padding_x, dark.panel_padding_x);
        assert_eq!(light.panel_padding_y, dark.panel_padding_y);
        assert_eq!(light.panel_radius, dark.panel_radius);
        assert_eq!(light.control_radius, dark.control_radius);
        assert_eq!(light.input_radius, dark.input_radius);
    }

    fn rgb_f32(color: Color) -> [f32; 3] {
        let [r, g, b, _] = color.to_rgba8().to_u8_array();
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ]
    }

    fn contrast(a: Color, b: Color) -> f64 {
        crate::oklch::contrast_ratio(rgb_f32(a), rgb_f32(b))
    }

    fn builtin_themes() -> [(&'static str, Theme); 3] {
        [
            ("dark", Theme::dark()),
            ("light", Theme::light()),
            ("orange_soft", Theme::orange_soft()),
        ]
    }

    fn composite(overlay: Color, backdrop: Color) -> Color {
        let fg = overlay.to_rgba8();
        let bg = backdrop.to_rgba8();
        let alpha = f64::from(fg.a) / 255.0;
        let mix = |f: u8, b: u8| -> u8 {
            (f64::from(f) * alpha + f64::from(b) * (1.0 - alpha))
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color::from_rgb8(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
    }

    #[test]
    fn default_primary_button_text_meets_aa_in_every_state() {
        for (name, theme) in builtin_themes() {
            for (state, background) in [
                ("rest", theme.accent),
                ("hover", theme.accent_hover),
                ("pressed", theme.accent_pressed),
            ] {
                let ratio = contrast(theme.accent_text, background);
                assert!(
                    ratio >= 4.5,
                    "{name} accent_text on {state} accent must meet AA: {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn secondary_button_separates_from_surface() {
        for (name, theme) in builtin_themes() {
            let rest = contrast(theme.secondary_button, theme.surface);
            let hover = contrast(theme.secondary_button_hover, theme.surface);
            let pressed = contrast(theme.secondary_button_pressed, theme.surface);
            assert!(
                rest >= 1.3,
                "{name} secondary button vs surface: {rest:.2}"
            );
            assert!(
                hover > rest,
                "{name} hover must lift further: {hover:.2} > {rest:.2}"
            );
            assert!(
                pressed > hover,
                "{name} pressed must remain visible: {pressed:.2} > {hover:.2}"
            );
            for state in [
                theme.secondary_button,
                theme.secondary_button_hover,
                theme.secondary_button_pressed,
            ] {
                assert!(
                    contrast(theme.secondary_button_text, state) >= 4.5,
                    "{name} secondary button text must meet AA on every state"
                );
            }
        }
    }

    #[test]
    fn placeholder_text_meets_aa_on_input_field() {
        for (name, theme) in builtin_themes() {
            let ratio = contrast(theme.placeholder_text, theme.input_background);
            assert!(
                ratio >= 4.5,
                "{name} placeholder on input field: {ratio:.2}"
            );
        }
    }

    #[test]
    fn destructive_button_text_meets_aa_in_every_state() {
        for (name, theme) in builtin_themes() {
            for (state, background) in [
                ("rest", theme.destructive_button),
                ("hover", theme.destructive_button_hover),
                ("pressed", theme.destructive_button_pressed),
            ] {
                let ratio = contrast(theme.destructive_text, background);
                assert!(
                    ratio >= 4.5,
                    "{name} destructive_text on {state} surface must meet AA: {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn input_field_borders_are_clearly_visible() {
        let dark = Theme::dark();
        let dark_edge = composite(dark.input_border, dark.surface);
        let dark_ratio = contrast(dark_edge, dark.surface);
        assert!(
            dark_ratio >= 2.0,
            "dark input border against surface: {dark_ratio:.2}"
        );

        let light = Theme::light();
        let light_edge = composite(light.input_border, light.surface);
        let light_ratio = contrast(light_edge, light.surface);
        assert!(
            light_ratio >= 1.5,
            "light input border against surface: {light_ratio:.2}"
        );
    }
}

#[cfg(test)]
mod adaptive_theme_tests {
    use super::*;

    #[test]
    fn adaptive_accent_picks_dominant_color_and_readable_foreground() {
        let mut rgba = Vec::new();
        for _ in 0..16 {
            rgba.extend_from_slice(&[240, 220, 40, 255]);
        }
        let themed = Theme::dark().with_adaptive_accent_from_rgba(&rgba);
        assert_eq!(themed.accent, Color::from_rgb8(240, 220, 40));
        assert_eq!(themed.accent_text, Color::from_rgb8(0, 0, 0));
    }

    #[test]
    fn color_from_json_rejects_out_of_range_channels() {
        assert_eq!(
            color_from_json(&serde_json::json!([10, 20, 30, 255])),
            Some(Color::from_rgba8(10, 20, 30, 255))
        );
        assert_eq!(color_from_json(&serde_json::json!([256, 0, 0, 255])), None);
        assert_eq!(color_from_json(&serde_json::json!([0, 300, 0, 255])), None);
        assert_eq!(color_from_json(&serde_json::json!([0, 0, 999, 255])), None);
        assert_eq!(color_from_json(&serde_json::json!([0, 0, 0, 256])), None);
    }
}

/// Semantic control role for unified interactive state resolution (`#612`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractiveRole {
    /// Accent-filled primary buttons and active toggles/sliders.
    Primary,
    /// Neutral secondary buttons, rows, and list items.
    Secondary,
    /// Destructive action buttons.
    Destructive,
    /// Text inputs and editable fields.
    Input,
}

/// Unified interactive control states shared across buttons, rows, inputs, toggles, and sliders (`#612`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractiveState {
    Rest,
    Hover,
    Pressed,
    Focused,
    Disabled,
}

/// Resolved visual tokens, elevation shift, and transition timing for an [`InteractiveState`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractiveStateStyle {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    /// Subtle vertical elevation offset in logical pixels (positive raises, negative depresses).
    pub elevation_delta: f32,
    /// Shared transition duration in milliseconds (aligned with `MotionTokens::shared()`).
    pub transition_ms: u64,
}

impl Theme {
    /// Resolve unified hover/press/focus/disabled surface, border, elevation, and timing tokens
    /// for primary accent controls (`#612`).
    pub const fn interactive_state_style(&self, state: InteractiveState) -> InteractiveStateStyle {
        self.interactive_state_style_for(InteractiveRole::Primary, state)
    }

    /// Resolve unified hover/press/focus/disabled tokens for any built-in control role (`#612`).
    pub const fn interactive_state_style_for(
        &self,
        role: InteractiveRole,
        state: InteractiveState,
    ) -> InteractiveStateStyle {
        let (elevation_delta, transition_ms) = match state {
            InteractiveState::Rest => (0.0, 140),
            InteractiveState::Hover => (1.0, 140),
            InteractiveState::Pressed => (-1.0, 70),
            InteractiveState::Focused => (1.0, 140),
            InteractiveState::Disabled => (0.0, 0),
        };
        if matches!(state, InteractiveState::Disabled) {
            return InteractiveStateStyle {
                background: self.disabled_button,
                foreground: self.disabled_text,
                border: self.surface_border,
                elevation_delta,
                transition_ms,
            };
        }
        let border = if matches!(state, InteractiveState::Focused) {
            self.focus_ring
        } else if matches!(role, InteractiveRole::Input) {
            self.input_border
        } else {
            self.surface_border
        };
        let (background, foreground) = match role {
            InteractiveRole::Primary => {
                let bg = match state {
                    InteractiveState::Hover => self.accent_hover,
                    InteractiveState::Pressed => self.accent_pressed,
                    InteractiveState::Rest
                    | InteractiveState::Focused
                    | InteractiveState::Disabled => self.accent,
                };
                (bg, self.accent_text)
            }
            InteractiveRole::Secondary => {
                let bg = match state {
                    InteractiveState::Hover => self.secondary_button_hover,
                    InteractiveState::Pressed => self.secondary_button_pressed,
                    InteractiveState::Rest
                    | InteractiveState::Focused
                    | InteractiveState::Disabled => self.secondary_button,
                };
                (bg, self.secondary_button_text)
            }
            InteractiveRole::Destructive => {
                let bg = match state {
                    InteractiveState::Hover => self.destructive_button_hover,
                    InteractiveState::Pressed => self.destructive_button_pressed,
                    InteractiveState::Rest
                    | InteractiveState::Focused
                    | InteractiveState::Disabled => self.destructive_button,
                };
                (bg, self.destructive_text)
            }
            InteractiveRole::Input => {
                let bg = match state {
                    InteractiveState::Hover | InteractiveState::Pressed => self.surface,
                    InteractiveState::Rest
                    | InteractiveState::Focused
                    | InteractiveState::Disabled => self.input_background,
                };
                (bg, self.text)
            }
        };
        InteractiveStateStyle {
            background,
            foreground,
            border,
            elevation_delta,
            transition_ms,
        }
    }
}

/// Resolved title-bar / header colors distinguishing focused vs unfocused windows (`#737`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleBarStyle {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub is_focused: bool,
}

impl Theme {
    /// Resolve title-bar colors for the active window focus state (`#737`).
    pub const fn title_bar_style(&self, window_focused: bool) -> TitleBarStyle {
        if window_focused {
            TitleBarStyle {
                background: self.surface,
                foreground: self.text,
                border: self.surface_border,
                is_focused: true,
            }
        } else {
            TitleBarStyle {
                background: self.background,
                foreground: self.secondary_text,
                border: self.input_border,
                is_focused: false,
            }
        }
    }
}

#[cfg(test)]
mod title_bar_focus_tests {
    use super::*;

    #[test]
    fn dark_and_light_themes_distinguish_unfocused_title_bar() {
        for theme in [Theme::dark(), Theme::light()] {
            let focused = theme.title_bar_style(true);
            let unfocused = theme.title_bar_style(false);
            assert!(focused.is_focused);
            assert!(!unfocused.is_focused);
            assert_ne!(focused.background, unfocused.background);
            assert_ne!(focused.foreground, unfocused.foreground);
        }
    }
}

#[cfg(test)]
mod interactive_state_tests {
    use super::*;

    #[test]
    fn dark_and_light_themes_resolve_distinct_interactive_states() {
        for theme in [Theme::dark(), Theme::light()] {
            let rest = theme.interactive_state_style(InteractiveState::Rest);
            let hover = theme.interactive_state_style(InteractiveState::Hover);
            let pressed = theme.interactive_state_style(InteractiveState::Pressed);
            let focused = theme.interactive_state_style(InteractiveState::Focused);
            let disabled = theme.interactive_state_style(InteractiveState::Disabled);

            assert_ne!(rest.background, hover.background);
            assert_ne!(hover.background, pressed.background);
            assert_ne!(rest.border, focused.border);
            assert_ne!(rest.foreground, disabled.foreground);

            assert_eq!(rest.elevation_delta, 0.0);
            assert_eq!(hover.elevation_delta, 1.0);
            assert_eq!(pressed.elevation_delta, -1.0);
            assert_eq!(focused.elevation_delta, 1.0);
            assert_eq!(disabled.elevation_delta, 0.0);

            assert_eq!(pressed.transition_ms, 70);
            assert_eq!(hover.transition_ms, 140);
            assert_eq!(focused.transition_ms, 140);
            assert_eq!(disabled.transition_ms, 0);
        }
    }

    #[test]
    fn all_roles_share_elevation_timing_and_focus_ring() {
        for theme in [Theme::dark(), Theme::light()] {
            for role in [
                InteractiveRole::Primary,
                InteractiveRole::Secondary,
                InteractiveRole::Destructive,
                InteractiveRole::Input,
            ] {
                let rest = theme.interactive_state_style_for(role, InteractiveState::Rest);
                let hover = theme.interactive_state_style_for(role, InteractiveState::Hover);
                let pressed = theme.interactive_state_style_for(role, InteractiveState::Pressed);
                let focused = theme.interactive_state_style_for(role, InteractiveState::Focused);
                let disabled = theme.interactive_state_style_for(role, InteractiveState::Disabled);

                assert_eq!(focused.border, theme.focus_ring);
                assert_eq!(disabled.background, theme.disabled_button);
                assert_eq!(disabled.foreground, theme.disabled_text);
                assert_eq!(disabled.transition_ms, 0);
                assert_eq!(rest.elevation_delta, 0.0);
                assert_eq!(hover.elevation_delta, 1.0);
                assert_eq!(pressed.elevation_delta, -1.0);
                assert_eq!(pressed.transition_ms, 70);
                assert_eq!(hover.transition_ms, 140);
            }
            assert_eq!(
                theme
                    .interactive_state_style_for(InteractiveRole::Input, InteractiveState::Rest)
                    .border,
                theme.input_border
            );
        }
    }

    #[test]
    fn interactive_state_timing_matches_shared_motion_tokens() {
        let motion = crate::anim_foundation::MotionTokens::shared();
        let theme = Theme::dark();
        assert_eq!(
            theme
                .interactive_state_style(InteractiveState::Pressed)
                .transition_ms,
            motion.fast.duration_ms()
        );
        assert_eq!(
            theme
                .interactive_state_style(InteractiveState::Hover)
                .transition_ms,
            motion.normal.duration_ms()
        );
        assert_eq!(
            theme
                .interactive_state_style(InteractiveState::Focused)
                .transition_ms,
            motion.normal.duration_ms()
        );
    }
}
