//! Mobile home-screen quick actions / dynamic app shortcuts contract (#883).

/// Metadata describing one home-screen quick action (`UIApplicationShortcutItem` / `ShortcutManager`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppShortcut {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
}

/// Host backend contract for registering dynamic app shortcuts.
pub trait AppShortcutBackend {
    fn set_shortcuts(&self, shortcuts: &[AppShortcut]) -> Result<(), String>;
}

/// Default no-op backend on unsupported platforms.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAppShortcutBackend;

impl AppShortcutBackend for NoopAppShortcutBackend {
    fn set_shortcuts(&self, _shortcuts: &[AppShortcut]) -> Result<(), String> {
        Ok(())
    }
}

/// Validates shortcut entries and registers them via `backend`.
pub fn set_app_shortcuts_with(
    shortcuts: &[AppShortcut],
    backend: &dyn AppShortcutBackend,
) -> Result<(), String> {
    for s in shortcuts {
        if s.id.trim().is_empty() || s.title.trim().is_empty() {
            return Err("app shortcut id and title must not be empty".to_string());
        }
    }
    backend.set_shortcuts(shortcuts)
}

/// Registers dynamic app shortcuts using the default platform backend.
pub fn set_app_shortcuts(shortcuts: &[AppShortcut]) -> Result<(), String> {
    set_app_shortcuts_with(shortcuts, &NoopAppShortcutBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingShortcuts(RefCell<Vec<AppShortcut>>);
    impl AppShortcutBackend for RecordingShortcuts {
        fn set_shortcuts(&self, shortcuts: &[AppShortcut]) -> Result<(), String> {
            *self.0.borrow_mut() = shortcuts.to_vec();
            Ok(())
        }
    }

    #[test]
    fn validates_and_registers_shortcuts() {
        let invalid = [AppShortcut {
            id: " ".into(),
            title: "New Tab".into(),
            subtitle: None,
            icon: None,
        }];
        assert!(set_app_shortcuts(&invalid).is_err());

        let valid = [AppShortcut {
            id: "new_tab".into(),
            title: "New Tab".into(),
            subtitle: Some("Open browser tab".into()),
            icon: Some("plus".into()),
        }];
        assert!(set_app_shortcuts(&valid).is_ok());

        let backend = RecordingShortcuts(RefCell::new(Vec::new()));
        set_app_shortcuts_with(&valid, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &valid);
    }
}
