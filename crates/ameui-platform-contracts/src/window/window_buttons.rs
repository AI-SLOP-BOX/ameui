//! Window titlebar button enablement flags (`WindowButtons`) (#939).
//!
//! Lets utility windows, dialogs, and inspectors toggle `CLOSE`, `MINIMIZE`,
//! and `MAXIMIZE` independently without disabling all window decorations.

use std::sync::RwLock;

/// Bitflag set matching standard window control buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowButtons(u8);

impl WindowButtons {
    pub const CLOSE: Self = Self(1 << 0);
    pub const MINIMIZE: Self = Self(1 << 1);
    pub const MAXIMIZE: Self = Self(1 << 2);
    pub const ALL: Self = Self(Self::CLOSE.0 | Self::MINIMIZE.0 | Self::MAXIMIZE.0);
    pub const NONE: Self = Self(0);

    /// Combine two button flag sets.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Remove flags present in `other`.
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Returns `true` when all flags in `other` are set.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Raw bit representation.
    pub const fn bits(self) -> u8 {
        self.0
    }
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self::ALL
    }
}

static ENABLED_WINDOW_BUTTONS: RwLock<WindowButtons> = RwLock::new(WindowButtons::ALL);

/// Returns the currently enabled window titlebar buttons.
pub fn enabled_window_buttons() -> WindowButtons {
    ENABLED_WINDOW_BUTTONS
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the enabled window titlebar buttons, returning `Some(buttons)` on change.
pub fn set_window_buttons(buttons: WindowButtons) -> Option<WindowButtons> {
    let mut guard = ENABLED_WINDOW_BUTTONS.write().ok()?;
    if *guard == buttons {
        return None;
    }
    *guard = buttons;
    Some(buttons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn manipulates_window_button_flags_and_updates_state() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = set_window_buttons(WindowButtons::ALL);
        assert!(enabled_window_buttons().contains(WindowButtons::MAXIMIZE));

        let dialog_buttons = WindowButtons::CLOSE.union(WindowButtons::MINIMIZE);
        assert!(dialog_buttons.contains(WindowButtons::CLOSE));
        assert!(!dialog_buttons.contains(WindowButtons::MAXIMIZE));
        assert_eq!(
            WindowButtons::ALL.without(WindowButtons::MAXIMIZE),
            dialog_buttons
        );

        assert_eq!(set_window_buttons(dialog_buttons), Some(dialog_buttons));
        assert_eq!(set_window_buttons(dialog_buttons), None);
        let _ = set_window_buttons(WindowButtons::ALL);
    }
}
