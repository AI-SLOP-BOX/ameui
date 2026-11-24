//! Pure mapping from winit OS appearance to Ame's system-theme flag.

/// Maps winit's OS appearance to the `dark` flag of
/// [`super::AmeEvent::SystemThemeChanged`]. This is a pure function: no window,
/// event loop, or runtime state is read. The match is deliberately exhaustive
/// over winit 0.30's two `Theme` variants (no catch-all arm), so a future
/// platform theme forces a deliberate mapping decision here instead of
/// silently defaulting to light.
pub fn theme_changed_to_dark(theme: winit::window::Theme) -> bool {
    match theme {
        winit::window::Theme::Dark => true,
        winit::window::Theme::Light => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{translate, AmeEvent};
    use super::theme_changed_to_dark;
    use winit::event::WindowEvent;

    #[test]
    fn winit_theme_maps_to_system_theme_changed_event() {
        assert!(theme_changed_to_dark(winit::window::Theme::Dark));
        assert!(!theme_changed_to_dark(winit::window::Theme::Light));
        assert_eq!(
            translate(
                &WindowEvent::ThemeChanged(winit::window::Theme::Dark),
                None
            ),
            Some(AmeEvent::SystemThemeChanged { dark: true })
        );
        assert_eq!(
            translate(
                &WindowEvent::ThemeChanged(winit::window::Theme::Light),
                None
            ),
            Some(AmeEvent::SystemThemeChanged { dark: false })
        );
    }
}
