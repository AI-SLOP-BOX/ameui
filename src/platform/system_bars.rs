//! System status/navigation bar style contract (`UIStatusBarStyle` / `WindowInsetsControllerCompat`) (#865).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemBarStyle {
    #[default]
    Auto,
    LightContent,
    DarkContent,
    Hidden,
}

impl SystemBarStyle {
    /// Returns `true` when system bars are hidden.
    #[must_use]
    pub const fn is_hidden(self) -> bool {
        matches!(self, Self::Hidden)
    }

    /// Returns `true` when system bar appearance follows the platform default.
    #[must_use]
    pub const fn is_auto(self) -> bool {
        matches!(self, Self::Auto)
    }
}

pub trait SystemBarsBackend {
    fn set_style(&self, style: SystemBarStyle) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSystemBarsBackend;

impl SystemBarsBackend for NoopSystemBarsBackend {
    fn set_style(&self, _style: SystemBarStyle) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_system_bars_with(
    style: SystemBarStyle,
    backend: &dyn SystemBarsBackend,
) -> Result<(), String> {
    backend.set_style(style)
}

type HostSystemBarsHandler = Box<dyn Fn(SystemBarStyle) -> Result<(), String> + Send + Sync>;

static HOST_SYSTEM_BARS: std::sync::OnceLock<std::sync::Mutex<Option<HostSystemBarsHandler>>> =
    std::sync::OnceLock::new();

fn host_system_bars_slot() -> &'static std::sync::Mutex<Option<HostSystemBarsHandler>> {
    HOST_SYSTEM_BARS.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers a host handler for system bar styling (for example Android
/// `WindowInsetsControllerCompat` + `Window` flags via JNI).
pub fn register_host_system_bars_handler(
    handler: impl Fn(SystemBarStyle) -> Result<(), String> + Send + Sync + 'static,
) {
    if let Ok(mut slot) = host_system_bars_slot().lock() {
        *slot = Some(Box::new(handler));
    }
}

/// Native system-bars backend.
///
/// - iOS: calls `UIApplication.setStatusBarHidden(_:animated:)` and
///   `setStatusBarStyle(_:animated:)` on the main thread.
/// - Android: forwards to the host-registered `WindowInsetsControllerCompat`
///   handler.
/// - Desktop: `Auto` is a no-op; explicit styles return an unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSystemBarsBackend;

impl SystemBarsBackend for NativeSystemBarsBackend {
    fn set_style(&self, style: SystemBarStyle) -> Result<(), String> {
        #[cfg(target_os = "ios")]
        {
            return ios_set_style(style);
        }
        #[cfg(not(target_os = "ios"))]
        {
            if let Ok(slot) = host_system_bars_slot().lock()
                && let Some(handler) = slot.as_ref()
            {
                return handler(style);
            }
            if style.is_auto() {
                Ok(())
            } else {
                Err("system bar styles are not supported on this platform".to_string())
            }
        }
    }
}

#[cfg(target_os = "ios")]
fn ios_set_style(style: SystemBarStyle) -> Result<(), String> {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIStatusBarStyle};

    let Some(marker) = MainThreadMarker::new() else {
        return Err("system bar styling must run on the main thread".to_string());
    };
    let app = UIApplication::sharedApplication(marker);
    // SAFETY: UIKit status bar setters must be called on the main thread.
    unsafe {
        if style.is_hidden() {
            app.setStatusBarHidden_animated(true, true);
            return Ok(());
        }
        app.setStatusBarHidden_animated(false, true);
        let bar_style = match style {
            SystemBarStyle::LightContent => UIStatusBarStyle::LightContent,
            SystemBarStyle::DarkContent => UIStatusBarStyle::DarkContent,
            SystemBarStyle::Auto | SystemBarStyle::Hidden => UIStatusBarStyle::Default,
        };
        app.setStatusBarStyle_animated(bar_style, true);
    }
    Ok(())
}

/// Applies the system bar style using the default platform backend.
pub fn set_system_bars(style: SystemBarStyle) -> Result<(), String> {
    set_system_bars_with(style, &NativeSystemBarsBackend)
}

/// Tracks the last applied system bar style to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemBarsTracker {
    last_style: Option<SystemBarStyle>,
}

impl SystemBarsTracker {
    /// Returns the last successfully applied system bar style, if any.
    #[must_use]
    pub const fn last_style(&self) -> Option<SystemBarStyle> {
        self.last_style
    }

    /// Dispatches `style` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        style: SystemBarStyle,
        backend: &dyn SystemBarsBackend,
    ) -> Result<bool, String> {
        if self.last_style == Some(style) {
            return Ok(false);
        }
        backend.set_style(style)?;
        self.last_style = Some(style);
        Ok(true)
    }

    /// Clears the cached style so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_style = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        style: Cell<SystemBarStyle>,
        calls: Cell<usize>,
    }
    impl SystemBarsBackend for Rec {
        fn set_style(&self, s: SystemBarStyle) -> Result<(), String> {
            self.style.set(s);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn updates_system_bar_style() {
        let b = Rec {
            style: Cell::new(SystemBarStyle::Auto),
            calls: Cell::new(0),
        };
        set_system_bars_with(SystemBarStyle::DarkContent, &b).unwrap();
        assert_eq!(b.style.get(), SystemBarStyle::DarkContent);
        assert!(SystemBarStyle::Hidden.is_hidden());
        assert!(SystemBarStyle::Auto.is_auto());
    }

    #[test]
    fn tracker_deduplicates_bar_style_updates() {
        let b = Rec {
            style: Cell::new(SystemBarStyle::Auto),
            calls: Cell::new(0),
        };
        let mut tracker = SystemBarsTracker::default();
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(true));
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(false));
        assert_eq!(tracker.last_style(), Some(SystemBarStyle::LightContent));
        assert_eq!(b.calls.get(), 1);
        tracker.reset();
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(true));
        assert_eq!(b.calls.get(), 2);
    }

    #[test]
    fn native_backend_uses_host_handler_and_falls_back_honestly() {
        use std::sync::Mutex;
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            if let Ok(mut slot) = host_system_bars_slot().lock() {
                *slot = None;
            }
            assert!(set_system_bars(SystemBarStyle::Auto).is_ok());
            assert!(set_system_bars(SystemBarStyle::Hidden).is_err());

            register_host_system_bars_handler(|style| {
                if style == SystemBarStyle::Hidden {
                    Ok(())
                } else {
                    Err("unsupported style".to_string())
                }
            });
            assert!(set_system_bars(SystemBarStyle::Hidden).is_ok());
            assert!(set_system_bars(SystemBarStyle::DarkContent).is_err());
            if let Ok(mut slot) = host_system_bars_slot().lock() {
                *slot = None;
            }
        }
    }
}
