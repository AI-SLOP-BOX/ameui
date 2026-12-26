//! Mobile home-screen quick actions / dynamic app shortcuts contract (#883).

use std::collections::HashSet;

/// Metadata describing one home-screen quick action (`UIApplicationShortcutItem` / `ShortcutManager`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppShortcut {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
}

impl AppShortcut {
    /// Creates a shortcut with no subtitle or icon.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            icon: None,
        }
    }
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

/// Validates shortcut entries (non-empty id/title, unique ids) and registers them via `backend`.
pub fn set_app_shortcuts_with(
    shortcuts: &[AppShortcut],
    backend: &dyn AppShortcutBackend,
) -> Result<(), String> {
    let mut seen_ids = HashSet::with_capacity(shortcuts.len());
    for s in shortcuts {
        let id = s.id.trim();
        if id.is_empty() || s.title.trim().is_empty() {
            return Err("app shortcut id and title must not be empty".to_string());
        }
        if !seen_ids.insert(id) {
            return Err(format!("duplicate app shortcut id: {id}"));
        }
    }
    backend.set_shortcuts(shortcuts)
}

/// Clears all dynamic app shortcuts via `backend`.
pub fn clear_app_shortcuts_with(backend: &dyn AppShortcutBackend) -> Result<(), String> {
    backend.set_shortcuts(&[])
}

/// Finds a shortcut by its trimmed identifier.
#[must_use]
pub fn find_shortcut<'a>(shortcuts: &'a [AppShortcut], id: &str) -> Option<&'a AppShortcut> {
    let needle = id.trim();
    shortcuts.iter().find(|s| s.id.trim() == needle)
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
        let invalid = [AppShortcut::new(" ", "New Tab")];
        assert!(set_app_shortcuts(&invalid).is_err());

        let duplicates = [
            AppShortcut::new("new_tab", "New Tab"),
            AppShortcut::new(" new_tab ", "Duplicate"),
        ];
        assert!(set_app_shortcuts(&duplicates).is_err());

        let valid = [AppShortcut {
            id: "new_tab".into(),
            title: "New Tab".into(),
            subtitle: Some("Open browser tab".into()),
            icon: Some("plus".into()),
        }];
        assert!(set_app_shortcuts(&valid).is_ok());
        assert_eq!(find_shortcut(&valid, "new_tab"), Some(&valid[0]));
        assert_eq!(find_shortcut(&valid, "missing"), None);

        let backend = RecordingShortcuts(RefCell::new(Vec::new()));
        set_app_shortcuts_with(&valid, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &valid);

        clear_app_shortcuts_with(&backend).unwrap();
        assert!(backend.0.borrow().is_empty());
    }
}
