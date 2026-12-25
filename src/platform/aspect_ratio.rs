//! Window aspect-ratio lock helper for video players and previews (#947).
//!
//! Validates optional width/height ratios and computes locked window sizes
//! while keeping dimensions strictly positive.

/// Optional fixed width-to-height aspect ratio lock for a window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AspectRatioLock(Option<f32>);

impl AspectRatioLock {
    /// Unlocked resizing (any aspect ratio permitted).
    pub const fn unlocked() -> Self {
        Self(None)
    }

    /// Create an aspect-ratio lock if `ratio` is finite and strictly positive.
    pub fn new(ratio: Option<f32>) -> Self {
        Self(ratio.filter(|r| r.is_finite() && *r > 0.0))
    }

    /// Construct a lock from `width / height` if both are finite and positive.
    pub fn from_dimensions(width: f32, height: f32) -> Self {
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            Self::new(Some(width / height))
        } else {
            Self::unlocked()
        }
    }

    /// Returns the active ratio, if locked.
    pub const fn ratio(self) -> Option<f32> {
        self.0
    }

    /// Clamp a requested `(width, height)` pair to match the locked aspect ratio,
    /// preserving `width` and adjusting `height` (both at least `1`).
    pub fn constrain_width_primary(self, width: u32, height: u32) -> (u32, u32) {
        let Some(ratio) = self.0 else {
            return (width, height);
        };
        let w = width.max(1);
        let h = (f64::from(w) / f64::from(ratio)).round().max(1.0);
        (w, h.min(f64::from(u32::MAX)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_constrains_aspect_ratio() {
        assert_eq!(AspectRatioLock::new(Some(0.0)).ratio(), None);
        assert_eq!(AspectRatioLock::new(Some(-1.5)).ratio(), None);
        assert_eq!(AspectRatioLock::new(Some(f32::NAN)).ratio(), None);
        assert_eq!(
            AspectRatioLock::unlocked().constrain_width_primary(800, 500),
            (800, 500)
        );

        let sixteen_nine = AspectRatioLock::from_dimensions(16.0, 9.0);
        assert_eq!(sixteen_nine.constrain_width_primary(1280, 500), (1280, 720));
        assert_eq!(sixteen_nine.constrain_width_primary(0, 0), (1, 1));
    }
}
