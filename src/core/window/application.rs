use super::*;
use crate::app::WindowPlacement;
use std::collections::HashMap;

// Declared here (rather than in window.rs) so the new native CSD bridge stays
// inside the files owned by this change. `#[path]` is relative to this file's
// directory, i.e. src/core/window/csd_native.rs.
#[path = "csd_native.rs"]
pub(super) mod csd_native;

/// Computes the physical outer position that centers a `window_w x window_h`
/// window inside a work area given by `(work_area_x, work_area_y, work_area_w,
/// work_area_h)`. All values are physical pixels; the work-area origin may be
/// negative on a multi-monitor setup.
///
/// The result is clamped so the window's top-left never moves before the work
/// area origin (which also keeps it non-negative for an origin at `0,0`) and,
/// whenever the window fits, never extends past the far edge. When the window
/// is larger than the work area, the position collapses to the origin rather
/// than going negative / off-screen.
pub(crate) fn centered_outer_position(
    work_area_x: i32,
    work_area_y: i32,
    work_area_w: u32,
    work_area_h: u32,
    window_w: u32,
    window_h: u32,
) -> (i32, i32) {
    fn axis(origin: i32, area: u32, window: u32) -> i32 {
        let origin = i64::from(origin);
        let area = i64::from(area);
        let window = i64::from(window);
        let centered = origin + (area - window) / 2;
        // `lower` keeps the top-left at or after the work-area origin; `upper`
        // additionally keeps the window inside the far edge when it fits.
        let lower = origin;
        let upper = (origin + area - window).max(lower);
        centered.clamp(lower, upper) as i32
    }

    (
        axis(work_area_x, work_area_w, window_w),
        axis(work_area_y, work_area_h, window_h),
    )
}

#[cfg(test)]
mod centered_outer_position_tests {
    use super::centered_outer_position;

    #[test]
    fn centers_exactly_when_window_fits() {
        assert_eq!(
            centered_outer_position(0, 0, 1000, 800, 400, 300),
            (300, 250)
        );
    }

    #[test]
    fn clamps_to_origin_when_window_is_larger_than_work_area() {
        // Naive centering would produce (-100, -150); the window must instead
        // keep its top-left at the work-area origin.
        assert_eq!(centered_outer_position(0, 0, 800, 600, 1000, 900), (0, 0));
    }

    #[test]
    fn honors_non_zero_work_area_origin() {
        assert_eq!(
            centered_outer_position(100, 50, 900, 700, 300, 200),
            (400, 300)
        );
        // A monitor to the left of the primary one has a negative origin; the
        // center is still relative to that monitor, not the global origin.
        assert_eq!(
            centered_outer_position(-1920, 0, 1920, 1080, 960, 540),
            (-1440, 270)
        );
    }

    #[test]
    fn is_safe_for_zero_sized_inputs() {
        assert_eq!(centered_outer_position(0, 0, 0, 0, 0, 0), (0, 0));
        assert_eq!(centered_outer_position(0, 0, 100, 100, 0, 0), (50, 50));
        assert_eq!(centered_outer_position(0, 0, 0, 0, 100, 100), (0, 0));
    }
}

#[derive(Default)]
pub(crate) struct PointerDispatchProfile {
    pub(crate) samples: u16,
    pub(crate) total_ms: f64,
    pub(crate) max_ms: f64,
    pub(crate) over_budget: u16,
}

impl PointerDispatchProfile {
    pub(crate) fn record(&mut self, elapsed_ms: f64) {
        self.samples += 1;
        self.total_ms += elapsed_ms;
        self.max_ms = self.max_ms.max(elapsed_ms);
        if elapsed_ms > 0.1 {
            self.over_budget += 1;
        }
        if self.samples == 120 {
            // Aggregate high-frequency pointer events instead of printing in
            // the hot path, which would distort the latency being measured.
            eprintln!(
                "ame-ui pointer dispatch: avg={:.3}ms max={:.3}ms over_0.1ms={}/120",
                self.total_ms / f64::from(self.samples),
                self.max_ms,
                self.over_budget,
            );
            *self = Self::default();
        }
    }
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn sync_window_title(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let mut title = self.app.window_config().title;
        if self.app.window_modified() {
            title.push_str(" *");
        }
        if self.applied_window_title.as_deref() != Some(title.as_str()) {
            window.set_title(&title);
            self.accessibility_window_title.clone_from(&title);
            self.applied_window_title = Some(title);
        }
        self.sync_system_tray();
    }

    pub(crate) fn new(app: A, state_context: StateContext, view_state: ViewStateStore) -> Self {
        let mut widgets = WidgetRenderer::new();
        // REQ-709: the native window paints plain text as vector outlines; the
        // headless harness keeps the CPU raster its pixel pins read back.
        widgets.set_gpu_glyph_text(true);
        widgets.set_scroll_physics(app.scroll_physics());
        widgets.set_max_content_width(app.content_max_width());
        for font in app.font_data() {
            if let Err(error) = widgets.load_font_data(font) {
                eprintln!("Ame UI ignored an app font that could not be registered: {error}");
            }
        }
        widgets.set_font_family(app.font_family());
        widgets.set_font_profile(app.font_profile());
        widgets.set_full_bleed(app.full_bleed_layout());
        let mut seen_cursor_names = std::collections::HashSet::new();
        let pending_custom_cursors = app
            .custom_cursors()
            .into_iter()
            .filter_map(|spec| match spec.validate() {
                Ok(()) => {
                    if !seen_cursor_names.insert(spec.name.clone()) {
                        eprintln!(
                            "Ame UI ignored duplicate custom cursor registration `{}`; the first entry wins",
                            spec.name
                        );
                        None
                    } else {
                        Some((
                            spec.name,
                            spec.rgba,
                            spec.width,
                            spec.height,
                            spec.hotspot_x,
                            spec.hotspot_y,
                        ))
                    }
                }
                Err(error) => {
                    eprintln!("Ame UI ignored an invalid custom cursor registration: {error}");
                    None
                }
            })
            .collect();
        Self {
            context: RenderContext::new(),
            window: None,
            surface: None,
            accesskit_adapter: None,
            event_loop_proxy: None,
            #[cfg(target_os = "macos")]
            stylus_monitor: None,
            hotkey_monitor: None,
            app_event_sender_ready: false,
            accessibility_active: false,
            accessibility_window_title: String::new(),
            pending_surface_size: None,
            engine: None,
            pointer_position: None,
            pointer_gestures: interaction_state::PointerGestureMachine::default(),
            #[cfg(target_os = "android")]
            touch_gestures: AndroidTouchGestures::default(),
            ime_enabled: false,
            ime_composing: false,
            modifiers: KeyModifiers::default(),
            key_sequences: crate::key_sequence::KeySequenceMatcher::default(),
            shortcut_sequences: crate::shortcut_sequence::SequenceMatcher::new(),
            text_selection: interaction_state::TextSelectionMachine::default(),
            canvas_pointer_capture: None,
            canvas_move_coalescer: crate::app::CanvasMoveCoalescer::default(),
            canvas_move_window_start: None,
            canvas_pointer_focus: None,
            hovered_canvas: None,
            last_canvas_click: None,
            last_focused_text: None,
            app,
            window_config: None,
            applied_window_title: None,
            widgets,
            actions: ActionRegistry::default(),
            clipboard: None,
            state_context,
            view_state,
            last_view_tree: None,
            view_dependencies_complete: false,
            tracked_view_state_ids: std::collections::HashSet::new(),
            last_node_count: 0,
            last_layout_scale_bits: None,
            last_resize_redraw: None,
            resize_redraw_due: None,
            last_ime_allowed: None,
            last_ime_cursor_area: None,
            caret_blink_due: None,
            canvas_redraw_due: None,
            app_tick_due: None,
            window_mapped: false,
            surface_stall_count: 0,
            canvas_only_redraw: false,
            window_occluded: false,
            debounce_due: None,
            text_change_debounces: std::collections::HashMap::new(),
            event_entry_instant: Instant::now(),
            pending_input_releases: Default::default(),
            pending_custom_cursors,
            custom_cursors: HashMap::new(),
            frame_index: 0,
            last_presented_frame: None,
            last_frame_metrics: None,
            last_gpu_profile: None,
            task_manager: None,
            profile_pointer_dispatch: std::env::var_os("AME_UI_PROFILE_INPUT").is_some(),
            pointer_dispatch_profile: PointerDispatchProfile::default(),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_menu: None,
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            tray_icon: None,
            last_tray_spec: None,
            last_native_menus: Vec::new(),
            slider_undo_coalescer: crate::undo_coalesce::UndoCoalescer::new(),
            multi_window: multi_window_host::MultiWindowHost::new(),
        }
    }

    pub(crate) fn set_event_loop_proxy(&mut self, proxy: EventLoopProxy<RuntimeEvent>) {
        self.multi_window.set_event_loop_proxy(proxy.clone());
        self.event_loop_proxy = Some(proxy);
    }

    /// Routes an `AppMessage` received on the native event loop. Deep links
    /// ride this channel from any thread via `AppEventSender::send_deep_link`
    /// and are decoded before delivery; every other message reaches the app
    /// unchanged as `AmeEvent::AppMessage`.
    pub(crate) fn dispatch_app_message(&mut self, message: &str) {
        if let Some((id, outcome)) = crate::platform::dialog_channel::decode_dialog_result_message(message) {
            self.app.on_event(&AmeEvent::DialogResult {
                id: id.clone(),
                outcome: outcome.clone(),
            });
            self.app.on_dialog_result(&id, &outcome);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        } else if let Some(url) = crate::deep_link::decode_deep_link_message(message) {
            if let Err(error) = self.dispatch_deep_link(url) {
                eprintln!("Ame UI ignored an invalid deep link: {error}");
            }
        } else {
            self.app.on_event(&AmeEvent::AppMessage(message.to_owned()));
        }
    }

    /// Parse a raw OS-level `ame://...` URL and deliver it to the app.
    ///
    /// This is the single delivery point for deep links. Hosts normally reach
    /// it through `AppEventSender::send_deep_link`, which forwards the URL
    /// through the native event loop; the method is also called directly when
    /// already on that thread. Parsing happens first, so a malformed URL
    /// returns an honest `Err(String)` and is never delivered to the app.
    pub(crate) fn dispatch_deep_link(&mut self, raw: &str) -> Result<(), String> {
        let link = crate::deep_link::parse_ame_deep_link(raw)
            .map_err(|error| format!("invalid deep link: {error}"))?;
        crate::deep_link::trace_deep_link(&link);
        self.app.on_event(&AmeEvent::DeepLink(link.clone()));
        self.app.on_deep_link(link);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        Ok(())
    }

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
        let spec = super::tray_sync::system_tray_to_spec(&config);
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
            items: &[NativeMenuItem],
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
                    .and_then(|s| crate::app::config::native_menu_accelerator(s).ok());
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

    pub(crate) fn initialize(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        if self.window.is_some() {
            return Ok(());
        }

        // Honour the app's explicit `window_config` size. A previous version
        // silently clamped width/height to 94%/88% of the monitor, which broke
        // any app that requested a specific canvas (e.g. a 620x1082 reference
        // panel became 620x1056 on a 1200px-tall Xvfb). The OS / window manager
        // already constrains windows that genuinely do not fit, so pre-emptive
        // shrinking only surprises developers and mis-sizes the render surface.
        let config = self.app.window_config();
        self.window_config = Some(config.clone());
        let window = Arc::new(
            event_loop
                .create_window(window_attributes(&config).with_visible(false))
                .map_err(|error| format!("failed to create Ame UI window: {error}"))?,
        );
        // Make the primary window reachable by the managed window-command API
        // so modal-style apps can recenter it after the user moves it.
        crate::app::WindowManager::register_native_window(
            crate::app::window_manager::PRIMARY_WINDOW_KEY,
            Arc::clone(&window),
        );
        self.multi_window.register_primary(window.id());
        // REQ-529 / CSD: validate the declared spec once at startup and, only
        // for an app that explicitly opted in, install the native transparent
        // window + rounded backing layer. Other apps keep their native chrome.
        let csd_spec = csd_native::validated_spec_or_default(&config);
        if config.csd && config.titlebar_hidden {
            if let Err(error) = csd_native::apply_native_csd(&window, csd_spec) {
                eprintln!("Ame UI could not install native CSD: {error}");
            }
        }
        #[cfg(target_os = "ios")]
        {
            use winit::platform::ios::WindowExtIOS;
            window.recognize_pinch_gesture(true);
            window.recognize_rotation_gesture(true);
            window.recognize_pan_gesture(true, 2, 2);
        }
        self.install_native_menu(&window)?;
        self.accesskit_adapter = self.event_loop_proxy.as_ref().map(|proxy| {
            AccessKitAdapter::with_event_loop_proxy(event_loop, &window, proxy.clone())
        });
        self.accessibility_active = false;
        self.widgets.set_accessibility_enabled(false);
        self.accessibility_window_title = config.title.clone();
        // Center before the window is mapped so the OS never flashes it at a
        // default position first. The window already carries its final size
        // (set through `window_attributes`), so `outer_size` is reliable here.
        // Physical pixels are used throughout, so no scale-factor conversion is
        // needed for `set_outer_position`.
        let monitors: Vec<(i32, i32, u32, u32, f64)> = event_loop
            .available_monitors()
            .map(|m| {
                let p = m.position();
                let s = m.size();
                (p.x, p.y, s.width, s.height, valid_scale_factor(m.scale_factor()))
            })
            .collect();
        let raw_restored = config
            .restore_geometry
            .as_deref()
            .and_then(crate::app::WindowGeometry::load_from_path);
        let restored = raw_restored.map(|g| {
            if let Some(clamped) = g.clone().clamp_to_available_monitors(
                &monitors,
                config.min_width,
                config.min_height,
            ) {
                if let (Some(cx), Some(cy)) = (clamped.x, clamped.y) {
                    window.set_outer_position(PhysicalPosition::new(cx, cy));
                }
                clamped
            } else {
                let mut cleared = g;
                cleared.x = None;
                cleared.y = None;
                cleared
            }
        });
        let has_restored_pos = restored.as_ref().is_some_and(|g| g.x.is_some() && g.y.is_some());
        if (config.placement == WindowPlacement::Center || raw_restored.is_some()) && !has_restored_pos {
            let monitor = window
                .current_monitor()
                .or_else(|| event_loop.primary_monitor());
            if let Some(monitor) = monitor {
                let origin = monitor.position();
                let area = monitor.size();
                let outer = window.outer_size();
                let (x, y) = centered_outer_position(
                    origin.x,
                    origin.y,
                    area.width,
                    area.height,
                    outer.width,
                    outer.height,
                );
                window.set_outer_position(PhysicalPosition::new(x, y));
            }
        }
        window.set_visible(true);
        // A freshly mapped winit window is not guaranteed to be the OS key
        // window (notably on macOS). Without this, keyboard events never
        // reach the app until the user clicks, which breaks focus-free
        // global-hotkey apps and any app that relies on global keys at startup.
        window.focus_window();
        window.set_fullscreen(None);
        let restored_maximized = restored.as_ref().is_some_and(|g| g.maximized);
        window.set_maximized(restored_maximized);
        if !restored_maximized {
            let (target_w, target_h) = restored.as_ref().map_or(
                (config.width, config.height),
                |g| (g.width.max(config.min_width), g.height.max(config.min_height)),
            );
            let _ = window.request_inner_size(LogicalSize::new(target_w, target_h));
        }
        let size = window.inner_size();
        let scale_factor = valid_scale_factor(window.scale_factor());
        self.app.on_event(&AmeEvent::Resized {
            width: (f64::from(size.width) / scale_factor).round() as u32,
            height: (f64::from(size.height) / scale_factor).round() as u32,
        });
        self.create_custom_cursors(event_loop);
        if let Some(name) = config.default_cursor.as_deref()
            && let Err(error) = self.set_named_cursor(name)
        {
            eprintln!("Ame UI: window cursor setting could not be applied: {error}");
        }
        let surface = pollster::block_on(self.context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            config.present_mode.to_wgpu(),
        ))
        .map_err(|error| format!("failed to create wgpu surface: {error}"))?;

        let device = &self.context.devices[surface.dev_id].device;
        // REQ-541: notify the app once with shared GPU handles so hosts can run
        // background GPU work (async decode / offscreen compositing) on the
        // same device without a CPU readback. Fires once per runtime init.
        crate::app::notify_gpu_ready(
            &mut self.app,
            device,
            &self.context.devices[surface.dev_id].queue,
        );
        // Real frames decorate glyph masks on the GPU instead of running the
        // CPU per-ink-pixel gradient/stroke/shadow loop.
        self.widgets
            .set_gpu_text_decoration(Some(std::sync::Arc::new(
                crate::core::text_decoration_gpu::GpuDecorationHook::new(
                    device,
                    &self.context.devices[surface.dev_id].queue,
                ),
            )));
        let engine =
            Engine::new(device).map_err(|error| format!("failed to initialize Vello: {error}"))?;

        self.install_system_tray()?;

        window.request_redraw();
        self.window = Some(window);
        self.sync_window_title();
        self.surface = Some(surface);
        self.engine = Some(engine);
        Ok(())
    }
}

#[cfg(test)]
mod deep_link_dispatch_tests {
    use super::*;
    use crate::deep_link::DeepLink;

    #[derive(Default)]
    struct RecordingApp {
        event_links: Vec<DeepLink>,
        callback_links: Vec<DeepLink>,
        messages: Vec<String>,
    }

    impl App for RecordingApp {
        fn on_event(&mut self, event: &AmeEvent) {
            match event {
                AmeEvent::DeepLink(link) => self.event_links.push(link.clone()),
                AmeEvent::AppMessage(message) => self.messages.push(message.clone()),
                _ => {}
            }
        }

        fn on_deep_link(&mut self, link: DeepLink) {
            self.callback_links.push(link);
        }
    }

    fn harness() -> AmeApplication<RecordingApp> {
        let context = StateContext::default();
        let view_state = context.view_state_store();
        AmeApplication::new(RecordingApp::default(), context, view_state)
    }

    #[test]
    fn dispatch_deep_link_parses_and_delivers_to_both_callbacks() {
        let mut app = harness();
        let raw = "ame://oauth/callback?code=token-42&state=s1#done";
        app.dispatch_deep_link(raw).expect("valid ame deep link");

        let expected = crate::deep_link::parse_ame_deep_link(raw).unwrap();
        assert_eq!(app.app.event_links, vec![expected.clone()]);
        assert_eq!(app.app.callback_links, vec![expected.clone()]);
        assert_eq!(expected.query_value("code"), Some("token-42"));
        assert_eq!(expected.query_value("state"), Some("s1"));
        assert_eq!(expected.fragment.as_deref(), Some("done"));
    }

    #[test]
    fn dispatch_deep_link_rejects_malformed_url_without_delivery() {
        let mut app = harness();

        let error = app
            .dispatch_deep_link("https://evil.example/callback")
            .expect_err("wrong scheme must be rejected");
        assert!(error.contains("wrong URL scheme"), "{error}");
        assert!(app.app.event_links.is_empty());
        assert!(app.app.callback_links.is_empty());

        let error = app
            .dispatch_deep_link("ame://oauth?code=%ZZ")
            .expect_err("bad percent escape must be rejected");
        assert!(error.contains("invalid percent-encoding"), "{error}");
        assert!(app.app.event_links.is_empty());
        assert!(app.app.callback_links.is_empty());
    }

    #[test]
    fn app_event_sender_bridge_reaches_on_deep_link() {
        use std::sync::{Arc, Mutex};

        let captured = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&captured);
        let sender = crate::app::AppEventSender::new(move |message| {
            *sink.lock().unwrap() = message;
            true
        });
        assert!(sender.send_deep_link("ame://oauth/cb?code=bridge"));

        let mut app = harness();
        let message = captured.lock().unwrap().clone();
        app.dispatch_app_message(&message);

        assert_eq!(app.app.event_links.len(), 1);
        assert_eq!(app.app.callback_links.len(), 1);
        assert_eq!(
            app.app.callback_links[0].query_value("code"),
            Some("bridge")
        );
        assert!(app.app.messages.is_empty());
    }

    #[test]
    fn dispatch_app_message_passes_ordinary_messages_unchanged() {
        let mut app = harness();
        app.dispatch_app_message("hello host");
        assert_eq!(app.app.messages, vec!["hello host".to_owned()]);
        assert!(app.app.event_links.is_empty());
        assert!(app.app.callback_links.is_empty());
    }
}
