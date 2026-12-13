//! Pure text metrics shared by the paint and measure paths.
//!
//! Split out of `render/text.rs` so that file stays inside the 800-line budget
//! (C6); the functions themselves are unchanged and are re-exported from
//! `render::text` for existing callers.

/// REQ-540: AmeUI span tracking is in *physical pixels*, but cosmic-text's
/// `Attrs::letter_spacing` is in *EM*: `shape.rs` adds it to the EM-space
/// `x_advance` and the layout multiplies by the glyph font size. Passing a
/// pixel value straight through made 13px kana advance ~18.2px instead of
/// ~13.4px, so a five-character headline wrapped after three glyphs.
/// Neutral (zero) tracking stays exactly zero, including for hostile sizes.
#[cfg(test)]
pub(crate) fn tracking_px_to_em(spacing_px: f32, font_size_px: f32) -> f32 {
    if spacing_px == 0.0 || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return 0.0;
    }
    spacing_px / font_size_px
}

/// Snaps a multiline text viewport height down to a whole number of line
/// heights so the editor never paints a partial last line cut mid-glyph at
/// its bottom border (REQ-414). When less than one line fits, one full line
/// is kept.
pub(crate) fn snap_text_viewport_to_lines(height: f32, line_height: f32) -> f32 {
    if !line_height.is_finite() || line_height <= 0.0 || !height.is_finite() {
        return height;
    }
    let lines = (height / line_height).floor();
    if lines < 1.0 {
        line_height
    } else {
        lines * line_height
    }
}
