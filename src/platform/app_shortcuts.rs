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

/// Backend used on hosts that do not support dynamic app shortcuts.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedAppShortcutBackend;

impl AppShortcutBackend for UnsupportedAppShortcutBackend {
    fn set_shortcuts(&self, _shortcuts: &[AppShortcut]) -> Result<(), String> {
        Err("app shortcuts are not supported on this host".to_string())
    }
}

/// Returns `true` when the native shortcut backend supports `os`.
#[must_use]
pub fn app_shortcuts_supported_for_os(os: &str) -> bool {
    matches!(os, "linux" | "ios")
}

/// Validates shortcut entries (non-empty id/title, unique ids).
pub fn validate_shortcuts(shortcuts: &[AppShortcut]) -> Result<(), String> {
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
    Ok(())
}

/// Renders a FreeDesktop `.desktop` entry carrying dynamic `Actions=` entries.
pub fn linux_desktop_entry_with_actions(
    shortcuts: &[AppShortcut],
    app_name: &str,
    exec: &str,
) -> Result<String, String> {
    validate_shortcuts(shortcuts)?;
    let actions = shortcuts
        .iter()
        .map(|s| s.id.trim())
        .collect::<Vec<_>>()
        .join(";");
    let mut out = format!(
        "[Desktop Entry]\nType=Application\nName={app_name}\nExec={exec}\n"
    );
    if !actions.is_empty() {
        out.push_str(&format!("Actions={actions};\n"));
        for shortcut in shortcuts {
            out.push_str(&format!(
                "\n[Desktop Action {}]\nName={}\nExec={exec} --shortcut {}\n",
                shortcut.id.trim(),
                shortcut.title.trim(),
                shortcut.id.trim()
            ));
        }
    }
    Ok(out)
}

/// Native shortcut backend.
///
/// On Linux, dynamic shortcuts are written as FreeDesktop `.desktop` actions.
/// On iOS they map to `UIApplication.shortcutItems`. Desktop macOS/Windows and
/// Android have no dynamic shortcut store and report an explicit error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAppShortcutBackend;

#[cfg(target_os = "linux")]
fn linux_desktop_file_path() -> Result<std::path::PathBuf, String> {
    if let Some(path) = std::env::var_os("AMEUI_DESKTOP_FILE") {
        return Ok(std::path::PathBuf::from(path));
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .map(|home| home.join(".local/share"))
        })
        .ok_or_else(|| "HOME/XDG_DATA_HOME is not set".to_string())?;
    let app_id = std::env::var("AMEUI_DESKTOP_ID").unwrap_or_else(|_| "ameui".to_string());
    Ok(base.join("applications").join(format!("{app_id}.desktop")))
}

impl AppShortcutBackend for NativeAppShortcutBackend {
    fn set_shortcuts(&self, shortcuts: &[AppShortcut]) -> Result<(), String> {
        validate_shortcuts(shortcuts)?;
        #[cfg(target_os = "linux")]
        {
            use std::io::Write;
            let path = linux_desktop_file_path()?;
            let exec = std::env::var("AMEUI_EXEC")
                .or_else(|_| std::env::current_exe().map(|p| p.to_string_lossy().into_owned()))
                .unwrap_or_else(|_| "ameui".to_string());
            let content = linux_desktop_entry_with_actions(shortcuts, "AmeUI", &exec)?;
            let parent = path
                .parent()
                .ok_or_else(|| "desktop file path has no parent directory".to_string())?;
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create applications directory: {e}"))?;
            let mut file = std::fs::File::create(&path)
                .map_err(|e| format!("cannot create desktop file: {e}"))?;
            file.write_all(content.as_bytes())
                .map_err(|e| format!("cannot write desktop file: {e}"))?;
            if shortcuts.is_empty() {
                let _ = std::fs::remove_file(&path);
            }
            Ok(())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{MainThreadMarker, NSArray, NSString};
            use objc2_ui_kit::{UIApplication, UIApplicationShortcutItem};
            let mtm = MainThreadMarker::new()
                .ok_or_else(|| "app shortcuts must be updated on the main thread".to_string())?;
            let app = UIApplication::sharedApplication(mtm);
            if shortcuts.is_empty() {
                unsafe { app.setShortcutItems(Some(&NSArray::new())) };
                return Ok(());
            }
            let items: Vec<_> = shortcuts
                .iter()
                .map(|s| {
                    UIApplicationShortcutItem::initWithType_localizedTitle_localizedSubtitle_icon_(
                        UIApplicationShortcutItem::alloc(),
                        &NSString::from_str(s.id.trim()),
                        Some(&NSString::from_str(s.title.trim())),
                        s.subtitle.as_deref().map(NSString::from_str).as_deref(),
                        None,
                    )
                })
                .collect();
            let array = NSArray::from_retained_slice(&items);
            unsafe { app.setShortcutItems(Some(&array)) };
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", target_os = "ios")))]
        {
            let _ = shortcuts;
            Err("app shortcuts are not supported on this host".to_string())
        }
    }
}

static PENDING_SHORTCUT_LAUNCH: std::sync::Mutex<Option<String>> =
    std::sync::Mutex::new(None);

/// Records a shortcut launch action delivered by the OS.
pub fn handle_shortcut_launch(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err("shortcut launch id must not be empty".to_string());
    }
    if let Ok(mut guard) = PENDING_SHORTCUT_LAUNCH.lock() {
        *guard = Some(trimmed.to_string());
        Ok(())
    } else {
        Err("shortcut launch state is poisoned".to_string())
    }
}

/// Returns and clears the pending shortcut launch action.
pub fn take_shortcut_launch_action() -> Option<String> {
    PENDING_SHORTCUT_LAUNCH
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
}

/// Returns the pending shortcut launch action without clearing it.
#[must_use]
pub fn peek_shortcut_launch_action() -> Option<String> {
    PENDING_SHORTCUT_LAUNCH
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Clears any recorded shortcut launch action.
pub fn reset_shortcut_launch_action() {
    if let Ok(mut guard) = PENDING_SHORTCUT_LAUNCH.lock() {
        *guard = None;
    }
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
    validate_shortcuts(shortcuts)?;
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

/// Returns the default platform shortcut backend for the current target.
#[must_use]
pub fn default_app_shortcut_backend() -> &'static (dyn AppShortcutBackend + Sync) {
    #[cfg(any(target_os = "linux", target_os = "ios"))]
    {
        &NativeAppShortcutBackend
    }
    #[cfg(not(any(target_os = "linux", target_os = "ios")))]
    {
        &NoopAppShortcutBackend
    }
}

/// Registers dynamic app shortcuts using the default platform backend.
pub fn set_app_shortcuts(shortcuts: &[AppShortcut]) -> Result<(), String> {
    set_app_shortcuts_with(shortcuts, default_app_shortcut_backend())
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

        assert!(set_app_shortcuts_with(&valid, &UnsupportedAppShortcutBackend).is_err());
        assert!(app_shortcuts_supported_for_os("linux"));
        assert!(app_shortcuts_supported_for_os("ios"));
        assert!(!app_shortcuts_supported_for_os("macos"));
        assert!(!app_shortcuts_supported_for_os("windows"));

        let desktop = linux_desktop_entry_with_actions(&valid, "AmeUI", "ameui").unwrap();
        assert!(desktop.contains("Actions=new_tab;"));
        assert!(desktop.contains("[Desktop Action new_tab]"));
        assert!(desktop.contains("--shortcut new_tab"));
        assert!(linux_desktop_entry_with_actions(&duplicates, "AmeUI", "ameui").is_err());
    }

    #[test]
    fn records_and_takes_launch_actions() {
        reset_shortcut_launch_action();
        assert!(handle_shortcut_launch("  ").is_err());
        handle_shortcut_launch(" new_tab ").unwrap();
        assert_eq!(peek_shortcut_launch_action().as_deref(), Some("new_tab"));
        assert_eq!(take_shortcut_launch_action().as_deref(), Some("new_tab"));
        assert_eq!(take_shortcut_launch_action(), None);
    }
}
