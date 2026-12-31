#[path = "event_handler_dispatch.rs"]
mod event_handler_dispatch;
#[path = "event_handler_pressure.rs"]
mod event_handler_pressure;
#[path = "event_handler_scroll.rs"]
mod event_handler_scroll;
pub(crate) use event_handler_pressure::normalize_touch_pressure;

#[path = "event_handler_trace.rs"]
mod event_handler_trace;
#[cfg(test)]
#[path = "event_handler_pressure_tests.rs"]
mod pressure_tests;
pub(crate) use event_handler_trace::{trace_ime_allowed, trace_ime_cursor_area, trace_key_event};

use super::*;
impl<A: App> AmeApplication<A> {
    pub(crate) fn sync_animation_and_drag_deadlines(
        &mut self,
        now: Instant,
        render_paused: bool,
    ) -> (Option<Instant>, Option<Instant>, bool, bool) {
        let drag_active = !render_paused && self.widgets.has_drag_autoscroll_candidate();
        let drag_tick = if drag_active {
            Some(
                *self
                    .drag_autoscroll_due
                    .get_or_insert(now + Duration::from_millis(16)),
            )
        } else {
            self.drag_autoscroll_due = None;
            None
        };
        let animations_active = !render_paused && self.widgets.has_active_animations();
        let animation_tick = if animations_active {
            Some(
                *self
                    .animation_redraw_due
                    .get_or_insert(now + Duration::from_millis(16)),
            )
        } else {
            self.animation_redraw_due = None;
            None
        };
        (drag_tick, animation_tick, drag_active, animations_active)
    }
}

impl<A: App> ApplicationHandler<RuntimeEvent> for AmeApplication<A> {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.drain_outbound_pointer_capture();
        self.multi_window
            .drain_secondary_pointer_captures(&mut self.app, &mut self.view_state);
        let now = Instant::now();
        let smoke_deadline = if let Some(smoke) = self.smoke.as_mut() {
            if smoke.is_timed_out(now) {
                smoke.fail_timeout();
                event_loop.exit();
                return;
            }
            if smoke.is_finished() {
                event_loop.exit();
                return;
            }
            Some(smoke.deadline())
        } else {
            None
        };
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
        let caret_tick = if !render_paused
            && (self.widgets.has_text_focus()
                || self.widgets.palette_focused()
                || self.widgets.searchable_select_open())
        {
            Some(*self.caret_blink_due.get_or_insert(
                now + Duration::from_millis(
                    crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                ),
            ))
        } else {
            self.caret_blink_due = None;
            None
        };
        let (drag_tick, animation_tick, drag_active, animations_active) =
            self.sync_animation_and_drag_deadlines(now, render_paused);
        let tooltip_tick = if render_paused {
            None
        } else {
            self.widgets.tooltip_deadline()
        };
        let app_tick = self.next_app_tick_deadline(now, render_paused);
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
            app_tick,
            tooltip_tick,
            animation_tick,
            self.widgets.hover_exit_deadline(),
            debounce_due,
            self.task_manager
                .as_ref()
                .and_then(|tasks| tasks.next_deadline()),
            smoke_deadline,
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
                    self.caret_blink_due = Some(
                        now + Duration::from_millis(
                            crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                        ),
                    );
                }
                if self.canvas_redraw_due.is_some_and(|canvas| canvas <= now)
                    && let Some(interval) = canvas_interval
                {
                    self.canvas_only_redraw = true;
                    self.canvas_redraw_due = Some(now + interval);
                }
                if self.drag_autoscroll_due.is_some_and(|due| due <= now) {
                    self.drag_autoscroll_due =
                        drag_active.then_some(now + Duration::from_millis(16));
                }
                if self.animation_redraw_due.is_some_and(|due| due <= now) {
                    self.animation_redraw_due =
                        animations_active.then_some(now + Duration::from_millis(16));
                }
                if !render_paused && self.fire_app_tick_if_due(now) {
                    // ticked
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
            self.startup_error = Some(error.clone());
            if let Some(smoke) = self.smoke.as_mut() {
                smoke.fail(format!("window launch failed: {error}"));
            }
            event_loop.exit();
        } else {
            if self.smoke.is_some() {
                self.widgets.set_accessibility_enabled(true);
            }
            let primary_win = self.window.clone();
            if let Some(smoke) = self.smoke.as_mut() {
                smoke.note_window_created(primary_win.as_ref());
            }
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
            if self.multi_window.manager().is_none()
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                let manager = crate::app::WindowManager::new(move |command| {
                    proxy
                        .send_event(RuntimeEvent::WindowCommand(command))
                        .is_ok()
                });
                self.multi_window.set_manager(manager.clone());
                self.app.on_window_manager_ready(manager);
            }
            self.window_suspended = false;
            self.sync_system_theme(self.window.as_ref().and_then(|window| window.theme()));
            self.app.on_event(&AmeEvent::AppResumed);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handle_focus_lost();
        self.reset_native_window_generation_state();
        self.accesskit_adapter = None;
        #[cfg(target_os = "macos")]
        {
            self.stylus_monitor = None;
        }
        self.hotkey_monitor = None;
        self.accessibility_active = false;
        if self.smoke.is_none() {
            self.widgets.set_accessibility_enabled(false);
        }
        self.pointer_position = None;
        self.pointer_gestures.active_touch = None;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.touch_gestures.clear() {
            for gesture in TwoFingerTouchGestures::phase_events(crate::event::TouchPhase::Cancelled)
            {
                self.app.on_event(&gesture);
            }
        }
        // Drop the surface before the window so mobile platforms can release
        // drawable resources while the app is in the background.
        self.cancel_outbound_pointer_capture();
        self.multi_window.cross_window_dnd_mut().cancel();
        self.multi_window.clear_all();
        self.slider_undo_coalescer.cancel_all();
        self.color_undo_coalescer.cancel_all();
        self.widgets.clear_standby_resources();
        self.last_view_tree = None;
        self.surface = None;
        self.engine = None;
        self.window = None;
        self.app.on_event(&AmeEvent::AppSuspended);
    }

    #[cfg_attr(target_arch = "wasm32", allow(unused))]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        self.handle_runtime_user_event(event_loop, event);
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
            let _ = self.multi_window.handle_secondary_window_event(
                window_id,
                event,
                crate::core::window::multi_window_host::events::SecondaryWindowEventCtx {
                    context: &mut self.context,
                    engine: self.engine.as_mut(),
                    primary_window: self.window.as_ref(),
                    app: &mut self.app,
                    state_context: &self.state_context,
                    view_state: &mut self.view_state,
                },
            );
            return;
        }
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Moved(_))
            && let Some(window) = self.window.as_ref()
        {
            let window = Arc::clone(window);
            self.multi_window.refresh_cross_window_bounds(&window);
        }
        if matches!(event, WindowEvent::Focused(true) | WindowEvent::Resized(_)) {
            self.notify_window_mapped_if_needed();
        }
        if let WindowEvent::Focused(focused) = &event {
            if !*focused {
                self.last_ime_commit_at = None;
                if let Some(window) = self.window.as_ref() {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                        .on_pointer_activity();
                }
            }
            self.multi_window
                .handle_focus_changed(window_id, *focused, self.window.as_ref());
        }
        self.canvas_only_redraw = false;
        if let (Some(adapter), Some(window)) =
            (self.accesskit_adapter.as_mut(), self.window.as_ref())
        {
            adapter.process_event(window, &event);
        }
        if matches!(
            &event,
            WindowEvent::KeyboardInput {
                is_synthetic: false,
                ..
            } | WindowEvent::Ime(_)
                | WindowEvent::Focused(true)
                | WindowEvent::MouseInput {
                    state: winit::event::ElementState::Pressed,
                    ..
                }
                | WindowEvent::Touch(winit::event::Touch {
                    phase: winit::event::TouchPhase::Started,
                    ..
                })
        ) && (self.widgets.has_text_focus()
            || self.widgets.palette_focused()
            || self.widgets.searchable_select_open())
        {
            self.widgets.reset_caret_blink();
            self.caret_blink_due = Some(
                Instant::now()
                    + Duration::from_millis(
                        crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                    ),
            );
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let scale_factor = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let precise_scroll = matches!(
            &event,
            WindowEvent::MouseWheel {
                delta: winit::event::MouseScrollDelta::PixelDelta(_),
                ..
            }
        );

        if let WindowEvent::CursorMoved { position, .. } = &event {
            self.pointer_position = Some((position.x, position.y));
            let scale = scale_factor;
            let (x, y) = (position.x / scale, position.y / scale);
            let cursor = self.cursor_for_pointer(x, y);
            if let Some(window) = &self.window {
                crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                    .on_pointer_activity();
                window.set_cursor(cursor);
            }
        } else if matches!(event, WindowEvent::CursorLeft { .. }) {
            self.pointer_position = None;
            self.handle_pointer_left();
            if let Some(window) = &self.window {
                crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                    .on_pointer_activity();
                window.set_cursor(winit::window::Cursor::Icon(
                    winit::window::CursorIcon::Default,
                ));
            }
        }

        let mut finish_touch_after_dispatch = false;
        let mut cancel_touch_after_dispatch = false;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let mut mobile_gesture_events = Vec::new();
        #[cfg(any(target_os = "android", target_os = "ios"))]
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
                self.cancel_active_primary_touch();
                self.widgets.cancel_touch_scroll();
                self.emit_cancelled_primary_touch();
            }
            is_multi
        } else {
            false
        };
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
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
                        let (scroll_can_x, scroll_can_y) =
                            self.widgets.touch_scroll_axes_at(logical_x, logical_y);
                        self.pointer_gestures.active_touch = Some(ActiveTouch {
                            pointer_id: touch.id,
                            pressure: touch.force.and_then(normalize_touch_pressure),
                            start_x: logical_x,
                            start_y: logical_y,
                            last_x: logical_x,
                            last_y: logical_y,
                            move_delta_x: 0.0,
                            move_delta_y: 0.0,
                            scroll_can_x,
                            scroll_can_y,
                            scrolling: false,
                            down_dispatched: false,
                        });
                        true
                    }
                    winit::event::TouchPhase::Moved => {
                        if let Some(active) = self
                            .pointer_gestures
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id)
                        {
                            active.pressure = touch.force.and_then(normalize_touch_pressure);
                            let previous_x = active.last_x;
                            let previous_y = active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            if (active.scroll_can_x || active.scroll_can_y) && !active.scrolling {
                                let dx = logical_x - active.start_x;
                                let dy = logical_y - active.start_y;
                                if dx * dx + dy * dy >= 64.0 {
                                    let horizontal_dominant = dx.abs() > dy.abs();
                                    let matches_scroll_axis = if horizontal_dominant {
                                        active.scroll_can_x
                                    } else {
                                        active.scroll_can_y
                                    };
                                    if matches_scroll_axis {
                                        active.scrolling = true;
                                        active.move_delta_x = dx;
                                        active.move_delta_y = dy;
                                    } else {
                                        // Moved along an axis no scroll container owns (e.g. a
                                        // horizontal slider inside a vertical ScrollView); keep
                                        // ownership with the child control for this touch.
                                        active.scroll_can_x = false;
                                        active.scroll_can_y = false;
                                        active.move_delta_x = logical_x - previous_x;
                                        active.move_delta_y = logical_y - previous_y;
                                    }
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
                            .pointer_gestures
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id);
                        if let Some(active) = active {
                            active.pressure = touch.force.and_then(normalize_touch_pressure);
                            active.move_delta_x = logical_x - active.last_x;
                            active.move_delta_y = logical_y - active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            finish_touch_after_dispatch = true;
                            cancel_touch_after_dispatch =
                                matches!(touch.phase, winit::event::TouchPhase::Cancelled);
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

        #[cfg(any(target_os = "android", target_os = "ios"))]
        if !mobile_gesture_events.is_empty() {
            for gesture in &mobile_gesture_events {
                self.handle_focus_and_gesture_event(gesture);
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }

        match &event {
            WindowEvent::Occluded(occluded) => {
                self.handle_window_occlusion(*occluded);
                if !*occluded {
                    self.notify_window_mapped_if_needed();
                }
            }
            WindowEvent::Ime(ime) => {
                if std::env::var_os("AME_DEBUG_KEYS").is_some() {
                    eprintln!("AME_IME_EVENT: {ime:?}");
                }
                event_handler_trace::trace_ime_event(ime);
                match ime {
                    winit::event::Ime::Enabled => {
                        self.ime_enabled = true;
                    }
                    winit::event::Ime::Disabled => {
                        self.ime_enabled = false;
                        self.last_ime_commit_at = None;
                        let _ = self.widgets.select_search_clear_preedit();
                        let _ = self.widgets.palette_clear_preedit();
                        self.widgets.cancel_preedit();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    winit::event::Ime::Preedit(text, _) if !text.is_empty() => {
                        self.last_ime_commit_at = None;
                    }
                    winit::event::Ime::Preedit(text, _)
                        if text.is_empty() && self.ime_composing =>
                    {
                        self.last_ime_commit_at = Some(std::time::Instant::now());
                    }
                    winit::event::Ime::Commit(text) if !text.is_empty() || self.ime_composing => {
                        self.last_ime_commit_at = Some(std::time::Instant::now());
                    }
                    _ => {}
                }
                self.ime_composing = next_ime_composition_state(self.ime_composing, ime);
            }
            WindowEvent::Moved(_) => {
                // Screen-space origin changed even if window-local widget
                // coordinates did not; force IME candidate anchor re-sync.
                self.last_ime_cursor_area = None;
                if let Some(window) = self.window.clone() {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                        .sync_refresh_rate();
                    self.sync_ime_cursor_area(&window);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = KeyModifiers {
                    shift: state.shift_key(),
                    control: state.control_key(),
                    alt: state.alt_key(),
                    super_key: state.super_key(),
                };
                if self.app.on_modifiers_changed(self.modifiers)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            _ => {}
        }

        if let WindowEvent::ScaleFactorChanged {
            scale_factor: new_scale,
            ..
        } = &event
        {
            let new_scale = valid_scale_factor(*new_scale);
            if let Some(window) = self.window.clone() {
                crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                    .sync_refresh_rate();
                let size = window.inner_size();
                if size.width > 0 && size.height > 0 {
                    self.pending_surface_size = Some(size);
                }
                self.last_ime_cursor_area = None;
                self.widgets.invalidate_paint_cache();
                self.sync_ime_cursor_area(&window);
                window.request_redraw();
            }
            self.app.on_event(&AmeEvent::ScaleFactorChanged {
                window_key: None,
                scale_factor: new_scale,
            });
            if self.app.on_scale_factor_changed(None, new_scale)
                && let Some(window) = &self.window
            {
                window.request_redraw();
            }
        }

        if let Some(physical_event) = touch_event.or_else(|| {
            event::translate_with_modifiers(
                &event,
                self.pointer_position,
                crate::core::window::logical_events::text_input_is_captured(
                    self.ime_composing,
                    self.app.captures_keyboard_input(),
                    self.widgets.accepts_text_input(),
                    self.app.has_global_shortcuts(),
                ),
                self.modifiers,
            )
        }) {
            if let AmeEvent::Resized { width, height } = &physical_event
                && *width > 0
                && *height > 0
            {
                self.pending_surface_size = Some(PhysicalSize::new(*width, *height));
                // Force IME candidate anchor re-push after resize so the OS
                // repositions the popup even if window-local (x, y) is unchanged
                // or changed between the resize event and the redrawn frame.
                self.last_ime_cursor_area = None;
                if let Some(window) = self.window.clone() {
                    if let Some(ratio) = self.app.window_config().aspect_ratio {
                        let lock = crate::platform::AspectRatioLock::new(Some(ratio as f32));
                        let _ = crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                            .apply_aspect_ratio_lock(lock);
                    }
                    self.sync_ime_cursor_area(&window);
                }
            }
            let ame_event = to_logical_event(&physical_event, &event, scale_factor);
            trace_key_event(&ame_event);
            self.handle_ame_window_event(&ame_event, scale_factor, precise_scroll);
            let stop_scroll_only = self.consume_scroll_stop_event(&ame_event);
            if !stop_scroll_only {
                let app_started = Instant::now();
                if !matches!(
                    ame_event,
                    AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. }
                ) {
                    self.app.on_event(&ame_event);
                }
                let back_exit_requested = matches!(ame_event, AmeEvent::BackRequested)
                    && !self.ime_composing
                    && self.app.on_back_requested();
                if matches!(
                    ame_event,
                    AmeEvent::PointerUp {
                        button: crate::event::PointerButton::Primary,
                        ..
                    }
                ) {
                    self.pending_input_releases
                        .record_app_event(app_started.elapsed().as_secs_f64() * 1000.0);
                }
                if !self.pre_dispatch_primary_input(&ame_event) {
                    let dispatch_started = self.profile_pointer_dispatch.then(Instant::now);
                    self.dispatch_ame_event_pointer(event_loop, &ame_event);
                    if let Some(started) = dispatch_started
                        && matches!(ame_event, AmeEvent::PointerMoved { .. })
                    {
                        self.pointer_dispatch_profile
                            .record(started.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                if let AmeEvent::SystemThemeChanged { dark } = ame_event {
                    self.last_system_theme_dark = Some(dark);
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    self.multi_window.request_redraw_all();
                }
                if matches!(
                    ame_event,
                    AmeEvent::Key { .. }
                        | AmeEvent::TextInput(_)
                        | AmeEvent::ImeCommit(_)
                        | AmeEvent::ImePreedit { .. }
                ) && let Some(window) = &self.window
                {
                    if matches!(ame_event, AmeEvent::TextInput(_) | AmeEvent::ImeCommit(_)) {
                        crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                            .on_typing_activity();
                    }
                    window.request_redraw();
                }
                if back_exit_requested || self.app.exit_requested() {
                    if let Some(window) = &self.window {
                        persist_window_geometry(window, &self.app.window_config());
                    }
                    event_loop.exit();
                    return;
                }
            }
        }
        if finish_touch_after_dispatch {
            if cancel_touch_after_dispatch {
                self.widgets.cancel_touch_scroll();
            } else {
                self.widgets.end_touch_scroll();
            }
            self.pointer_gestures.active_touch = None;
            self.pointer_position = None;
        }
        self.sync_window_title();
    }
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn dispatch_smoke_ame_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        ame_event: &AmeEvent,
    ) {
        let scale_factor = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        trace_key_event(ame_event);
        self.handle_ame_window_event(ame_event, scale_factor, false);
        self.app.on_event(ame_event);
        let back_exit_requested = matches!(ame_event, AmeEvent::BackRequested)
            && !self.ime_composing
            && self.app.on_back_requested();
        if !self.pre_dispatch_primary_input(ame_event) {
            self.dispatch_ame_event_pointer(event_loop, ame_event);
        }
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
        if back_exit_requested || self.app.exit_requested() {
            if let Some(window) = &self.window {
                persist_window_geometry(window, &self.app.window_config());
            }
            event_loop.exit();
        }
        self.sync_window_title();
    }
}
