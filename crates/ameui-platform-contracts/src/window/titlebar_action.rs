//! OS titlebar double-click action policy for CSD windows (#936).
//!
//! Maps platform preferences (such as macOS `AppleActionOnDoubleClick` and
//! GNOME `org.gnome.desktop.wm.preferences action-double-click-titlebar`) into
//! a typed enum so custom-titlebar windows honor Zoom / Minimize / None instead
//! of hardcoding maximize toggling.

use std::sync::RwLock;

/// Action executed when the user double-clicks a window's titlebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitlebarDoubleClickAction {
    /// Toggle maximize / zoom (`Zoom` on macOS, `Maximize` on Windows/Linux).
    #[default]
    MaximizeOrZoom,
    /// Minimize the window to the Dock / taskbar.
    Minimize,
    /// Do nothing on double-click.
    None,
}

impl TitlebarDoubleClickAction {
    /// Parse macOS `AppleActionOnDoubleClick` defaults string
    /// (`"Maximize"`, `"Zoom"`, `"Minimize"`, `"None"`).
    #[must_use]
    pub fn from_macos_default(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "minimize" => Self::Minimize,
            "none" => Self::None,
            "maximize" | "zoom" => Self::MaximizeOrZoom,
            _ => Self::MaximizeOrZoom,
        }
    }

    /// Parse GNOME `org.gnome.desktop.wm.preferences action-double-click-titlebar`
    /// string (e.g. `"toggle-maximize"`, `"minimize"`, `"none"`). Surrounding
    /// single quotes emitted by `gsettings get` are stripped automatically.
    #[must_use]
    pub fn from_gnome_setting(value: &str) -> Self {
        let normalized = value.trim().trim_matches('\'').trim().to_ascii_lowercase();
        match normalized.as_str() {
            "minimize" => Self::Minimize,
            "none" => Self::None,
            "toggle-maximize" | "toggle-maximize-horizontally" | "toggle-maximize-vertically" => {
                Self::MaximizeOrZoom
            }
            _ => Self::MaximizeOrZoom,
        }
    }

    /// Parse an OS-specific titlebar double-click preference string for `os`
    /// (matching `std::env::consts::OS`).
    #[must_use]
    pub fn from_os_setting(os: &str, value: &str) -> Self {
        match os {
            "macos" => Self::from_macos_default(value),
            "linux" => Self::from_gnome_setting(value),
            _ => Self::MaximizeOrZoom,
        }
    }
}

static TITLEBAR_ACTION: RwLock<TitlebarDoubleClickAction> =
    RwLock::new(TitlebarDoubleClickAction::MaximizeOrZoom);

/// Returns the active titlebar double-click action.
pub fn titlebar_double_click_action() -> TitlebarDoubleClickAction {
    TITLEBAR_ACTION
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the active titlebar double-click action.
pub fn set_titlebar_double_click_action(action: TitlebarDoubleClickAction) {
    if let Ok(mut guard) = TITLEBAR_ACTION.write() {
        *guard = action;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn parses_macos_double_click_action_and_updates_global_state() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            TitlebarDoubleClickAction::from_macos_default("Minimize"),
            TitlebarDoubleClickAction::Minimize
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_macos_default(" none "),
            TitlebarDoubleClickAction::None
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_macos_default("Maximize"),
            TitlebarDoubleClickAction::MaximizeOrZoom
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_macos_default("Zoom"),
            TitlebarDoubleClickAction::MaximizeOrZoom
        );

        set_titlebar_double_click_action(TitlebarDoubleClickAction::Minimize);
        assert_eq!(
            titlebar_double_click_action(),
            TitlebarDoubleClickAction::Minimize
        );
        set_titlebar_double_click_action(TitlebarDoubleClickAction::MaximizeOrZoom);
    }

    #[test]
    fn parses_gnome_and_os_specific_settings() {
        assert_eq!(
            TitlebarDoubleClickAction::from_gnome_setting("'minimize'"),
            TitlebarDoubleClickAction::Minimize
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_gnome_setting(" 'none' "),
            TitlebarDoubleClickAction::None
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_gnome_setting("'toggle-maximize'"),
            TitlebarDoubleClickAction::MaximizeOrZoom
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_os_setting("linux", "'minimize'"),
            TitlebarDoubleClickAction::Minimize
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_os_setting("macos", "None"),
            TitlebarDoubleClickAction::None
        );
        assert_eq!(
            TitlebarDoubleClickAction::from_os_setting("windows", "minimize"),
            TitlebarDoubleClickAction::MaximizeOrZoom
        );
    }
}
