use super::*;
use crate::app::{PRIMARY_WINDOW_KEY, WindowCommand, WindowManager};
use crate::multi_window::{WindowError, WindowGraph, WindowId as GraphWindowId, WindowKind};
use std::collections::HashMap;

/// Live native state for a secondary window managed by [`MultiWindowHost`].
#[path = "multi_window_events.rs"]
pub(crate) mod events;
#[path = "secondary_render.rs"]
mod secondary_render;

pub(crate) struct SecondaryWindowState {
    // Drop the wgpu surface before the native window handle (iced#2687).
    pub(crate) surface: RenderSurface<'static>,
    pub(crate) window: Arc<Window>,
    pub(crate) widgets: WidgetRenderer,
    pub(crate) view_state: Option<ViewStateStore>,
    pub(crate) restore_geometry_path: Option<std::path::PathBuf>,
    pub(crate) actions: ActionRegistry,
    pub(crate) last_view_tree: Option<Arc<crate::view::ViewTree>>,
    pub(crate) pending_surface_size: Option<PhysicalSize<u32>>,
    pub(crate) pointer_position: Option<(f64, f64)>,
    pub(crate) applied_title: Option<String>,
    pub(crate) accesskit_adapter: Option<AccessKitAdapter>,
    pub(crate) accessibility_active: bool,
    pub(crate) modifiers: KeyModifiers,
    pub(crate) ime_enabled: bool,
    pub(crate) ime_composing: bool,
    pub(crate) last_ime_commit_at: Option<std::time::Instant>,
    pub(crate) occluded: bool,
    pub(crate) last_ime_allowed: Option<bool>,
    pub(crate) last_ime_purpose: Option<winit::window::ImePurpose>,
    pub(crate) last_ime_cursor_area: Option<(f64, f64, f64, f64)>,
    pub(crate) selecting_text: bool,
    pub(crate) last_layout_scale_bits: Option<u32>,
    pub(crate) clipboard: Option<Box<dyn super::ClipboardAccess>>,
    pub(crate) canvas_pointer_capture: Option<CanvasPointerCapture>,
    pub(crate) outbound_pointer_capture: crate::platform::PointerCaptureController,
    pub(crate) canvas_pointer_focus: Option<String>,
    pub(crate) hovered_canvas: Option<String>,
    pub(crate) last_canvas_click: Option<CanvasClickState>,
    pub(crate) last_text_click: Option<TextClickState>,
    pub(crate) last_focused_text: Option<crate::view::NodePath>,
    pub(crate) slider_undo_coalescer: crate::undo_coalesce::UndoCoalescer<f32>,
    pub(crate) color_undo_coalescer: crate::undo_coalesce::UndoCoalescer<String>,
}

/// Bridges [`WindowGraph`] and [`WindowManager`] to live winit windows and
/// Vello [`RenderSurface`]s in [`AmeApplication`].
#[derive(Default)]
pub(crate) struct MultiWindowHost {
    graph: WindowGraph,
    primary_graph_id: Option<GraphWindowId>,
    key_to_graph: HashMap<String, GraphWindowId>,
    graph_to_key: HashMap<GraphWindowId, String>,
    winit_to_key: HashMap<WindowId, String>,
    secondary: HashMap<String, SecondaryWindowState>,
    manager: Option<WindowManager>,
    event_loop_proxy: Option<EventLoopProxy<RuntimeEvent>>,
    pub(crate) gpu_recovery: crate::platform::GpuRecoveryTracker,
    cross_window_dnd: crate::cross_window_dnd::DndBroker,
    dnd_window_ids: HashMap<WindowId, crate::cross_window_dnd::WindowId>,
    next_dnd_window_id: u64,
}

struct SecondaryWindowOpenSpec<'a> {
    key: String,
    parent_key: Option<&'a str>,
    kind: WindowKind,
    physical_pos: Option<(i32, i32)>,
}

impl MultiWindowHost {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn set_event_loop_proxy(&mut self, proxy: EventLoopProxy<RuntimeEvent>) {
        self.event_loop_proxy = Some(proxy);
    }

    pub(crate) fn set_manager(&mut self, manager: WindowManager) {
        self.manager = Some(manager);
        self.publish_snapshot();
    }

    pub(crate) fn manager(&self) -> Option<&WindowManager> {
        self.manager.as_ref()
    }

    /// Registers the primary window in the graph and publishes the live snapshot.
    pub(crate) fn register_primary(&mut self, winit_id: WindowId) {
        let graph_id = if let Some(id) = self.primary_graph_id {
            id
        } else {
            let id = self
                .graph
                .create(WindowKind::Normal, None)
                .expect("root window creation never fails");
            let _ = self.graph.focus(id);
            self.primary_graph_id = Some(id);
            id
        };
        self.key_to_graph
            .insert(PRIMARY_WINDOW_KEY.to_owned(), graph_id);
        self.graph_to_key
            .insert(graph_id, PRIMARY_WINDOW_KEY.to_owned());
        self.winit_to_key
            .insert(winit_id, PRIMARY_WINDOW_KEY.to_owned());
        self.publish_snapshot();
    }

    pub(crate) fn request_redraw_all(&self) {
        for state in self.secondary.values() {
            state.window.request_redraw();
        }
    }

    pub(crate) fn clear_all(&mut self) {
        WindowManager::unregister_native_window(PRIMARY_WINDOW_KEY);
        for (key, mut state) in self.secondary.drain() {
            state.outbound_pointer_capture.cancel();
            WindowManager::unregister_native_window(&key);
        }
        self.winit_to_key.clear();
        self.key_to_graph.clear();
        self.graph_to_key.clear();
        self.primary_graph_id = None;
        self.graph = WindowGraph::default();
        self.cross_window_dnd = crate::cross_window_dnd::DndBroker::new();
        self.dnd_window_ids.clear();
        self.next_dnd_window_id = 0;
        self.publish_snapshot();
    }

    fn dnd_window_id(&mut self, winit_id: WindowId) -> crate::cross_window_dnd::WindowId {
        if let Some(id) = self.dnd_window_ids.get(&winit_id) {
            return *id;
        }
        self.next_dnd_window_id += 1;
        let id = crate::cross_window_dnd::WindowId(self.next_dnd_window_id);
        self.dnd_window_ids.insert(winit_id, id);
        id
    }

    fn window_dnd_bounds(window: &Window) -> Option<crate::cross_window_dnd::WindowGeometry> {
        let position = window.outer_position().ok()?;
        let size = window.inner_size();
        let scale = valid_scale_factor(window.scale_factor());
        let geometry = crate::cross_window_dnd::WindowGeometry::new(
            f64::from(position.x) / scale,
            f64::from(position.y) / scale,
            f64::from(size.width) / scale,
            f64::from(size.height) / scale,
        );
        geometry.is_valid().then_some(geometry)
    }

    /// Registers a live window with the cross-window drag broker.
    pub(crate) fn register_cross_window_window(
        &mut self,
        window: &Window,
        accepts: Vec<crate::cross_window_dnd::PayloadType>,
    ) {
        let bounds = Self::window_dnd_bounds(window);
        self.register_cross_window_window_for_id(window.id(), accepts, bounds);
    }

    fn register_cross_window_window_for_id(
        &mut self,
        winit_id: WindowId,
        accepts: Vec<crate::cross_window_dnd::PayloadType>,
        bounds: Option<crate::cross_window_dnd::WindowGeometry>,
    ) {
        let id = self.dnd_window_id(winit_id);
        let target = crate::cross_window_dnd::DropTarget::new(id, accepts);
        let _ = self.cross_window_dnd.register(target, bounds);
    }

    /// Updates a registered window's desktop bounds after move/resize.
    pub(crate) fn refresh_cross_window_bounds(&mut self, window: &Window) {
        let bounds = Self::window_dnd_bounds(window);
        self.refresh_cross_window_bounds_for_id(window.id(), bounds);
    }

    fn refresh_cross_window_bounds_for_id(
        &mut self,
        winit_id: WindowId,
        bounds: Option<crate::cross_window_dnd::WindowGeometry>,
    ) {
        let Some(id) = self.dnd_window_ids.get(&winit_id).copied() else {
            return;
        };
        let accepts = self
            .cross_window_dnd
            .window(id)
            .map(|registered| registered.accepts.clone())
            .unwrap_or_default();
        let target = crate::cross_window_dnd::DropTarget::new(id, accepts);
        let _ = self.cross_window_dnd.register(target, bounds);
    }

    pub(crate) fn unregister_cross_window_window(&mut self, window: &Window) {
        self.unregister_cross_window_window_for_id(window.id());
    }

    fn unregister_cross_window_window_for_id(&mut self, winit_id: WindowId) {
        if let Some(id) = self.dnd_window_ids.remove(&winit_id) {
            self.cross_window_dnd.unregister(id);
        }
    }

    /// True while a live modal window blocks focus on `key`. Close requests
    /// aimed at a blocked owner are held until the modal closes.
    pub(crate) fn key_is_blocked(&self, key: &str) -> bool {
        self.key_to_graph
            .get(key)
            .is_some_and(|id| self.graph.is_blocked(*id))
    }

    pub(crate) fn cross_window_dnd(&self) -> &crate::cross_window_dnd::DndBroker {
        &self.cross_window_dnd
    }

    pub(crate) fn cross_window_dnd_mut(&mut self) -> &mut crate::cross_window_dnd::DndBroker {
        &mut self.cross_window_dnd
    }

    fn secondary_capture_handle(window: &Window) -> crate::platform::CaptureWindowHandle {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(handle) = window.window_handle()
                && let RawWindowHandle::Win32(handle) = handle.as_raw()
            {
                return crate::platform::CaptureWindowHandle {
                    raw: handle.hwnd.get() as usize,
                };
            }
        }
        let _ = window;
        crate::platform::CaptureWindowHandle::default()
    }

    pub(crate) fn begin_secondary_pointer_capture(state: &mut SecondaryWindowState) {
        if state.outbound_pointer_capture.is_active() {
            return;
        }
        let handle = Self::secondary_capture_handle(&state.window);
        if let Err(error) = state.outbound_pointer_capture.start(handle) {
            match error {
                crate::platform::PointerCaptureError::Unsupported => {}
                other => {
                    eprintln!("Ame UI could not capture the pointer for secondary drag: {other}")
                }
            }
        }
    }

    pub(crate) fn end_secondary_pointer_capture(state: &mut SecondaryWindowState) {
        state.outbound_pointer_capture.release();
    }

    /// Polls OS pointer capture for secondary windows and routes samples into
    /// each window's drag transaction.
    pub(crate) fn drain_secondary_pointer_captures<A: App>(
        &mut self,
        app: &mut A,
        state_context: &StateContext,
    ) {
        for state in self.secondary.values_mut() {
            let samples = state.outbound_pointer_capture.poll();
            for sample in samples {
                match sample.phase {
                    crate::platform::PointerCapturePhase::Moved => {
                        let mut view_state = state
                            .view_state
                            .take()
                            .unwrap_or_else(|| state_context.view_state_store());
                        super::secondary_interactions::handle_secondary_move(
                            state,
                            app,
                            &mut view_state,
                            sample.x,
                            sample.y,
                        );
                        state.view_state = Some(view_state);
                        state.window.request_redraw();
                    }
                    crate::platform::PointerCapturePhase::Released => {
                        let mut view_state = state
                            .view_state
                            .take()
                            .unwrap_or_else(|| state_context.view_state_store());
                        super::secondary_interactions::handle_secondary_release(
                            state,
                            app,
                            &mut view_state,
                            sample.x,
                            sample.y,
                        );
                        state.view_state = Some(view_state);
                        state.window.request_redraw();
                    }
                    crate::platform::PointerCapturePhase::Cancelled => {
                        state.widgets.cancel_pointer_drag();
                        state.widgets.invalidate_paint_cache();
                        state.window.request_redraw();
                    }
                }
            }
        }
    }

    fn publish_snapshot(&self) {
        let Some(manager) = &self.manager else {
            return;
        };
        manager.publish_open_keys(self.key_to_graph.keys().cloned());
        let focused_key = self
            .graph
            .focused()
            .and_then(|id| self.graph_to_key.get(&id).cloned());
        manager.publish_focused_key(focused_key);
    }

    fn window_for_key<'a>(
        &'a self,
        key: &str,
        primary_window: Option<&'a Arc<Window>>,
    ) -> Option<&'a Arc<Window>> {
        if key == PRIMARY_WINDOW_KEY {
            primary_window
        } else {
            self.secondary.get(key).map(|state| &state.window)
        }
    }

    fn record_secondary_in_graph(
        &mut self,
        key: String,
        parent_key: Option<&str>,
        kind: WindowKind,
        winit_id: WindowId,
    ) -> Result<GraphWindowId, WindowError> {
        let parent_id = match parent_key {
            Some(parent) => Some(
                self.key_to_graph
                    .get(parent)
                    .copied()
                    .ok_or(WindowError::UnknownParent)?,
            ),
            None => None,
        };
        let graph_id = self.graph.create(kind, parent_id)?;
        self.key_to_graph.insert(key.clone(), graph_id);
        self.graph_to_key.insert(graph_id, key.clone());
        self.winit_to_key.insert(winit_id, key);
        self.publish_snapshot();
        Ok(graph_id)
    }

    /// Applies OS focus changes to [`WindowGraph`] and enforces modal blocking:
    /// if a blocked owner window gains OS focus while a modal child is open,
    /// focus is immediately returned to the active modal window.
    pub(crate) fn handle_focus_changed(
        &mut self,
        winit_id: WindowId,
        focused: bool,
        primary_window: Option<&Arc<Window>>,
    ) {
        if !focused {
            return;
        }
        let Some(key) = self.winit_to_key.get(&winit_id).cloned() else {
            return;
        };
        let Some(graph_id) = self.key_to_graph.get(&key).copied() else {
            return;
        };
        match self.graph.focus(graph_id) {
            Ok(()) => {
                self.publish_snapshot();
            }
            Err(WindowError::FocusBlocked) => {
                if let Some(modal_id) = self.graph.focused()
                    && let Some(modal_key) = self.graph_to_key.get(&modal_id)
                    && let Some(modal_window) = self.window_for_key(modal_key, primary_window)
                {
                    modal_window.focus_window();
                }
            }
            Err(WindowError::UnknownWindow | WindowError::UnknownParent | WindowError::Cycle) => {}
        }
    }

    pub(crate) fn handle_command<A: App>(
        &mut self,
        command: WindowCommand,
        event_loop: &ActiveEventLoop,
        context: &mut RenderContext,
        primary_window: Option<&Arc<Window>>,
        app: &mut A,
    ) -> bool {
        match command {
            WindowCommand::Open(key) => {
                self.open_secondary(
                    SecondaryWindowOpenSpec {
                        key,
                        parent_key: None,
                        kind: WindowKind::Normal,
                        physical_pos: None,
                    },
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::OpenModalChild { parent, key } => {
                self.open_secondary(
                    SecondaryWindowOpenSpec {
                        key,
                        parent_key: Some(&parent),
                        kind: WindowKind::Modal,
                        physical_pos: None,
                    },
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::OpenAtPhysical { key, x, y } => {
                self.open_secondary(
                    SecondaryWindowOpenSpec {
                        key,
                        parent_key: None,
                        kind: WindowKind::Normal,
                        physical_pos: Some((x, y)),
                    },
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::Close(key) => {
                if self.key_is_blocked(&key) {
                    return false;
                }
                if key == crate::app::PRIMARY_WINDOW_KEY {
                    return true;
                }
                if self.secondary.contains_key(&key) && app.on_window_close_requested(&key) {
                    self.close_by_key(&key, primary_window);
                }
            }
            WindowCommand::SendMessage { key, message } => {
                if !self.key_to_graph.contains_key(&key) {
                    return false;
                }
                app.on_window_message(&key, &message);
                if let Some(window) = self.window_for_key(&key, primary_window) {
                    window.request_redraw();
                }
            }
            other => {
                let target_key = command_target_key(&other);
                if let Some(key) = target_key
                    && let Some(window) = self.window_for_key(key, primary_window)
                {
                    crate::app::window_manager::apply_to_window(&other, window);
                } else {
                    crate::app::window_manager::apply_registered_command(other);
                }
            }
        }
        false
    }

    fn open_secondary<A: App>(
        &mut self,
        spec: SecondaryWindowOpenSpec<'_>,
        event_loop: &ActiveEventLoop,
        context: &mut RenderContext,
        app: &mut A,
    ) {
        let SecondaryWindowOpenSpec {
            key,
            parent_key,
            kind,
            physical_pos,
        } = spec;
        if key.trim().is_empty() || key == PRIMARY_WINDOW_KEY {
            return;
        }
        let config = app.window_config_for(&key);
        if let Some(existing) = self.secondary.get(&key) {
            if let Some((x, y)) = physical_pos {
                let (x, y) =
                    crate::app::window_manager::clamp_position_for_window(&existing.window, x, y);
                existing
                    .window
                    .set_outer_position(PhysicalPosition::new(x, y));
            }
            existing.window.set_visible(true);
            if should_focus_secondary_on_open(kind, config.nonactivating) {
                existing.window.focus_window();
            }
            existing.window.request_redraw();
            return;
        }
        if let Some(parent) = parent_key
            && !self.key_to_graph.contains_key(parent)
        {
            return;
        }
        let mut attrs = crate::platform::winit_adapter::apply_opacity_attributes(
            window_attributes(&config).with_visible(false),
            crate::platform::WindowOpacityConfig {
                transparent: config.transparent,
                ..Default::default()
            },
        );
        let monitors: Vec<(i32, i32, u32, u32, f64)> = event_loop
            .available_monitors()
            .map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                (
                    position.x,
                    position.y,
                    size.width,
                    size.height,
                    valid_scale_factor(monitor.scale_factor()),
                )
            })
            .collect();
        if let Some((x, y)) = physical_pos {
            let work_areas: Vec<(crate::platform::MonitorWorkArea, f64)> = monitors
                .iter()
                .map(|&(x, y, width, height, scale)| {
                    (
                        crate::platform::MonitorWorkArea {
                            x,
                            y,
                            width,
                            height,
                        },
                        scale,
                    )
                })
                .collect();
            let (x, y) = crate::platform::clamp_logical_position(
                x,
                y,
                config.width,
                config.height,
                &work_areas,
            );
            attrs = attrs.with_position(PhysicalPosition::new(x, y));
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        let window = Arc::new(window);
        let restored_origin = if physical_pos.is_none() {
            let restored = config
                .restore_geometry
                .as_deref()
                .and_then(crate::app::WindowGeometry::load_from_path);
            restore_origin(
                restored.as_ref(),
                &monitors,
                config.min_width,
                config.min_height,
            )
        } else {
            RestoreOrigin::Unspecified
        };
        let restored_position_applied = match restored_origin {
            RestoreOrigin::Position(x, y) => {
                window.set_outer_position(PhysicalPosition::new(x, y));
                true
            }
            RestoreOrigin::Center | RestoreOrigin::Unspecified => false,
        };
        let size = window.inner_size();
        let Ok(surface) = pollster::block_on(context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            config.present_mode.to_wgpu(),
        )) else {
            return;
        };
        if self
            .record_secondary_in_graph(key.clone(), parent_key, kind, window.id())
            .is_err()
        {
            return;
        }
        WindowManager::register_native_window(key.clone(), Arc::clone(&window));

        let csd_spec = super::application::csd_native::validated_spec_or_default(&config);
        if config.csd
            && config.titlebar_hidden
            && let Err(error) = super::application::csd_native::apply_native_csd(&window, csd_spec)
        {
            eprintln!("Ame UI could not install native CSD on secondary window: {error}");
        }
        if config.nonactivating
            && let Err(error) =
                super::application::nonactivating::apply_nonactivating_window_style(&window)
        {
            eprintln!("Ame UI could not apply nonactivating style on secondary window: {error}");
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
        if let Some(ratio) = config.aspect_ratio {
            let lock = crate::platform::AspectRatioLock::new(Some(ratio as f32));
            let _ = crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                .apply_aspect_ratio_lock(lock);
        }
        crate::platform::winit_adapter::WinitWindowAdapter::new(&window).sync_refresh_rate();
        if physical_pos.is_none()
            && !restored_position_applied
            && (config.placement == crate::WindowPlacement::Center
                || restored_origin == RestoreOrigin::Center)
            && let Some(monitor) = window
                .current_monitor()
                .or_else(|| event_loop.primary_monitor())
        {
            let origin = monitor.position();
            let area = monitor.size();
            let outer = window.outer_size();
            let (cx, cy) = super::application::centered_outer_position(
                origin.x,
                origin.y,
                area.width,
                area.height,
                outer.width,
                outer.height,
            );
            window.set_outer_position(PhysicalPosition::new(cx, cy));
        }

        let mut widgets = WidgetRenderer::new();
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

        let accesskit_adapter = self.event_loop_proxy.as_ref().map(|proxy| {
            AccessKitAdapter::with_event_loop_proxy(event_loop, &window, proxy.clone())
        });
        window.set_visible(true);
        if should_focus_secondary_on_open(kind, config.nonactivating) {
            window.focus_window();
        }
        window.request_redraw();
        let drag_types = app.cross_window_drag_types();
        self.register_cross_window_window(&window, drag_types);
        self.secondary.insert(
            key.clone(),
            SecondaryWindowState {
                window,
                surface,
                widgets,
                view_state: None,
                restore_geometry_path: config.restore_geometry.clone(),
                actions: ActionRegistry::default(),
                last_view_tree: None,
                pending_surface_size: None,
                pointer_position: None,
                applied_title: Some(config.title),
                accesskit_adapter,
                accessibility_active: false,
                modifiers: KeyModifiers::default(),
                ime_enabled: false,
                ime_composing: false,
                last_ime_commit_at: None,
                occluded: false,
                last_ime_allowed: None,
                last_ime_purpose: None,
                last_ime_cursor_area: None,
                selecting_text: false,
                last_layout_scale_bits: None,
                clipboard: None,
                canvas_pointer_capture: None,
                outbound_pointer_capture: crate::platform::PointerCaptureController::default(),
                canvas_pointer_focus: None,
                hovered_canvas: None,
                last_canvas_click: None,
                last_text_click: None,
                last_focused_text: None,
                slider_undo_coalescer: crate::undo_coalesce::UndoCoalescer::new(),
                color_undo_coalescer: crate::undo_coalesce::UndoCoalescer::new(),
            },
        );
    }

    pub(crate) fn recreate_secondary_surfaces(&mut self, context: &mut vello::util::RenderContext) {
        for state in self.secondary.values_mut() {
            let size = state.window.inner_size();
            let present_mode = state.surface.config.present_mode;
            let window = Arc::clone(&state.window);
            if let Ok(surface) = pollster::block_on(context.create_surface(
                window,
                size.width.max(1),
                size.height.max(1),
                present_mode,
            )) {
                state.surface = surface;
                state.pending_surface_size = None;
                state.window.request_redraw();
            }
        }
    }

    /// Cascade-closes `key` and all descendant windows in [`WindowGraph`],
    /// restoring OS focus to the surviving ancestor selected by the graph.
    pub(crate) fn close_by_key(&mut self, key: &str, primary_window: Option<&Arc<Window>>) {
        if key == PRIMARY_WINDOW_KEY {
            return;
        }
        let Some(graph_id) = self.key_to_graph.get(key).copied() else {
            return;
        };
        let Some(report) = self.graph.close(graph_id) else {
            return;
        };
        for closed_id in report.closed {
            if let Some(closed_key) = self.graph_to_key.remove(&closed_id) {
                self.key_to_graph.remove(&closed_key);
                WindowManager::unregister_native_window(&closed_key);
                if let Some(mut removed) = self.secondary.remove(&closed_key) {
                    removed.outbound_pointer_capture.cancel();
                    if let Some(path) = removed.restore_geometry_path.as_deref() {
                        persist_window_geometry_to_path(&removed.window, path);
                    }
                    self.unregister_cross_window_window(&removed.window);
                    self.winit_to_key.remove(&removed.window.id());
                }
            }
        }
        if report.focus_moved
            && let Some(target_id) = report.focus_moved_to
            && let Some(target_key) = self.graph_to_key.get(&target_id)
            && let Some(target_window) = self.window_for_key(target_key, primary_window)
        {
            target_window.focus_window();
        }
        self.publish_snapshot();
    }
}

fn should_focus_secondary_on_open(kind: WindowKind, nonactivating: bool) -> bool {
    kind != WindowKind::Popup && !nonactivating
}

fn command_target_key(command: &WindowCommand) -> Option<&str> {
    match command {
        WindowCommand::MoveToPhysical { key, .. }
        | WindowCommand::SetBounds { key, .. }
        | WindowCommand::Center { key }
        | WindowCommand::SetFullscreen { key, .. }
        | WindowCommand::SetMaximized { key, .. }
        | WindowCommand::SetMinimized { key, .. }
        | WindowCommand::SetIcon { key, .. }
        | WindowCommand::SetProgress { key, .. }
        | WindowCommand::SetBadgeLabel { key, .. }
        | WindowCommand::SetRepresentedFile { key, .. }
        | WindowCommand::SetAlwaysOnTop { key, .. }
        | WindowCommand::SetCursorHittest { key, .. } => Some(key.as_str()),
        _ => None,
    }
}

pub(crate) fn route_secondary_ime_event(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    view_state: &mut ViewStateStore,
    ime: &winit::event::Ime,
) {
    match ime {
        winit::event::Ime::Enabled => state.ime_enabled = true,
        winit::event::Ime::Disabled => {
            state.ime_enabled = false;
            state.widgets.clear_search_preedits();
            state.widgets.cancel_preedit();
        }
        winit::event::Ime::Preedit(text, cursor) => {
            if state.widgets.searchable_select_open() {
                if text.is_empty() {
                    state.widgets.select_search_clear_preedit();
                } else {
                    state.widgets.select_search_update_preedit(text);
                }
            } else if state.widgets.palette_focused() {
                state.widgets.palette_update_preedit(text);
            } else {
                state.widgets.update_preedit(text.clone(), *cursor);
            }
        }
        winit::event::Ime::Commit(text) => {
            if text.is_empty() {
                state.widgets.clear_search_preedits();
                state.widgets.cancel_preedit();
            } else if state.widgets.searchable_select_open() {
                let _ = state.widgets.select_search_append(text);
            } else if state.widgets.palette_focused() {
                if state.widgets.palette_append_text(view_state, text)
                    && let Some((id, query)) = state.widgets.focused_palette_query(view_state)
                {
                    state.actions.invoke_palette_query(id, query);
                }
            } else if let Some((id, value)) = state.widgets.insert_text(text) {
                events::notify_secondary_text_change(state, app, id, value);
            }
        }
    }
}

pub(crate) fn handle_secondary_select_activate<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
) -> bool {
    let Some(id) = state.widgets.focused_button_id() else {
        return false;
    };
    let is_select = state
        .last_view_tree
        .as_ref()
        .and_then(|tree| tree.node(id))
        .is_some_and(|node| matches!(node.kind, crate::view::ViewKind::Select { .. }));
    if !is_select {
        return false;
    }
    if state.widgets.focused_select_menu_open() {
        if let Some((target_id, value)) = state.widgets.commit_open_select() {
            state.actions.invoke_select_change(target_id, value.clone());
            if let Some(tree) = state.last_view_tree.as_ref()
                && let Some(action) = event::action_invoked(
                    tree,
                    target_id,
                    event::ActionKind::SelectChange,
                    Some(event::ActionValue::Text(value)),
                )
            {
                app.on_event(&action);
            }
        }
        state.widgets.invalidate_paint_cache();
        state.window.request_redraw();
        return true;
    }
    if state.widgets.toggle_focused_select() {
        state.widgets.invalidate_paint_cache();
        state.window.request_redraw();
        return true;
    }
    false
}

pub(crate) fn dispatch_secondary_control_release<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    lx: f64,
    ly: f64,
) {
    let kind = state
        .last_view_tree
        .as_ref()
        .and_then(|tree| tree.node(id))
        .map(|node| node.kind.clone());
    match kind {
        Some(crate::view::ViewKind::Switch { disabled: true, .. })
        | Some(crate::view::ViewKind::Checkbox { disabled: true, .. })
        | Some(crate::view::ViewKind::Button { disabled: true, .. }) => {}
        Some(crate::view::ViewKind::Switch { checked, .. }) => {
            let next = !checked;
            state.actions.invoke_checkbox_change(id, next);
            app.on_event(&AmeEvent::CheckboxChanged {
                target: id,
                checked: next,
            });
            if let Some(action) = state.last_view_tree.as_ref().and_then(|tree| {
                crate::event::action_invoked(
                    tree,
                    id,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                )
            }) {
                app.on_event(&action);
            }
        }
        Some(crate::view::ViewKind::Checkbox {
            checked,
            indeterminate,
            ..
        }) => {
            let next = if indeterminate { true } else { !checked };
            state.actions.invoke_checkbox_change(id, next);
            app.on_event(&AmeEvent::CheckboxChanged {
                target: id,
                checked: next,
            });
            if let Some(action) = state.last_view_tree.as_ref().and_then(|tree| {
                crate::event::action_invoked(
                    tree,
                    id,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                )
            }) {
                app.on_event(&action);
            }
        }
        _ => {
            state.actions.invoke(id, PressEvent { x: lx, y: ly });
            app.on_event(&AmeEvent::ButtonClicked(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn host_graph_modal_blocks_primary_and_cascade_closes() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&sent);
        let manager = WindowManager::new(move |cmd| {
            sink.lock().unwrap().push(cmd);
            true
        });

        let mut host = MultiWindowHost::new();
        host.set_manager(manager.clone());
        let primary_winit = WindowId::from(1u64);
        host.register_primary(primary_winit);
        assert!(manager.is_open(PRIMARY_WINDOW_KEY));
        assert_eq!(
            manager.focused_window_key().as_deref(),
            Some(PRIMARY_WINDOW_KEY)
        );

        let modal_winit = WindowId::from(2u64);
        let modal_id = host
            .record_secondary_in_graph(
                "settings".to_owned(),
                Some(PRIMARY_WINDOW_KEY),
                WindowKind::Modal,
                modal_winit,
            )
            .expect("modal child creation");
        assert!(host.graph.is_blocked(host.primary_graph_id.unwrap()));
        assert!(host.key_is_blocked(PRIMARY_WINDOW_KEY));
        assert!(!host.key_is_blocked("settings"));
        assert_eq!(host.graph.focused(), Some(modal_id));
        assert_eq!(manager.focused_window_key().as_deref(), Some("settings"));
        assert_eq!(
            manager.open_window_keys(),
            vec![PRIMARY_WINDOW_KEY.to_owned(), "settings".to_owned()]
        );

        let popup_winit = WindowId::from(3u64);
        host.record_secondary_in_graph(
            "settings_popup".to_owned(),
            Some("settings"),
            WindowKind::Popup,
            popup_winit,
        )
        .expect("popup child creation");

        // Focusing the blocked primary window must leave focus on the modal.
        host.handle_focus_changed(primary_winit, true, None);
        assert_eq!(host.graph.focused(), Some(modal_id));
        assert_eq!(manager.focused_window_key().as_deref(), Some("settings"));

        // Closing the modal cascades to its popup child and restores primary focus.
        host.close_by_key("settings", None);
        assert_eq!(
            manager.open_window_keys(),
            vec![PRIMARY_WINDOW_KEY.to_owned()]
        );
        assert_eq!(
            manager.focused_window_key().as_deref(),
            Some(PRIMARY_WINDOW_KEY)
        );
    }

    #[test]
    fn cross_window_registration_tracks_primary_secondary_and_teardown() {
        let mut host = MultiWindowHost::new();
        let primary = WindowId::from(21u64);
        let secondary = WindowId::from(22u64);
        host.register_primary(primary);
        let text = vec![crate::cross_window_dnd::PayloadType::text()];
        host.register_cross_window_window_for_id(
            primary,
            text.clone(),
            Some(crate::cross_window_dnd::WindowGeometry::new(
                0.0, 0.0, 300.0, 200.0,
            )),
        );
        host.register_cross_window_window_for_id(
            secondary,
            text.clone(),
            Some(crate::cross_window_dnd::WindowGeometry::new(
                400.0, 0.0, 300.0, 200.0,
            )),
        );
        assert_eq!(host.cross_window_dnd().windows().len(), 2);
        let primary_dnd = host.dnd_window_ids[&primary];
        let secondary_dnd = host.dnd_window_ids[&secondary];
        assert_eq!(
            host.cross_window_dnd().window_at(10.0, 10.0),
            Some(primary_dnd)
        );
        assert_eq!(
            host.cross_window_dnd().window_at(410.0, 10.0),
            Some(secondary_dnd)
        );

        host.cross_window_dnd_mut()
            .begin(crate::cross_window_dnd::TypedPayload::text(
                "payload",
                primary_dnd,
            ))
            .expect("registered source starts a drag");
        let update = host
            .cross_window_dnd_mut()
            .pointer_moved(410.0, 10.0)
            .expect("pointer over secondary");
        assert_eq!(update.target, Some(secondary_dnd));
        assert!(update.accepted);

        host.refresh_cross_window_bounds_for_id(
            secondary,
            Some(crate::cross_window_dnd::WindowGeometry::new(
                800.0, 0.0, 300.0, 200.0,
            )),
        );
        assert_eq!(host.cross_window_dnd().window_at(410.0, 10.0), None);
        assert_eq!(
            host.cross_window_dnd().window_at(10.0, 10.0),
            Some(primary_dnd)
        );
        assert_eq!(
            host.cross_window_dnd().window_at(810.0, 10.0),
            Some(secondary_dnd)
        );

        host.unregister_cross_window_window_for_id(secondary);
        assert!(host.cross_window_dnd().window(secondary_dnd).is_none());
        assert!(host.dnd_window_ids.get(&secondary).is_none());
        assert!(
            !host.cross_window_dnd().is_active(),
            "removing the hovered target cancels the active drag"
        );
        host.cross_window_dnd_mut()
            .begin(crate::cross_window_dnd::TypedPayload::text(
                "payload",
                primary_dnd,
            ))
            .expect("source re-registers its drag");
        assert!(host.cross_window_dnd().is_active());
        host.unregister_cross_window_window_for_id(primary);
        assert!(!host.cross_window_dnd().is_active());
        assert!(host.cross_window_dnd().windows().is_empty());
    }

    #[test]
    fn clear_all_resets_cross_window_broker_and_registration_ids() {
        let mut host = MultiWindowHost::new();
        let primary = WindowId::from(30u64);
        let secondary = WindowId::from(31u64);
        host.register_primary(primary);
        host.register_cross_window_window_for_id(
            primary,
            vec![crate::cross_window_dnd::PayloadType::text()],
            Some(crate::cross_window_dnd::WindowGeometry::new(
                0.0, 0.0, 100.0, 100.0,
            )),
        );
        host.register_cross_window_window_for_id(
            secondary,
            vec![crate::cross_window_dnd::PayloadType::text()],
            Some(crate::cross_window_dnd::WindowGeometry::new(
                200.0, 0.0, 100.0, 100.0,
            )),
        );
        let primary_dnd = host.dnd_window_ids[&primary];
        host.cross_window_dnd_mut()
            .begin(crate::cross_window_dnd::TypedPayload::text(
                "payload",
                primary_dnd,
            ))
            .unwrap();
        assert!(host.cross_window_dnd().is_active());

        host.clear_all();
        assert!(host.cross_window_dnd().windows().is_empty());
        assert!(!host.cross_window_dnd().is_active());
        assert!(host.dnd_window_ids.is_empty());

        let resumed = WindowId::from(40u64);
        host.register_cross_window_window_for_id(
            resumed,
            vec![crate::cross_window_dnd::PayloadType::text()],
            Some(crate::cross_window_dnd::WindowGeometry::new(
                0.0, 0.0, 100.0, 100.0,
            )),
        );
        assert_eq!(
            host.dnd_window_ids[&resumed],
            crate::cross_window_dnd::WindowId(1),
            "registration ids restart after teardown"
        );
    }

    #[test]
    fn nonactivating_and_popup_secondary_windows_do_not_steal_focus() {
        assert!(should_focus_secondary_on_open(WindowKind::Normal, false));
        assert!(should_focus_secondary_on_open(WindowKind::Modal, false));
        assert!(!should_focus_secondary_on_open(WindowKind::Popup, false));
        assert!(!should_focus_secondary_on_open(WindowKind::Normal, true));
        assert!(!should_focus_secondary_on_open(WindowKind::Modal, true));
    }

    #[test]
    fn clear_all_clears_primary_tracking_and_snapshot() {
        let manager = WindowManager::new(|_| true);
        let mut host = MultiWindowHost::new();
        host.set_manager(manager.clone());
        let primary_winit = WindowId::from(10u64);
        host.register_primary(primary_winit);
        assert!(manager.is_open(PRIMARY_WINDOW_KEY));

        host.clear_all();
        assert!(!manager.is_open(PRIMARY_WINDOW_KEY));
        assert_eq!(manager.focused_window_key(), None);
        assert!(host.primary_graph_id.is_none());
        assert!(host.key_to_graph.is_empty());
        assert!(host.graph_to_key.is_empty());
        assert!(host.winit_to_key.is_empty());
        assert!(WindowManager::native_window(PRIMARY_WINDOW_KEY).is_none());
    }
}
