//! Wide-gamut color space (`Display P3`) and ICC profile capability contract.
//!
//! Exposes display color-space queries and color-management preferences for
//! creative, photo, video, and modern macOS/iOS rendering pipelines.

/// Color space supported or selected for a display or surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DisplayColorSpace {
    #[default]
    Srgb,
    DisplayP3,
    Rec2020,
    CustomIcc,
}

impl DisplayColorSpace {
    /// Returns `true` when the color space exceeds the sRGB gamut.
    #[must_use]
    pub const fn is_wide_gamut(self) -> bool {
        matches!(self, Self::DisplayP3 | Self::Rec2020 | Self::CustomIcc)
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::DisplayP3 => "display_p3",
            Self::Rec2020 => "rec2020",
            Self::CustomIcc => "custom_icc",
        }
    }

    /// Resolves a preferred color space against the active display capability,
    /// falling back to `Srgb` when a wide-gamut preference targets an sRGB display.
    #[must_use]
    pub const fn resolve_for_display(self, display: Self) -> Self {
        if self.is_wide_gamut() && !display.is_wide_gamut() {
            Self::Srgb
        } else {
            self
        }
    }
}

/// Optional ICC profile metadata attached to a display or decoded image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IccProfileInfo {
    pub description: String,
    pub byte_len: usize,
}

impl IccProfileInfo {
    /// Returns `true` when the ICC profile carries no payload bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.byte_len == 0
    }
}

/// Color-management configuration for image decode and surface presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorManagementConfig {
    pub preferred_space: DisplayColorSpace,
    pub apply_icc_profiles: bool,
}

impl Default for ColorManagementConfig {
    fn default() -> Self {
        Self {
            preferred_space: DisplayColorSpace::Srgb,
            apply_icc_profiles: true,
        }
    }
}

impl ColorManagementConfig {
    /// Resolves the effective surface color space for a display capability.
    #[must_use]
    pub const fn resolve_surface_space(&self, display: DisplayColorSpace) -> DisplayColorSpace {
        self.preferred_space.resolve_for_display(display)
    }
}

/// Host backend contract for querying display wide-gamut capabilities.
pub trait ColorSpaceBackend {
    /// Returns the active color space for the primary display or window surface.
    fn display_color_space(&self) -> DisplayColorSpace;

    /// Returns whether the current display supports wide-gamut output.
    fn supports_wide_gamut(&self) -> bool {
        self.display_color_space().is_wide_gamut()
    }
}

/// Default no-op backend reporting standard sRGB capability.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopColorSpaceBackend;

impl ColorSpaceBackend for NoopColorSpaceBackend {
    fn display_color_space(&self) -> DisplayColorSpace {
        DisplayColorSpace::Srgb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_wide_gamut_spaces_and_defaults_to_srgb() {
        let noop = NoopColorSpaceBackend;
        assert_eq!(noop.display_color_space(), DisplayColorSpace::Srgb);
        assert!(!noop.supports_wide_gamut());

        assert!(!DisplayColorSpace::Srgb.is_wide_gamut());
        assert!(DisplayColorSpace::DisplayP3.is_wide_gamut());
        assert!(DisplayColorSpace::Rec2020.is_wide_gamut());
        assert!(DisplayColorSpace::CustomIcc.is_wide_gamut());

        let cfg = ColorManagementConfig::default();
        assert_eq!(cfg.preferred_space, DisplayColorSpace::Srgb);
        assert!(cfg.apply_icc_profiles);
    }

    #[test]
    fn resolves_surface_space_and_icc_emptiness() {
        assert_eq!(DisplayColorSpace::DisplayP3.as_str(), "display_p3");
        assert_eq!(
            DisplayColorSpace::DisplayP3.resolve_for_display(DisplayColorSpace::Srgb),
            DisplayColorSpace::Srgb
        );
        assert_eq!(
            DisplayColorSpace::DisplayP3.resolve_for_display(DisplayColorSpace::DisplayP3),
            DisplayColorSpace::DisplayP3
        );

        let cfg = ColorManagementConfig {
            preferred_space: DisplayColorSpace::Rec2020,
            apply_icc_profiles: true,
        };
        assert_eq!(
            cfg.resolve_surface_space(DisplayColorSpace::Srgb),
            DisplayColorSpace::Srgb
        );
        assert_eq!(
            cfg.resolve_surface_space(DisplayColorSpace::Rec2020),
            DisplayColorSpace::Rec2020
        );

        let empty = IccProfileInfo {
            description: String::new(),
            byte_len: 0,
        };
        let non_empty = IccProfileInfo {
            description: "Display P3".to_string(),
            byte_len: 548,
        };
        assert!(empty.is_empty());
        assert!(!non_empty.is_empty());
    }
}
