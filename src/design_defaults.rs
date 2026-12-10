//! AmeUI design-system defaults: the aesthetic decisions that used to live as
//! anonymous literals in `Theme` constructors.
//!
//! Every value here is a *decision*, not an algorithm. Widgets and theme
//! presets reference these names so a design change is one edit with one
//! digest, instead of a hunt through paint code.

/// Base spacing unit. All panel padding is an integer multiple of this.
pub const BASE_SPACING: f64 = 4.0;

/// Light-theme panel padding: 6 and 4.5 base units (24px / 18px).
pub const LIGHT_PADDING: (f64, f64) = (BASE_SPACING * 6.0, BASE_SPACING * 4.5);

/// Dark-theme panel padding: 5 and 4 base units (20px / 16px).
pub const DARK_PADDING: (f64, f64) = (BASE_SPACING * 5.0, BASE_SPACING * 4.0);

/// Shared type ladder: the aesthetic half of the Linear token set that was
/// previously left as "existing typography: deliberately untouched".
pub const BODY_FONT_SIZE: f32 = 14.0;
pub const TITLE_FONT_SIZE: f32 = 22.0;
pub const CAPTION_FONT_SIZE: f32 = 12.0;
/// Line height as a multiple of the body size (14 * 1.45 ≈ 20px).
pub const LINE_HEIGHT_RATIO: f32 = 1.45;

/// Hairline border alpha: 28% — visible on dark glass, quiet on light.
pub const BORDER_ALPHA: f64 = 0.28;

/// Nested corner radius: a child surface inside a padded parent uses
/// `parent - padding`, never the parent's radius (REQ-440).
pub const NESTED_RADIUS_RATIO: f32 = 1.0;

/// Resolve a child radius from its parent's radius and inset.
pub fn nested_radius(parent: f32, inset: f32) -> f32 {
    (parent - inset * NESTED_RADIUS_RATIO).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_defaults_are_base_unit_multiples() {
        assert_eq!(LIGHT_PADDING, (24.0, 18.0));
        assert_eq!(DARK_PADDING, (20.0, 16.0));
        assert!(LIGHT_PADDING.0 > DARK_PADDING.0);
    }

    #[test]
    fn nested_radius_never_equals_parent_and_never_goes_negative() {
        assert_eq!(nested_radius(28.0, 12.0), 16.0);
        assert_eq!(nested_radius(8.0, 40.0), 0.0);
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn typography_ladder_is_shared_and_balanced() {
        assert_eq!(
            (BODY_FONT_SIZE, TITLE_FONT_SIZE, CAPTION_FONT_SIZE),
            (14.0, 22.0, 12.0)
        );
        assert!(TITLE_FONT_SIZE > BODY_FONT_SIZE && BODY_FONT_SIZE > CAPTION_FONT_SIZE);
        assert!((1.3..=1.6).contains(&LINE_HEIGHT_RATIO));
        assert!((BODY_FONT_SIZE * LINE_HEIGHT_RATIO - 20.0).abs() < 1.0);
    }

    #[test]
    fn border_alpha_is_quiet_but_visible() {
        assert!((0.2..=0.35).contains(&BORDER_ALPHA));
    }
}
