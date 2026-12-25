//! OS-native window backdrop material contract (Mica / Acrylic / Vibrancy / Blur) (#884).

/// Opt-in OS-native translucent backdrop material applied behind window content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowBackdrop {
    /// Standard opaque window background.
    #[default]
    None,
    /// Windows 11 DWM Mica material (`DWMWA_SYSTEMBACKDROP_TYPE`).
    Mica,
    /// Windows 11 DWM Acrylic material.
    Acrylic,
    /// macOS `NSVisualEffectView` vibrancy material.
    Vibrancy,
    /// Linux/Wayland compositor blur (`org_kde_kwin_blur` / `ext-background-effect-v1`).
    Blur,
}

impl WindowBackdrop {
    /// Returns `true` when this backdrop requests a translucent OS surface.
    pub fn is_translucent(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Host backend contract for applying an OS-native backdrop material to a window.
pub trait WindowBackdropBackend {
    /// Applies `backdrop` to the active window, falling back to opaque background if unsupported.
    fn apply_backdrop(&self, backdrop: WindowBackdrop) -> Result<(), String>;
}

/// Default no-op backend accepting `None` and falling back silently for other materials.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWindowBackdropBackend;

impl WindowBackdropBackend for NoopWindowBackdropBackend {
    fn apply_backdrop(&self, _backdrop: WindowBackdrop) -> Result<(), String> {
        Ok(())
    }
}

/// Applies `backdrop` via `backend`.
pub fn set_window_backdrop_with(
    backdrop: WindowBackdrop,
    backend: &dyn WindowBackdropBackend,
) -> Result<(), String> {
    backend.apply_backdrop(backdrop)
}

/// Applies `backdrop` using the default platform backend.
pub fn set_window_backdrop(backdrop: WindowBackdrop) -> Result<(), String> {
    set_window_backdrop_with(backdrop, &NoopWindowBackdropBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBackdrop(Cell<WindowBackdrop>);

    impl WindowBackdropBackend for RecordingBackdrop {
        fn apply_backdrop(&self, backdrop: WindowBackdrop) -> Result<(), String> {
            self.0.set(backdrop);
            Ok(())
        }
    }

    #[test]
    fn records_backdrop_and_reports_translucency() {
        assert!(!WindowBackdrop::default().is_translucent());
        assert!(WindowBackdrop::Mica.is_translucent());
        assert!(WindowBackdrop::Acrylic.is_translucent());
        assert!(WindowBackdrop::Vibrancy.is_translucent());
        assert!(WindowBackdrop::Blur.is_translucent());
        assert!(set_window_backdrop(WindowBackdrop::Vibrancy).is_ok());

        let backend = RecordingBackdrop(Cell::new(WindowBackdrop::None));
        set_window_backdrop_with(WindowBackdrop::Acrylic, &backend).unwrap();
        assert_eq!(backend.0.get(), WindowBackdrop::Acrylic);
    }
}
