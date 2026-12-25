//! Wayland fractional scaling (`wp-fractional-scale-v1`) math helpers (#961).
//!
//! Wayland reports preferred fractional scales in units of `1/120` (e.g.
//! `150` = `1.25x`, `180` = `1.5x`, `210` = `1.75x`, `240` = `2.0x`). These
//! helpers convert cleanly to logical scale factors and physical buffer sizes.

/// Convert a Wayland `wp-fractional-scale-v1` preferred scale (numerator over `120`)
/// into a positive floating-point scale factor. Rejects `0` as `None`.
pub fn wp_fractional_scale_to_factor(scale_120: u32) -> Option<f64> {
    (scale_120 > 0).then(|| f64::from(scale_120) / 120.0)
}

/// Convert a logical pixel size into a physical backing buffer size using a
/// fractional scale factor (clamping invalid/non-positive inputs safely to `1.0`).
pub fn physical_size_for_fractional_scale(
    logical_width: u32,
    logical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let w = (f64::from(logical_width) * scale).round().max(0.0);
    let h = (f64::from(logical_height) * scale).round().max(0.0);
    (
        w.min(f64::from(u32::MAX)) as u32,
        h.min(f64::from(u32::MAX)) as u32,
    )
}

/// Returns `true` when `scale_factor` represents a non-integer fractional scale.
pub fn is_fractional_scale(scale_factor: f64) -> bool {
    scale_factor.is_finite()
        && scale_factor > 0.0
        && (scale_factor - scale_factor.round()).abs() > 1e-4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_wayland_120ths_and_computes_physical_sizes() {
        assert_eq!(wp_fractional_scale_to_factor(0), None);
        let s125 = wp_fractional_scale_to_factor(150).unwrap();
        let s150 = wp_fractional_scale_to_factor(180).unwrap();
        let s200 = wp_fractional_scale_to_factor(240).unwrap();
        assert!((s125 - 1.25).abs() < 1e-9);
        assert!(is_fractional_scale(s125));
        assert!(is_fractional_scale(s150));
        assert!(!is_fractional_scale(s200));
        assert_eq!(
            physical_size_for_fractional_scale(1000, 800, s125),
            (1250, 1000)
        );
        assert_eq!(
            physical_size_for_fractional_scale(1000, 800, f64::NAN),
            (1000, 800)
        );
    }
}
