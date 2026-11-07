//! Semantic color palettes shared by the built-in renderer.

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
            background: Color::from_rgb8(244, 243, 238),
            surface: Color::from_rgb8(255, 254, 250),
            surface_border: Color::from_rgb8(228, 226, 217),
            text: Color::from_rgb8(35, 49, 52),
            // Slightly darken supporting copy so it stays readable beside the
            // already dark primary text on common laptop panels.
            secondary_text: Color::from_rgb8(88, 102, 96),
            placeholder_text: Color::from_rgb8(130, 142, 135),
            accent: Color::from_rgb8(49, 120, 111),
            accent_hover: Color::from_rgb8(39, 99, 92),
            accent_pressed: Color::from_rgb8(31, 81, 75),
            accent_text: Color::from_rgb8(255, 255, 255),
            secondary_button: Color::from_rgb8(232, 238, 233),
            secondary_button_hover: Color::from_rgb8(217, 229, 221),
            secondary_button_pressed: Color::from_rgb8(202, 218, 207),
            secondary_button_text: Color::from_rgb8(52, 78, 69),
            destructive_button: Color::from_rgb8(250, 239, 232),
            destructive_button_hover: Color::from_rgb8(243, 222, 210),
            destructive_button_pressed: Color::from_rgb8(233, 204, 188),
            destructive_text: Color::from_rgb8(160, 77, 54),
            disabled_button: Color::from_rgb8(232, 232, 226),
            disabled_text: Color::from_rgb8(145, 150, 142),
            input_background: Color::from_rgb8(255, 254, 250),
            input_border: Color::from_rgb8(211, 218, 210),
            selection: Color::from_rgba8(49, 120, 111, 78),
            focus_ring: Color::from_rgb8(114, 174, 158),
        }
    }

    /// A restrained dark palette with the same semantic contrast hierarchy.
    pub const fn dark() -> Self {
        Self {
            density: UiDensity::Standard,
            panel_radius: 6.0,
            panel_padding_x: 20.0,
            panel_padding_y: 16.0,
            control_radius: 4.0,
            input_radius: 4.0,
            body_font_size: 13.0,
            title_font_size: 20.0,
            caption_font_size: 11.0,
            background: Color::from_rgb8(38, 41, 46),
            surface: Color::from_rgb8(30, 32, 36),
            surface_border: Color::from_rgb8(54, 57, 65),
            text: Color::from_rgb8(238, 240, 244),
            // Lift secondary text and placeholders a little: the previous
            // values looked washed out at the compact default typography size.
            secondary_text: Color::from_rgb8(158, 164, 176),
            placeholder_text: Color::from_rgb8(122, 127, 139),
            accent: Color::from_rgb8(235, 147, 57),
            accent_hover: Color::from_rgb8(245, 160, 75),
            accent_pressed: Color::from_rgb8(215, 130, 40),
            accent_text: Color::from_rgb8(255, 255, 255),
            secondary_button: Color::from_rgb8(52, 56, 61),
            secondary_button_hover: Color::from_rgb8(64, 69, 76),
            secondary_button_pressed: Color::from_rgb8(74, 80, 88),
            secondary_button_text: Color::from_rgb8(227, 228, 230),
            destructive_button: Color::from_rgb8(64, 43, 37),
            destructive_button_hover: Color::from_rgb8(84, 54, 45),
            destructive_button_pressed: Color::from_rgb8(98, 62, 50),
            destructive_text: Color::from_rgb8(247, 177, 148),
            disabled_button: Color::from_rgb8(43, 49, 47),
            disabled_text: Color::from_rgb8(124, 137, 129),
            input_background: Color::from_rgb8(28, 29, 32),
            input_border: Color::from_rgb8(58, 61, 69),
            selection: Color::from_rgba8(235, 147, 57, 70),
            focus_ring: Color::from_rgb8(235, 147, 57),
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
