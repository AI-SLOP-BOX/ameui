//! OS native color picker dialog contract (`NSColorPanel` / `ChooseColorW` / portal) (#894).

/// Host backend contract for presenting the OS native color picker dialog.
pub trait ColorPickerDialogBackend {
    /// Opens the native color picker initialized with `initial` RGBA bytes.
    fn pick_color(&self, initial: Option<[u8; 4]>) -> Option<[u8; 4]>;
}

/// Default no-op backend returning `None` when no native color picker is wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopColorPickerDialogBackend;

impl ColorPickerDialogBackend for NoopColorPickerDialogBackend {
    fn pick_color(&self, _initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
        None
    }
}

/// Opens the native color picker dialog via `backend`.
pub fn pick_color_dialog_with(
    initial: Option<[u8; 4]>,
    backend: &dyn ColorPickerDialogBackend,
) -> Option<[u8; 4]> {
    backend.pick_color(initial)
}

/// Opens the native color picker dialog using the default platform backend.
///
/// Currently returns `None` until native macOS (`NSColorPanel`), Windows (`ChooseColorW`),
/// and Linux (`org.freedesktop.portal.Screenshot.PickColor`) backends are linked.
pub fn pick_color_dialog(initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
    pick_color_dialog_with(initial, &NoopColorPickerDialogBackend)
}

/// Converts an `[r, g, b, a]` color into a CSS-style `#RRGGBBAA` string.
pub fn format_rgba_hex(rgba: [u8; 4]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        rgba[0], rgba[1], rgba[2], rgba[3]
    )
}

/// Parses a CSS-style hex color (`#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA`) into RGBA bytes.
#[must_use]
pub fn parse_rgba_hex(hex: &str) -> Option<[u8; 4]> {
    let raw = hex.trim();
    let digits = raw.strip_prefix('#').unwrap_or(raw);
    match digits.len() {
        3 => {
            let r = parse_hex_nibble(digits.as_bytes()[0])?;
            let g = parse_hex_nibble(digits.as_bytes()[1])?;
            let b = parse_hex_nibble(digits.as_bytes()[2])?;
            Some([r * 17, g * 17, b * 17, 255])
        }
        4 => {
            let r = parse_hex_nibble(digits.as_bytes()[0])?;
            let g = parse_hex_nibble(digits.as_bytes()[1])?;
            let b = parse_hex_nibble(digits.as_bytes()[2])?;
            let a = parse_hex_nibble(digits.as_bytes()[3])?;
            Some([r * 17, g * 17, b * 17, a * 17])
        }
        6 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            let a = u8::from_str_radix(&digits[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

const fn parse_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedColorBackend(Option<[u8; 4]>);

    impl ColorPickerDialogBackend for FixedColorBackend {
        fn pick_color(&self, initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
            self.0.or(initial)
        }
    }

    #[test]
    fn picks_and_formats_rgba_color() {
        assert_eq!(pick_color_dialog(Some([1, 2, 3, 255])), None);

        let backend = FixedColorBackend(Some([0x12, 0x34, 0xAB, 0xFF]));
        let picked = pick_color_dialog_with(None, &backend).expect("picked color");
        assert_eq!(picked, [0x12, 0x34, 0xAB, 0xFF]);
        assert_eq!(format_rgba_hex(picked), "#1234ABFF");

        let fallback = FixedColorBackend(None);
        assert_eq!(
            pick_color_dialog_with(Some([10, 20, 30, 255]), &fallback),
            Some([10, 20, 30, 255])
        );
    }

    #[test]
    fn parses_hex_colors_into_rgba() {
        assert_eq!(parse_rgba_hex("#f0a"), Some([0xFF, 0x00, 0xAA, 0xFF]));
        assert_eq!(parse_rgba_hex("#f0a8"), Some([0xFF, 0x00, 0xAA, 0x88]));
        assert_eq!(parse_rgba_hex(" 1234ab "), Some([0x12, 0x34, 0xAB, 0xFF]));
        assert_eq!(parse_rgba_hex("#1234AB80"), Some([0x12, 0x34, 0xAB, 0x80]));
        assert_eq!(parse_rgba_hex("#12345"), None);
        assert_eq!(parse_rgba_hex("#GGGGGG"), None);
    }
}
