#[path = "event_handler_pressure.rs"]
mod event_handler_pressure;
pub(crate) use event_handler_pressure::normalize_touch_pressure;

#[path = "event_handler_trace.rs"]
mod event_handler_trace;
#[cfg(test)]
#[path = "event_handler_pressure_tests.rs"]
mod pressure_tests;
pub(crate) use event_handler_trace::{trace_ime_allowed, trace_ime_cursor_area, trace_key_event};

use super::*;
impl<A: App> ApplicationHandler<RuntimeEvent> for AmeApplication<A> {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let render_paused = self.is_render_paused();
        let canvas_interval = if render_paused {
            None
        } else {
            self.window.as_ref().and_then(|_| {
                self.app
                    .canvas_frame_interval()
                    .map(|interval| interval.max(Duration::from_millis(8)))
            })
        };
        if canvas_interval.is_none() {
            self.canvas_redraw_due = None;
        } else if self.canvas_redraw_due.is_none() {
            self.canvas_redraw_due = canvas_interval.map(|interval| now + interval);
        }
        let caret_tick = if !render_paused && self.widgets.has_text_focus() {
            Some(
                *self
                    .caret_blink_due
                    .get_or_insert(now + Duration::from_millis(530)),
            )
        } else {
            self.caret_blink_due = None;
            None
        };
        let drag_tick = (!render_paused && self.widgets.has_drag_autoscroll_candidate())
            .then_some(now + Duration::from_millis(16));
        let tooltip_tick = if render_paused {
            None
        } else {
            self.widgets.tooltip_deadline()
        };
        let animation_tick = (!render_paused && self.widgets.has_active_animations())
            .then_some(now + Duration::from_millis(16));
        let debounce_due = self.debounce_due;
        if self.widgets.activate_hover_exits_if_due(now) {
            self.notify_hover_actions();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let deadline = [
            self.resize_redraw_due,
            drag_tick,
            caret_tick,
            self.canvas_redraw_due,
            tooltip_tick,
            animation_tick,
            self.widgets.hover_exit_deadline(),
            debounce_due,
            self.task_manager
                .as_ref()
                .and_then(|tasks| tasks.next_deadline()),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(tasks) = &self.task_manager
            && tasks.expire_due(now)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        if let Some(deadline) = deadline {
            if now >= deadline {
                if self.resize_redraw_due.is_some_and(|resize| resize <= now) {
                    self.resize_redraw_due = None;
                }
                if self.caret_blink_due.is_some_and(|caret| caret <= now) {
                    self.widgets.toggle_caret_visibility();
                    self.caret_blink_due = Some(now + Duration::from_millis(530));
                }
                if self.canvas_redraw_due.is_some_and(|canvas| canvas <= now)
                    && let Some(interval) = canvas_interval
                {
                    self.canvas_only_redraw = true;
                    self.canvas_redraw_due = Some(now + interval);
                }
                if self.debounce_due.is_some_and(|due| due <= now) {
                    self.flush_debounced_text_changes(now);
                }
                self.widgets.activate_tooltip_if_due(now);
                event_loop.set_control_flow(ControlFlow::Wait);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            } else {
                set_wait_until(event_loop, deadline);
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.initialize(event_loop) {
            eprintln!("Ame UI could not start: {error}");
            event_loop.exit();
        } else {
            if !self.app_event_sender_ready
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                self.app
                    .on_event_loop_ready(crate::app::AppEventSender::new(move |message| {
                        proxy.send_event(RuntimeEvent::AppMessage(message)).is_ok()
                    }));
                self.app_event_sender_ready = true;
            }
            #[cfg(target_os = "macos")]
            if self.stylus_monitor.is_none()
                && let (Some(window), Some(proxy)) =
                    (self.window.as_ref(), self.event_loop_proxy.clone())
            {
                match super::native_stylus::NativeStylusMonitor::install(window, proxy) {
                    Ok(monitor) => self.stylus_monitor = Some(monitor),
                    Err(error) => eprintln!("Ame UI could not enable native stylus input: {error}"),
                }
            }
            #[cfg(target_os = "macos")]
            if let Some(proxy) = self.event_loop_proxy.clone() {
                super::native_hotkey::ensure_default_monitor(&mut self.hotkey_monitor, proxy);
            }
            if self.task_manager.is_none()
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                let tasks = crate::task::TaskManager::new(move |task_id| {
                    let _ = proxy.send_event(RuntimeEvent::TaskUpdated(task_id));
                });
                self.task_manager = Some(tasks.clone());
                self.app.on_task_manager_ready(tasks);
            }
            self.app.on_event(&AmeEvent::AppResumed);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handle_focus_lost();
        self.canvas_redraw_due = None;
        self.canvas_only_redraw = false;
        self.accesskit_adapter = None;
        #[cfg(target_os = "macos")]
        {
            self.stylus_monitor = None;
            self.hotkey_monitor = None;
        }
        self.accessibility_active = false;
        self.widgets.set_accessibility_enabled(false);
        self.pointer_position = None;
        self.pointer_gestures.active_touch = None;
        #[cfg(target_os = "android")]
        if self.touch_gestures.clear() {
            for gesture in AndroidTouchGestures::phase_events(crate::event::TouchPhase::Cancelled) {
                self.app.on_event(&gesture);
            }
        }
        // Drop the surface before the window so mobile platforms can release
        // drawable resources while the app is in the background.
        self.surface = None;
        self.engine = None;
        self.window = None;
        self.app.on_event(&AmeEvent::AppSuspended);
    }

    #[cfg_attr(target_arch = "wasm32", allow(unused))]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        self.canvas_only_redraw = false;
        match event {
            RuntimeEvent::AppMessage(message) => {
                self.dispatch_app_message(&message);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            #[cfg(target_os = "macos")]
            RuntimeEvent::NativeStylusPointer {
                phase,
                pointer_id,
                x,
                y,
                button,
                pressure,
                tilt,
            } => {
                let Some(window) = self.window.as_ref() else {
                    return;
                };
                let scale = window.scale_factor();
                let height = window.inner_size().height as f64 / scale;
                self.handle_ame_event(
                    event_loop,
                    &AmeEvent::StylusPointer {
                        phase,
                        pointer_id,
                        x: x * scale,
                        y: (height - y) * scale,
                        button,
                        pressure,
                        tilt,
                        coalesced_samples: vec![crate::app::CanvasPointerSample {
                            x: x * scale,
                            y: (height - y) * scale,
                            pressure,
                            tilt,
                        }],
                    },
                );
            }
            RuntimeEvent::StateChanged => {
                self.canvas_only_redraw = false;
                let (changed_states, requires_full_rebuild) =
                    self.state_context.take_pending_changes();
                let Some(_) = self.last_view_tree.as_deref() else {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return;
                };
                let relevant = requires_full_rebuild
                    || !changed_states.is_empty()
                        && (!self.view_dependencies_complete
                            || changed_states
                                .iter()
                                .any(|state| self.tracked_view_state_ids.contains(state)));
                if !relevant {
                    return;
                }
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::AssetReady(key) => {
                self.canvas_only_redraw = false;
                self.widgets.invalidate_asset(&key);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::TaskUpdated(task_id) => {
                // Let the app read the final status/progress snapshot before
                // acknowledging the notification removes a finished task.
                self.app.on_event(&AmeEvent::TaskUpdated {
                    task_id: task_id.get(),
                });
                if let Some(tasks) = &self.task_manager {
                    tasks.acknowledge(task_id);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::Accessibility(event) => {
                if self
                    .window
                    .as_ref()
                    .is_none_or(|window| window.id() != event.window_id)
                {
                    return;
                }
                match event.window_event {
                    AccessKitWindowEvent::InitialTreeRequested => {
                        self.accessibility_active = true;
                        self.widgets.set_accessibility_enabled(true);
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    AccessKitWindowEvent::AccessibilityDeactivated => {
                        self.accessibility_active = false;
                        self.widgets.set_accessibility_enabled(false);
                    }
                    AccessKitWindowEvent::ActionRequested(request) => {
                        self.handle_accessibility_action(request);
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::NativeMenuAction(id) => {
                if let Some(id) = id.strip_prefix("__ame_tray__") {
                    self.app.on_tray_menu_action(id);
                } else {
                    self.app.on_native_menu_action(&id);
                }
                if self.app.exit_requested() {
                    event_loop.exit();
                    return;
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::TrayIconActivated => {
                if let Some(window) = &self.window {
                    window.set_visible(true);
                    window.focus_window();
                    window.request_redraw();
                }
                self.app.on_tray_icon_activated();
            }
            RuntimeEvent::GlobalHotkey { chord_id } => {
                super::native_hotkey::dispatch_global_hotkey(&mut self.app, chord_id);
                if let Some(window) = &self.window {
                    window.set_visible(true);
                    window.focus_window();
                    window.request_redraw();
                }
            }
        }
        self.sync_window_title();
    }

    ame_device_event_handler!();
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        self.event_entry_instant = Instant::now();
        if self
            .window
            .as_ref()
            .is_none_or(|window| window.id() != window_id)
        {
            return;
        }
        self.canvas_only_redraw = false;
        if let (Some(adapter), Some(window)) =
            (self.accesskit_adapter.as_mut(), self.window.as_ref())
        {
            adapter.process_event(window, &event);
        }
        if matches!(
            &event,
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
        ) && self.widgets.has_text_focus()
        {
            self.widgets.reset_caret_blink();
            self.caret_blink_due = Some(Instant::now() + Duration::from_millis(530));
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let scale_factor = self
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
            self.pointer_position = Some((position.x, position.y));
            let scale = self
                .window
                .as_ref()
                .map_or(1.0, |window| window.scale_factor())
                .max(0.001);
            let (x, y) = (position.x / scale, position.y / scale);
            let cursor = self.cursor_for_pointer(x, y);
            if let Some(window) = &self.window {
                window.set_cursor(cursor);
            }
        } else if matches!(event, WindowEvent::CursorLeft { .. }) {
            self.pointer_position = None;
            self.handle_pointer_left();
            if let Some(window) = &self.window {
                window.set_cursor(winit::window::Cursor::Icon(
                    winit::window::CursorIcon::Default,
                ));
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
                self.touch_gestures
                    .update(touch.id, touch.phase, logical_x, logical_y);
            let is_multi = self.touch_gestures.points.len() > 1
                && touch.phase == winit::event::TouchPhase::Started;
            if is_multi {
                // A second finger turns the interaction into a gesture; don't
                // leave a widget captured by the first finger.
                self.widgets.cancel_button_press();
                if let Some((id, value)) = self.widgets.end_slider_drag() {
                    self.notify_slider_release(id, value);
                }
                self.widgets.cancel_timeline_drag();
                self.widgets.end_split_pane_drag();
                self.widgets.end_table_column_drag();
                self.widgets.cancel_pointer_drag();
                self.text_selection.selecting_text = false;
                self.cancel_canvas_pointer_capture();
                self.widgets.end_touch_scroll();
                self.pointer_gestures.active_touch = None;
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
                match touch.phase {
                    winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                        self.pointer_gestures.last_touch_position = Some((logical_x, logical_y));
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        // Keep the last position: an ending touch often fires a
                        // follow-up gesture whose delivery needs a location.
                    }
                }
                let accepted = match touch.phase {
                    winit::event::TouchPhase::Started
                        if self.pointer_gestures.active_touch.is_none() && !touch_is_multi =>
                    {
                        self.pointer_gestures.active_touch = Some(ActiveTouch {
                            pointer_id: touch.id,
                            pressure: touch.force.and_then(normalize_touch_pressure),
                            start_x: logical_x,
                            start_y: logical_y,
                            last_x: logical_x,
                            last_y: logical_y,
                            move_delta_x: 0.0,
                            move_delta_y: 0.0,
                            scroll_candidate: self
                                .widgets
                                .touch_scrollable_at(logical_x, logical_y),
                            scrolling: false,
                            scroll_claimed: false,
                        });
                        true
                    }
                    winit::event::TouchPhase::Moved => {
                        if let Some(active) = self
                            .pointer_gestures.active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id)
                        {
                            active.pressure = touch.force.and_then(normalize_touch_pressure);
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
                            .pointer_gestures.active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id);
                        if let Some(active) = active {
                            active.pressure = touch.force.and_then(normalize_touch_pressure);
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
                    self.pointer_position = Some((touch.location.x, touch.location.y));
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
                        pressure: touch.force.and_then(normalize_touch_pressure),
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
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }

        match &event {
            WindowEvent::Occluded(occluded) => self.handle_window_occlusion(*occluded),
            WindowEvent::Ime(ime) => {
                if std::env::var_os("AME_DEBUG_KEYS").is_some() {
                    eprintln!("AME_IME_EVENT: {ime:?}");
                }
                event_handler_trace::trace_ime_event(ime);
                if matches!(ime, winit::event::Ime::Enabled) {
                    self.ime_enabled = true;
                } else if matches!(ime, winit::event::Ime::Disabled) {
                    self.ime_enabled = false;
                    self.widgets.cancel_preedit();
                }
                self.ime_composing = next_ime_composition_state(self.ime_composing, ime);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = KeyModifiers {
                    shift: state.shift_key(),
                    control: state.control_key(),
                    alt: state.alt_key(),
                    super_key: state.super_key(),
                };
            }
            _ => {}
        }

        if matches!(event, WindowEvent::ScaleFactorChanged { .. })
            && let Some(window) = &self.window
        {
            let size = window.inner_size();
            self.pending_surface_size =
                Some(PhysicalSize::new(size.width.max(1), size.height.max(1)));
            window.request_redraw();
        }

        if let Some(physical_event) = touch_event.or_else(|| {
            event::translate_with_modifiers(
                &event,
                self.pointer_position,
                self.ime_composing || self.app.captures_keyboard_input()
                    || (!self.widgets.focused_text_editable() && self.app.has_global_shortcuts()),
                self.modifiers,
            )
        }) {
            if let AmeEvent::Resized { width, height } = &physical_event
                && *width > 0
                && *height > 0
            {
                self.pending_surface_size = Some(PhysicalSize::new(*width, *height));
            }
            let ame_event = to_logical_event(&physical_event, &event, scale_factor);
            trace_key_event(&ame_event);
            match &ame_event {
                AmeEvent::PointerMoved { x, y } => {
                    self.maybe_confine_text_selection(*x, *y);
                    let hover_changed = self.widgets.update_hover(*x, *y);
                    self.notify_hover_actions();
                    if let Some((id, action_id, payload)) = self.widgets.update_rating_drag(*x, *y)
                    {
                        self.notify_named_action(id, action_id, payload);
                    }
                    let inspector_changed = self.app.show_layout_inspector_overlay()
                        && self.widgets.update_inspector_pointer(*x as f32, *y as f32);
                    if (hover_changed || inspector_changed)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    self.widgets.move_external_file_drag(*x, *y);
                    if let Some((id, action, payload)) = self.widgets.update_pointer_drag(*x, *y) {
                        self.widgets.cancel_button_press();
                        self.text_selection.selecting_text = false;
                        self.notify_named_action(id, action, payload);
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if self.widgets.pointer_drag_active() {
                        self.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if let Some(update) =
                        self.widgets
                            .update_timeline_drag(&mut self.view_state, *x, *y)
                    {
                        if let Some(time) = update.scrub_time {
                            self.notify_timeline_scrub(update.id, time);
                        }
                        if let Some((zoom, offset)) = update.navigation {
                            self.notify_timeline_navigation(update.id, zoom, offset);
                        }
                        if let Some((index, time)) = update.marker_move {
                            self.notify_timeline_marker_move(update.id, index, time);
                        }
                        if let Some((start, end)) = update.loop_change {
                            self.notify_timeline_loop_change(update.id, start, end);
                        }
                        if let Some((start, end)) = update.selection_change {
                            self.notify_timeline_selection_change(update.id, start, end);
                        }
                        // Optimistic drag feedback lives in the widget bounds;
                        // repaint even when the host callback keeps state put.
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if let Some((id, css)) = self.widgets.update_gradient_drag(*x) {
                        self.notify_gradient_change(id, css);
                    }
                    if let Some((id, json)) = self.widgets.update_curve_drag(*x, *y) {
                        self.notify_curve_change(id, json);
                    }
                    self.widgets.set_slider_fine_scrub(self.modifiers.shift);
                    if let Some((id, value)) = self.widgets.update_slider_drag(*x, *y) {
                        self.notify_slider_change(id, value);
                    }
                    if let Some((id, color)) = self.widgets.update_color_picker_drag(*x, *y) {
                        self.notify_color_change(id, color);
                    }
                    if let Some((id, ratio)) = self.widgets.update_split_pane_drag(*x, *y) {
                        self.notify_split_pane_change(id, ratio);
                    }
                    if let Some((id, column, width)) = self.widgets.update_table_column_drag(*x) {
                        self.notify_table_column_width_change(id, column, width);
                    }
                    if self.text_selection.selecting_text {
                        if self.text_selection.block_text_selection {
                            self.widgets.update_block_selection(*x, *y);
                        } else {
                            self.widgets.select_to_point(*x, *y);
                        }
                    }
                }
                AmeEvent::PointerLeft => {
                    self.widgets.clear_hover();
                    self.widgets.clear_hover_immediately();
                    self.notify_hover_actions();
                    let inspector_changed = self.widgets.clear_inspector_pointer();
                    self.widgets.cancel_pointer_drag();
                    if inspector_changed && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                AmeEvent::FileDragEntered { path, x, y } => {
                    let point = (*x).zip(*y).or_else(|| {
                        self.pointer_position
                            .map(|(x, y)| (x / scale_factor, y / scale_factor))
                    });
                    if let Some((x, y)) = point {
                        self.widgets.update_external_file_drag(path.clone(), x, y);
                    }
                }
                AmeEvent::FileDragExited => {
                    self.widgets.clear_external_file_drag();
                }
                AmeEvent::FileDropped { .. } => {
                    self.widgets.cancel_pointer_drag();
                }
                AmeEvent::Scroll { delta_x, delta_y } => {
                    if self.dispatch_canvas_scroll(&ame_event) {
                        // The canvas under the pointer consumed the wheel;
                        // underlying scroll containers must not also scroll.
                    } else if self.dispatch_timeline_scroll(&ame_event) {
                        // A timeline consumed the wheel (pan or modifier zoom).
                    } else if let Some((x, y)) = self.pointer_position {
                        let (x, y) = (x / scale_factor, y / scale_factor);
                        let inspector_scrolled = self.app.show_layout_inspector_overlay()
                            && self
                                .widgets
                                .scroll_inspector_at(x as f32, y as f32, *delta_y);
                        let menu_scrolled = !inspector_scrolled
                            && self.widgets.scroll_select_menu_at(x, y, *delta_y);
                        let content_scrolled = !inspector_scrolled
                            && !menu_scrolled
                            && self.widgets.scroll_at_with_axes(
                                x,
                                y,
                                if *delta_x == 0.0 && self.modifiers.shift {
                                    *delta_y
                                } else {
                                    *delta_x
                                },
                                *delta_y,
                                precise_scroll,
                            );
                        if inspector_scrolled || menu_scrolled || content_scrolled {
                            if menu_scrolled {
                                self.widgets.invalidate_paint_cache();
                            }
                            if let Some(window) = &self.window {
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
                } if !self.pointer_gestures.suppress_scroll_stop_click => {
                    let stopped = self.widgets.stop_scroll_animation_at(*x, *y);
                    if stopped {
                        self.pointer_gestures.suppress_scroll_stop_click = true;
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    stopped
                }
                AmeEvent::PointerUp {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.pointer_gestures.suppress_scroll_stop_click => {
                    self.pointer_gestures.suppress_scroll_stop_click = false;
                    true
                }
                AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.pointer_gestures.suppress_scroll_stop_click => {
                    // A release can be lost when the pointer leaves the native
                    // window. Do not let that stale suppression swallow the
                    // release of a later, unrelated click.
                    self.pointer_gestures.suppress_scroll_stop_click = false;
                    false
                }
                _ => false,
            };
            if !stop_scroll_only {
                self.app.on_event(&ame_event);
                self.handle_ame_event(event_loop, &ame_event);
                // A host with no focused widget handles keys itself; force a
                // repaint so its view change is visible immediately.
                if matches!(
                    ame_event,
                    AmeEvent::Key { .. }
                        | AmeEvent::TextInput(_)
                        | AmeEvent::ImeCommit(_)
                        | AmeEvent::ImePreedit { .. }
                ) && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
                if self.app.exit_requested() {
                    event_loop.exit();
                    return;
                }
            }
        }
        if finish_touch_after_dispatch {
            self.widgets.end_touch_scroll();
            self.pointer_gestures.active_touch = None;
            self.pointer_position = None;
        }
        self.sync_window_title();
    }
}
