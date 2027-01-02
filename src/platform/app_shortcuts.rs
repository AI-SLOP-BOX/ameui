//! Mobile home-screen quick actions / dynamic app shortcuts contract (#883).

#![warn(clippy::undocumented_unsafe_blocks)]
use std::collections::HashSet;

/// Maximum number of shortcuts accepted in one registration.
pub const MAX_APP_SHORTCUTS: usize = 32;
/// Maximum length of a shortcut identifier.
pub const MAX_SHORTCUT_ID_LEN: usize = 64;
/// Maximum length of a shortcut title.
pub const MAX_SHORTCUT_TITLE_LEN: usize = 128;
/// Maximum length of a shortcut subtitle.
pub const MAX_SHORTCUT_SUBTITLE_LEN: usize = 256;
/// Maximum length of a shortcut icon name.
pub const MAX_SHORTCUT_ICON_LEN: usize = 128;

const MAX_DESKTOP_APP_NAME_LEN: usize = 128;
const MAX_DESKTOP_EXEC_LEN: usize = 4096;
const MAX_DESKTOP_ID_LEN: usize = 64;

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

fn contains_control_chars(value: &str) -> bool {
    value.chars().any(char::is_control)
}

fn validate_optional_text(name: &str, value: Option<&str>, max_len: usize) -> Result<(), String> {
    if let Some(value) = value {
        if value.chars().count() > max_len {
            return Err(format!("app shortcut {name} exceeds {max_len} characters"));
        }
        if contains_control_chars(value) {
            return Err(format!(
                "app shortcut {name} must not contain control characters"
            ));
        }
    }
    Ok(())
}

/// Validates shortcut entries (non-empty id/title, unique ids, bounded input).
pub fn validate_shortcuts(shortcuts: &[AppShortcut]) -> Result<(), String> {
    if shortcuts.len() > MAX_APP_SHORTCUTS {
        return Err(format!(
            "too many app shortcuts (maximum {MAX_APP_SHORTCUTS})"
        ));
    }
    let mut seen_ids = HashSet::with_capacity(shortcuts.len());
    for s in shortcuts {
        let id = s.id.trim();
        let title = s.title.trim();
        if id.is_empty() || title.is_empty() {
            return Err("app shortcut id and title must not be empty".to_string());
        }
        if id.chars().count() > MAX_SHORTCUT_ID_LEN {
            return Err(format!(
                "app shortcut id exceeds {MAX_SHORTCUT_ID_LEN} characters"
            ));
        }
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            || id.starts_with('.')
            || id.contains("..")
        {
            return Err(format!("app shortcut id contains invalid characters: {id}"));
        }
        if title.chars().count() > MAX_SHORTCUT_TITLE_LEN {
            return Err(format!(
                "app shortcut title exceeds {MAX_SHORTCUT_TITLE_LEN} characters"
            ));
        }
        if contains_control_chars(&s.id) || contains_control_chars(&s.title) {
            return Err(
                "app shortcut id and title must not contain control characters".to_string(),
            );
        }
        validate_optional_text("subtitle", s.subtitle.as_deref(), MAX_SHORTCUT_SUBTITLE_LEN)?;
        validate_optional_text("icon", s.icon.as_deref(), MAX_SHORTCUT_ICON_LEN)?;
        if !seen_ids.insert(id) {
            return Err(format!("duplicate app shortcut id: {id}"));
        }
    }
    Ok(())
}

fn escape_desktop_value(value: &str) -> Result<String, String> {
    if contains_control_chars(value) {
        return Err("desktop entry values must not contain control characters".to_string());
    }
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch == '\\' {
            escaped.push_str("\\\\");
        } else {
            escaped.push(ch);
        }
    }
    Ok(escaped)
}

fn quote_exec_arg(arg: &str) -> Result<String, String> {
    if contains_control_chars(arg) {
        return Err("desktop entry Exec must not contain control characters".to_string());
    }
    let is_bare_safe = !arg.is_empty()
        && arg.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '/' | '.' | '_' | '-' | '+' | ':' | '@' | ',' | '=')
        });
    if is_bare_safe {
        return Ok(arg.to_string());
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    for ch in arg.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

/// Renders a FreeDesktop `.desktop` entry carrying dynamic `Actions=` entries.
pub fn linux_desktop_entry_with_actions(
    shortcuts: &[AppShortcut],
    app_name: &str,
    exec: &str,
) -> Result<String, String> {
    validate_shortcuts(shortcuts)?;
    let app_name = app_name.trim();
    if app_name.is_empty() || app_name.chars().count() > MAX_DESKTOP_APP_NAME_LEN {
        return Err(format!(
            "desktop entry app name must be 1..={MAX_DESKTOP_APP_NAME_LEN} characters"
        ));
    }
    let exec = exec.trim();
    if exec.is_empty() || exec.chars().count() > MAX_DESKTOP_EXEC_LEN {
        return Err(format!(
            "desktop entry Exec must be 1..={MAX_DESKTOP_EXEC_LEN} characters"
        ));
    }
    let app_name = escape_desktop_value(app_name)?;
    let exec = quote_exec_arg(exec)?;
    let escaped_exec = escape_desktop_value(&exec)?;
    let mut out =
        format!("[Desktop Entry]\nType=Application\nName={app_name}\nExec={escaped_exec}\n");
    if !shortcuts.is_empty() {
        let actions = shortcuts
            .iter()
            .map(|s| s.id.trim())
            .collect::<Vec<_>>()
            .join(";");
        out.push_str(&format!("Actions={actions};\n"));
        for shortcut in shortcuts {
            let id = shortcut.id.trim();
            let title = escape_desktop_value(shortcut.title.trim())?;
            let action_exec = format!("{exec} --shortcut {}", quote_exec_arg(id)?);
            let action_exec = escape_desktop_value(&action_exec)?;
            out.push_str(&format!(
                "\n[Desktop Action {id}]\nName={title}\nExec={action_exec}\n"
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
fn validate_desktop_app_id(app_id: &str) -> Result<&str, String> {
    if app_id.is_empty()
        || app_id.len() > MAX_DESKTOP_ID_LEN
        || app_id.starts_with('.')
        || app_id.contains("..")
        || !app_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("AMEUI_DESKTOP_ID contains invalid characters".to_string());
    }
    Ok(app_id)
}

#[cfg(target_os = "linux")]
fn linux_desktop_file_path_for(
    base: &std::path::Path,
    app_id: &str,
) -> Result<std::path::PathBuf, String> {
    let app_id = validate_desktop_app_id(app_id)?;
    Ok(base.join("applications").join(format!("{app_id}.desktop")))
}

#[cfg(target_os = "linux")]
fn linux_desktop_file_path() -> Result<std::path::PathBuf, String> {
    if let Some(path) = std::env::var_os("AMEUI_DESKTOP_FILE") {
        if path.is_empty() {
            return Err("AMEUI_DESKTOP_FILE must not be empty".to_string());
        }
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
    linux_desktop_file_path_for(&base, &app_id)
}

#[cfg(target_os = "linux")]
fn write_desktop_file_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    let file_name = path
        .file_name()
        .ok_or_else(|| "desktop file path has no file name".to_string())?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("cannot create applications directory: {e}"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let temp_path = parent.join(temp_name);
    let result = (|| -> Result<(), String> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|e| format!("cannot create temporary desktop file: {e}"))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("cannot write desktop file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("cannot sync desktop file: {e}"))?;
        std::fs::rename(&temp_path, path)
            .map_err(|e| format!("cannot replace desktop file: {e}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result
}

#[cfg(target_os = "linux")]
fn remove_desktop_file(path: &std::path::Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove desktop file: {error}")),
    }
}

impl AppShortcutBackend for NativeAppShortcutBackend {
    fn set_shortcuts(&self, shortcuts: &[AppShortcut]) -> Result<(), String> {
        validate_shortcuts(shortcuts)?;
        #[cfg(target_os = "linux")]
        {
            let path = linux_desktop_file_path()?;
            if shortcuts.is_empty() {
                return remove_desktop_file(&path);
            }
            let exec = std::env::var("AMEUI_EXEC")
                .or_else(|_| std::env::current_exe().map(|p| p.to_string_lossy().into_owned()))
                .unwrap_or_else(|_| "ameui".to_string());
            let content = linux_desktop_entry_with_actions(shortcuts, "AmeUI", &exec)?;
            write_desktop_file_atomic(&path, &content)
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{MainThreadMarker, NSArray, NSString};
            use objc2_ui_kit::{UIApplication, UIApplicationShortcutItem};
            let mtm = MainThreadMarker::new()
                .ok_or_else(|| "app shortcuts must be updated on the main thread".to_string())?;
            let app = UIApplication::sharedApplication(mtm);
            if shortcuts.is_empty() {
                // SAFETY: UIApplication shortcut updates run on the main thread.
                unsafe { app.setShortcutItems(Some(&NSArray::new())) };
                return Ok(());
            }
            use objc2::AnyThread;
            let items: Vec<_> = shortcuts
                .iter()
                .map(|s| {
                    let title = NSString::from_str(s.title.trim());
                    let subtitle = s.subtitle.as_deref().map(NSString::from_str);
                    unsafe {
                        // SAFETY: shortcut items are allocated and initialized on the main thread.
                        UIApplicationShortcutItem::initWithType_localizedTitle_localizedSubtitle_icon_userInfo(
                            UIApplicationShortcutItem::alloc(),
                            &NSString::from_str(s.id.trim()),
                            &title,
                            subtitle.as_deref(),
                            None,
                            None,
                        )
                    }
                })
                .collect();
            let array = NSArray::from_retained_slice(&items);
            // SAFETY: UIApplication shortcut updates run on the main thread.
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

static PENDING_SHORTCUT_LAUNCH: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Records a shortcut launch action delivered by the OS.
pub fn handle_shortcut_launch(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err("shortcut launch id must not be empty".to_string());
    }
    if trimmed.chars().count() > MAX_SHORTCUT_ID_LEN || contains_control_chars(trimmed) {
        return Err("shortcut launch id is too long or contains control characters".to_string());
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
    #[test]
    fn rejects_injection_and_out_of_range_inputs() {
        for invalid in [
            AppShortcut::new("bad;id", "Title"),
            AppShortcut::new("bad id", "Title"),
            AppShortcut::new("bad/id", "Title"),
            AppShortcut::new("bad\nid", "Title"),
            AppShortcut::new("new_tab", "Line\nExec=/bin/sh"),
            AppShortcut {
                id: "new_tab".into(),
                title: "Title".into(),
                subtitle: Some("bad\nsubtitle".into()),
                icon: Some("bad\ticon".into()),
            },
        ] {
            assert!(validate_shortcuts(&[invalid]).is_err());
        }

        let long_id = "a".repeat(MAX_SHORTCUT_ID_LEN + 1);
        assert!(validate_shortcuts(&[AppShortcut::new(long_id, "Title")]).is_err());
        let long_title = "t".repeat(MAX_SHORTCUT_TITLE_LEN + 1);
        assert!(validate_shortcuts(&[AppShortcut::new("new_tab", long_title)]).is_err());
        assert!(
            validate_shortcuts(&[AppShortcut {
                id: "new_tab".into(),
                title: "Title".into(),
                subtitle: Some("s".repeat(MAX_SHORTCUT_SUBTITLE_LEN + 1)),
                icon: None,
            }])
            .is_err()
        );
        assert!(
            validate_shortcuts(&[AppShortcut {
                id: "new_tab".into(),
                title: "Title".into(),
                subtitle: None,
                icon: Some("i".repeat(MAX_SHORTCUT_ICON_LEN + 1)),
            }])
            .is_err()
        );

        let too_many = (0..=MAX_APP_SHORTCUTS)
            .map(|index| AppShortcut::new(format!("action_{index}"), "Title"))
            .collect::<Vec<_>>();
        assert!(validate_shortcuts(&too_many).is_err());

        let valid = [AppShortcut::new("new_tab", "Title")];
        assert!(linux_desktop_entry_with_actions(&valid, "AmeUI\nExec=/bin/sh", "ameui").is_err());
        assert!(linux_desktop_entry_with_actions(&valid, "AmeUI", "ameui\nExec=/bin/sh").is_err());
        assert!(linux_desktop_entry_with_actions(&valid, "", "ameui").is_err());
        assert!(linux_desktop_entry_with_actions(&valid, "AmeUI", " ").is_err());
    }

    #[test]
    fn escapes_desktop_values_and_quotes_exec_arguments() {
        let shortcuts = [
            AppShortcut::new("new_tab", r"A \ B"),
            AppShortcut::new("open_file", "Open \"File\""),
        ];
        let desktop =
            linux_desktop_entry_with_actions(&shortcuts, "AmeUI", "/opt/My App/ameui").unwrap();
        assert!(desktop.contains(r"Name=A \\ B"));
        assert!(desktop.contains(r#"Name=Open "File""#));
        assert!(desktop.contains(r#"Exec="/opt/My App/ameui""#));
        assert!(desktop.contains(r#"Exec="/opt/My App/ameui" --shortcut new_tab"#));
        assert!(desktop.contains(r#"Exec="/opt/My App/ameui" --shortcut open_file"#));
    }

    #[cfg(target_os = "linux")]
    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ameui-shortcuts-{tag}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn validates_desktop_ids_and_writes_files_atomically() {
        let base = std::path::Path::new("/tmp/xdg");
        let path = linux_desktop_file_path_for(base, "org.example.App_1").unwrap();
        assert_eq!(
            path,
            base.join("applications").join("org.example.App_1.desktop")
        );
        for bad in [
            "",
            "..",
            ".",
            "../evil",
            "foo/bar",
            "foo\\bar",
            "bad\nname",
            "a b",
            ".hidden",
            "a..b",
        ] {
            assert!(
                linux_desktop_file_path_for(base, bad).is_err(),
                "accepted {bad:?}"
            );
        }

        let dir = temp_test_dir("atomic");
        let desktop_path = dir.join("app.desktop");
        write_desktop_file_atomic(&desktop_path, "first").unwrap();
        assert_eq!(std::fs::read_to_string(&desktop_path).unwrap(), "first");
        write_desktop_file_atomic(&desktop_path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&desktop_path).unwrap(), "second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        remove_desktop_file(&desktop_path).unwrap();
        remove_desktop_file(&desktop_path).unwrap();
        assert!(!desktop_path.exists());
        assert!(write_desktop_file_atomic(std::path::Path::new("/"), "x").is_err());
        assert!(remove_desktop_file(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
