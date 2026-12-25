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
}
