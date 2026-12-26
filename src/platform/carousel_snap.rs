//! Scroll-snap and overlap depth transform helpers for horizontal card carousels (#813).

/// Depth transform computed for a carousel card relative to the viewport center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarouselCardTransform {
    pub scale: f32,
    pub opacity: f32,
    pub z_index: i32,
}

impl CarouselCardTransform {
    /// Returns `true` when the card is at full center scale and opacity.
    #[must_use]
    pub fn is_centered(self) -> bool {
        self.scale >= 0.999 && self.opacity >= 0.999
    }
}

/// Returns the zero-based index of the nearest carousel item of width `item_step`.
#[must_use]
pub fn nearest_snap_index(scroll_offset: f32, item_step: f32, item_count: usize) -> usize {
    if item_count <= 1 || !item_step.is_finite() || item_step <= 0.0 || !scroll_offset.is_finite() {
        return 0;
    }
    let max_index = (item_count - 1) as f32;
    let clamped = scroll_offset.clamp(0.0, max_index * item_step);
    (clamped / item_step).round() as usize
}

/// Returns the scroll offset that centers the nearest item of width `item_step`.
#[must_use]
pub fn nearest_snap_offset(scroll_offset: f32, item_step: f32, item_count: usize) -> f32 {
    if item_count <= 1 || !item_step.is_finite() || item_step <= 0.0 {
        return 0.0;
    }
    nearest_snap_index(scroll_offset, item_step, item_count) as f32 * item_step
}

/// Computes `scale`, `opacity`, and `z_index` from a card's normalized distance from center.
#[must_use]
pub fn carousel_card_transform(normalized_distance: f32) -> CarouselCardTransform {
    let dist = if normalized_distance.is_finite() {
        normalized_distance.abs().clamp(0.0, 4.0)
    } else {
        4.0
    };
    let scale = (1.0 - dist * 0.08).clamp(0.72, 1.0);
    let opacity = (1.0 - dist * 0.22).clamp(0.35, 1.0);
    let z_index = 100 - (dist * 20.0).round() as i32;
    CarouselCardTransform {
        scale,
        opacity,
        z_index,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_nearest_card_and_computes_depth_transforms() {
        assert_eq!(nearest_snap_offset(140.0, 200.0, 4), 200.0);
        assert_eq!(nearest_snap_offset(999.0, 200.0, 4), 600.0);
        assert_eq!(nearest_snap_offset(10.0, 0.0, 4), 0.0);
        let center = carousel_card_transform(0.0);
        let side = carousel_card_transform(1.0);
        assert_eq!(center.scale, 1.0);
        assert!(side.scale < center.scale);
        assert!(side.opacity < center.opacity);
        assert!(side.z_index < center.z_index);
        assert!(center.is_centered());
        assert!(!side.is_centered());
    }

    #[test]
    fn nearest_snap_index_handles_bounds_and_non_finite_values() {
        assert_eq!(nearest_snap_index(140.0, 200.0, 4), 1);
        assert_eq!(nearest_snap_index(999.0, 200.0, 4), 3);
        assert_eq!(nearest_snap_index(-50.0, 200.0, 4), 0);
        assert_eq!(nearest_snap_index(f32::NAN, 200.0, 4), 0);
        assert_eq!(nearest_snap_index(100.0, 200.0, 0), 0);
    }
}
