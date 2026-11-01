use super::*;

impl<A: App> AmeApplication<A> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fn install_system_tray(&mut self) -> Result<(), String> {
        use tray_icon::{
            Icon, TrayIconBuilder,
            menu::{IsMenuItem, Menu, MenuItem},
        };

        let Some(config) = self.app.system_tray() else {
            return Ok(());
        };
        validate_system_tray_config(&config)?;
        let mut items = Vec::with_capacity(config.items.len());
        for item in config.items {
            items.push(MenuItem::with_id(
                format!("__ame_app_{}____ame_tray__{}", self.app_id, item.id),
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
        self.runtime.tray_icon = Some(
            TrayIconBuilder::new()
                .with_id(format!("ame-app-{}", self.app_id))
                .with_tooltip(config.tooltip)
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|error| format!("failed to create system-tray icon: {error}"))?,
        );
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn install_system_tray(&mut self) -> Result<(), String> {
        if self.app.system_tray().is_some() {
            Err("system-tray icons are available only on desktop platforms".to_owned())
        } else {
            Ok(())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        use muda::{IsMenuItem, Menu, MenuItem, Submenu};
        use std::collections::HashSet;

        // macOS exposes one application menu for the whole process. Keep it
        // attached to the first app instance instead of letting later windows
        // silently replace the global menu.
        #[cfg(target_os = "macos")]
        if self.app_id != 0 {
            return Ok(());
        }

        let groups = self.app.native_menus();
        if groups.is_empty() {
            return Ok(());
        }
        let mut ids = HashSet::new();
        let mut accelerators = HashSet::new();
        let menu = Menu::new();
        let mut has_items = false;
        for group in groups {
            if group.title.trim().is_empty() {
                return Err("native menu titles cannot be empty".to_owned());
            }
            if group.items.is_empty() {
                continue;
            }
            let mut items = Vec::with_capacity(group.items.len());
            for item in group.items {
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
                let accelerator = item
                    .shortcut
                    .as_ref()
                    .map(crate::app::native_menu_accelerator)
                    .transpose()?;
                if let Some(accelerator) = &accelerator
                    && !accelerators.insert(accelerator.id())
                {
                    return Err(format!(
                        "duplicate native menu accelerator on item `{}`",
                        item.id
                    ));
                }
                let menu_item = MenuItem::with_id(
                    format!("__ame_app_{}__{}", self.app_id, item.id),
                    item.label,
                    item.enabled,
                    None,
                );
                if let Some(accelerator) = accelerator {
                    menu_item
                        .set_key_accelerator(Some(accelerator))
                        .map_err(|error| format!("failed to set native menu shortcut: {error}"))?;
                }
                items.push(menu_item);
            }
            let item_refs: Vec<&dyn IsMenuItem> =
                items.iter().map(|item| item as &dyn IsMenuItem).collect();
            let submenu = Submenu::with_items(group.title, true, &item_refs)
                .map_err(|error| format!("failed to create native menu: {error}"))?;
            menu.append(&submenu)
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
            has_items = true;
        }
        if !has_items {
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
        self.runtime.native_menu = Some(menu);
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars are not supported on this platform".to_owned())
        }
    }

    #[cfg(target_os = "linux")]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars require a GTK-backed window; this winit backend does not expose one".to_owned())
        }
    }

    pub(super) fn initialize(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        if self.runtime.window.is_some() {
            return Ok(());
        }

        let mut config = self.app.window_config();
        // Automatically adapt window size to active display work area so developers
        // don't have to manually adjust sizes per monitor.
        let monitor = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next());
        if let Some(monitor) = monitor {
            let scale = valid_scale_factor(monitor.scale_factor());
            let mon_phys = monitor.size();
            let mon_width = (f64::from(mon_phys.width) / scale).max(320.0);
            let mon_height = (f64::from(mon_phys.height) / scale).max(240.0);
            // Allow up to ~94% of screen width and ~88% of screen height (leaving room for menu bar/dock/taskbars)
            let max_w = (mon_width * 0.94).floor();
            let max_h = (mon_height * 0.88).floor();
            if config.width > max_w {
                config.width = max_w;
            }
            if config.height > max_h {
                config.height = max_h;
            }
        }
        self.runtime.window_config = Some(config.clone());
        let window = Arc::new(
            event_loop
                .create_window(window_attributes(&config).with_visible(false))
                .map_err(|error| format!("failed to create Ame UI window: {error}"))?,
        );
        self.app.on_window_ready(&window);
        #[cfg(target_os = "ios")]
        {
            use winit::platform::ios::WindowExtIOS;
            window.recognize_pinch_gesture(true);
            window.recognize_rotation_gesture(true);
            window.recognize_pan_gesture(true, 2, 2);
        }
        self.install_native_menu(&window)?;
        #[cfg(feature = "accessibility")]
        {
            self.runtime.accesskit_adapter = self.event_loop_proxy.as_ref().map(|proxy| {
                AccessKitAdapter::with_event_loop_proxy(event_loop, &window, proxy.clone())
            });
            self.runtime.accessibility_active = false;
        }
        self.runtime.widgets.set_accessibility_enabled(false);
        #[cfg(feature = "accessibility")]
        {
            self.runtime.accessibility_window_title = config.title.clone();
        }
        let fullscreen = self.app.window_fullscreen();
        window.set_fullscreen(fullscreen.then(|| Fullscreen::Borderless(window.current_monitor())));
        self.runtime.window_fullscreen = fullscreen;
        window.set_maximized(false);
        let _ = window.request_inner_size(LogicalSize::new(config.width, config.height));
        let size = window.inner_size();
        let scale_factor = valid_scale_factor(window.scale_factor());
        self.app.on_event(&AmeEvent::Resized {
            width: (f64::from(size.width) / scale_factor).round() as u32,
            height: (f64::from(size.height) / scale_factor).round() as u32,
        });
        let surface = pollster::block_on(self.context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            vello::wgpu::PresentMode::AutoVsync,
        ))
        .map_err(|error| format!("failed to create wgpu surface: {error}"))?;

        let device = &self.context.devices[surface.dev_id].device;
        if std::env::var_os("AME_UI_DIAGNOSTICS").is_some() {
            let adapter = device.adapter_info();
            eprintln!(
                "Ame UI GPU: {} ({:?}, {:?}); Vello CPU fallback disabled",
                adapter.name, adapter.backend, adapter.device_type
            );
        }
        let engine =
            Engine::new(device).map_err(|error| format!("failed to initialize Vello: {error}"))?;

        self.install_system_tray()?;

        window.request_redraw();
        self.runtime.window = Some(window.clone());
        if let Some(theme) = window.theme() {
            self.app
                .on_event(&crate::event::AmeEvent::SystemThemeChanged {
                    dark: theme == winit::window::Theme::Dark,
                });
        }
        self.sync_window_title();
        self.runtime.surface = Some(surface);
        self.runtime.engine = Some(engine);
        self.sync_window_runtime_config();
        if let Some(position) = self.runtime.pending_initial_position.take() {
            let monitors = window
                .available_monitors()
                .map(|monitor| (monitor.position(), monitor.size()));
            window.set_outer_position(keep_window_reachable(
                position,
                window.outer_size(),
                monitors,
            ));
        }
        window.set_visible(true);
        Ok(())
    }
}
