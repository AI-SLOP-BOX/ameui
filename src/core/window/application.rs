use super::*;
use crate::app::WindowPlacement;
use std::collections::HashMap;

// Declared here (rather than in window.rs) so the new native CSD bridge stays
// inside the files owned by this change. `#[path]` is relative to this file's
// directory, i.e. src/core/window/csd_native.rs.
#[path = "csd_native.rs"]
pub(super) mod csd_native;
#[path = "nonactivating.rs"]
pub(super) mod nonactivating;
#[path = "platform_menus.rs"]
mod platform_menus;
#[path = "window_placement.rs"]
mod window_placement;
pub(crate) use window_placement::{
    WakePlacementBounds, centered_outer_position, wake_placement_position,
};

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
    /// Applies the OS/window theme preference to the app when known and changed.
    /// Deduplicates identical notifications and leaves explicit app theme policies
    /// untouched when the platform reports `None`.
    pub(crate) fn sync_system_theme(&mut self, theme: Option<winit::window::Theme>) -> bool {
        let Some(theme) = theme else {
            return false;
        };
        let dark = crate::event::theme_changed_to_dark(theme);
        if self.last_system_theme_dark == Some(dark) {
            return false;
        }
        self.last_system_theme_dark = Some(dark);
        self.app.on_event(&AmeEvent::SystemThemeChanged { dark });
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        self.multi_window.request_redraw_all();
        true
    }

    pub(crate) fn sync_window_title(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let modified = self.app.window_modified();
        crate::platform::set_document_edited(modified);
        let mut title = self.app.window_config().title;
        if modified {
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
        #[cfg(target_os = "ios")]
        crate::platform::install_ios_keyboard_observer();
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
            #[cfg(any(target_os = "android", target_os = "ios"))]
            touch_gestures: TwoFingerTouchGestures::default(),
            ime_enabled: false,
            ime_composing: false,
            canvases_pre_dispatched_gesture: false,
            last_ime_commit_at: None,
            modifiers: KeyModifiers::default(),
            key_sequences: crate::key_sequence::KeySequenceMatcher::default(),
            shortcut_sequences: crate::shortcut_sequence::SequenceMatcher::new(),
            text_selection: interaction_state::TextSelectionMachine::default(),
            canvas_pointer_capture: None,
            outbound_pointer_capture: crate::platform::PointerCaptureController::default(),
            canvas_move_coalescer: crate::app::CanvasMoveCoalescer::default(),
            canvas_move_window_start: None,
            canvas_pointer_focus: None,
            hovered_canvas: None,
            last_native_surfaces: std::collections::HashSet::new(),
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
            last_system_theme_dark: None,
            last_ime_purpose: None,
            last_ime_cursor_area: None,
            caret_blink_due: None,
            canvas_redraw_due: None,
            animation_redraw_due: None,
            drag_autoscroll_due: None,
            app_tick_due: None,
            window_mapped: false,
            surface_stall_count: 0,
            gpu_recovery: crate::platform::GpuRecoveryTracker::default(),
            canvas_only_redraw: false,
            window_occluded: false,
            startup_error: None,
            tray_standby: false,
            window_suspended: false,
            debounce_due: None,
            text_change_debounces: std::collections::HashMap::new(),
            event_entry_instant: Instant::now(),
            pending_input_releases: Default::default(),
            pending_custom_cursors,
            custom_cursors: HashMap::new(),
            frame_index: 0,
            last_presented_frame: None,
            last_frame_metrics: None,
            task_manager: None,
            profile_pointer_dispatch: std::env::var_os("AME_UI_PROFILE_INPUT").is_some(),
            pointer_dispatch_profile: PointerDispatchProfile::default(),
            #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
            native_menu: None,
            #[cfg(all(
                feature = "tray",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ))]
            tray_icon: None,
            #[cfg(all(
                feature = "tray",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ))]
            last_tray_spec: None,
            #[cfg(any(
                target_os = "linux",
                all(feature = "tray", any(target_os = "macos", target_os = "windows"))
            ))]
            last_native_menus: Vec::new(),
            slider_undo_coalescer: crate::undo_coalesce::UndoCoalescer::new(),
            color_undo_coalescer: crate::undo_coalesce::UndoCoalescer::new(),
            multi_window: multi_window_host::MultiWindowHost::new(),
            smoke: None,
        }
    }

    pub(crate) fn set_event_loop_proxy(&mut self, proxy: EventLoopProxy<RuntimeEvent>) {
        self.multi_window.set_event_loop_proxy(proxy.clone());
        let wake_proxy = proxy.clone();
        crate::platform::set_viewport_inset_wake_listener(Some(std::sync::Arc::new(move || {
            let _ = wake_proxy.send_event(RuntimeEvent::ViewportInsetsChanged);
        })));
        self.event_loop_proxy = Some(proxy);
    }

    /// Routes an `AppMessage` received on the native event loop. Deep links
    /// ride this channel from any thread via `AppEventSender::send_deep_link`
    /// and are decoded before delivery; every other message reaches the app
    /// unchanged as `AmeEvent::AppMessage`.
    pub(crate) fn dispatch_app_message(&mut self, message: &str) {
        if let Some((id, outcome)) =
            crate::platform::dialog_channel::decode_dialog_result_message(message)
        {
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
        let drag_types = self.app.cross_window_drag_types();
        self.multi_window
            .register_cross_window_window(&window, drag_types);
        // REQ-529 / CSD: validate the declared spec once at startup and, only
        // for an app that explicitly opted in, install the native transparent
        // window + rounded backing layer. Other apps keep their native chrome.
        let csd_spec = csd_native::validated_spec_or_default(&config);
        if config.csd
            && config.titlebar_hidden
            && let Err(error) = csd_native::apply_native_csd(&window, csd_spec)
        {
            eprintln!("Ame UI could not install native CSD: {error}");
        }
        if config.nonactivating
            && let Err(error) = nonactivating::apply_nonactivating_window_style(&window)
        {
            eprintln!("Ame UI could not apply nonactivating window style: {error}");
        }
        #[cfg(target_os = "ios")]
        {
            use winit::platform::ios::WindowExtIOS;
            window.recognize_pinch_gesture(true);
            window.recognize_rotation_gesture(true);
            window.recognize_pan_gesture(true, 2, 2);
        }
        #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
        self.install_native_menu(&window)?;
        #[cfg(not(all(feature = "tray", any(target_os = "macos", target_os = "windows"))))]
        if let Err(error) = self.install_native_menu(&window) {
            eprintln!("Ame UI native menu bar is not available on this platform: {error}");
        }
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
                (
                    p.x,
                    p.y,
                    s.width,
                    s.height,
                    valid_scale_factor(m.scale_factor()),
                )
            })
            .collect();
        let raw_restored = config
            .restore_geometry
            .as_deref()
            .and_then(crate::app::WindowGeometry::load_from_path);
        let origin = restore_origin(
            raw_restored.as_ref(),
            &monitors,
            config.min_width,
            config.min_height,
        );
        if let RestoreOrigin::Position(x, y) = origin {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        let restored = raw_restored.map(|g| {
            g.clamp_to_available_monitors(&monitors, config.min_width, config.min_height)
                .unwrap_or(crate::app::WindowGeometry {
                    x: None,
                    y: None,
                    ..g
                })
        });
        let center_on_open = match origin {
            RestoreOrigin::Position(..) => false,
            RestoreOrigin::Center => true,
            RestoreOrigin::Unspecified => {
                config.placement == WindowPlacement::Center || raw_restored.is_some()
            }
        };
        if center_on_open {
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
        if !config.cursor_hittest {
            use crate::platform::cursor_hittest::CursorHittestBackend;
            let _ = crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                .set_ignore_cursor_events(true);
        }
        if !config.csd_shadow {
            use crate::platform::window_shadow::WindowShadowBackend;
            let _ = crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                .set_has_shadow(false);
        }
        // Sync OS theme preference before the window becomes visible so the first frame matches.
        self.sync_system_theme(window.theme());
        window.set_visible(true);
        // A freshly mapped winit window is not guaranteed to be the OS key
        // window (notably on macOS). Without this, keyboard events never
        // reach the app until the user clicks, which breaks focus-free
        // global-hotkey apps and any app that relies on global keys at startup.
        if !config.nonactivating {
            window.focus_window();
        }
        window.set_fullscreen(None);
        let restored_maximized = restored.as_ref().is_some_and(|g| g.maximized);
        window.set_maximized(restored_maximized);
        if !restored_maximized {
            let (target_w, target_h) =
                restored
                    .as_ref()
                    .map_or((config.width, config.height), |g| {
                        (
                            g.width.max(config.min_width),
                            g.height.max(config.min_height),
                        )
                    });
            let _ = window.request_inner_size(LogicalSize::new(target_w, target_h));
        }
        crate::platform::winit_adapter::WinitWindowAdapter::new(&window).sync_refresh_rate();
        if let Some(ratio) = config.aspect_ratio {
            let lock = crate::platform::AspectRatioLock::new(Some(ratio as f32));
            let _ = crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                .apply_aspect_ratio_lock(lock);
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
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        self.widgets
            .set_gpu_text_decoration(Some(std::sync::Arc::new(
                crate::core::text_decoration_gpu::GpuDecorationHook::new(
                    device,
                    &self.context.devices[surface.dev_id].queue,
                ),
            )));
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        self.widgets.set_gpu_shader_hook(Some(std::sync::Arc::new(
            crate::core::shader_effect_gpu::GpuShaderHook::new(
                device,
                &self.context.devices[surface.dev_id].queue,
            ),
        )));
        let adapter = self.context.devices[surface.dev_id].adapter();
        let engine = Engine::for_adapter(device, adapter)
            .map_err(|error| format!("failed to initialize Vello: {error}"))?;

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

#[cfg(test)]
mod system_theme_sync_tests {
    use super::*;

    #[derive(Default)]
    struct ThemeRecordingApp {
        events: Vec<bool>,
    }

    impl App for ThemeRecordingApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::SystemThemeChanged { dark } = event {
                self.events.push(*dark);
            }
        }
    }

    fn harness() -> AmeApplication<ThemeRecordingApp> {
        let context = StateContext::default();
        let view_state = context.view_state_store();
        AmeApplication::new(ThemeRecordingApp::default(), context, view_state)
    }

    #[test]
    fn sync_system_theme_emits_on_change_and_deduplicates() {
        let mut app = harness();
        assert!(app.sync_system_theme(Some(winit::window::Theme::Dark)));
        assert_eq!(app.app.events, vec![true]);
        // Identical notification is deduplicated.
        assert!(!app.sync_system_theme(Some(winit::window::Theme::Dark)));
        assert_eq!(app.app.events, vec![true]);
        // Transition on resume emits again.
        assert!(app.sync_system_theme(Some(winit::window::Theme::Light)));
        assert_eq!(app.app.events, vec![true, false]);
    }

    #[test]
    fn sync_system_theme_ignores_unknown_preference() {
        let mut app = harness();
        assert!(!app.sync_system_theme(None));
        assert!(app.app.events.is_empty());
        assert_eq!(app.last_system_theme_dark, None);
        assert!(app.sync_system_theme(Some(winit::window::Theme::Dark)));
        assert!(!app.sync_system_theme(None));
        assert_eq!(app.last_system_theme_dark, Some(true));
        assert_eq!(app.app.events, vec![true]);
    }

    #[test]
    fn sync_system_theme_adapts_default_light_ame_app_before_first_frame() {
        let source = r#"
app ThemeStartupProbe {
  window { title: "Theme" size: 320, 200 min_size: 200, 160 }
  view { Text("hi") }
}
"#;
        let runtime = crate::lang::compile("theme_startup.ame", source).expect("compiles");
        let context = StateContext::default();
        let view_state = context.view_state_store();
        let mut app = AmeApplication::new(runtime, context, view_state);
        let initial_bg = app.app.theme().background;
        assert!(app.sync_system_theme(Some(winit::window::Theme::Dark)));
        assert_ne!(app.app.theme().background, initial_bg);
    }
}
