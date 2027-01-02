//! OS font_scale / Dynamic Type text scaling helper (`0.75..=2.5`) (#853).

pub const MIN_FONT_SCALE: f32 = 0.75;
pub const MAX_FONT_SCALE: f32 = 2.5;

/// Sanitizes an OS font scale factor into a finite positive range (`0.75..=2.5`).
pub fn sanitize_font_scale(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 {
        1.0
    } else {
        scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE)
    }
}

/// Scales a logical font size independently of display DPI `scale_factor`.
/// Non-finite or negative `base_size` values clamp safely to `0.0`.
pub fn apply_font_scale(base_size: f32, font_scale: f32) -> f32 {
    if !base_size.is_finite() || base_size <= 0.0 {
        return 0.0;
    }
    base_size * sanitize_font_scale(font_scale)
}

/// Returns `true` when the sanitized font scale equals the default `1.0`.
#[must_use]
pub fn is_default_font_scale(font_scale: f32) -> bool {
    (sanitize_font_scale(font_scale) - 1.0).abs() < f32::EPSILON
}

/// Converts a scaled font size back to its unscaled logical base size.
#[must_use]
pub fn inverse_font_scale(font_scale: f32) -> f32 {
    1.0 / sanitize_font_scale(font_scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_and_applies_font_scale() {
        assert_eq!(sanitize_font_scale(f32::NAN), 1.0);
        assert_eq!(sanitize_font_scale(-1.0), 1.0);
        assert_eq!(sanitize_font_scale(0.2), MIN_FONT_SCALE);
        assert_eq!(sanitize_font_scale(5.0), MAX_FONT_SCALE);
        assert_eq!(apply_font_scale(16.0, 1.5), 24.0);
        assert_eq!(apply_font_scale(f32::NAN, 1.5), 0.0);
        assert_eq!(apply_font_scale(-12.0, 1.5), 0.0);
        assert!(is_default_font_scale(1.0));
        assert!(is_default_font_scale(f32::NAN));
        assert!(!is_default_font_scale(1.25));
        assert!((inverse_font_scale(2.0) - 0.5).abs() < 1e-6);
    }
}
