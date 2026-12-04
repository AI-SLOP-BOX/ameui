use super::*;
use crate::app::{PRIMARY_WINDOW_KEY, WindowCommand, WindowManager};
use crate::multi_window::{WindowError, WindowGraph, WindowId as GraphWindowId, WindowKind};
use std::collections::HashMap;

/// Live native state for a secondary window managed by [`MultiWindowHost`].
pub(crate) struct SecondaryWindowState {
    pub(crate) window: Arc<Window>,
    pub(crate) surface: RenderSurface<'static>,
    pub(crate) widgets: WidgetRenderer,
    pub(crate) actions: ActionRegistry,
    pub(crate) last_view_tree: Option<Arc<crate::view::ViewTree>>,
    pub(crate) pending_surface_size: Option<PhysicalSize<u32>>,
    pub(crate) pointer_position: Option<(f64, f64)>,
    pub(crate) applied_title: Option<String>,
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
}

impl MultiWindowHost {
    pub(crate) fn new() -> Self {
        Self::default()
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
        for (key, _) in self.secondary.drain() {
            WindowManager::unregister_native_window(&key);
        }
        self.winit_to_key.clear();
        self.key_to_graph.clear();
        self.graph_to_key.clear();
        self.primary_graph_id = None;
        self.graph = WindowGraph::default();
        self.publish_snapshot();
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_command<A: App>(
        &mut self,
        command: WindowCommand,
        event_loop: &ActiveEventLoop,
        context: &mut RenderContext,
        primary_window: Option<&Arc<Window>>,
        app: &mut A,
    ) {
        match command {
            WindowCommand::Open(key) => {
                self.open_secondary(
                    key,
                    None,
                    WindowKind::Normal,
                    None,
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::OpenModalChild { parent, key } => {
                self.open_secondary(
                    key,
                    Some(&parent),
                    WindowKind::Modal,
                    None,
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::OpenAtPhysical { key, x, y } => {
                self.open_secondary(
                    key,
                    None,
                    WindowKind::Normal,
                    Some((x, y)),
                    event_loop,
                    context,
                    app,
                );
            }
            WindowCommand::Close(key) => {
                self.close_by_key(&key, primary_window);
            }
            WindowCommand::SendMessage { key, message } => {
                if !self.key_to_graph.contains_key(&key) {
                    return;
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
    }

    #[allow(clippy::too_many_arguments)]
    fn open_secondary<A: App>(
        &mut self,
        key: String,
        parent_key: Option<&str>,
        kind: WindowKind,
        physical_pos: Option<(i32, i32)>,
        event_loop: &ActiveEventLoop,
        context: &mut RenderContext,
        app: &mut A,
    ) {
        if key.trim().is_empty() || key == PRIMARY_WINDOW_KEY {
            return;
        }
        if let Some(existing) = self.secondary.get(&key) {
            if let Some((x, y)) = physical_pos {
                existing
                    .window
                    .set_outer_position(PhysicalPosition::new(x, y));
            }
            existing.window.set_visible(true);
            existing.window.focus_window();
            existing.window.request_redraw();
            return;
        }
        if let Some(parent) = parent_key
            && !self.key_to_graph.contains_key(parent)
        {
            return;
        }
        let config = app.window_config_for(&key);
        let mut attrs = window_attributes(&config).with_visible(false);
        if let Some((x, y)) = physical_pos {
            attrs = attrs.with_position(PhysicalPosition::new(x, y));
        }
        let Ok(window) = event_loop.create_window(attrs) else {
            return;
        };
        let window = Arc::new(window);
        let size = window.inner_size();
        let Ok(surface) = pollster::block_on(context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            vello::wgpu::PresentMode::AutoVsync,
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

        let mut widgets = WidgetRenderer::new();
        widgets.set_gpu_glyph_text(true);
        widgets.set_scroll_physics(app.scroll_physics());
        widgets.set_max_content_width(app.content_max_width());
        for font in app.font_data() {
            let _ = widgets.load_font_data(font);
        }
        widgets.set_font_family(app.font_family());
        widgets.set_font_profile(app.font_profile());
        widgets.set_full_bleed(app.full_bleed_layout());

        window.set_visible(true);
        if kind != WindowKind::Popup {
            window.focus_window();
        }
        window.request_redraw();

        self.secondary.insert(
            key.clone(),
            SecondaryWindowState {
                window,
                surface,
                widgets,
                actions: ActionRegistry::default(),
                last_view_tree: None,
                pending_surface_size: None,
                pointer_position: None,
                applied_title: Some(config.title),
            },
        );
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
                if let Some(removed) = self.secondary.remove(&closed_key) {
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_secondary_window_event<A: App>(
        &mut self,
        winit_id: WindowId,
        event: WindowEvent,
        context: &mut RenderContext,
        engine: Option<&mut Engine>,
        primary_window: Option<&Arc<Window>>,
        app: &mut A,
        state_context: &StateContext,
        view_state: &mut ViewStateStore,
    ) -> bool {
        let Some(key) = self.winit_to_key.get(&winit_id).cloned() else {
            return false;
        };
        if key == PRIMARY_WINDOW_KEY || !self.secondary.contains_key(&key) {
            return false;
        }
        match &event {
            WindowEvent::CloseRequested => {
                if app.on_window_close_requested(&key) {
                    self.close_by_key(&key, primary_window);
                }
                return true;
            }
            WindowEvent::Focused(focused) => {
                self.handle_focus_changed(winit_id, *focused, primary_window);
                return true;
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.secondary.get_mut(&key)
                    && size.width > 0
                    && size.height > 0
                {
                    state.pending_surface_size = Some(*size);
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.pointer_position = Some((position.x, position.y));
                    let scale = valid_scale_factor(state.window.scale_factor());
                    if state.widgets.update_hover(position.x / scale, position.y / scale) {
                        state.window.request_redraw();
                    }
                }
                return true;
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                let button = match button {
                    winit::event::MouseButton::Left => crate::event::PointerButton::Primary,
                    winit::event::MouseButton::Right => crate::event::PointerButton::Secondary,
                    winit::event::MouseButton::Middle => crate::event::PointerButton::Middle,
                    _ => return true,
                };
                if let Some(sec) = self.secondary.get_mut(&key)
                    && let Some((px, py)) = sec.pointer_position
                {
                    let scale = valid_scale_factor(sec.window.scale_factor());
                    let (lx, ly) = (px / scale, py / scale);
                    match button_state {
                        winit::event::ElementState::Pressed => {
                            if button == crate::event::PointerButton::Primary {
                                let _ = sec.widgets.begin_button_press(lx, ly);
                            }
                        }
                        winit::event::ElementState::Released => {
                            if button == crate::event::PointerButton::Primary
                                && let Some(id) = sec.widgets.end_button_press(lx, ly)
                            {
                                sec.actions.invoke(id, crate::view::PressEvent { x: lx, y: ly });
                                app.on_event(&AmeEvent::ButtonClicked(id));
                            }
                        }
                    }
                    sec.window.request_redraw();
                }
                return true;
            }
            WindowEvent::RedrawRequested => {
                if let Some(engine) = engine {
                    self.render_secondary(&key, context, engine, app, state_context, view_state);
                }
                return true;
            }
            _ => {}
        }
        true
    }

    fn render_secondary<A: App>(
        &mut self,
        key: &str,
        context: &mut RenderContext,
        engine: &mut Engine,
        app: &mut A,
        state_context: &StateContext,
        view_state: &mut ViewStateStore,
    ) {
        let Some(state) = self.secondary.get_mut(key) else {
            return;
        };
        if let Some(size) = state.pending_surface_size.take()
            && size.width > 0
            && size.height > 0
            && (state.surface.config.width != size.width
                || state.surface.config.height != size.height)
        {
            context.resize_surface(&mut state.surface, size.width, size.height);
        }
        let scale_factor = valid_scale_factor(state.window.scale_factor());
        let (width, height) = logical_size(
            state.surface.config.width,
            state.surface.config.height,
            scale_factor,
        );
        let viewport = Viewport { width, height };
        let theme = app.theme();
        let config = app.window_config_for(key);
        if state.applied_title.as_deref() != Some(config.title.as_str()) {
            state.window.set_title(&config.title);
            state.applied_title = Some(config.title);
        }
        let Ok(built) = app.window_view_with_state(key, view_state).build() else {
            return;
        };
        let same_tree = state.last_view_tree.as_deref() == Some(&built.tree);
        state.actions = built.actions;
        let mut logical_scene = Scene::new();
        let assets = app.asset_store();
        if state
            .widgets
            .draw_with_assets(
                &mut logical_scene,
                &built.tree,
                viewport,
                view_state,
                &theme,
                scale_factor as f32,
                same_tree,
                &assets,
                state_context,
            )
            .is_err()
        {
            return;
        }
        state.last_view_tree = Some(Arc::new(built.tree));
        let mut physical_scene = Scene::new();
        physical_scene.append(&logical_scene, Some(Affine::scale(scale_factor)));
        let _ = engine.render(context, &mut state.surface, &physical_scene, theme.background);
    }
}

fn command_target_key(command: &WindowCommand) -> Option<&str> {
    match command {
        WindowCommand::MoveToPhysical { key, .. }
        | WindowCommand::Center { key }
        | WindowCommand::SetFullscreen { key, .. }
        | WindowCommand::SetMaximized { key, .. }
        | WindowCommand::SetMinimized { key, .. }
        | WindowCommand::SetIcon { key, .. }
        | WindowCommand::SetProgress { key, .. }
        | WindowCommand::SetAlwaysOnTop { key, .. } => Some(key.as_str()),
        _ => None,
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
        assert_eq!(manager.focused_window_key().as_deref(), Some(PRIMARY_WINDOW_KEY));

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
        assert_eq!(manager.open_window_keys(), vec![PRIMARY_WINDOW_KEY.to_owned()]);
        assert_eq!(manager.focused_window_key().as_deref(), Some(PRIMARY_WINDOW_KEY));
    }
}
