//! Centralized default safety caps for untrusted input (REQ-500).
//!
//! These are *policy* limits, not rendering or layout sizes. The helpers here
//! are pure and allocation-light so they can be called before any expensive
//! work (building a view tree, rasterizing an image, allocating a text buffer)
//! happens. Nothing in this module depends on widgets, views or the window
//! runtime, which keeps the limits easy to pin with tests.
//!
//! The paste byte cap is deliberately smaller than four bytes times the
//! character cap: UTF-8 uses at most four bytes per scalar, so if the byte cap
//! were `1 MiB` with a `65536` character cap the byte branch could never fire
//! for valid UTF-8. Choosing `128 KiB` / `65536` makes both branches reachable
//! and independently testable while staying generous for a text field.

/// Maximum number of bytes accepted from one paste / text insertion.
pub const MAX_PASTE_BYTES: usize = 128 * 1024;

/// Maximum number of Unicode scalar values accepted from one paste / insertion.
pub const MAX_PASTE_CHARS: usize = 65_536;

/// Maximum number of expanded rows in a `ForEach` view.
pub const MAX_FOR_ENTRIES: usize = 10_000;

/// Maximum side length (pixels) of an SVG raster target.
pub const MAX_SVG_DIMENSION: u32 = 8192;

/// Maximum area (pixels) of an SVG raster target.
pub const MAX_SVG_PIXELS: u64 = 16 * 1024 * 1024;

/// Maximum size of raw SVG markup accepted by the rasterizer.
pub const MAX_SVG_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// Returns the longest valid UTF-8 prefix of `text` that fits both paste caps.
///
/// The boolean is `true` when the input had to be clipped. Scanning stops as
/// soon as a budget is exhausted, so a hostile multi-gigabyte string cannot
/// force a full traversal before the cap is applied.
pub fn clamp_paste_text(text: &str) -> (&str, bool) {
    let mut end = 0usize;
    for (chars, (index, character)) in text.char_indices().enumerate() {
        let next_end = index + character.len_utf8();
        if next_end > MAX_PASTE_BYTES || chars >= MAX_PASTE_CHARS {
            break;
        }
        end = next_end;
    }
    let clipped = end != text.len();
    (&text[..end], clipped)
}

/// Builds the diagnostic emitted when a paste is clipped, if it was clipped.
pub fn paste_clamp_diagnostic(original: &str, kept: &str) -> Option<String> {
    (original.len() != kept.len()).then(|| {
        format!(
            "pasted text exceeded the {MAX_PASTE_BYTES}-byte/{MAX_PASTE_CHARS}-character safety cap; kept {} of {} bytes",
            kept.len(),
            original.len()
        )
    })
}

/// Human-readable diagnostic for a `ForEach` collection that is too large.
pub fn for_each_limit_message(entries: usize) -> String {
    format!(
        "ForEach expansion exceeds the {MAX_FOR_ENTRIES}-entry safety cap (got {entries} entries)"
    )
}

/// Validates raw SVG markup length before parsing it.
pub fn validate_svg_source_len(len: usize) -> Result<(), String> {
    if len > MAX_SVG_SOURCE_BYTES {
        return Err(format!(
            "SVG source exceeds the {MAX_SVG_SOURCE_BYTES}-byte safety cap"
        ));
    }
    Ok(())
}

/// Validates an SVG raster target before any pixmap is allocated.
///
/// Both the per-side dimension and the total pixel count are checked, so a
/// very long but thin target cannot smuggle in an oversized allocation.
pub fn validate_svg_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_SVG_DIMENSION || height > MAX_SVG_DIMENSION {
        return Err(format!(
            "SVG raster dimensions must be between 1 and {MAX_SVG_DIMENSION} pixels; got {width}x{height}"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_SVG_PIXELS {
        return Err(format!(
            "SVG raster exceeds the {MAX_SVG_PIXELS}-pixel safety cap; got {width}x{height}"
        ));
    }
    Ok(())
}

/// Clamps a `ForEach` entry count to [`MAX_FOR_ENTRIES`].
/// Returns `(clamped_count, was_clipped)`.
pub fn clamp_for_each_count(entries: usize) -> (usize, bool) {
    if entries > MAX_FOR_ENTRIES {
        (MAX_FOR_ENTRIES, true)
    } else {
        (entries, false)
    }
}

/// Validates arbitrary image/thumbnail dimensions against caller-supplied
/// per-side and total pixel caps before allocating a decode buffer.
pub fn validate_image_dimensions(
    width: u32,
    height: u32,
    max_dimension: u32,
    max_pixels: u64,
) -> Result<(), String> {
    if width == 0 || height == 0 || width > max_dimension || height > max_dimension {
        return Err(format!(
            "image dimensions must be between 1 and {max_dimension} pixels; got {width}x{height}"
        ));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > max_pixels {
        return Err(format!(
            "image exceeds the {max_pixels}-pixel safety cap; got {width}x{height}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_clamp_keeps_small_inputs_untouched_without_diagnostic() {
        let (kept, clipped) = clamp_paste_text("hello 🙂 語");
        assert_eq!(kept, "hello 🙂 語");
        assert!(!clipped);
        assert_eq!(paste_clamp_diagnostic("hello 🙂 語", kept), None);
    }

    #[test]
    fn paste_clamp_enforces_the_character_cap_at_a_utf8_boundary() {
        let input = format!("{}😀", "a".repeat(MAX_PASTE_CHARS));
        let (kept, clipped) = clamp_paste_text(&input);
        assert!(clipped);
        assert_eq!(kept.chars().count(), MAX_PASTE_CHARS);
        assert!(kept.bytes().all(|byte| byte == b'a'));
        assert!(kept.is_char_boundary(kept.len()));
        let diagnostic = paste_clamp_diagnostic(&input, kept).expect("clipped paste is diagnosed");
        assert!(diagnostic.contains("safety cap"), "{diagnostic}");
    }

    #[test]
    fn paste_clamp_enforces_the_byte_cap_on_multibyte_input() {
        // Four-byte scalars reach the byte budget well before the character
        // budget, which keeps this branch independently observable.
        let input = "😀".repeat(MAX_PASTE_BYTES / 4 + 32);
        let (kept, clipped) = clamp_paste_text(&input);
        assert!(clipped);
        assert!(kept.len() <= MAX_PASTE_BYTES);
        assert_eq!(kept.len(), (MAX_PASTE_BYTES / 4) * 4);
        assert_eq!(kept.chars().count(), MAX_PASTE_BYTES / 4);
        assert!(kept.is_char_boundary(kept.len()));
    }

    #[test]
    fn foreach_limit_message_reports_both_limit_and_observed_count() {
        let message = for_each_limit_message(MAX_FOR_ENTRIES + 1);
        assert!(message.contains(&MAX_FOR_ENTRIES.to_string()), "{message}");
        assert!(
            message.contains(&(MAX_FOR_ENTRIES + 1).to_string()),
            "{message}"
        );
    }

    #[test]
    fn svg_dimension_cap_rejects_oversized_sides_and_areas() {
        assert!(validate_svg_dimensions(1, 1).is_ok());
        assert!(validate_svg_dimensions(MAX_SVG_DIMENSION, 1).is_ok());
        assert!(validate_svg_dimensions(0, 1).is_err());
        assert!(validate_svg_dimensions(1, 0).is_err());
        assert!(validate_svg_dimensions(MAX_SVG_DIMENSION + 1, 1).is_err());
        // Each side is legal, but the combined area is not.
        let wide = ((MAX_SVG_PIXELS / u64::from(MAX_SVG_DIMENSION)) + 1) as u32;
        assert!(wide <= MAX_SVG_DIMENSION);
        assert!(validate_svg_dimensions(wide, MAX_SVG_DIMENSION).is_err());
    }

    #[test]
    fn svg_source_len_cap_rejects_oversized_markup() {
        assert!(validate_svg_source_len(MAX_SVG_SOURCE_BYTES).is_ok());
        assert!(validate_svg_source_len(MAX_SVG_SOURCE_BYTES + 1).is_err());
    }

    #[test]
    fn clamp_for_each_and_validate_image_dimensions() {
        assert_eq!(clamp_for_each_count(42), (42, false));
        assert_eq!(
            clamp_for_each_count(MAX_FOR_ENTRIES + 5),
            (MAX_FOR_ENTRIES, true)
        );
        assert!(validate_image_dimensions(1920, 1080, 4096, 8_000_000).is_ok());
        assert!(validate_image_dimensions(0, 100, 4096, 8_000_000).is_err());
        assert!(validate_image_dimensions(4097, 100, 4096, 8_000_000).is_err());
        assert!(validate_image_dimensions(4000, 4000, 4096, 8_000_000).is_err());
    }
}
