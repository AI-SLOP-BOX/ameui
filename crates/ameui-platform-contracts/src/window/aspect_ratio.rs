//! Window aspect-ratio lock helper for video players and previews (#947).
//!
//! Validates optional width/height ratios and computes locked window sizes
//! while keeping dimensions strictly positive.

/// Optional fixed width-to-height aspect ratio lock for a window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AspectRatioLock(Option<f64>);

impl AspectRatioLock {
    /// Unlocked resizing (any aspect ratio permitted).
    pub const fn unlocked() -> Self {
        Self(None)
    }

    /// Create an aspect-ratio lock if `ratio` is finite and strictly positive.
    pub fn new(ratio: Option<f32>) -> Self {
        Self(ratio.filter(|r| r.is_finite() && *r > 0.0).map(f64::from))
    }

    /// Construct a lock from `width / height` if both are finite and positive.
    pub fn from_dimensions(width: f32, height: f32) -> Self {
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            let ratio = f64::from(width) / f64::from(height);
            let ratio_f32 = ratio as f32;
            if ratio.is_finite() && ratio > 0.0 && ratio_f32.is_finite() && ratio_f32 > 0.0 {
                Self(Some(ratio))
            } else {
                Self::unlocked()
            }
        } else {
            Self::unlocked()
        }
    }

    /// Returns the active ratio, if locked.
    pub fn ratio(self) -> Option<f32> {
        self.0.map(|r| r as f32)
    }

    /// Clamp a requested `(width, height)` pair to match the locked aspect ratio,
    /// preserving `width` and adjusting `height` (both at least `1`).
    pub fn constrain_width_primary(self, width: u32, height: u32) -> (u32, u32) {
        let Some(ratio) = self.0 else {
            return (width, height);
        };
        let w = width.max(1);
        let h = (f64::from(w) / ratio).round().max(1.0);
        (w, h.min(f64::from(u32::MAX)) as u32)
    }

    /// Clamp a requested `(width, height)` pair to match the locked aspect ratio,
    /// preserving `height` and adjusting `width` (both at least `1`).
    pub fn constrain_height_primary(self, width: u32, height: u32) -> (u32, u32) {
        let Some(ratio) = self.0 else {
            return (width, height);
        };
        let h = height.max(1);
        let w = (f64::from(h) * ratio).round().max(1.0);
        (w.min(f64::from(u32::MAX)) as u32, h)
    }

    /// Return the largest `(width, height)` pair matching the locked aspect ratio
    /// that fits inside `(max_width, max_height)` without exceeding either axis
    /// (both at least `1`).
    pub fn constrain_fit(self, max_width: u32, max_height: u32) -> (u32, u32) {
        let Some(ratio) = self.0 else {
            return (max_width, max_height);
        };
        let max_w = max_width.max(1);
        let max_h = max_height.max(1);
        let height_for_w = (f64::from(max_w) / ratio).round().max(1.0);
        if height_for_w <= f64::from(max_h) {
            (max_w, height_for_w as u32)
        } else {
            let width_for_h = (f64::from(max_h) * ratio).round().max(1.0);
            (width_for_h.min(f64::from(max_w)) as u32, max_h)
        }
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
            AspectRatioLock::from_dimensions(f32::MAX, 1e-30).ratio(),
            None
        );
        assert_eq!(
            AspectRatioLock::unlocked().constrain_width_primary(800, 500),
            (800, 500)
        );
        assert_eq!(
            AspectRatioLock::unlocked().constrain_height_primary(800, 500),
            (800, 500)
        );
        assert_eq!(
            AspectRatioLock::unlocked().constrain_fit(800, 500),
            (800, 500)
        );

        let sixteen_nine = AspectRatioLock::from_dimensions(16.0, 9.0);
        assert_eq!(sixteen_nine.constrain_width_primary(1280, 500), (1280, 720));
        assert_eq!(sixteen_nine.constrain_width_primary(0, 0), (1, 1));
        assert_eq!(sixteen_nine.constrain_height_primary(500, 720), (1280, 720));
        assert_eq!(sixteen_nine.constrain_height_primary(0, 0), (2, 1));
    }

    #[test]
    fn constrain_fit_keeps_locked_size_within_bounds() {
        let sixteen_nine = AspectRatioLock::from_dimensions(16.0, 9.0);
        assert_eq!(sixteen_nine.constrain_fit(1000, 800), (1000, 563));
        assert_eq!(sixteen_nine.constrain_fit(1600, 500), (889, 500));
        assert_eq!(sixteen_nine.constrain_fit(0, 0), (1, 1));

        let portrait = AspectRatioLock::from_dimensions(9.0, 16.0);
        assert_eq!(portrait.constrain_fit(800, 1000), (563, 1000));
        assert_eq!(portrait.constrain_fit(400, 1000), (400, 711));
    }
}
