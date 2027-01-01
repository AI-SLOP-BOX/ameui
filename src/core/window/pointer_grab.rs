use super::*;

impl<A: App> AmeApplication<A> {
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
    pub(crate) fn lock_pointer_for_drag(
        &mut self,
        canvas_id: &str,
        button_held: bool,
        declared_lock: bool,
    ) {
        if self.pointer_gestures.native_pointer_confined
            || !crate::app::should_lock(
                declared_lock || self.app.canvas_pointer_lock_requested(canvas_id),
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
        let bounds = self.canvas_bounds_or_zero(&capture.canvas_id);
        let declared_lock = self.widgets.pointer_lock_marker_at(
            f64::from(bounds.x) + capture.last_x,
            f64::from(bounds.y) + capture.last_y,
        );
        if !declared_lock && !self.app.canvas_pointer_lock_requested(&capture.canvas_id) {
            return;
        }
        // One host-level event per native sample: raw, never clamped and never
        // divided by the window's scale factor.
        if let Some(event) = crate::app::translate_device_mouse_motion(delta) {
            self.app.on_event(&event);
        }
        let (delta_x, delta_y) =
            crate::app::accumulate_delta((capture.raw_delta_x, capture.raw_delta_y), delta);
        if let Some(active) = self.canvas_pointer_capture.as_mut() {
            active.raw_delta_x = delta_x;
            active.raw_delta_y = delta_y;
        }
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
            match window.set_cursor_grab(winit::window::CursorGrabMode::None) {
                Ok(()) => self.pointer_gestures.native_pointer_confined = false,
                Err(error) => eprintln!("Ame UI failed to release pointer grab: {error}"),
            }
        } else {
            self.pointer_gestures.native_pointer_confined = false;
        }
    }

    /// Shared teardown path clearing all active widget drag captures (#1304).
    ///
    /// Pass `emit_slider_release = true` for focus-loss/cursor-left exits that
    /// historically committed slider release, and `false` for hard touch
    /// cancellations / gesture takeovers that must not emit a release callback.
    pub(crate) fn cancel_all_widget_drags(&mut self, emit_slider_release: bool) {
        self.widgets.cancel_keyboard_drag();
        self.widgets.cancel_button_press();
        if let Some((id, value)) = self.widgets.end_slider_drag()
            && emit_slider_release
        {
            self.notify_slider_release(id, value);
        }
        self.widgets.cancel_timeline_drag();
        self.widgets.end_split_pane_drag();
        self.widgets.end_table_column_drag();
        self.widgets.end_scrollbar_drag();
        let active_color = self.widgets.active_color_picker();
        self.widgets.cancel_color_picker_drag();
        if let Some((id, color)) = active_color {
            if emit_slider_release {
                self.notify_color_release(id, color);
            } else {
                let key = format!("color:{}", id.0);
                self.color_undo_coalescer.cancel_drag(&key);
                let _ = self.color_undo_coalescer.take_entries();
            }
        }
        self.widgets.end_curve_drag();
        self.widgets.end_gradient_drag();
        self.widgets.end_rating_drag();
        self.widgets.cancel_bottom_sheet_drag();
        self.widgets.cancel_deck_switcher_drag();
        self.widgets.cancel_pointer_drag();
    }

    pub(crate) fn handle_focus_lost(&mut self) {
        let had_modifiers = self.modifiers != crate::event::KeyModifiers::default();
        self.modifiers = crate::event::KeyModifiers::default();
        if had_modifiers {
            self.app.on_modifiers_changed(self.modifiers);
        }
        self.release_pointer_after_drag();
        self.cancel_outbound_capture_on_focus_loss();
        self.cancel_canvas_pointer_capture();
        // One call cancels the whole gesture: no stale drag origin, slider
        // click suppression or touch state survives into the next focus.
        self.text_selection.cancel();
        self.emit_cancelled_primary_touch();
        self.widgets.cancel_touch_scroll();
        self.pointer_gestures.cancel();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.touch_gestures.clear() {
            for gesture in TwoFingerTouchGestures::phase_events(crate::event::TouchPhase::Cancelled)
            {
                self.app.on_event(&gesture);
            }
        }
        self.ime_enabled = false;
        self.ime_composing = false;
        self.last_ime_commit_at = None;
        self.last_ime_allowed = Some(false);
        self.last_ime_purpose = None;
        self.last_ime_cursor_area = None;
        let _ = self.widgets.select_search_clear_preedit();
        let _ = self.widgets.palette_clear_preedit();
        self.widgets.cancel_preedit();
        self.widgets.clear_hover();
        self.widgets.clear_hover_immediately();
        self.widgets.release_focused_button();
        self.cancel_all_widget_drags(true);
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.set_ime_allowed(false);
            crate::platform::report_platform_ime_allowed(false);
            window.request_redraw();
        }
    }

    /// Ends pointer-owned interactions if the platform does not deliver a
    /// release event before the cursor leaves the window. Pointer confinement
    /// is best-effort on some window systems, so CursorLeft is a final guard.
    pub(crate) fn handle_pointer_left(&mut self) {
        self.update_canvas_hover(None);
        if self.outbound_pointer_capture.is_active() {
            // OS pointer capture keeps an outbound drag alive past the window
            // edge; captured samples finish or cancel it later.
            return;
        }
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        self.text_selection.selecting_text = false;
        self.text_selection.text_drag_origin = None;
        self.pointer_gestures.suppress_scroll_stop_click = false;
        self.cancel_all_widget_drags(true);
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
