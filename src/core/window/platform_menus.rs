use super::super::*;

impl<A: App> AmeApplication<A> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    pub(crate) fn install_system_tray(&mut self) -> Result<(), String> {
        if self.app.system_tray().is_some() {
            Err("system-tray icons are available only on desktop platforms".to_owned())
        } else {
            Ok(())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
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
                    let check = CheckMenuItem::with_id(
                        &item.id,
                        &item.label,
                        item.enabled,
                        checked,
                        accel,
                    );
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
            return Ok(());
        }

        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();

        #[cfg(target_os = "windows")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = _window
                .window_handle()
                .map_err(|error| format!("failed to get native window handle: {error}"))?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return Err("winit did not provide a Win32 window handle".to_owned());
            };
            // SAFETY: `window` remains owned by the application for at least as
            // long as the attached menu, and its HWND came from winit.
            unsafe { menu.init_for_hwnd(handle.hwnd.get() as isize) }
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
        }
        self.last_native_menus = groups;
        self.native_menu = Some(menu);
        Ok(())
    }

    pub(crate) fn refresh_native_menus(&mut self) {
        if let Some(window) = self.window.clone()
            && let Err(error) = self.install_native_menu(&window)
        {
            eprintln!("Ame UI could not refresh native menu bar: {error}");
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    pub(crate) fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars are not supported on this platform".to_owned())
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars require a GTK-backed window; this winit backend does not expose one".to_owned())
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
