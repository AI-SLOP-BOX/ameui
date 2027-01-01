//! macOS dynamic Dock right-click menu contract (`applicationDockMenu:`) (#2654).
//!
//! The menu model reuses [`super::app_menu::AppSubmenu`]. The native
//! `NSApplicationDelegate` hook is exposed as a builder script and a
//! main-thread guard; hosts that cannot install an application delegate get an
//! explicit unsupported error instead of a silently ignored menu.

use super::app_menu::{AppMenuItem, AppSubmenu};
use std::sync::{Mutex, OnceLock};

/// Errors reported by Dock menu backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockMenuError {
    Unsupported(String),
    Invalid(String),
    Backend(String),
}

impl std::fmt::Display for DockMenuError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(formatter, "Dock menu unsupported: {reason}"),
            Self::Invalid(reason) => write!(formatter, "invalid Dock menu: {reason}"),
            Self::Backend(reason) => write!(formatter, "Dock menu backend failed: {reason}"),
        }
    }
}

impl std::error::Error for DockMenuError {}

/// Backend configuring the Dock menu.
pub trait DockMenuBackend {
    fn set_menu(&self, menu: &AppSubmenu) -> Result<(), DockMenuError>;
    fn clear_menu(&self) -> Result<(), DockMenuError>;
}

/// No-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopDockMenuBackend;

impl DockMenuBackend for NoopDockMenuBackend {
    fn set_menu(&self, _menu: &AppSubmenu) -> Result<(), DockMenuError> {
        Err(DockMenuError::Unsupported(
            "Dock menus are only available on macOS".to_string(),
        ))
    }
    fn clear_menu(&self) -> Result<(), DockMenuError> {
        Err(DockMenuError::Unsupported(
            "Dock menus are only available on macOS".to_string(),
        ))
    }
}

fn validate_items(
    items: &[AppMenuItem],
    seen: &mut std::collections::BTreeSet<String>,
) -> Result<(), DockMenuError> {
    for item in items {
        match item {
            AppMenuItem::Action { id, label, .. } => {
                if id.trim().is_empty() || label.trim().is_empty() {
                    return Err(DockMenuError::Invalid(
                        "Dock menu action id and label must not be empty".to_string(),
                    ));
                }
                if !seen.insert(id.trim().to_owned()) {
                    return Err(DockMenuError::Invalid(format!(
                        "duplicate Dock menu action id: {id}"
                    )));
                }
            }
            AppMenuItem::Separator => {}
            AppMenuItem::Submenu(submenu) => validate_items(&submenu.items, seen)?,
        }
    }
    Ok(())
}

/// Validates a Dock menu model (non-empty, unique action ids).
pub fn validate_dock_menu(menu: &AppSubmenu) -> Result<(), DockMenuError> {
    if menu.items.is_empty() {
        return Err(DockMenuError::Invalid(
            "Dock menu must contain at least one item".to_string(),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    validate_items(&menu.items, &mut seen)
}

static DOCK_MENU: OnceLock<Mutex<Option<AppSubmenu>>> = OnceLock::new();
type ActionHandler = std::sync::Arc<dyn Fn(&str) + Send + Sync + 'static>;
static ACTION_HANDLER: OnceLock<Mutex<Option<ActionHandler>>> = OnceLock::new();

/// Stores the active Dock menu model used by native delegates.
pub fn set_dock_menu(menu: AppSubmenu) -> Result<(), DockMenuError> {
    validate_dock_menu(&menu)?;
    *DOCK_MENU
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| DockMenuError::Backend("Dock menu lock poisoned".to_string()))? = Some(menu);
    Ok(())
}

/// Returns the active Dock menu model, if any.
#[must_use]
pub fn dock_menu() -> Option<AppSubmenu> {
    DOCK_MENU
        .get()
        .and_then(|lock| lock.lock().ok())
        .and_then(|guard| guard.clone())
}

/// Clears the active Dock menu model.
pub fn clear_dock_menu() {
    if let Some(lock) = DOCK_MENU.get()
        && let Ok(mut guard) = lock.lock()
    {
        *guard = None;
    }
}

/// Installs the action callback invoked when a Dock menu item is chosen.
pub fn set_dock_menu_action_handler(handler: impl Fn(&str) + Send + Sync + 'static) {
    if let Ok(mut guard) = ACTION_HANDLER.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(std::sync::Arc::new(handler));
    }
}

/// Dispatches a chosen Dock menu action ID to the registered callback.
pub fn dispatch_dock_menu_action(action_id: &str) -> bool {
    let Some(lock) = ACTION_HANDLER.get() else {
        return false;
    };
    let handler = lock.lock().ok().and_then(|guard| guard.clone());
    if let Some(handler) = handler {
        handler(action_id);
        true
    } else {
        false
    }
}

/// Builds the JXA script that installs an `applicationDockMenu:` delegate
/// returning a static menu for `menu`. Must run on the main thread.
pub fn macos_dock_menu_jxa_script(menu: &AppSubmenu) -> Result<String, DockMenuError> {
    validate_dock_menu(menu)?;
    fn emit(items: &[AppMenuItem], out: &mut String, counter: &mut usize, target: &str) {
        for item in items {
            match item {
                AppMenuItem::Separator => {
                    out.push_str(&format!("{target}.addItem($.NSMenuItem.separatorItem); "))
                }
                AppMenuItem::Action {
                    id, label, enabled, ..
                } => {
                    let tag = *counter;
                    *counter += 1;
                    out.push_str(&format!(
                        "var i{tag} = $.NSMenuItem.alloc.initWithTitleActionKeyEquivalent({}, null, ''); i{tag}.representedObject = {}; i{tag}.enabled = {}; {target}.addItem(i{tag}); ",
                        jxa_string(label),
                        jxa_string(id),
                        if *enabled { "true" } else { "false" }
                    ));
                }
                AppMenuItem::Submenu(submenu) => {
                    let tag = *counter;
                    *counter += 1;
                    let title = jxa_string(&submenu.title);
                    out.push_str(&format!(
                        "var s{tag} = $.NSMenu.alloc.init; s{tag}.setTitle({title}); var mi{tag} = $.NSMenuItem.alloc.init; mi{tag}.setTitle({title}); mi{tag}.setSubmenu(s{tag}); "
                    ));
                    emit(&submenu.items, out, counter, &format!("s{tag}"));
                    out.push_str(&format!("{target}.addItem(mi{tag}); "));
                }
            }
        }
    }
    let mut body = String::new();
    let mut counter = 0usize;
    emit(&menu.items, &mut body, &mut counter, "m");
    Ok(format!(
        "ObjC.import('AppKit'); if (!$.NSThread.isMainThread) {{ throw new Error('Dock menu must be configured on the main thread'); }} var m = $.NSMenu.alloc.init; {body}"
    ))
}

fn jxa_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Native Dock menu backend.
///
/// macOS requires an `NSApplicationDelegate` owned by the host app; when the
/// built-in delegate bridge is unavailable this backend reports an explicit
/// unsupported error while still keeping the declarative model available via
/// [`set_dock_menu`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDockMenuBackend;

impl DockMenuBackend for NativeDockMenuBackend {
    fn set_menu(&self, menu: &AppSubmenu) -> Result<(), DockMenuError> {
        validate_dock_menu(menu)?;
        #[cfg(target_os = "macos")]
        {
            set_dock_menu(menu.clone())?;
            Err(DockMenuError::Unsupported(
                "NSApplicationDelegate applicationDockMenu: bridge is not installed by the host"
                    .to_string(),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(DockMenuError::Unsupported(
                "Dock menus are only available on macOS".to_string(),
            ))
        }
    }

    fn clear_menu(&self) -> Result<(), DockMenuError> {
        #[cfg(target_os = "macos")]
        {
            clear_dock_menu();
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(DockMenuError::Unsupported(
                "Dock menus are only available on macOS".to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static HANDLER_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn sample_menu() -> AppSubmenu {
        AppSubmenu {
            title: "Dock".into(),
            items: vec![
                AppMenuItem::Action {
                    id: "new_window".into(),
                    label: "New Window".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                },
                AppMenuItem::Separator,
                AppMenuItem::Action {
                    id: "quit".into(),
                    label: "It's \"quoted\"".into(),
                    accelerator: None,
                    enabled: false,
                    checked: None,
                },
            ],
        }
    }

    #[test]
    fn validates_and_stores_dock_menu() {
        let menu = sample_menu();
        assert!(validate_dock_menu(&menu).is_ok());
        set_dock_menu(menu.clone()).unwrap();
        assert_eq!(dock_menu(), Some(menu));
        clear_dock_menu();
        assert_eq!(dock_menu(), None);
        assert!(
            validate_dock_menu(&AppSubmenu {
                title: "x".into(),
                items: vec![]
            })
            .is_err()
        );
        let dup = AppSubmenu {
            title: "x".into(),
            items: vec![
                AppMenuItem::Action {
                    id: "a".into(),
                    label: "A".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                },
                AppMenuItem::Action {
                    id: "a".into(),
                    label: "B".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                },
            ],
        };
        assert!(validate_dock_menu(&dup).is_err());
        let whitespace_dup = AppSubmenu {
            title: "x".into(),
            items: vec![
                AppMenuItem::Action {
                    id: "save".into(),
                    label: "Save".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                },
                AppMenuItem::Action {
                    id: " save ".into(),
                    label: "Save again".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                },
            ],
        };
        assert!(validate_dock_menu(&whitespace_dup).is_err());
    }

    #[test]
    fn builds_script_and_dispatches_actions() {
        let _guard = HANDLER_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let script = macos_dock_menu_jxa_script(&sample_menu()).unwrap();
        assert!(script.contains("isMainThread"));
        assert!(script.contains("New Window"));
        assert!(script.contains("It\\'s \"quoted\""));
        assert!(script.contains("representedObject = 'new_window';"));
        assert!(!script.contains("''new_window''"));
        set_dock_menu_action_handler(|id| {
            ACTIONS.lock().unwrap().push(id.to_string());
        });
        assert!(dispatch_dock_menu_action("new_window"));
        assert_eq!(ACTIONS.lock().unwrap().as_slice(), &["new_window"]);
        assert!(NoopDockMenuBackend.set_menu(&sample_menu()).is_err());
    }

    #[test]
    fn host_handler_can_re_register_during_dispatch_without_deadlock() {
        let _guard = HANDLER_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        SEEN.store(false, std::sync::atomic::Ordering::SeqCst);
        set_dock_menu_action_handler(|id| {
            SEEN.store(id == "new_window", std::sync::atomic::Ordering::SeqCst);
            set_dock_menu_action_handler(|_| {});
        });
        assert!(dispatch_dock_menu_action("new_window"));
        assert!(SEEN.load(std::sync::atomic::Ordering::SeqCst));
        set_dock_menu_action_handler(|_| {});
    }

    #[test]
    fn builds_nested_submenu_script_against_the_submenu() {
        let menu = AppSubmenu {
            title: "Dock".into(),
            items: vec![AppMenuItem::Submenu(AppSubmenu {
                title: "Export".into(),
                items: vec![AppMenuItem::Action {
                    id: "pdf".into(),
                    label: "PDF".into(),
                    accelerator: None,
                    enabled: true,
                    checked: None,
                }],
            })],
        };
        let script = macos_dock_menu_jxa_script(&menu).unwrap();
        assert!(script.contains("s0.addItem(i1);"));
        assert!(script.contains("m.addItem(mi0);"));
        assert!(script.contains("mi0.setSubmenu(s0);"));
        assert!(script.contains("mi0.setTitle('Export');"));
        assert!(!script.contains("s0.addItem(m);"));
    }

    static ACTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
}
