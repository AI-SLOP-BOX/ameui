//! Multi-window event routing, lifecycle, and cross-window drag coordination.

use super::*;

fn is_parent_modal_blocked_event(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CloseRequested
            | WindowEvent::Focused(true)
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::TouchpadPressure { .. }
            | WindowEvent::AxisMotion { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::PinchGesture { .. }
            | WindowEvent::PanGesture { .. }
            | WindowEvent::DoubleTapGesture { .. }
            | WindowEvent::RotationGesture { .. }
            | WindowEvent::HoveredFile(_)
            | WindowEvent::HoveredFileCancelled
            | WindowEvent::DroppedFile(_)
    )
}

impl<A: App> ApplicationHandler<RuntimeEvent> for AmeWindowGroup<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let manager = self.window_manager.clone();
        for app in &mut self.apps {
            app.resumed(event_loop);
            if !app.close_requested
                && !app.window_manager_ready
                && let Some(manager) = &manager
            {
                app.app.on_window_manager_ready(manager.clone());
                app.window_manager_ready = true;
            }
        }
        if self.prune_failed_apps() {
            event_loop.exit();
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        for app in &mut self.apps {
            app.suspended(event_loop);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.expire_managed_pointer_drag();
        for app in &mut self.apps {
            app.about_to_wait(event_loop);
        }
        let drag_wake = self
            .managed_drag
            .as_ref()
            .map(|drag| drag.last_activity + Duration::from_secs(15));
        let next_wake = self
            .apps
            .iter()
            .filter_map(|app| app.next_wake)
            .chain(drag_wake)
            .min();
        if let Some(deadline) = next_wake {
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        match event {
            RuntimeEvent::StateChanged => {
                for app in &mut self.apps {
                    app.user_event(event_loop, RuntimeEvent::StateChanged);
                }
            }
            RuntimeEvent::AppMessage { app_id, message } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(event_loop, RuntimeEvent::AppMessage { app_id, message });
                }
            }
            RuntimeEvent::AppToast {
                app_id,
                message,
                duration,
                is_error,
            } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(
                        event_loop,
                        RuntimeEvent::AppToast {
                            app_id,
                            message,
                            duration,
                            is_error,
                        },
                    );
                }
            }
            RuntimeEvent::ScrollTo {
                app_id,
                id,
                offset,
                duration_ms,
            } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(
                        event_loop,
                        RuntimeEvent::ScrollTo {
                            app_id,
                            id,
                            offset,
                            duration_ms,
                        },
                    );
                }
            }
            RuntimeEvent::EnsureVisible {
                app_id,
                id,
                target,
                duration_ms,
            } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(
                        event_loop,
                        RuntimeEvent::EnsureVisible {
                            app_id,
                            id,
                            target,
                            duration_ms,
                        },
                    );
                }
            }
            RuntimeEvent::EnsureIndexVisible {
                app_id,
                id,
                index,
                duration_ms,
            } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(
                        event_loop,
                        RuntimeEvent::EnsureIndexVisible {
                            app_id,
                            id,
                            index,
                            duration_ms,
                        },
                    );
                }
            }
            RuntimeEvent::TaskUpdated { app_id, task_id } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(event_loop, RuntimeEvent::TaskUpdated { app_id, task_id });
                }
            }
            RuntimeEvent::AssetReady(key) => {
                for app in &mut self.apps {
                    app.user_event(event_loop, RuntimeEvent::AssetReady(key.clone()));
                }
            }
            #[cfg(feature = "accessibility")]
            RuntimeEvent::Accessibility(event) => {
                let target = self.apps.iter().position(|app| {
                    app.runtime
                        .window
                        .as_ref()
                        .is_some_and(|window| window.id() == event.window_id)
                });
                if let Some(index) = target {
                    let app_id = self.apps[index].app_id;
                    if !self.has_open_modal_child(app_id) {
                        self.apps[index].user_event(event_loop, RuntimeEvent::Accessibility(event));
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::NativeMenuAction(action) => {
                let app_id = action
                    .strip_prefix("__ame_app_")
                    .and_then(|value| value.split_once("__"))
                    .and_then(|(id, _)| id.parse::<u64>().ok())
                    .unwrap_or(0);
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(event_loop, RuntimeEvent::NativeMenuAction(action));
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::TrayIconActivated { app_id } => {
                if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
                    app.user_event(event_loop, RuntimeEvent::TrayIconActivated { app_id });
                }
            }
            RuntimeEvent::WindowCommand(command) => match command {
                WindowCommand::Open(key) => self.open_window(event_loop, key, None, None),
                WindowCommand::OpenModalChild { parent, key } => {
                    self.open_window(event_loop, key, None, Some(parent))
                }
                WindowCommand::OpenAtPhysical { key, x, y } => {
                    self.open_window(event_loop, key, Some(PhysicalPosition::new(x, y)), None)
                }
                WindowCommand::Close(key) => self.close_window(event_loop, &key),
                WindowCommand::SendMessage { key, message } => {
                    if let Some(app_id) = self.window_keys.get(&key).copied()
                        && let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id)
                    {
                        app.user_event(event_loop, RuntimeEvent::AppMessage { app_id, message });
                    }
                }
            },
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let app_index = self.apps.iter().position(|app| {
            app.runtime
                .window
                .as_ref()
                .is_some_and(|window| window.id() == window_id)
        });
        if let Some(app_index) = app_index {
            let app_id = self.apps[app_index].app_id;
            if self.has_open_modal_child(app_id) {
                if matches!(event, WindowEvent::Focused(true)) {
                    self.focus_modal_child(app_id);
                }
                if is_parent_modal_blocked_event(&event) {
                    return;
                }
            }
            let escape_pressed = matches!(
                &event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == winit::event::ElementState::Pressed
                        && event.logical_key
                            == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)
            );
            if escape_pressed {
                self.clear_managed_pointer_drag();
            }
            if let WindowEvent::CursorMoved { position, .. } = &event {
                let scale = self.apps[app_index]
                    .runtime
                    .window
                    .as_ref()
                    .map_or(1.0, |window| window.scale_factor())
                    .max(0.001);
                self.route_managed_pointer_move(app_id, position.x / scale, position.y / scale);
            }
            let managed_release = matches!(
                &event,
                WindowEvent::MouseInput {
                    state: winit::event::ElementState::Released,
                    button: winit::event::MouseButton::Left,
                    ..
                }
            ) && self.managed_drag.is_some();
            if managed_release {
                let desktop_position = self.desktop_cursor_position(app_index);
                let is_source = self
                    .managed_drag
                    .as_ref()
                    .is_some_and(|drag| drag.source_app_id == app_id);
                let local_target = if is_source {
                    desktop_position.and_then(|position| {
                        self.logical_cursor_position(app_index, position)
                            .and_then(|(x, y)| {
                                self.apps[app_index]
                                    .runtime
                                    .widgets
                                    .active_pointer_drop_target_at(x, y)
                            })
                    })
                } else {
                    None
                };
                // A source-window target is handled by its ordinary pointer
                // release path below. Every other release is a managed drop:
                // route it to a sibling target, or let the source app decide
                // whether an unhandled payload should become a new window.
                if local_target.is_none() {
                    if let Some(position) = desktop_position {
                        self.finish_managed_drop_at(app_id, position);
                    } else {
                        self.clear_managed_pointer_drag();
                    }
                    self.apps[app_index].runtime.widgets.cancel_button_press();
                }
            }
            let focus_change = match &event {
                WindowEvent::Focused(focused) => Some(*focused),
                _ => None,
            };
            self.apps[app_index].window_event(event_loop, window_id, event);
            self.refresh_managed_pointer_drag(app_id);
            if self.apps[app_index].close_requested {
                self.clear_managed_pointer_drag_for(app_id);
            }
            if let Some(focused) = focus_change
                && let Some(key) = self
                    .window_keys
                    .iter()
                    .find_map(|(key, candidate)| (*candidate == app_id).then(|| key.clone()))
                && let Some(manager) = &self.window_manager
            {
                if focused {
                    manager.publish_focused_key(Some(key.clone()));
                } else if manager.focused_window_key().as_deref() == Some(key.as_str()) {
                    manager.publish_focused_key(None);
                }
            }
            if self.apps[app_index].close_requested {
                self.apps[app_index].release_window_resources();
                self.apps[app_index].app.on_event(&AmeEvent::AppSuspended);
                let removed = self.apps.remove(app_index);
                self.remove_window_key(removed.app_id);
                if self.apps.is_empty() {
                    event_loop.exit();
                }
            }
        }
    }
}

impl<A: App> AmeWindowGroup<A> {
    fn desktop_cursor_position(&self, app_index: usize) -> Option<(i32, i32)> {
        let app = self.apps.get(app_index)?;
        let window = app.runtime.window.as_ref()?;
        desktop_position_from_client(
            window.inner_position().ok()?,
            app.runtime.last_cursor_position?,
        )
    }

    fn logical_cursor_position(
        &self,
        app_index: usize,
        desktop_position: (i32, i32),
    ) -> Option<(f64, f64)> {
        let window = self.apps.get(app_index)?.runtime.window.as_ref()?;
        Some(logical_position_in_window(
            desktop_position,
            window.inner_position().ok()?,
            window.scale_factor(),
        ))
    }

    pub(super) fn finish_managed_drop_at(
        &mut self,
        release_app_id: u64,
        desktop_position: (i32, i32),
    ) {
        let Some(drag) = self.managed_drag.as_ref() else {
            return;
        };
        let source_app_id = drag.source_app_id;
        let payload = drag.payload.clone();

        // Prefer the window that received the release, then inspect the other
        // managed windows. A window's native bounds and scale factor convert
        // the desktop point back into the logical coordinates used by Ame.
        let mut candidates = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| app.app_id != source_app_id)
            .map(|(index, app)| (app.app_id != release_app_id, index))
            .collect::<Vec<_>>();
        candidates.sort_by_key(|(is_not_release_window, index)| {
            (*is_not_release_window, std::cmp::Reverse(*index))
        });

        let mut target = None;
        for (_, index) in candidates {
            let Some(window) = self.apps[index].runtime.window.as_ref() else {
                continue;
            };
            let Some(origin) = window.inner_position().ok() else {
                continue;
            };
            let (x, y) =
                logical_position_in_window(desktop_position, origin, window.scale_factor());
            self.apps[index]
                .runtime
                .widgets
                .update_external_internal_drag(payload.clone(), x, y);
            target = self.apps[index]
                .runtime
                .widgets
                .external_internal_drop_target_at(x, y)
                .map(|(target_id, action_id, payload, position)| {
                    (index, target_id, action_id, payload, position)
                });
            if target.is_some() {
                break;
            }
        }

        self.clear_managed_pointer_drag();
        if let Some((index, target_id, action_id, payload, position)) = target {
            self.apps[index].runtime.widgets.cancel_button_press();
            self.apps[index].notify_drop_action(target_id, action_id, payload, position);
        } else if let Some(source) = self.apps.iter_mut().find(|app| app.app_id == source_app_id) {
            source.app.on_internal_drop_released_outside(
                &payload,
                desktop_position.0,
                desktop_position.1,
            );
            if let Some(window) = &source.runtime.window {
                window.request_redraw();
            }
        }
    }

    fn open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        key: String,
        initial_position: Option<PhysicalPosition<i32>>,
        modal_parent_key: Option<String>,
    ) {
        let modal_parent_id = modal_parent_key
            .as_ref()
            .and_then(|parent| self.window_keys.get(parent).copied());
        if modal_parent_key.is_some() && modal_parent_id.is_none() {
            return;
        }
        if let Some(parent_id) = modal_parent_id
            && let Some(existing_child) = self
                .modal_parent_apps
                .iter()
                .find_map(|(child, parent)| (*parent == parent_id).then_some(*child))
            && self.window_keys.get(&key) != Some(&existing_child)
        {
            self.focus_modal_child(parent_id);
            return;
        }
        if let Some(app_id) = self.window_keys.get(&key).copied()
            && let Some(index) = self.apps.iter().position(|app| app.app_id == app_id)
        {
            if let Some(parent_id) = modal_parent_id {
                if self
                    .modal_parent_apps
                    .get(&app_id)
                    .is_some_and(|existing_parent| *existing_parent != parent_id)
                {
                    return;
                }
                self.modal_parent_apps.insert(app_id, parent_id);
            }
            let app = &mut self.apps[index];
            if let Some(window) = &app.runtime.window {
                window.set_visible(true);
                window.focus_window();
            }
            self.publish_focused_window(key);
            return;
        }
        let (Some(state_context), Some(factory), Some(proxy)) = (
            self.state_context.as_ref(),
            self.window_factory.as_mut(),
            self.event_loop_proxy.as_ref(),
        ) else {
            return;
        };
        if let Some(parent_id) = modal_parent_id
            && let Some(existing_child) = self
                .modal_parent_apps
                .iter()
                .find_map(|(child, parent)| (*parent == parent_id).then_some(*child))
            && let Some(existing) = self.apps.iter().find(|app| app.app_id == existing_child)
        {
            if let Some(window) = &existing.runtime.window {
                window.set_visible(true);
                window.focus_window();
            }
            return;
        }
        let app = factory(state_context, &key);
        let view_state = state_context.view_state_store();
        let app_id = self.next_app_id;
        self.next_app_id = self.next_app_id.wrapping_add(1);
        let mut runtime =
            AmeApplication::new_with_id(app, state_context.clone(), view_state, app_id);
        runtime.runtime.pending_initial_position = initial_position;
        runtime.exit_on_close = false;
        runtime.managed_window_group = true;
        runtime.set_event_loop_proxy(proxy.clone());
        self.window_keys.insert(key.clone(), app_id);
        if let Some(parent_id) = modal_parent_id {
            self.modal_parent_apps.insert(app_id, parent_id);
        }
        self.apps.push(runtime);
        let index = self.apps.len() - 1;
        self.apps[index].resumed(event_loop);
        if self.apps[index].close_requested {
            if self.prune_failed_apps() {
                event_loop.exit();
            }
            return;
        }
        if let Some(manager) = self.window_manager.clone() {
            let app = &mut self.apps[index];
            if !app.window_manager_ready {
                app.app.on_window_manager_ready(manager);
                app.window_manager_ready = true;
            }
        }
        self.publish_window_keys();
        self.publish_focused_window(key);
    }

    pub(super) fn prune_failed_apps(&mut self) -> bool {
        let failed_ids = self
            .apps
            .iter()
            .filter(|app| app.close_requested)
            .map(|app| app.app_id)
            .collect::<Vec<_>>();
        for app_id in failed_ids {
            let Some(index) = self.apps.iter().position(|app| app.app_id == app_id) else {
                continue;
            };
            let mut removed = self.apps.remove(index);
            removed.release_window_resources();
            removed.app.on_event(&AmeEvent::AppSuspended);
            self.remove_window_key(app_id);
        }
        self.apps.is_empty()
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, key: &str) {
        let Some(app_id) = self.window_keys.get(key).copied() else {
            return;
        };
        let Some(index) = self.apps.iter().position(|app| app.app_id == app_id) else {
            self.window_keys.remove(key);
            self.publish_window_keys();
            return;
        };
        if self.has_open_modal_child(app_id) {
            self.focus_modal_child(app_id);
            return;
        }
        // The renderer's close guard must run before app-level close side
        // effects. A modal keeps ownership of the window until it is resolved.
        if !self.apps[index].runtime.widgets.has_modal_overlay() {
            self.apps[index].app.on_event(&AmeEvent::CloseRequested);
        }
        self.apps[index].handle_ame_event(event_loop, &AmeEvent::CloseRequested);
        if self.apps[index].close_requested {
            let mut removed = self.apps.remove(index);
            removed.release_window_resources();
            removed.app.on_event(&AmeEvent::AppSuspended);
            self.window_keys.remove(key);
            self.publish_window_keys();
            if self.apps.is_empty() {
                event_loop.exit();
            }
        }
    }

    pub(super) fn remove_window_key(&mut self, app_id: u64) {
        self.clear_managed_pointer_drag_for(app_id);
        self.window_keys.retain(|_, candidate| *candidate != app_id);
        let parent_to_restore = self.modal_parent_apps.remove(&app_id);
        self.modal_parent_apps
            .retain(|child, parent| *child != app_id && *parent != app_id);
        // Restore keyboard focus when the modal child leaves the managed group.
        if let Some(parent_id) = parent_to_restore
            && let Some(window) = self
                .apps
                .iter()
                .find(|app| app.app_id == parent_id)
                .and_then(|app| app.runtime.window.as_ref())
        {
            window.focus_window();
        }
        self.publish_window_keys();
    }

    pub(super) fn has_open_modal_child(&self, parent_id: u64) -> bool {
        self.modal_parent_apps
            .iter()
            .any(|(child_id, candidate_parent)| {
                *candidate_parent == parent_id
                    && self.apps.iter().any(|app| app.app_id == *child_id)
            })
    }

    fn focus_modal_child(&self, parent_id: u64) {
        if let Some(child_id) = self
            .modal_parent_apps
            .iter()
            .find_map(|(child, parent)| (*parent == parent_id).then_some(*child))
            && let Some(window) = self
                .apps
                .iter()
                .find(|app| app.app_id == child_id)
                .and_then(|app| app.runtime.window.as_ref())
        {
            window.focus_window();
        }
    }

    fn publish_window_keys(&self) {
        if let Some(manager) = &self.window_manager {
            manager.publish_open_keys(self.window_keys.keys().cloned());
        }
    }

    fn publish_focused_window(&self, key: String) {
        if let Some(manager) = &self.window_manager {
            manager.publish_focused_key(Some(key));
        }
    }

    pub(super) fn clear_managed_pointer_drag(&mut self) {
        if self.managed_drag.take().is_none() {
            return;
        }
        for app in &mut self.apps {
            let mut changed = app.runtime.widgets.clear_external_internal_drag();
            changed |= app.runtime.widgets.cancel_pointer_drag();
            if changed {
                app.runtime.widgets.invalidate_paint_cache();
                if let Some(window) = &app.runtime.window {
                    window.request_redraw();
                }
            }
        }
    }

    fn clear_managed_pointer_drag_for(&mut self, app_id: u64) {
        if self
            .managed_drag
            .as_ref()
            .is_some_and(|drag| drag.source_app_id == app_id || drag.preview_app_id == Some(app_id))
        {
            self.clear_managed_pointer_drag();
        }
    }

    pub(super) fn refresh_managed_pointer_drag(&mut self, app_id: u64) {
        let payload = self
            .apps
            .iter()
            .find(|app| app.app_id == app_id)
            .and_then(|app| app.runtime.widgets.active_pointer_drag_payload());
        match (self.managed_drag.as_ref(), payload) {
            (Some(drag), None) if drag.source_app_id == app_id => {
                self.clear_managed_pointer_drag();
            }
            (Some(drag), Some(payload)) if drag.source_app_id == app_id => {
                let drag = self.managed_drag.as_mut().expect("drag remained present");
                drag.payload = payload;
                drag.last_activity = Instant::now();
            }
            (None, Some(payload)) => {
                self.managed_drag = Some(ManagedPointerDrag {
                    source_app_id: app_id,
                    payload,
                    preview_app_id: None,
                    last_activity: Instant::now(),
                });
            }
            _ => {}
        }
    }

    pub(super) fn route_managed_pointer_move(&mut self, app_id: u64, x: f64, y: f64) {
        let Some(mut drag) = self.managed_drag.take() else {
            return;
        };
        drag.last_activity = Instant::now();
        if drag.source_app_id == app_id {
            if let Some(previous_preview) = drag.preview_app_id.take()
                && let Some(app) = self
                    .apps
                    .iter_mut()
                    .find(|app| app.app_id == previous_preview)
            {
                app.runtime.widgets.clear_external_internal_drag();
                if let Some(window) = &app.runtime.window {
                    window.request_redraw();
                }
            }
            self.managed_drag = Some(drag);
            return;
        }
        if drag.preview_app_id != Some(app_id)
            && let Some(previous_preview) = drag.preview_app_id
            && let Some(app) = self
                .apps
                .iter_mut()
                .find(|app| app.app_id == previous_preview)
        {
            app.runtime.widgets.clear_external_internal_drag();
            if let Some(window) = &app.runtime.window {
                window.request_redraw();
            }
        }
        if let Some(app) = self.apps.iter_mut().find(|app| app.app_id == app_id) {
            app.runtime
                .widgets
                .update_external_internal_drag(drag.payload.clone(), x, y);
            if let Some(window) = &app.runtime.window {
                window.request_redraw();
            }
            drag.preview_app_id = Some(app_id);
        } else {
            drag.preview_app_id = None;
        }
        self.managed_drag = Some(drag);
    }

    fn expire_managed_pointer_drag(&mut self) {
        const DRAG_IDLE_TIMEOUT: Duration = Duration::from_secs(15);
        if self
            .managed_drag
            .as_ref()
            .is_some_and(|drag| drag.last_activity.elapsed() >= DRAG_IDLE_TIMEOUT)
        {
            self.clear_managed_pointer_drag();
        }
    }
}

#[cfg(test)]
mod modal_event_tests {
    use super::is_parent_modal_blocked_event;
    use winit::{dpi::PhysicalSize, event::WindowEvent};

    #[test]
    fn parent_modality_blocks_user_input_and_close_but_allows_window_maintenance() {
        assert!(is_parent_modal_blocked_event(&WindowEvent::CloseRequested));
        assert!(is_parent_modal_blocked_event(&WindowEvent::Focused(true)));
        assert!(!is_parent_modal_blocked_event(&WindowEvent::Resized(
            PhysicalSize::new(800, 600)
        )));
        assert!(!is_parent_modal_blocked_event(
            &WindowEvent::RedrawRequested
        ));
    }
}
