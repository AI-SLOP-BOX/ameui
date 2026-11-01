//! Native winit event handling for a single Ame application window.

use super::*;

impl<A: App> ApplicationHandler<RuntimeEvent> for AmeApplication<A> {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let requested_fullscreen = self.app.window_fullscreen();
        if requested_fullscreen != self.runtime.window_fullscreen
            && let Some(window) = &self.runtime.window
        {
            window.set_fullscreen(
                requested_fullscreen.then(|| Fullscreen::Borderless(window.current_monitor())),
            );
            self.runtime.window_fullscreen = requested_fullscreen;
        }
        self.sync_window_runtime_config();
        let now = Instant::now();
        let task_timeout_due = self
            .runtime
            .task_manager
            .as_ref()
            .and_then(TaskManager::next_deadline);
        let asset_request_deadline = self.runtime.widgets.next_asset_request_deadline();
        let canvas_interval = self.runtime.window.as_ref().and_then(|_| {
            self.app
                .canvas_frame_interval()
                .map(|interval| interval.max(Duration::from_millis(8)))
        });
        let app_interval = self.runtime.window.as_ref().and_then(|_| {
            self.app
                .frame_interval()
                .map(|interval| interval.max(Duration::from_millis(8)))
        });
        if app_interval.is_none() {
            self.runtime.app_frame_due = None;
        } else if self.runtime.app_frame_due.is_none() {
            self.runtime.app_frame_due = app_interval.map(|interval| now + interval);
        }
        if canvas_interval.is_none() {
            self.runtime.canvas_redraw_due = None;
        } else if self.runtime.canvas_redraw_due.is_none() {
            self.runtime.canvas_redraw_due = canvas_interval.map(|interval| now + interval);
        }
        let caret_tick = if self.runtime.widgets.has_text_focus() {
            Some(
                *self
                    .runtime
                    .caret_blink_due
                    .get_or_insert(now + Duration::from_millis(530)),
            )
        } else {
            self.runtime.caret_blink_due = None;
            None
        };
        let drag_tick = self
            .runtime
            .widgets
            .has_drag_autoscroll_candidate()
            .then_some(now + Duration::from_millis(16));
        let tooltip_tick = self.runtime.widgets.tooltip_deadline();
        let hover_exit_tick = self.runtime.widgets.hover_exit_deadline();
        let animation_tick = self
            .runtime
            .widgets
            .has_active_animations()
            .then_some(now + Duration::from_millis(16));
        let deadline = [
            self.runtime.resize_redraw_due,
            self.runtime.surface_retry_due,
            drag_tick,
            caret_tick,
            self.runtime.canvas_redraw_due,
            self.runtime.app_frame_due,
            task_timeout_due,
            asset_request_deadline,
            tooltip_tick,
            hover_exit_tick,
            animation_tick,
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(deadline) = deadline {
            if now >= deadline {
                self.next_wake = None;
                if let Some(tasks) = &self.runtime.task_manager {
                    tasks.expire_due(now);
                }
                let (asset_retries, asset_timeout_changed) =
                    self.runtime.widgets.expire_asset_requests(now);
                for key in asset_retries {
                    self.app.on_event(&AmeEvent::AssetRequested {
                        asset_id: key.id,
                        revision: key.revision,
                    });
                }
                if asset_timeout_changed {
                    self.runtime.widgets.invalidate_paint_cache();
                }
                if self
                    .runtime
                    .resize_redraw_due
                    .is_some_and(|resize| resize <= now)
                {
                    self.runtime.resize_redraw_due = None;
                }
                if self
                    .runtime
                    .surface_retry_due
                    .is_some_and(|retry| retry <= now)
                {
                    self.runtime.surface_retry_due = None;
                }
                if self
                    .runtime
                    .caret_blink_due
                    .is_some_and(|caret| caret <= now)
                {
                    self.runtime.widgets.toggle_caret_visibility();
                    self.runtime.caret_blink_due = Some(now + Duration::from_millis(530));
                }
                if self
                    .runtime
                    .canvas_redraw_due
                    .is_some_and(|canvas| canvas <= now)
                    && let Some(interval) = canvas_interval
                {
                    self.runtime.canvas_only_redraw = true;
                    self.runtime.canvas_redraw_due = Some(now + interval);
                }
                if self.runtime.app_frame_due.is_some_and(|frame| frame <= now)
                    && let Some(interval) = app_interval
                {
                    self.runtime.canvas_only_redraw = false;
                    self.runtime.widgets.invalidate_paint_cache();
                    self.app.on_event(&AmeEvent::FrameTick);
                    self.runtime.app_frame_due = Some(now + interval);
                }
                self.runtime.widgets.activate_tooltip_if_due(now);
                if self.runtime.widgets.activate_hover_exits_if_due(now) {
                    self.notify_hover_actions();
                }
                event_loop.set_control_flow(ControlFlow::Wait);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            } else {
                self.next_wake = Some(deadline);
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        } else {
            self.next_wake = None;
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.initialize(event_loop) {
            eprintln!("Ame UI could not start: {error}");
            self.request_close(event_loop);
        } else {
            // Native cursor handles belong to the active event loop, so build
            // them here and reuse them while the pointer moves.
            self.runtime.custom_cursors.clear();
            for spec in self.app.custom_pointer_cursors() {
                let source = winit::window::CustomCursor::from_rgba(
                    spec.rgba,
                    spec.width,
                    spec.height,
                    spec.hotspot_x,
                    spec.hotspot_y,
                );
                match source {
                    Ok(source) => {
                        self.runtime
                            .custom_cursors
                            .insert(spec.id, event_loop.create_custom_cursor(source));
                    }
                    Err(error) => {
                        eprintln!("Ame UI ignored invalid custom cursor {}: {error}", spec.id)
                    }
                }
            }
            if !self.app_event_sender_ready
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                let app_id = self.app_id;
                let sender = AppEventSender::new(move |request| match request {
                    AppRequest::Message(message) => proxy
                        .send_event(RuntimeEvent::AppMessage { app_id, message })
                        .is_ok(),
                    AppRequest::Toast {
                        message,
                        duration,
                        is_error,
                    } => proxy
                        .send_event(RuntimeEvent::AppToast {
                            app_id,
                            message,
                            duration,
                            is_error,
                        })
                        .is_ok(),
                    AppRequest::ScrollTo {
                        id,
                        offset,
                        duration_ms,
                    } => proxy
                        .send_event(RuntimeEvent::ScrollTo {
                            app_id,
                            id,
                            offset,
                            duration_ms,
                        })
                        .is_ok(),
                    AppRequest::EnsureVisible {
                        id,
                        target,
                        duration_ms,
                    } => proxy
                        .send_event(RuntimeEvent::EnsureVisible {
                            app_id,
                            id,
                            target,
                            duration_ms,
                        })
                        .is_ok(),
                    AppRequest::EnsureIndexVisible {
                        id,
                        index,
                        duration_ms,
                    } => proxy
                        .send_event(RuntimeEvent::EnsureIndexVisible {
                            app_id,
                            id,
                            index,
                            duration_ms,
                        })
                        .is_ok(),
                });
                self.app.on_event_loop_ready(sender);
                self.app_event_sender_ready = true;
            }
            if self.runtime.task_manager.is_none()
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                let app_id = self.app_id;
                let tasks = TaskManager::new(move |task_id| {
                    let _ = proxy.send_event(RuntimeEvent::TaskUpdated { app_id, task_id });
                });
                self.runtime.task_manager = Some(tasks.clone());
                self.app.on_task_manager_ready(tasks);
            }
            self.app.on_event(&AmeEvent::AppResumed);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handle_focus_lost();
        self.runtime.canvas_redraw_due = None;
        self.runtime.app_frame_due = None;
        self.runtime.canvas_only_redraw = false;
        #[cfg(feature = "accessibility")]
        {
            self.runtime.accesskit_adapter = None;
            self.runtime.accessibility_active = false;
        }
        self.runtime.widgets.set_accessibility_enabled(false);
        self.runtime.pointer_position = None;
        self.runtime.last_cursor_icon = None;
        self.runtime.custom_cursors.clear();
        self.runtime.active_touch = None;
        #[cfg(target_os = "android")]
        if let Some(gesture) = self.runtime.touch_gestures.clear() {
            self.app.on_event(&gesture);
        }
        // Drop the surface before the window so mobile platforms can release
        // drawable resources while the app is in the background.
        self.runtime.surface = None;
        self.runtime.engine = None;
        self.runtime.window = None;
        self.app.on_event(&AmeEvent::AppSuspended);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        self.runtime.canvas_only_redraw = false;
        match event {
            RuntimeEvent::StateChanged => {
                self.runtime.canvas_only_redraw = false;
                self.state_context.clear_pending();
                self.runtime.widgets.invalidate_paint_cache();
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::AppMessage { message, .. } => {
                let quit_requested = message == "ame.app.quit";
                if message == "ame.window.raise"
                    && let Some(window) = &self.runtime.window
                {
                    window.set_visible(true);
                    window.focus_window();
                }
                self.app.on_event(&AmeEvent::AppMessage(message));
                if quit_requested {
                    _event_loop.exit();
                    return;
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::AppToast {
                message,
                duration,
                is_error,
                ..
            } => {
                self.runtime
                    .widgets
                    .show_global_toast(message, duration, is_error);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::ScrollTo {
                id,
                offset,
                duration_ms,
                ..
            } => {
                self.runtime
                    .widgets
                    .request_scroll(&id, offset, duration_ms);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::EnsureVisible {
                id,
                target,
                duration_ms,
                ..
            } => {
                self.runtime
                    .widgets
                    .request_ensure_visible(&id, target, duration_ms);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::EnsureIndexVisible {
                id,
                index,
                duration_ms,
                ..
            } => {
                self.runtime
                    .widgets
                    .request_ensure_index_visible(&id, index, duration_ms);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::TaskUpdated { task_id, .. } => {
                self.app.on_event(&AmeEvent::TaskUpdated {
                    task_id: task_id.get(),
                });
                // Let the app read the final status/progress snapshot before
                // acknowledging the notification removes a finished task.
                if let Some(tasks) = &self.runtime.task_manager {
                    tasks.acknowledge(task_id);
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::AssetReady(key) => {
                self.runtime.canvas_only_redraw = false;
                self.runtime.widgets.invalidate_asset(&key);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            #[cfg(feature = "accessibility")]
            RuntimeEvent::Accessibility(event) => {
                if self
                    .runtime
                    .window
                    .as_ref()
                    .is_none_or(|window| window.id() != event.window_id)
                {
                    return;
                }
                match event.window_event {
                    AccessKitWindowEvent::InitialTreeRequested => {
                        self.runtime.accessibility_active = true;
                        self.runtime.widgets.set_accessibility_enabled(true);
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                    AccessKitWindowEvent::AccessibilityDeactivated => {
                        self.runtime.accessibility_active = false;
                        self.runtime.widgets.set_accessibility_enabled(false);
                    }
                    AccessKitWindowEvent::ActionRequested(request) => {
                        self.handle_accessibility_action(request);
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::NativeMenuAction(id) => {
                match native_menu_action_target(&id, self.app_id) {
                    NativeMenuActionTarget::Tray(action) => self.app.on_tray_menu_action(action),
                    NativeMenuActionTarget::Command(action) => {
                        self.app.on_command(action);
                    }
                }
                if self.app.exit_requested() {
                    _event_loop.exit();
                    return;
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::TrayIconActivated { .. } => {
                if let Some(window) = &self.runtime.window {
                    window.set_visible(true);
                    window.focus_window();
                    window.request_redraw();
                }
                self.app.on_tray_icon_activated();
            }
            RuntimeEvent::WindowCommand(_) => {}
        }
        self.refresh_pointer_cursor();
        self.sync_window_title();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let native_event_started_at = Instant::now();
        if self
            .runtime
            .window
            .as_ref()
            .is_none_or(|window| window.id() != window_id)
        {
            return;
        }
        if let WindowEvent::ThemeChanged(theme) = &event {
            let theme_event = AmeEvent::SystemThemeChanged {
                dark: *theme == winit::window::Theme::Dark,
            };
            self.app.on_event(&theme_event);
            self.handle_ame_event(event_loop, &theme_event);
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
        }
        if let WindowEvent::Occluded(occluded) = &event {
            if *occluded {
                self.runtime.surface_retry_due = None;
            } else if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
        }
        self.runtime.canvas_only_redraw = false;
        #[cfg(feature = "accessibility")]
        if let (Some(adapter), Some(window)) = (
            self.runtime.accesskit_adapter.as_mut(),
            self.runtime.window.as_ref(),
        ) {
            adapter.process_event(window, &event);
        }
        if matches!(
            &event,
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
        ) && self.runtime.widgets.has_text_focus()
        {
            self.runtime.widgets.reset_caret_blink();
            self.runtime.caret_blink_due = Some(Instant::now() + Duration::from_millis(530));
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
        }
        let scale_factor = self
            .runtime
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        let precise_scroll = matches!(
            &event,
            WindowEvent::MouseWheel {
                delta: winit::event::MouseScrollDelta::PixelDelta(_),
                ..
            }
        );

        if let WindowEvent::CursorMoved { position, .. } = &event {
            self.runtime.pointer_position = Some((position.x, position.y));
            self.runtime.last_cursor_position = Some(*position);
            self.refresh_pointer_cursor();
        } else if matches!(event, WindowEvent::CursorLeft { .. }) {
            let captured = self.runtime.widgets.widget_pointer_capture().is_some()
                || (self.runtime.selecting_text && self.runtime.native_pointer_confined);
            if !captured {
                self.runtime.pointer_position = None;
                self.runtime.last_cursor_position = None;
                self.runtime.last_cursor_icon = Some(winit::window::Cursor::Icon(
                    winit::window::CursorIcon::Default,
                ));
            }
            self.handle_pointer_left();
            if !captured && let Some(window) = &self.runtime.window {
                window.set_cursor(winit::window::CursorIcon::Default);
            }
        }

        let mut finish_touch_after_dispatch = false;
        #[cfg(target_os = "android")]
        let mut mobile_gesture_events = Vec::new();
        #[cfg(target_os = "android")]
        let touch_is_multi = if let WindowEvent::Touch(touch) = &event {
            let logical_x = touch.location.x / scale_factor;
            let logical_y = touch.location.y / scale_factor;
            mobile_gesture_events =
                self.runtime
                    .touch_gestures
                    .update(touch.id, touch.phase, logical_x, logical_y);
            let is_multi = self.runtime.touch_gestures.points.len() > 1
                && touch.phase == winit::event::TouchPhase::Started;
            if is_multi {
                // A second finger turns the interaction into a gesture; don't
                // leave a widget captured by the first finger.
                self.runtime.widgets.cancel_button_press();
                self.runtime.widgets.end_slider_drag();
                self.runtime.widgets.end_split_pane_drag();
                self.runtime.widgets.end_scroll_thumb_drag();
                self.runtime.widgets.cancel_pointer_drag();
                self.runtime.selecting_text = false;
                self.cancel_canvas_pointer_capture();
                self.runtime.widgets.end_touch_scroll();
                self.runtime.active_touch = None;
            }
            is_multi
        } else {
            false
        };
        #[cfg(not(target_os = "android"))]
        let touch_is_multi = false;
        let touch_event = match &event {
            WindowEvent::Touch(touch) => {
                let logical_x = touch.location.x / scale_factor;
                let logical_y = touch.location.y / scale_factor;
                let accepted = match touch.phase {
                    winit::event::TouchPhase::Started
                        if self.runtime.active_touch.is_none() && !touch_is_multi =>
                    {
                        self.runtime.active_touch = Some(ActiveTouch {
                            pointer_id: touch.id,
                            start_x: logical_x,
                            start_y: logical_y,
                            last_x: logical_x,
                            last_y: logical_y,
                            move_delta_x: 0.0,
                            move_delta_y: 0.0,
                            scroll_candidate: self
                                .runtime
                                .widgets
                                .touch_scrollable_at(logical_x, logical_y),
                            scrolling: false,
                            scroll_claimed: false,
                        });
                        true
                    }
                    winit::event::TouchPhase::Moved => {
                        if let Some(active) = self
                            .runtime
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id)
                        {
                            let previous_x = active.last_x;
                            let previous_y = active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            if active.scroll_candidate && !active.scrolling {
                                let dx = logical_x - active.start_x;
                                let dy = logical_y - active.start_y;
                                active.scrolling = dx * dx + dy * dy >= 64.0;
                                if active.scrolling {
                                    active.move_delta_x = dx;
                                    active.move_delta_y = dy;
                                } else {
                                    active.move_delta_x = logical_x - previous_x;
                                    active.move_delta_y = logical_y - previous_y;
                                }
                            } else {
                                active.move_delta_x = logical_x - previous_x;
                                active.move_delta_y = logical_y - previous_y;
                            }
                            true
                        } else {
                            false
                        }
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        let active = self
                            .runtime
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id);
                        if let Some(active) = active {
                            active.move_delta_x = logical_x - active.last_x;
                            active.move_delta_y = logical_y - active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            finish_touch_after_dispatch = true;
                            true
                        } else {
                            false
                        }
                    }
                    winit::event::TouchPhase::Started => false,
                };
                if accepted {
                    self.runtime.pointer_position = Some((touch.location.x, touch.location.y));
                    let phase = match touch.phase {
                        winit::event::TouchPhase::Started => crate::event::TouchPhase::Started,
                        winit::event::TouchPhase::Moved => crate::event::TouchPhase::Moved,
                        winit::event::TouchPhase::Ended => crate::event::TouchPhase::Ended,
                        winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    };
                    let translated = AmeEvent::Touch {
                        pointer_id: touch.id,
                        phase,
                        x: touch.location.x,
                        y: touch.location.y,
                    };
                    Some(translated)
                } else {
                    None
                }
            }
            _ => None,
        };

        #[cfg(target_os = "android")]
        if !mobile_gesture_events.is_empty() {
            for gesture in &mobile_gesture_events {
                self.app.on_event(gesture);
                self.handle_ame_event(event_loop, gesture);
            }
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
        }

        // Remember the pending dead-key state before updating it for this
        // event; the first following printable key is the composed character.
        let completing_dead_key = self.runtime.ime_dead_key_pending
            && !self.runtime.ime_composing
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == winit::event::ElementState::Pressed
                        && !matches!(
                            &event.logical_key,
                            winit::keyboard::Key::Dead(_)
                        )
            );

        match &event {
            WindowEvent::Ime(ime) => {
                self.runtime.ime_dead_key_pending = false;
                if matches!(ime, winit::event::Ime::Enabled) {
                    self.runtime.ime_enabled = true;
                } else if matches!(ime, winit::event::Ime::Disabled) {
                    self.runtime.ime_enabled = false;
                    self.runtime.widgets.cancel_preedit();
                }
                self.runtime.ime_composing =
                    next_ime_composition_state(self.runtime.ime_composing, ime);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == winit::event::ElementState::Pressed =>
            {
                if matches!(&event.logical_key, winit::keyboard::Key::Dead(_)) {
                    self.runtime.ime_dead_key_pending = true;
                } else if completing_dead_key {
                    self.runtime.ime_dead_key_pending = false;
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.runtime.modifiers = KeyModifiers {
                    shift: state.shift_key(),
                    control: state.control_key(),
                    alt: state.alt_key(),
                    super_key: state.super_key(),
                };
            }
            _ => {}
        }

        if matches!(event, WindowEvent::ScaleFactorChanged { .. })
            && let Some(window) = &self.runtime.window
        {
            let size = window.inner_size();
            self.runtime.pending_surface_size =
                Some(PhysicalSize::new(size.width.max(1), size.height.max(1)));
            window.request_redraw();
        }

        if let WindowEvent::Resized(size) = &event
            && let Some(ratio) = self
                .app
                .window_runtime_config()
                .and_then(|config| config.aspect_ratio)
                .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
            && let Some(surface) = &self.runtime.surface
            && size.width > 0
            && size.height > 0
        {
            let previous_width = surface.config.width.max(1);
            let previous_height = surface.config.height.max(1);
            let width_change =
                f64::from(size.width.abs_diff(previous_width)) / f64::from(previous_width);
            let height_change =
                f64::from(size.height.abs_diff(previous_height)) / f64::from(previous_height);
            let actual_ratio = f64::from(size.width) / f64::from(size.height);
            if (actual_ratio - ratio).abs() > 0.005 {
                let corrected = if width_change >= height_change {
                    PhysicalSize::new(
                        size.width,
                        (f64::from(size.width) / ratio).round().max(1.0) as u32,
                    )
                } else {
                    PhysicalSize::new(
                        (f64::from(size.height) * ratio).round().max(1.0) as u32,
                        size.height,
                    )
                };
                if let Some(window) = &self.runtime.window {
                    let _ = window.request_inner_size(corrected);
                }
            }
        }

        if let Some(physical_event) = touch_event.or_else(|| {
            event::translate_with_modifiers_and_dead_key(
                &event,
                self.runtime.pointer_position,
                self.runtime.ime_enabled
                    || (!self.runtime.widgets.focused_text_editable()
                        && self.app.has_global_shortcuts())
                    || self.app.captures_keyboard_input(),
                self.runtime.modifiers,
                completing_dead_key,
            )
        }) {
            if let AmeEvent::Resized { width, height } = &physical_event
                && *width > 0
                && *height > 0
            {
                self.runtime.pending_surface_size = Some(PhysicalSize::new(*width, *height));
            }
            let ame_event = to_logical_event(&physical_event, &event, scale_factor);
            match &ame_event {
                AmeEvent::PointerMoved { x, y } => {
                    self.maybe_confine_text_selection(*x, *y);
                    let hover_changed = self.runtime.widgets.update_hover(*x, *y);
                    self.notify_hover_actions();
                    let inspector_changed = self.app.show_layout_inspector_overlay()
                        && self
                            .runtime
                            .widgets
                            .update_inspector_pointer(*x as f32, *y as f32);
                    if (hover_changed || inspector_changed)
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                    self.runtime.widgets.move_external_file_drag(*x, *y);
                    if let Some((id, action, payload)) =
                        self.runtime.widgets.update_pointer_drag(*x, *y)
                    {
                        self.runtime.widgets.cancel_button_press();
                        self.runtime.selecting_text = false;
                        self.notify_named_action(id, action, payload);
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                    if self.runtime.widgets.pointer_drag_active() {
                        self.runtime.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                    if let Some((id, value)) = self.runtime.widgets.update_slider_drag(*x, *y) {
                        self.notify_slider_change(id, value);
                    }
                    if let Some((id, ratio)) = self.runtime.widgets.update_split_pane_drag(*x, *y) {
                        self.notify_split_pane_change(id, ratio);
                    }
                    if self.runtime.widgets.update_scroll_thumb_drag(*x, *y)
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                    if self.runtime.selecting_text {
                        self.runtime.widgets.select_to_point(*x, *y);
                    }
                }
                AmeEvent::PointerLeft => {
                    self.runtime.widgets.clear_hover();
                    self.notify_hover_actions();
                    let inspector_changed = self.runtime.widgets.clear_inspector_pointer();
                    if !self.managed_window_group || !self.runtime.widgets.suspend_pointer_drag() {
                        self.runtime.widgets.cancel_pointer_drag();
                    }
                    if inspector_changed && let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                }
                AmeEvent::FileDragEntered { path, x, y } => {
                    let point = (*x).zip(*y).or_else(|| {
                        self.runtime
                            .pointer_position
                            .map(|(x, y)| (x / scale_factor, y / scale_factor))
                    });
                    if let Some((x, y)) = point {
                        self.runtime
                            .widgets
                            .update_external_file_drag(path.clone(), x, y);
                    }
                }
                AmeEvent::FileDragExited => {
                    self.runtime.widgets.clear_external_file_drag();
                }
                AmeEvent::FileDropped { .. } => {
                    self.runtime.widgets.cancel_pointer_drag();
                }
                AmeEvent::Scroll { delta_x, delta_y } => {
                    if let Some((x, y)) = self.runtime.pointer_position {
                        let (x, y) = (x / scale_factor, y / scale_factor);
                        // A wheel over a slider is an explicit value gesture;
                        // only consume it when the value actually changes so
                        // a slider at its limit does not trap scrolling.
                        let slider_change = self
                            .runtime
                            .widgets
                            .adjust_slider_with_wheel(x, y, *delta_y);
                        let slider_adjusted = slider_change.is_some();
                        if let Some((id, value)) = slider_change {
                            self.notify_slider_change(id, value);
                        }
                        let inspector_scrolled = !slider_adjusted
                            && self.app.show_layout_inspector_overlay()
                            && self
                                .runtime
                                .widgets
                                .scroll_inspector_at(x as f32, y as f32, *delta_y);
                        let menu_scrolled = !slider_adjusted
                            && !inspector_scrolled
                            && self.runtime.widgets.scroll_select_menu_at(x, y, *delta_y);
                        let content_scrolled = !slider_adjusted
                            && !inspector_scrolled
                            && !menu_scrolled
                            && self.runtime.widgets.scroll_at_with_axes(
                                x,
                                y,
                                if *delta_x == 0.0 && self.runtime.modifiers.shift {
                                    *delta_y
                                } else {
                                    *delta_x
                                },
                                *delta_y,
                                precise_scroll,
                            );
                        if slider_adjusted
                            || inspector_scrolled
                            || menu_scrolled
                            || content_scrolled
                        {
                            self.runtime.pending_hover_recheck = true;
                            if menu_scrolled {
                                self.runtime.widgets.invalidate_paint_cache();
                            }
                            if let Some(window) = &self.runtime.window {
                                window.request_redraw();
                            }
                        }
                    }
                }
                _ => {}
            }
            let stop_scroll_only = match &ame_event {
                AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    x,
                    y,
                } if !self.runtime.suppress_scroll_stop_click => {
                    let stopped = self.runtime.widgets.stop_scroll_animation_at(*x, *y);
                    if stopped {
                        self.runtime.suppress_scroll_stop_click = true;
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                    stopped
                }
                AmeEvent::PointerUp {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.runtime.suppress_scroll_stop_click => {
                    self.runtime.suppress_scroll_stop_click = false;
                    true
                }
                AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.runtime.suppress_scroll_stop_click => {
                    // A release can be lost when the pointer leaves the native
                    // window. Do not let that stale suppression swallow the
                    // release of a later, unrelated click.
                    self.runtime.suppress_scroll_stop_click = false;
                    false
                }
                _ => false,
            };
            if !stop_scroll_only {
                let primary_release_started = matches!(
                    ame_event,
                    AmeEvent::PointerUp {
                        button: crate::event::PointerButton::Primary,
                        ..
                    }
                )
                .then(|| (native_event_started_at, Instant::now()));
                let app_event_started = Instant::now();
                let app_result = self.app.on_event_with_result(&ame_event);
                let app_event_ms = app_event_started.elapsed().as_secs_f64() * 1000.0;
                let widget_dispatch_started = Instant::now();
                let captured_interaction_must_finish =
                    (matches!(
                        ame_event,
                        AmeEvent::PointerUp {
                            button: crate::event::PointerButton::Primary,
                            ..
                        } | AmeEvent::Focused(false)
                    ) && (self.runtime.widgets.widget_pointer_capture().is_some()
                        || (self.runtime.selecting_text && self.runtime.native_pointer_confined)));
                if app_result == crate::app::EventResult::Ignored
                    || captured_interaction_must_finish
                {
                    if let AmeEvent::PointerDown {
                        button: crate::event::PointerButton::Primary,
                        x,
                        y,
                    } = &ame_event
                        && self.app.window_drag_region(*x, *y)
                        && let Some(window) = &self.runtime.window
                    {
                        let _ = window.drag_window();
                    }
                    self.handle_ame_event(event_loop, &ame_event);
                }
                let widget_dispatch_ms = widget_dispatch_started.elapsed().as_secs_f64() * 1000.0;
                if let Some((started_at, dispatch_started_at)) = primary_release_started {
                    self.runtime
                        .pending_interaction
                        .get_or_insert_with(|| PendingInteraction::new(started_at))
                        .record_primary_release(
                            started_at,
                            dispatch_started_at,
                            app_event_ms,
                            widget_dispatch_ms,
                        );
                }
                if self.app.exit_requested() {
                    self.request_close(event_loop);
                    return;
                }
            }
        }
        if finish_touch_after_dispatch {
            self.runtime.widgets.end_touch_scroll();
            self.runtime.active_touch = None;
            self.runtime.pointer_position = None;
        }
        self.refresh_pointer_cursor();
        self.sync_window_title();
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
enum NativeMenuActionTarget<'a> {
    Tray(&'a str),
    Command(&'a str),
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn native_menu_action_target(id: &str, app_id: u64) -> NativeMenuActionTarget<'_> {
    let prefix = format!("__ame_app_{app_id}__");
    let action = id.strip_prefix(&prefix).unwrap_or(id);
    action.strip_prefix("__ame_tray__").map_or(
        NativeMenuActionTarget::Command(action),
        NativeMenuActionTarget::Tray,
    )
}

#[cfg(all(
    test,
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
mod tray_menu_routing_tests {
    use super::{NativeMenuActionTarget, native_menu_action_target};

    #[test]
    fn native_tray_menu_items_dispatch_the_original_action_id() {
        assert!(matches!(
            native_menu_action_target("__ame_app_12____ame_tray__show", 12),
            NativeMenuActionTarget::Tray("show")
        ));
        assert!(matches!(
            native_menu_action_target("__ame_app_12__document.save", 12),
            NativeMenuActionTarget::Command("document.save")
        ));
        assert!(matches!(
            native_menu_action_target("__ame_app_13____ame_tray__show", 12),
            NativeMenuActionTarget::Command("__ame_app_13____ame_tray__show")
        ));
    }
}
