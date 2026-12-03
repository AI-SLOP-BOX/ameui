use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn canvas_bounds_or_zero(&self, canvas_id: &str) -> crate::app::CanvasBounds {
        self.widgets
            .canvas_bounds(canvas_id)
            .unwrap_or(crate::app::CanvasBounds {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
                clip_x: 0.0,
                clip_y: 0.0,
                clip_width: 0.0,
                clip_height: 0.0,
                scale_factor: 1.0,
            })
    }

    pub(crate) fn cancel_canvas_pointer_capture(&mut self) {
        let Some(capture) = self.canvas_pointer_capture.take() else {
            return;
        };
        let bounds = self.canvas_bounds_or_zero(&capture.canvas_id);
        self.app.on_canvas_pointer_event_with_bounds(
            &capture.canvas_id,
            crate::app::CanvasPointerEvent {
                phase: crate::app::CanvasPointerPhase::Cancelled,
                kind: capture.kind,
                pointer_id: capture.pointer_id,
                x: capture.last_x,
                y: capture.last_y,
                button: None,
                modifiers: self.modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: self.pointer_gestures.space_pan_active,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
            bounds,
        );
    }

    pub(crate) fn dispatch_canvas_pointer(&mut self, event: &AmeEvent) -> bool {
        let (phase, x, y, button) = match event {
            AmeEvent::PointerMoved { x, y } => {
                (crate::app::CanvasPointerPhase::Moved, *x, *y, None)
            }
            AmeEvent::PointerDown { button, x, y } => {
                (crate::app::CanvasPointerPhase::Down, *x, *y, Some(*button))
            }
            AmeEvent::PointerUp { button, x, y } => {
                (crate::app::CanvasPointerPhase::Up, *x, *y, Some(*button))
            }
            AmeEvent::StylusPointer {
                phase,
                x,
                y,
                button,
                ..
            } => (
                match phase {
                    crate::event::StylusPointerPhase::Moved => {
                        crate::app::CanvasPointerPhase::Moved
                    }
                    crate::event::StylusPointerPhase::Down => crate::app::CanvasPointerPhase::Down,
                    crate::event::StylusPointerPhase::Up => crate::app::CanvasPointerPhase::Up,
                    crate::event::StylusPointerPhase::Cancelled => {
                        crate::app::CanvasPointerPhase::Cancelled
                    }
                },
                *x,
                *y,
                *button,
            ),
            _ => return false,
        };
        let (kind, pointer_id, pressure, tilt, mut samples) = match event {
            AmeEvent::StylusPointer {
                pointer_id,
                pressure,
                tilt,
                coalesced_samples,
                ..
            } => (
                crate::app::CanvasPointerKind::Stylus,
                Some(*pointer_id),
                pressure
                    .filter(|value| value.is_finite())
                    .map(|value| value.clamp(0.0, 1.0)),
                tilt.filter(|value| value.iter().all(|axis| axis.is_finite())),
                coalesced_samples.clone(),
            ),
            _ => self.pointer_gestures.active_touch.map_or(
                (
                    crate::app::CanvasPointerKind::Mouse,
                    None,
                    None,
                    None,
                    Vec::new(),
                ),
                |touch| {
                    (
                        crate::app::CanvasPointerKind::Touch,
                        Some(touch.pointer_id),
                        touch.pressure,
                        None,
                        Vec::new(),
                    )
                },
            ),
        };
        let capture = self.canvas_pointer_capture.clone();
        if let Some(capture) = &capture
            && (capture.kind != kind || capture.pointer_id != pointer_id)
        {
            return false;
        }
        let hovered_now = if phase == crate::app::CanvasPointerPhase::Moved {
            self.widgets
                .canvas_at(x, y)
                .map(|(id, bounds)| (id.to_owned(), bounds))
        } else {
            None
        };
        if phase == crate::app::CanvasPointerPhase::Moved {
            self.update_canvas_hover(
                hovered_now
                    .as_ref()
                    .map(|(id, bounds)| (id.as_str(), *bounds, x, y, kind, pointer_id)),
            );
        }
        let target = if let Some(capture) = &capture {
            self.widgets
                .canvas_bounds(&capture.canvas_id)
                .map(|bounds| (capture.canvas_id.as_str(), bounds))
        } else {
            self.widgets.canvas_at(x, y)
        };
        let Some((canvas_id, bounds)) = target else {
            if capture.is_some() {
                self.cancel_canvas_pointer_capture();
                return true;
            }
            if phase == crate::app::CanvasPointerPhase::Down {
                // A press outside every canvas slot releases canvas keyboard
                // focus so global shortcuts and widgets work again.
                self.release_canvas_focus();
            }
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let local_x = x - f64::from(bounds.x);
        let local_y = y - f64::from(bounds.y);
        let click_count = if phase == crate::app::CanvasPointerPhase::Down {
            self.track_canvas_click(&canvas_id, local_x, local_y)
        } else {
            1
        };
        // REQ-550: high-frequency mouse motion inside one frame window is
        // merged into a single delivery. Earlier points travel in
        // `coalesced_samples`; the latest coordinates are delivered now.
        let coalescing = self.app.canvas_move_coalescing_ms();
        if phase == crate::app::CanvasPointerPhase::Moved
            && capture.is_some()
            && let Some(budget) = coalescing
        {
            let now = Instant::now();
            let elapsed = self
                .canvas_move_window_start
                .map_or(0.0, |started| now.saturating_duration_since(started).as_secs_f64() * 1000.0);
            if self.canvas_move_window_start.is_none() {
                self.canvas_move_window_start = Some(now);
            }
            let earlier = self.canvas_move_coalescer.push(
                crate::app::CanvasPointerSample {
                    x: local_x,
                    y: local_y,
                    pressure,
                    tilt,
                },
                elapsed,
                budget,
            );
            match earlier {
                Some(earlier) => {
                    samples.extend(earlier);
                    self.canvas_move_window_start = Some(now);
                }
                None => return true,
            }
        } else {
            self.canvas_move_coalescer.clear();
            self.canvas_move_window_start = None;
        }
        let bounds = self.canvas_bounds_or_zero(&canvas_id);
        let consumed = self.app.on_canvas_pointer_event_with_bounds(
            &canvas_id,
            crate::app::CanvasPointerEvent {
                phase,
                kind,
                pointer_id,
                x: local_x,
                y: local_y,
                button,
                modifiers: self.modifiers,
                pressure,
                tilt,
                coalesced_samples: samples
                    .into_iter()
                    .map(|mut sample| {
                        sample.x -= f64::from(bounds.x);
                        sample.y -= f64::from(bounds.y);
                        sample.pressure = sample
                            .pressure
                            .filter(|value| value.is_finite())
                            .map(|value| value.clamp(0.0, 1.0));
                        sample.tilt = sample
                            .tilt
                            .filter(|value| value.iter().all(|axis| axis.is_finite()));
                        sample
                    })
                    .collect(),
                click_count,
                space_pressed: self.pointer_gestures.space_pan_active,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
            bounds,
        );
        if !consumed && phase == crate::app::CanvasPointerPhase::Up && button == Some(crate::event::PointerButton::Primary) && let Some(action_id) = crate::app::canvas_button_action_at(&self.app.canvas_accessibility_items(&canvas_id), local_x, local_y) {
            self.app.on_event(&AmeEvent::ActionInvoked { target: crate::view::ViewId(0), action_id, value: None }); }
        if phase == crate::app::CanvasPointerPhase::Down {
            if consumed {
                if self.canvas_pointer_focus.as_deref() != Some(canvas_id.as_str()) {
                    if let Some(previous) = self.canvas_pointer_focus.take() {
                        self.app.on_canvas_focus_changed(&previous, false);
                    }
                    self.canvas_pointer_focus = Some(canvas_id.clone());
                    self.app.on_canvas_focus_changed(&canvas_id, true);
                }
            } else {
                // A press that no canvas consumes releases canvas keyboard
                // focus so global shortcuts and widgets work again.
                self.release_canvas_focus();
            }
        }
        if phase == crate::app::CanvasPointerPhase::Down && consumed {
            let declared_lock = self.widgets.pointer_lock_marker_at(x, y);
            if crate::app::should_lock(
                declared_lock || self.app.canvas_pointer_lock_requested(&canvas_id),
                true,
            ) {
                self.lock_pointer_for_drag(&canvas_id, true);
            }
            self.canvas_pointer_capture = Some(CanvasPointerCapture {
                canvas_id: canvas_id.to_owned(),
                pointer_id,
                kind,
                last_x: local_x,
                last_y: local_y,
                raw_delta_x: 0.0,
                raw_delta_y: 0.0,
            });
        } else if capture.is_some() {
            if let Some(active) = self.canvas_pointer_capture.as_mut() {
                active.last_x = local_x;
                active.last_y = local_y;
            }
            if matches!(
                phase,
                crate::app::CanvasPointerPhase::Up | crate::app::CanvasPointerPhase::Cancelled
            ) {
                self.canvas_pointer_capture = None;
            }
        }
        let captured =
            capture.is_some() || (phase == crate::app::CanvasPointerPhase::Down && consumed);
        if (consumed || captured)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        consumed || captured
    }

    /// Picks the cursor for a logical pointer position: a host-declared
    /// canvas cursor wins inside a canvas slot, otherwise a named custom
    /// cursor under the pointer, otherwise widget icons and the default apply.
    pub(crate) fn cursor_for_pointer(&mut self, x: f64, y: f64) -> winit::window::Cursor {
        let canvas = self.widgets.canvas_at(x, y).and_then(|(canvas_id, bounds)| {
            self.app.canvas_cursor_spec(
                canvas_id,
                x - f64::from(bounds.x),
                y - f64::from(bounds.y),
            )
        });
        let widget_named =
            crate::widgets::named_cursor_at(&self.widgets.cursor_bounds, x as f32, y as f32);
        let widget_icon = self.widgets.cursor_icon_at(x, y);
        let choice = crate::app::choose_cursor(
            canvas,
            widget_named.as_deref(),
            widget_icon,
            |name| self.custom_cursors.contains_key(name),
        );
        match choice {
            crate::app::CursorChoice::Icon(icon) => winit::window::Cursor::Icon(icon),
            crate::app::CursorChoice::Named(name) => self
                .custom_cursors
                .get(&name)
                .cloned()
                .map(winit::window::Cursor::Custom)
                .unwrap_or(winit::window::Cursor::Icon(widget_icon)),
        }
    }

    /// Delivers wheel input to a timeline under the pointer before scroll
    /// containers scroll: plain wheel pans, Ctrl/⌘+wheel zooms in place.
    pub(crate) fn dispatch_timeline_scroll(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Scroll { delta_x, delta_y } = event else {
            return false;
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.pointer_gestures.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let zoom_modifier =
            self.modifiers.control || self.modifiers.super_key || self.modifiers.alt;
        let (consumed, nav) = self.widgets.scroll_timeline_at(
            &mut self.view_state,
            x,
            y,
            *delta_x,
            *delta_y,
            zoom_modifier,
        );
        if consumed {
            if let Some((id, zoom, offset)) = nav {
                self.notify_timeline_navigation(id, zoom, offset);
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            true
        } else {
            false
        }
    }

    /// Delivers scroll-wheel input to a canvas under the pointer before any
    /// scroll container scrolls. Coordinates are slot-local logical pixels.
    pub(crate) fn dispatch_canvas_scroll(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Scroll { delta_x, delta_y } = event else {
            return false;
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.pointer_gestures.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let scroll = crate::app::CanvasScrollEvent {
            x: x - f64::from(bounds.x),
            y: y - f64::from(bounds.y),
            delta_x: *delta_x,
            delta_y: *delta_y,
            modifiers: self.modifiers,
        };
        let consumed = self
            .app
            .on_canvas_scroll_with_bounds(canvas_id, scroll, bounds);
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
        consumed
    }

    /// Delivers native multi-touch gestures (pinch/pan/rotate) to a canvas at
    /// the last known pointer position.
    pub(crate) fn dispatch_canvas_gesture(&mut self, event: &AmeEvent) -> bool {
        let gesture = match event {
            AmeEvent::Pinch { delta, phase } => crate::app::CanvasGestureKind::Pinch {
                delta: *delta,
                phase: *phase,
            },
            AmeEvent::Pan {
                delta_x,
                delta_y,
                phase,
            } => crate::app::CanvasGestureKind::Pan {
                delta_x: *delta_x,
                delta_y: *delta_y,
                phase: *phase,
            },
            AmeEvent::Rotate {
                delta_degrees,
                phase,
            } => crate::app::CanvasGestureKind::Rotate {
                delta_degrees: *delta_degrees,
                phase: *phase,
            },
            _ => return false,
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.pointer_gestures.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let gesture_event = crate::app::CanvasGestureEvent {
            x: x - f64::from(bounds.x),
            y: y - f64::from(bounds.y),
            gesture,
            modifiers: self.modifiers,
        };
        let consumed = self.app.on_canvas_gesture(canvas_id, gesture_event);
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
        consumed
    }

    /// Delivers keyboard input to the canvas holding pointer focus, before
    /// text editing and other widget key handling consume the key.
    pub(crate) fn dispatch_canvas_key(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Key {
            key,
            pressed,
            repeat,
            modifiers,
        } = event
        else {
            return false;
        };
        let Some(canvas_id) = self.canvas_pointer_focus.clone() else {
            return false;
        };
        if self.widgets.canvas_bounds(&canvas_id).is_none() {
            // The focused canvas left the tree; drop the stale focus silently.
            self.release_canvas_focus();
            return false;
        }
        if self.widgets.focused_text_editable() {
            return false;
        }
        let key_event = crate::app::CanvasKeyEvent {
            key: key.clone(),
            pressed: *pressed,
            repeat: *repeat,
            modifiers: *modifiers,
        };
        let consumed = self.app.on_canvas_key_event(&canvas_id, key_event);
        if consumed {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return true;
        }
        self.handle_focused_canvas_item_key(key, *pressed, modifiers.shift)
    }

    /// Delivers IME composition or committed text to a canvas slot that holds
    /// pointer focus. Returning `true` consumes the event.
    pub(crate) fn dispatch_canvas_ime(&mut self, event: &AmeEvent) -> bool {
        let (ime_event, cancel_preedit) = match event {
            AmeEvent::ImePreedit { text, cursor_range } => (
                crate::app::CanvasImeEvent::Preedit {
                    text: text.clone(),
                    cursor_range: *cursor_range,
                },
                false,
            ),
            AmeEvent::ImeCommit(text) => (
                crate::app::CanvasImeEvent::Commit(text.clone()),
                text.is_empty(),
            ),
            _ => return false,
        };
        let Some(canvas_id) = self.canvas_pointer_focus.clone() else {
            return false;
        };
        if self.widgets.canvas_bounds(&canvas_id).is_none() {
            self.release_canvas_focus();
            return false;
        }
        if self.widgets.focused_text_editable() {
            return false;
        }
        let consumed = self.app.on_canvas_ime_event(&canvas_id, ime_event);
        if consumed {
            if cancel_preedit {
                self.ime_composing = false;
            }
            if let Some(window) = self.window.clone() {
                self.sync_ime_cursor_area(&window);
                window.request_redraw();
            }
        }
        consumed
    }

    pub(crate) fn track_text_click(&mut self, x: f64, y: f64) -> u8 {
        let Some(field_id) = self.widgets.focused_text_field_id() else {
            self.text_selection.last_text_click = None;
            return 1;
        };
        let now = Instant::now();
        let count = self.text_selection.last_text_click.map_or(1, |previous| {
            let within_time =
                now.saturating_duration_since(previous.at) <= Duration::from_millis(500);
            let dx = x - previous.x;
            let dy = y - previous.y;
            let within_distance = dx * dx + dy * dy <= 16.0;
            if previous.field_id == field_id && within_time && within_distance {
                if previous.count >= 3 {
                    1
                } else {
                    previous.count + 1
                }
            } else {
                1
            }
        });
        self.text_selection.last_text_click = Some(TextClickState {
            at: now,
            x,
            y,
            field_id,
            count,
        });
        count
    }

    /// Counts consecutive pointer presses on one slider (REQ-400).
    pub(crate) fn track_slider_click(
        &mut self,
        slider_id: crate::view::ViewId,
        x: f64,
        y: f64,
    ) -> u8 {
        let now = crate::wasm_time::Instant::now();
        let count = self.text_selection.last_slider_click.map_or(1, |previous| {
            let (id, at, px, py, count) = previous;
            let within_time =
                now.saturating_duration_since(at) <= std::time::Duration::from_millis(500);
            let dx = x - px;
            let dy = y - py;
            if id == slider_id && within_time && dx * dx + dy * dy <= 16.0 && count < 3 {
                count + 1
            } else {
                1
            }
        });
        self.text_selection.last_slider_click = Some((slider_id, now, x, y, count));
        count
    }

    /// Counts consecutive pointer presses on one canvas for double/triple
    /// click delivery, mirroring the text-field click cadence (500ms and
    /// 2 logical px between presses).
    pub(crate) fn track_canvas_click(&mut self, canvas_id: &str, x: f64, y: f64) -> u32 {
        let now = Instant::now();
        let count = self.last_canvas_click.as_ref().map_or(1, |previous| {
            let within_time =
                now.saturating_duration_since(previous.at) <= Duration::from_millis(500);
            let dx = x - previous.x;
            let dy = y - previous.y;
            let within_distance = dx * dx + dy * dy <= 4.0;
            if previous.canvas_id == canvas_id && within_time && within_distance {
                if previous.count >= 3 {
                    1
                } else {
                    previous.count + 1
                }
            } else {
                1
            }
        });
        self.last_canvas_click = Some(CanvasClickState {
            canvas_id: canvas_id.to_owned(),
            at: now,
            x,
            y,
            count,
        });
        count
    }

    /// Releases canvas keyboard focus, notifying the host only on a change.
    pub(crate) fn release_canvas_focus(&mut self) {
        self.widgets.focused_canvas_item = None;
        if let Some(previous) = self.canvas_pointer_focus.take() {
            self.app.on_canvas_focus_changed(&previous, false);
            if let Some(window) = &self.window {
                self.sync_ime_cursor_area(&window.clone());
            }
        }
    }

    pub(crate) fn confine_pointer_for_drag(&mut self) {
        if self.pointer_gestures.native_pointer_confined {
            return;
        }
        if let Some(window) = &self.window
            && window
                .set_cursor_grab(winit::window::CursorGrabMode::Confined)
                .is_ok()
        {
            self.pointer_gestures.native_pointer_confined = true;
        }
    }

    /// Engage a locked pointer grab for an opted-in canvas drag (REQ-543).
    ///
    /// `Locked` hides the cursor and keeps reporting relative motion past the
    /// screen edge. Platforms that reject it (or require a focused window)
    /// fall back to the pre-existing `Confined` grab so the drag still works,
    /// just without guaranteed raw deltas.
    pub(crate) fn lock_pointer_for_drag(&mut self, canvas_id: &str, button_held: bool) {
        if self.pointer_gestures.native_pointer_confined
            || !crate::app::should_lock(
                self.app.canvas_pointer_lock_requested(canvas_id),
                button_held,
            )
        {
            return;
        }
        let Some(window) = &self.window else {
            return;
        };
        if window
            .set_cursor_grab(winit::window::CursorGrabMode::Locked)
            .is_ok()
            || window
                .set_cursor_grab(winit::window::CursorGrabMode::Confined)
                .is_ok()
        {
            self.pointer_gestures.native_pointer_confined = true;
        }
    }

    /// Routes a native relative mouse delta to the app while a canvas owns a
    /// locked grab. Without opt-in this is a no-op, so normal pointer motion
    /// never produces extra events.
    pub(crate) fn handle_device_mouse_motion(&mut self, delta: (f64, f64)) {
        if !self.pointer_gestures.native_pointer_confined || !crate::app::is_finite_delta(delta) {
            return;
        }
        let Some(capture) = self.canvas_pointer_capture.clone() else {
            return;
        };
        let declared_lock = self.widgets.pointer_lock_marker_at(capture.last_x, capture.last_y);
        if !declared_lock && !self.app.canvas_pointer_lock_requested(&capture.canvas_id) {
            return;
        }
        // One host-level event per native sample: raw, never clamped and never
        // divided by the window's scale factor.
        if let Some(event) = crate::app::translate_device_mouse_motion(delta) {
            self.app.on_event(&event);
        }
        let (delta_x, delta_y) = crate::app::accumulate_delta(
            (capture.raw_delta_x, capture.raw_delta_y),
            delta,
        );
        if let Some(active) = self.canvas_pointer_capture.as_mut() {
            active.raw_delta_x = delta_x;
            active.raw_delta_y = delta_y;
        }
        let bounds = self.canvas_bounds_or_zero(&capture.canvas_id);
        let consumed = self.app.on_canvas_pointer_event_with_bounds(
            &capture.canvas_id,
            crate::app::CanvasPointerEvent {
                phase: crate::app::CanvasPointerPhase::Moved,
                kind: capture.kind,
                pointer_id: capture.pointer_id,
                x: capture.last_x,
                y: capture.last_y,
                button: None,
                modifiers: self.modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: self.pointer_gestures.space_pan_active,
                delta_x,
                delta_y,
                locked: true,
            },
            bounds,
        );
        if let Some(active) = self.canvas_pointer_capture.as_mut() {
            active.raw_delta_x = 0.0;
            active.raw_delta_y = 0.0;
        }
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn maybe_confine_text_selection(&mut self, x: f64, y: f64) {
        let Some((start_x, start_y)) = self.text_selection.text_drag_origin else {
            return;
        };
        if !self.text_selection.selecting_text || !self.widgets.focused_text_editable() {
            self.text_selection.text_drag_origin = None;
            return;
        }
        let dx = x - start_x;
        let dy = y - start_y;
        if dx * dx + dy * dy >= 9.0 {
            self.text_selection.text_drag_origin = None;
            self.confine_pointer_for_drag();
        }
    }

    pub(crate) fn release_pointer_after_drag(&mut self) {
        if !self.pointer_gestures.native_pointer_confined {
            return;
        }
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
        }
        self.pointer_gestures.native_pointer_confined = false;
    }

    pub(crate) fn handle_focus_lost(&mut self) {
        self.modifiers = crate::event::KeyModifiers::default();
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        // One call cancels the whole gesture: no stale drag origin, slider
        // click suppression or touch state survives into the next focus.
        self.text_selection.cancel();
        self.pointer_gestures.cancel();
        self.ime_enabled = false;
        self.ime_composing = false;
        self.last_ime_allowed = Some(false);
        self.last_ime_cursor_area = None;
        self.widgets.cancel_preedit();
        self.widgets.clear_hover();
        self.widgets.release_focused_button();
        if let Some((id, value)) = self.widgets.end_slider_drag() {
            self.notify_slider_release(id, value);
        }
        self.widgets.cancel_timeline_drag();
        self.widgets.end_split_pane_drag();
        self.widgets.end_table_column_drag();
        self.widgets.cancel_pointer_drag();
        if let Some(window) = &self.window {
            window.set_ime_allowed(false);
            window.request_redraw();
        }
    }

    /// Ends pointer-owned interactions if the platform does not deliver a
    /// release event before the cursor leaves the window. Pointer confinement
    /// is best-effort on some window systems, so CursorLeft is a final guard.
    pub(crate) fn handle_pointer_left(&mut self) {
        self.update_canvas_hover(None);
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        self.text_selection.selecting_text = false;
        self.text_selection.text_drag_origin = None;
        self.pointer_gestures.suppress_scroll_stop_click = false;
        if let Some((id, value)) = self.widgets.end_slider_drag() {
            self.notify_slider_release(id, value);
        }
        self.widgets.cancel_timeline_drag();
        self.widgets.end_split_pane_drag();
        self.widgets.end_table_column_drag();
        self.widgets.cancel_pointer_drag();
        self.widgets.cancel_button_press();
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
