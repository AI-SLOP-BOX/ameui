use super::application::csd_native;
use super::*;

#[path = "outbound_pointer_capture.rs"]
mod outbound_pointer_capture;
#[path = "pointer_grab.rs"]
mod pointer_grab;

pub(crate) fn next_canvas_click_count(
    previous: Option<&CanvasClickState>,
    canvas_id: &str,
    x: f64,
    y: f64,
    now: Instant,
) -> u32 {
    previous.map_or(1, |previous| {
        let within_time = now.saturating_duration_since(previous.at) <= Duration::from_millis(500);
        let dx = x - previous.x;
        let dy = y - previous.y;
        if previous.canvas_id == canvas_id && within_time && dx * dx + dy * dy <= 4.0 {
            if previous.count >= 3 {
                1
            } else {
                previous.count + 1
            }
        } else {
            1
        }
    })
}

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
        self.release_pointer_after_drag();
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
        let (local_x, local_y) = self.widgets.canvas_local_point(&canvas_id, x, y);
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
            let elapsed = self.canvas_move_window_start.map_or(0.0, |started| {
                now.saturating_duration_since(started).as_secs_f64() * 1000.0
            });
            if self.canvas_move_window_start.is_none() {
                self.canvas_move_window_start = Some(now);
            }
            let earlier = self.canvas_move_coalescer.push(
                crate::app::CanvasPointerSample {
                    x,
                    y,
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
                        let (local_x, local_y) = self
                            .widgets
                            .canvas_local_point(&canvas_id, sample.x, sample.y);
                        sample.x = local_x;
                        sample.y = local_y;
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
        if matches!(
            phase,
            crate::app::CanvasPointerPhase::Up | crate::app::CanvasPointerPhase::Cancelled
        ) {
            self.release_pointer_after_drag();
        }
        if !consumed
            && phase == crate::app::CanvasPointerPhase::Up
            && button == Some(crate::event::PointerButton::Primary)
            && let Some(action_id) = crate::app::canvas_button_action_at(
                &self.app.canvas_accessibility_items(&canvas_id),
                local_x,
                local_y,
            )
        {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target: crate::view::ViewId(0),
                action_id,
                value: None,
            });
        }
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
                self.lock_pointer_for_drag(&canvas_id, true, declared_lock);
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
        let csd_active = self
            .window_config
            .as_ref()
            .is_some_and(|config| config.csd && config.titlebar_hidden);
        if csd_active {
            let (win_w, win_h) = self.current_logical_window_size();
            if let Some(direction) = csd_native::resize_direction_at(true, win_w, win_h, x, y) {
                return winit::window::Cursor::Icon(csd_native::resize_cursor_icon(direction));
            }
        }
        let canvas = if let Some((canvas_id, _bounds)) = self
            .widgets
            .canvas_at(x, y)
            .map(|(id, b)| (id.to_owned(), b))
        {
            let (local_x, local_y) = self.widgets.canvas_local_point(&canvas_id, x, y);
            self.app.canvas_cursor_spec(&canvas_id, local_x, local_y)
        } else {
            None
        };
        let widget_named =
            crate::widgets::named_cursor_at(&self.widgets.cursor_bounds, x as f32, y as f32);
        let widget_icon = self.widgets.cursor_icon_at(x, y);
        let choice =
            crate::app::choose_cursor(canvas, widget_named.as_deref(), widget_icon, |name| {
                self.custom_cursors.contains_key(name)
            });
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
        let Some((x, y)) = self.logical_pointer_position() else {
            return false;
        };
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
        let Some((x, y)) = self.logical_pointer_position() else {
            return false;
        };
        let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let (local_x, local_y) = self.widgets.canvas_local_point(&canvas_id, x, y);
        let scroll = crate::app::CanvasScrollEvent {
            x: local_x,
            y: local_y,
            delta_x: *delta_x,
            delta_y: *delta_y,
            modifiers: self.modifiers,
        };
        let consumed = self
            .app
            .on_canvas_scroll_with_bounds(&canvas_id, scroll, bounds);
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
        let Some((x, y)) = self.logical_pointer_position() else {
            return false;
        };
        let Some((canvas_id, _bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let (local_x, local_y) = self.widgets.canvas_local_point(&canvas_id, x, y);
        let gesture_event = crate::app::CanvasGestureEvent {
            x: local_x,
            y: local_y,
            gesture,
            modifiers: self.modifiers,
        };
        let consumed = self.app.on_canvas_gesture(&canvas_id, gesture_event);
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
                if *pressed {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                        .on_typing_activity();
                }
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
                if matches!(event, AmeEvent::ImeCommit(text) if !text.is_empty()) {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                        .on_typing_activity();
                }
                self.sync_ime_cursor_area(&window);
                window.request_redraw();
            }
        }
        consumed
    }
}

#[cfg(test)]
mod click_count_tests {
    use super::*;

    fn state(canvas: &str, x: f64, y: f64, at: Instant, count: u32) -> CanvasClickState {
        CanvasClickState {
            canvas_id: canvas.to_owned(),
            at,
            x,
            y,
            count,
        }
    }

    #[test]
    fn canvas_click_count_wraps_after_triple_click_and_uses_two_pixel_slop() {
        let now = Instant::now();
        let first = state("scene", 10.0, 10.0, now, 1);
        assert_eq!(
            next_canvas_click_count(Some(&first), "scene", 12.0, 10.0, now),
            2
        );
        assert_eq!(
            next_canvas_click_count(Some(&first), "scene", 12.01, 10.0, now),
            1
        );
        assert_eq!(
            next_canvas_click_count(Some(&first), "other", 10.0, 10.0, now),
            1
        );

        let triple = state("scene", 10.0, 10.0, now, 3);
        assert_eq!(
            next_canvas_click_count(Some(&triple), "scene", 10.0, 10.0, now),
            1
        );
        assert_eq!(next_canvas_click_count(None, "scene", 10.0, 10.0, now), 1);
    }
}
