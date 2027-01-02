//! Eyedropper pixel color sampling (REQ-465, pure sampling/validation slice).
//!
//! The full `Eyedropper` feature clicks an arbitrary window pixel under the
//! pointer, samples the displayed color, and writes it to a `hex` binding.
//! That needs a GPU framebuffer readback plus pointer-tool / binding wiring,
//! none of which exists here yet.
//!
//! This module is only the deterministic, state-free core of that pipeline:
//! a bounds-checked RGBA8 read, an `#RRGGBB` formatter, and an integer bounds
//! predicate. Nothing in the renderer calls these today — only the unit
//! tests below do. GPU readback, pointer tool, and binding wiring are pending.
#![allow(dead_code)] // GPU readback / UI + binding wiring pending; tests consume these today

/// Read one RGBA8 pixel from a tightly packed `(width * height * 4)` buffer.
///
/// The buffer length is the authority on how many rows exist (there is no
/// `height` parameter), so a row whose bytes are not all present yields
/// `None`. Bounds are checked with saturating/checked integer arithmetic so
/// extreme `x`/`y` values can never overflow into a valid-looking offset or
/// panic — they simply fail closed. Deterministic and side-effect free.
pub(crate) fn sample_pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> Option<[u8; 4]> {
    // Zero width means there is no row stride at all; every read is invalid.
    if width == 0 || x >= width {
        return None;
    }
    let width = width as usize;
    let x = x as usize;
    let y = y as usize;
    let row_start = y.checked_mul(width)?.checked_mul(4)?;
    let offset = row_start.checked_add(x.checked_mul(4)?)?;
    let end = offset.checked_add(4)?;
    let pixel = rgba.get(offset..end)?;
    Some([pixel[0], pixel[1], pixel[2], pixel[3]])
}

/// Format the RGB channels of an RGBA8 pixel as a `#RRGGBB` string.
///
/// Output hex digits are uppercase and the alpha channel is intentionally
/// ignored: an eyedropper captures the displayed color, not its opacity.
pub(crate) fn rgba_to_hex([r, g, b, _a]: [u8; 4]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Whether integer pixel coordinates fall inside a `width x height` surface.
///
/// Both bounds are exclusive (`x < width && y < height`), matching the index
/// space used by [`sample_pixel`]. All inputs are `u32`, so there are no NaN /
/// infinity cases: the predicate is total and deterministic. A zero-sized
/// surface contains no points.
pub(crate) fn eyeball_in_bounds(x: u32, y: u32, width: u32, height: u32) -> bool {
    x < width && y < height
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3x3 RGBA8 image with a distinct center and distinct corners.
    /// Row-major layout; byte `(x, y)` = `(x*4 + y*width*4)..+4`.
    fn image() -> Vec<u8> {
        vec![
            10, 11, 12, 13, 20, 21, 22, 23, 30, 31, 32, 33, // row 0
            40, 41, 42, 43, 77, 88, 99, 111, 60, 61, 62, 63, // row 1
            70, 71, 72, 73, 80, 81, 82, 83, 90, 91, 92, 93, // row 2
        ]
    }

    /// PIN (REQ-465): the center and both corners read back their exact
    /// RGBA bytes, proving the row-major `y * width + x` index math.
    #[test]
    fn sample_center_and_corner_pixels() {
        let rgba = image();
        assert_eq!(sample_pixel(&rgba, 3, 1, 1), Some([77, 88, 99, 111]));
        assert_eq!(sample_pixel(&rgba, 3, 0, 0), Some([10, 11, 12, 13]));
        assert_eq!(sample_pixel(&rgba, 3, 2, 2), Some([90, 91, 92, 93]));
        assert_eq!(sample_pixel(&rgba, 3, 2, 0), Some([30, 31, 32, 33]));
        assert_eq!(sample_pixel(&rgba, 3, 0, 2), Some([70, 71, 72, 73]));
    }

    /// PIN (REQ-465): anything outside the buffer's implied dimensions —
    /// including a short buffer, zero width, and extreme coordinates —
    /// returns `None` instead of panicking or reading stale bytes.
    #[test]
    fn out_of_bounds_returns_none() {
        let rgba = vec![1, 2, 3, 4, 5, 6, 7, 8]; // 2 pixels, one row
        assert_eq!(sample_pixel(&rgba, 2, 2, 0), None, "x == width");
        assert_eq!(sample_pixel(&rgba, 2, 0, 1), None, "y past last row");
        assert_eq!(sample_pixel(&rgba, 0, 0, 0), None, "zero width");
        assert_eq!(sample_pixel(&[], 0, 0, 0), None);
        assert_eq!(sample_pixel(&rgba, 4, 3, 0), None, "short buffer");
        assert_eq!(sample_pixel(&rgba, 2, u32::MAX, u32::MAX), None, "extremes");
    }

    /// PIN (REQ-465): `#RRGGBB` is uppercase, padded, and alpha-agnostic —
    /// the value a `hex` binding would receive after an eyedropper click.
    #[test]
    fn rgba_to_hex_formats_rrggbb() {
        assert_eq!(rgba_to_hex([0x00, 0x00, 0x00, 0xFF]), "#000000");
        assert_eq!(rgba_to_hex([0xFF, 0xFF, 0xFF, 0xFF]), "#FFFFFF");
        assert_eq!(rgba_to_hex([0x12, 0xAB, 0xCD, 0x00]), "#12ABCD");
        assert_eq!(rgba_to_hex([0xFF, 0x00, 0x80, 0x7F]), "#FF0080");
        assert_eq!(
            rgba_to_hex([0x0A, 0x0B, 0x0C, 0x00]),
            rgba_to_hex([0x0A, 0x0B, 0x0C, 0xFF]),
            "alpha is ignored"
        );
    }

    /// PIN (REQ-465): bounds use an exclusive upper edge, reject zero-sized
    /// surfaces, and stay total for the largest representable coordinates.
    #[test]
    fn eyeball_in_bounds_checks_exclusive_upper_bound() {
        assert!(eyeball_in_bounds(0, 0, 3, 2));
        assert!(eyeball_in_bounds(2, 1, 3, 2), "last valid pixel");
        assert!(!eyeball_in_bounds(3, 0, 3, 2), "x == width is out");
        assert!(!eyeball_in_bounds(0, 2, 3, 2), "y == height is out");
        assert!(!eyeball_in_bounds(0, 0, 0, 2), "zero width");
        assert!(!eyeball_in_bounds(0, 0, 3, 0), "zero height");
        assert!(!eyeball_in_bounds(u32::MAX, u32::MAX, u32::MAX, u32::MAX));
    }
}
