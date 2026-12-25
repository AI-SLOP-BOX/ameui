//! Declarative native application menu bar model (`NSMenu` / DBusMenu) (#931).
//!
//! Lets desktop apps describe top-level menus, submenus, separators, check/radio
//! items, keyboard accelerators, and enabled state and store the active menu bar.

use std::sync::RwLock;

/// Individual entry inside an [`AppSubmenu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppMenuItem {
    Action {
        id: String,
        label: String,
        accelerator: Option<String>,
        enabled: bool,
        checked: Option<bool>,
    },
    Separator,
    Submenu(AppSubmenu),
}

/// Named menu or nested submenu containing ordered items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSubmenu {
    pub title: String,
    pub items: Vec<AppMenuItem>,
}

/// Declarative top-level application menu bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppMenu {
    pub menus: Vec<AppSubmenu>,
}

impl AppMenu {
    /// Count actionable leaf items matching `enabled_only` across all submenus.
    pub fn find_action(&self, target_id: &str) -> Option<&AppMenuItem> {
        fn search<'a>(items: &'a [AppMenuItem], target_id: &str) -> Option<&'a AppMenuItem> {
            for item in items {
                match item {
                    AppMenuItem::Action { id, .. } if id == target_id => return Some(item),
                    AppMenuItem::Submenu(sub) => {
                        if let Some(found) = search(&sub.items, target_id) {
                            return Some(found);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        for menu in &self.menus {
            if let Some(found) = search(&menu.items, target_id) {
                return Some(found);
            }
        }
        None
    }
}

static APP_MENU: RwLock<Option<AppMenu>> = RwLock::new(None);

/// Installs or replaces the active application menu bar.
pub fn set_app_menu(menu: Option<AppMenu>) {
    if let Ok(mut guard) = APP_MENU.write() {
        *guard = menu;
    }
}

/// Returns a clone of the active application menu bar, if installed.
pub fn app_menu() -> Option<AppMenu> {
    APP_MENU.read().ok().and_then(|guard| guard.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn builds_stores_and_looks_up_nested_app_menu_actions() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let menu = AppMenu {
            menus: vec![AppSubmenu {
                title: "File".to_owned(),
                items: vec![
                    AppMenuItem::Action {
                        id: "file.open".to_owned(),
                        label: "Open...".to_owned(),
                        accelerator: Some("Cmd+O".to_owned()),
                        enabled: true,
                        checked: None,
                    },
                    AppMenuItem::Separator,
                    AppMenuItem::Submenu(AppSubmenu {
                        title: "Export".to_owned(),
                        items: vec![AppMenuItem::Action {
                            id: "file.export.pdf".to_owned(),
                            label: "PDF".to_owned(),
                            accelerator: None,
                            enabled: true,
                            checked: Some(false),
                        }],
                    }),
                ],
            }],
        };

        set_app_menu(Some(menu));
        let active = app_menu().expect("menu installed");
        assert!(active.find_action("file.open").is_some());
        assert!(active.find_action("file.export.pdf").is_some());
        assert!(active.find_action("missing").is_none());
        set_app_menu(None);
    }
}
