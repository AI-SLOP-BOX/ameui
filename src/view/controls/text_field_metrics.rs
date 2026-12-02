//! Pure text-field geometry shared by paint and hit testing (REQ: Spotlight
//! leading icon). Keeping these decisions here guarantees the painted glyph
//! starts exactly where pointer caret mapping expects it to.

/// Extra left inset reserved for a leading icon (12px base + 24px slot).
pub const LEADING_ICON_WIDTH: f32 = 24.0;

/// x of the first text pixel inside a field. With no icon this is exactly the
/// historical `x + 12.0`; with an icon the text starts one icon slot later.
pub fn text_field_text_x(x: f32, horizontal_scroll: f32, leading_icon: Option<&str>) -> f32 {
    let reserve = if leading_icon.is_some() {
        LEADING_ICON_WIDTH
    } else {
        0.0
    };
    x + 12.0 + reserve - horizontal_scroll
}

/// Usable text width after the leading icon slot has been reserved.
pub fn text_field_content_width(width: f32, leading_icon: Option<&str>) -> f32 {
    let reserve = if leading_icon.is_some() {
        LEADING_ICON_WIDTH
    } else {
        0.0
    };
    (width - 24.0 - reserve).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_icon_keeps_the_legacy_text_offset() {
        assert_eq!(text_field_text_x(100.0, 0.0, None), 112.0);
        assert_eq!(text_field_text_x(100.0, 5.0, None), 107.0);
        assert_eq!(text_field_content_width(200.0, None), 176.0);
    }

    #[test]
    fn leading_icon_reserves_one_slot_for_paint_and_hit_test() {
        assert_eq!(text_field_text_x(100.0, 0.0, Some("search")), 136.0);
        assert_eq!(
            text_field_text_x(100.0, 0.0, Some("search")) - text_field_text_x(100.0, 0.0, None),
            LEADING_ICON_WIDTH
        );
        assert_eq!(text_field_content_width(200.0, Some("search")), 152.0);
    }
}
