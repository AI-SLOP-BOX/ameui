use super::super::*;

impl<A: App> AmeApplication<A> {
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    pub(crate) fn install_system_tray(&mut self) -> Result<(), String> {
        use tray_icon::{
            Icon, TrayIconBuilder,
            menu::{IsMenuItem, Menu, MenuItem},
        };

        let Some(config) = self.app.system_tray() else {
            return Ok(());
        };
        validate_system_tray_config(&config)?;
        let spec = super::super::tray_sync::system_tray_to_spec(&config);
        let mut items = Vec::with_capacity(config.items.len());
        for item in config.items {
            items.push(MenuItem::with_id(
                format!("__ame_tray__{}", item.id),
                item.label,
                item.enabled,
                None,
            ));
        }
        let menu = Menu::new();
        let item_refs: Vec<&dyn IsMenuItem> =
            items.iter().map(|item| item as &dyn IsMenuItem).collect();
        menu.append_items(&item_refs)
            .map_err(|error| format!("failed to create system-tray menu: {error}"))?;
        let icon = Icon::from_rgba(config.icon_rgba, config.icon_width, config.icon_height)
            .map_err(|error| format!("invalid system-tray icon: {error}"))?;
        self.tray_icon = Some(
            TrayIconBuilder::new()
                .with_tooltip(config.tooltip)
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|error| format!("failed to create system-tray icon: {error}"))?,
        );
        self.last_tray_spec = Some(spec);
        Ok(())
    }

    #[cfg(not(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    )))]
    pub(crate) fn install_system_tray(&mut self) -> Result<(), String> {
        if self.app.system_tray().is_some() {
            Err("system-tray icons are available only on desktop platforms".to_owned())
        } else {
            Ok(())
        }
    }

    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
    fn detach_native_menu(menu: &mut Option<muda::Menu>, _window: &Window) {
        if let Some(menu) = menu.take() {
            #[cfg(target_os = "macos")]
            menu.remove_for_nsapp();
            #[cfg(target_os = "windows")]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(handle) = _window.window_handle()
                    && let RawWindowHandle::Win32(handle) = handle.as_raw()
                {
                    // SAFETY: the HWND came from winit and belongs to this window.
                    let _ = unsafe { menu.remove_for_hwnd(handle.hwnd.get()) };
                }
            }
        }
    }

    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
    pub(crate) fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        use muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
        use std::collections::HashSet;

        fn append_items(
            submenu: &Submenu,
            items: &[crate::app::NativeMenuItem],
            ids: &mut HashSet<String>,
        ) -> Result<(), String> {
            for item in items {
                if item.separator {
                    submenu
                        .append(&PredefinedMenuItem::separator())
                        .map_err(|error| format!("failed to append separator: {error}"))?;
                    continue;
                }
                if !item.submenu.is_empty() {
                    if item.label.trim().is_empty() {
                        return Err("native submenu labels cannot be empty".to_owned());
                    }
                    let nested = Submenu::new(&item.label, item.enabled);
                    append_items(&nested, &item.submenu, ids)?;
                    submenu
                        .append(&nested)
                        .map_err(|error| format!("failed to append submenu: {error}"))?;
                    continue;
                }
                if item.id.trim().is_empty() || item.label.trim().is_empty() {
                    return Err("native menu item ids and labels cannot be empty".to_owned());
                }
                if item.id.starts_with("__ame_tray__") {
                    return Err(
                        "native menu item ids may not use the reserved system-tray prefix"
                            .to_owned(),
                    );
                }
                if !ids.insert(item.id.clone()) {
                    return Err(format!("duplicate native menu action id `{}`", item.id));
                }
                let accel = item
                    .shortcut
                    .as_ref()
                    .and_then(|s| crate::app::native_menu_accelerator(s).ok());
                if let Some(checked) = item.checked {
                    let check =
                        CheckMenuItem::with_id(&item.id, &item.label, item.enabled, checked, accel);
                    submenu
                        .append(&check)
                        .map_err(|error| format!("failed to append check menu item: {error}"))?;
                } else {
                    let entry = MenuItem::with_id(&item.id, &item.label, item.enabled, accel);
                    submenu
                        .append(&entry)
                        .map_err(|error| format!("failed to append menu item: {error}"))?;
                }
            }
            Ok(())
        }

        let groups = self.app.native_menus();
        if groups == self.last_native_menus && self.native_menu.is_some() {
            return Ok(());
        }
        if groups.is_empty() {
            self.last_native_menus.clear();
            Self::detach_native_menu(&mut self.native_menu, _window);
            return Ok(());
        }
        let mut ids = HashSet::new();
        let menu = Menu::new();
        let mut has_items = false;
        for group in &groups {
            if group.title.trim().is_empty() {
                return Err("native menu titles cannot be empty".to_owned());
            }
            if group.items.is_empty() {
                continue;
            }
            let submenu = Submenu::new(&group.title, true);
            append_items(&submenu, &group.items, &mut ids)?;
            menu.append(&submenu)
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
            has_items = true;
        }
        if !has_items {
            self.last_native_menus.clear();
            Self::detach_native_menu(&mut self.native_menu, _window);
            return Ok(());
        }

        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();

        #[cfg(target_os = "windows")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            Self::detach_native_menu(&mut self.native_menu, _window);
            let handle = _window
                .window_handle()
                .map_err(|error| format!("failed to get native window handle: {error}"))?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return Err("winit did not provide a Win32 window handle".to_owned());
            };
            // SAFETY: `window` remains owned by the application for at least as
            // long as the attached menu, and its HWND came from winit.
            unsafe { menu.init_for_hwnd(handle.hwnd.get()) }
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
        }
        self.last_native_menus = groups;
        self.native_menu = Some(menu);
        Ok(())
    }

    pub(crate) fn refresh_native_menus(&mut self) {
        if let Some(window) = self.window.clone() {
            match self.install_native_menu(&window) {
                Ok(()) => {
                    #[cfg(target_os = "linux")]
                    window.request_redraw();
                }
                Err(error) => eprintln!("Ame UI could not refresh native menu bar: {error}"),
            }
        }
    }

    #[cfg(not(any(
        target_os = "linux",
        all(feature = "tray", any(target_os = "macos", target_os = "windows"))
    )))]
    pub(crate) fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars are not available in this build".to_owned())
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        self.last_native_menus = self.app.native_menus();
        Ok(())
    }

    pub(crate) fn maybe_wrap_with_in_window_menu_bar(
        &self,
        view: crate::view::View,
    ) -> crate::view::View {
        #[cfg(target_os = "linux")]
        {
            wrap_view_with_in_window_menu_bar(&self.last_native_menus, view)
        }
        #[cfg(not(target_os = "linux"))]
        {
            view
        }
    }

    pub(crate) fn dispatch_context_menu_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        pointer_pos: Option<(f64, f64)>,
    ) {
        if let Some(native_id) = action_id.strip_prefix(NATIVE_MENU_ACTION_PREFIX) {
            self.app.on_native_menu_action(native_id);
            return;
        }
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id: action_id.clone(),
            value: None,
        });
        if let Some((x, y)) = pointer_pos {
            self.app.on_event(&AmeEvent::ContextMenuActivated {
                target,
                action_id,
                x,
                y,
            });
        }
    }

    /// Creates any CustomCursorSource registrations recorded before the
    /// first window existed. Idempotent: already-created cursors stay cached.
    pub(crate) fn create_custom_cursors(&mut self, event_loop: &ActiveEventLoop) {
        let pending = std::mem::take(&mut self.pending_custom_cursors);
        for (name, rgba, width, height, hotspot_x, hotspot_y) in pending {
            match winit::window::CustomCursor::from_rgba(rgba, width, height, hotspot_x, hotspot_y)
            {
                Ok(source) => {
                    self.custom_cursors
                        .insert(name, event_loop.create_custom_cursor(source));
                }
                Err(error) => {
                    eprintln!("Ame UI could not create custom cursor `{name}`: {error}");
                }
            }
        }
    }

    /// Applies a named registered cursor to the active window. Returns an
    /// error instead of panicking when the name is unknown.
    pub(crate) fn set_named_cursor(&mut self, name: &str) -> Result<(), String> {
        let Some(cursor) = self.custom_cursors.get(name) else {
            return Err(format!(
                "custom cursor `{name}` was not registered or failed to create"
            ));
        };
        let Some(window) = self.window.as_ref() else {
            return Ok(());
        };
        window.set_cursor(winit::window::Cursor::Custom(cursor.clone()));
        Ok(())
    }
}

pub(crate) const NATIVE_MENU_ACTION_PREFIX: &str = "__ame_native_menu__:";

#[cfg(any(target_os = "linux", test))]
fn format_shortcut_label(shortcut: &crate::event::Shortcut) -> String {
    let mut parts = Vec::new();
    if shortcut.modifiers.control {
        parts.push("Ctrl");
    }
    if shortcut.modifiers.super_key {
        parts.push("Super");
    }
    if shortcut.modifiers.alt {
        parts.push("Alt");
    }
    if shortcut.modifiers.shift {
        parts.push("Shift");
    }
    parts.push(shortcut.key.as_str());
    parts.join("+")
}

#[cfg(any(target_os = "linux", test))]
fn native_item_to_context_item(item: &crate::app::NativeMenuItem) -> crate::view::ContextMenuItem {
    if item.separator {
        return crate::view::ContextMenuItem::separator();
    }
    let mut display_label = item.label.clone();
    if let Some(shortcut) = &item.shortcut {
        display_label.push_str("    ");
        display_label.push_str(&format_shortcut_label(shortcut));
    }
    if !item.submenu.is_empty() {
        let children = item
            .submenu
            .iter()
            .map(native_item_to_context_item)
            .collect::<Vec<_>>();
        return crate::view::ContextMenuItem::submenu(display_label, children)
            .disabled(!item.enabled)
            .checked(item.checked.unwrap_or(false));
    }
    let action_id = format!("{NATIVE_MENU_ACTION_PREFIX}{}", item.id);
    crate::view::ContextMenuItem::new(action_id, display_label)
        .disabled(!item.enabled)
        .checked(item.checked.unwrap_or(false))
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn build_in_window_native_menu_bar(
    menus: &[crate::app::NativeMenu],
) -> crate::view::View {
    let buttons = menus
        .iter()
        .map(|menu| {
            let context_items = menu
                .items
                .iter()
                .map(native_item_to_context_item)
                .collect::<Vec<_>>();
            let button = crate::view::ButtonView::new(menu.title.clone())
                .small()
                .secondary();
            crate::view::View::context_menu(crate::view::View::Button(button), context_items)
        })
        .collect::<Vec<_>>();
    crate::view::View::accessible(
        crate::view::View::HStack(buttons),
        crate::view::AccessibilityRole::Group,
        "MenuBar",
    )
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn wrap_view_with_in_window_menu_bar(
    menus: &[crate::app::NativeMenu],
    content: crate::view::View,
) -> crate::view::View {
    if menus.is_empty() {
        return content;
    }
    crate::view::View::VStack(vec![
        build_in_window_native_menu_bar(menus),
        content.grow(1),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{NativeMenu, NativeMenuItem};

    #[test]
    fn in_window_menu_bar_builds_valid_tree_from_native_menus() {
        let menus = vec![
            NativeMenu::new(
                "File",
                vec![
                    NativeMenuItem::new("file.new", "New")
                        .shortcut("Ctrl+N")
                        .unwrap(),
                    NativeMenuItem::separator(),
                    NativeMenuItem::submenu(
                        "Recent",
                        vec![NativeMenuItem::new("file.recent.0", "demo.ame").checked(true)],
                    ),
                ],
            ),
            NativeMenu::new(
                "Edit",
                vec![NativeMenuItem::new("edit.undo", "Undo").enabled(false)],
            ),
        ];
        let wrapped = wrap_view_with_in_window_menu_bar(&menus, crate::view::Text("Hello"));
        let built = wrapped
            .build()
            .expect("in-window menu bar builds valid view tree");
        let root_children = &built.tree.root.children;
        assert_eq!(root_children.len(), 2);
        assert_eq!(
            root_children[0]
                .accessibility
                .as_ref()
                .and_then(|a| a.name.as_deref()),
            Some("MenuBar")
        );
        assert_eq!(root_children[0].children.len(), 2);
    }

    #[test]
    fn wrap_view_with_empty_menus_returns_content_unchanged() {
        let wrapped = wrap_view_with_in_window_menu_bar(&[], crate::view::Text("Solo"));
        let built = wrapped.build().expect("solo view builds");
        assert!(built.tree.root.children.is_empty());
    }
}
