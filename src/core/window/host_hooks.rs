//! Host lifecycle hooks for periodic ticks (#104), window map/surface stall
//! notifications (#106), and canvas invalidation (#111).

use super::*;
use winit::event_loop::ActiveEventLoop;

impl<A: App> AmeApplication<A> {
    /// Computes the next periodic `App::tick_interval()` deadline, suppressing
    /// ticks while the window is occluded or suspended (#104).
    pub(crate) fn next_app_tick_deadline(
        &mut self,
        now: Instant,
        render_paused: bool,
    ) -> Option<Instant> {
        if render_paused {
            self.app_tick_due = None;
            return None;
        }
        let Some(interval) = self
            .app
            .tick_interval()
            .map(|d| d.max(Duration::from_millis(4)))
        else {
            self.app_tick_due = None;
            return None;
        };
        if self.app_tick_due.is_none() {
            self.app_tick_due = Some(now + interval);
        }
        self.app_tick_due
    }

    /// Fires `AmeEvent::Tick` and `App::on_tick()` if the tick deadline has
    /// elapsed, coalescing missed intervals to `now + interval` (#104).
    pub(crate) fn fire_app_tick_if_due(&mut self, now: Instant) -> bool {
        let Some(due) = self.app_tick_due else {
            return false;
        };
        if now < due {
            return false;
        }
        if let Some(interval) = self
            .app
            .tick_interval()
            .map(|d| d.max(Duration::from_millis(4)))
        {
            self.app_tick_due = Some(now + interval);
        } else {
            self.app_tick_due = None;
        }
        self.app.on_event(&AmeEvent::Tick);
        self.app.on_tick();
        true
    }

    /// Emits `AmeEvent::WindowMapped` and `App::on_window_mapped()` once the
    /// native window becomes viewable, forcing a redraw so pre-map frames are
    /// never left black (#106).
    pub(crate) fn notify_window_mapped_if_needed(&mut self) {
        if self.window_mapped {
            return;
        }
        self.window_mapped = true;
        self.app.on_event(&AmeEvent::WindowMapped);
        self.app.on_window_mapped();
        if let Some(window) = &self.window {
            crate::platform::winit_adapter::WinitWindowAdapter::new(window).sync_refresh_rate();
            window.request_redraw();
        }
    }

    /// Surfaces repeated `Occluded`/`Timeout` surface acquire outcomes (#106).
    pub(crate) fn check_surface_stalled(&mut self) {
        let Some(engine) = &self.engine else {
            return;
        };
        let retries = engine.surface_retry_count();
        if retries > self.surface_stall_count {
            self.surface_stall_count = retries;
            self.app.on_event(&AmeEvent::SurfaceStalled {
                reason: "surface_occluded_or_timeout".to_owned(),
                count: retries,
            });
        }
    }
}

impl<A: App> AmeApplication<A> {
    pub(super) fn handle_runtime_user_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: RuntimeEvent,
    ) {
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
                if self.window.is_none() {
                    return;
                }
                let event = AmeEvent::StylusPointer {
                    phase,
                    pointer_id,
                    x,
                    y,
                    button,
                    pressure,
                    tilt,
                    coalesced_samples: vec![crate::app::CanvasPointerSample {
                        x,
                        y,
                        pressure,
                        tilt,
                    }],
                };
                if !self.pre_dispatch_primary_input(&event) {
                    self.dispatch_ame_event_pointer(event_loop, &event);
                }
            }
            RuntimeEvent::ViewportInsetsChanged => {
                self.canvas_only_redraw = false;
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                self.multi_window.request_redraw_all();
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
                self.multi_window.request_redraw_all();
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
                    .is_some_and(|w| w.id() == event.window_id)
                {
                    self.handle_accessibility_runtime_event(event);
                } else {
                    let _ = self
                        .multi_window
                        .handle_accessibility_event(event, &mut self.app);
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
                    if let Some(window) = &self.window {
                        persist_window_geometry(window, &self.app.window_config());
                    }
                    event_loop.exit();
                    return;
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::TrayIconActivated => {
                self.wake_from_tray_standby();
                self.app.on_tray_icon_activated();
            }
            RuntimeEvent::GlobalHotkey { chord_id } => {
                let focused = self
                    .window
                    .as_ref()
                    .is_some_and(|window| window.has_focus());
                super::native_hotkey::dispatch_global_hotkey(&mut self.app, chord_id);
                if !focused {
                    self.wake_from_tray_standby();
                }
            }
            RuntimeEvent::WindowCommand(crate::app::WindowCommand::RefreshNativeMenus) => {
                self.refresh_native_menus();
            }
            RuntimeEvent::WindowCommand(crate::app::WindowCommand::ShowPrimary) => {
                self.wake_from_tray_standby();
            }
            RuntimeEvent::WindowCommand(crate::app::WindowCommand::HideToTray) => {
                self.enter_tray_standby();
            }
            RuntimeEvent::WindowCommand(crate::app::WindowCommand::InvalidateCanvas(canvas_id)) => {
                self.widgets.invalidate_canvas(&canvas_id);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::WindowCommand(command) => {
                if self.multi_window.handle_command(
                    command,
                    event_loop,
                    &mut self.context,
                    self.window.as_ref(),
                    &mut self.app,
                ) {
                    self.handle_primary_close_requested(Some(event_loop));
                }
            }
            RuntimeEvent::SmokeStep => {
                self.advance_smoke_step(event_loop);
            }
            RuntimeEvent::ImeInput(event) => {
                if let Some(ime) = event.to_winit() {
                    if let Some(window) = self.window.as_ref() {
                        let window_id = window.id();
                        ApplicationHandler::window_event(
                            self,
                            event_loop,
                            window_id,
                            WindowEvent::Ime(ime),
                        );
                    }
                } else if let crate::platform::AndroidImeEvent::Backspace(count) = event {
                    for _ in 0..count {
                        self.dispatch_platform_backspace(Some(event_loop));
                    }
                }
            }
        }
        self.sync_window_title();
    }
}
