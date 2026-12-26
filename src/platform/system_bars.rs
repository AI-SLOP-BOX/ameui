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
}
