use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn dispatch_text_and_overlay_key_event(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        event: &AmeEvent,
    ) {
        match event {
            AmeEvent::TextInput(text) => {
                if self.widgets.context_menu_open() {
                    if self.widgets.jump_context_menu_by_prefix(text)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_append(text) {
                    if let Some(window) = &self.window {
                        crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                            .on_typing_activity();
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    if self.widgets.palette_append_text(&mut self.view_state, text) {
                        self.deliver_palette_query();
                        if let Some(window) = &self.window {
                            crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                                .on_typing_activity();
                            window.request_redraw();
                        }
                    }
                } else if let Some((id, value)) = self.widgets.insert_text(text) {
                    if let Some(window) = &self.window {
                        crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                            .on_typing_activity();
                    }
                    self.notify_text_change(id, value);
                }
            }
            AmeEvent::ImeCommit(text) => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if text.is_empty() {
                    self.widgets.clear_search_preedits();
                    self.widgets.cancel_preedit();
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.searchable_select_open() {
                    let _ = self.widgets.select_search_append(text);
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    if self.widgets.palette_append_text(&mut self.view_state, text) {
                        self.deliver_palette_query();
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.widgets.insert_text(text) {
                    self.dispatch_text_change_immediate(id, value);
                    if let Some(window) = self.window.clone() {
                        crate::platform::winit_adapter::WinitWindowAdapter::new(&window)
                            .on_typing_activity();
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::ImePreedit { text, cursor_range } => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if self.widgets.searchable_select_open() {
                    if text.is_empty() {
                        self.widgets.select_search_clear_preedit();
                    } else {
                        self.widgets.select_search_update_preedit(text);
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    self.widgets.palette_update_preedit(text);
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.update_preedit(text.clone(), *cursor_range)
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Escape)" && !self.ime_composing => {
                let canvas_capture_active = self.canvas_pointer_capture.is_some();
                let outbound_capture_active = self.outbound_pointer_capture.is_active();
                if canvas_capture_active {
                    self.cancel_canvas_pointer_capture();
                }
                if outbound_capture_active {
                    self.cancel_outbound_pointer_capture();
                }
                let mut cancelled = canvas_capture_active
                    || outbound_capture_active
                    || self.widgets.cancel_keyboard_drag();
                if let Some((id, value)) = self.widgets.cancel_slider_drag() {
                    self.notify_slider_change(id, value);
                    cancelled = true;
                }
                if let Some((id, ratio)) = self.widgets.cancel_split_pane_drag() {
                    self.notify_split_pane_change(id, ratio);
                    cancelled = true;
                }
                cancelled |= self.widgets.end_scrollbar_drag();
                cancelled |= self.widgets.end_table_column_drag();
                cancelled |= self.widgets.end_curve_drag();
                cancelled |= self.widgets.end_gradient_drag();
                self.widgets.cancel_timeline_drag();
                self.widgets.cancel_color_picker_drag();
                self.widgets.end_rating_drag();
                if self.text_selection.text_drag_origin.is_some()
                    || (self.text_selection.selecting_text
                        && self.pointer_gestures.native_pointer_confined)
                {
                    self.text_selection.text_drag_origin = None;
                    self.text_selection.block_text_selection = false;
                    self.text_selection.selecting_text = false;
                    cancelled = true;
                }
                cancelled |= self.widgets.cancel_pointer_drag();
                if !cancelled {
                    cancelled = self.widgets.close_or_pop_context_menu()
                        || self.widgets.close_select_menu()
                        || if self.widgets.palette_focused() {
                            self.widgets.clear_palette_query(&mut self.view_state)
                                || self.widgets.blur_palette()
                        } else {
                            false
                        }
                        || self.widgets.close_notification_center()
                        || self.widgets.clear_inspector_selection();
                }
                if cancelled {
                    self.widgets.cancel_button_press();
                    self.release_pointer_after_drag();
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if let Some(id) = self.widgets.active_overlay_dismiss_target() {
                    self.activate_overlay_dismiss(id);
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if self.widgets.palette_focused()
                && !self.ime_composing
                && matches!(
                    key.as_str(),
                    "Named(ArrowDown)"
                        | "Named(ArrowUp)"
                        | "Named(PageDown)"
                        | "Named(PageUp)"
                        | "Named(Home)"
                        | "Named(End)"
                ) =>
            {
                let direction = match key.as_str() {
                    "Named(ArrowDown)" => 1,
                    "Named(ArrowUp)" => -1,
                    "Named(PageDown)" => 8,
                    "Named(PageUp)" => -8,
                    "Named(End)" => 10_000,
                    _ => -10_000,
                };
                self.widgets
                    .palette_move_selection(&mut self.view_state, direction);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if key == "Named(Backspace)"
                && !self.ime_composing
                && (self.widgets.palette_focused() || self.widgets.searchable_select_open()) =>
            {
                if self.widgets.palette_focused() {
                    if self.widgets.palette_backspace(&mut self.view_state) {
                        self.deliver_palette_query();
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_backspace()
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if self.widgets.context_menu_open() => {
                if self.handle_context_menu_key(key)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if self.app.show_layout_inspector_overlay()
                && !self.ime_composing
                && !self.widgets.has_text_focus()
                && !self.widgets.context_menu_open()
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                if self.widgets.move_inspector_selection(direction)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.widgets.context_menu_open()
                && (key == "Named(Enter)" || key == "Named(Space)") =>
            {
                if let Some((target, action_id)) = self.widgets.activate_context_menu_selection() {
                    self.dispatch_context_menu_action(target, action_id, None);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !self.ime_composing
                && !self.widgets.has_text_focus()
                && !self.widgets.palette_focused()
                && !self.widgets.context_menu_open()
                && self.widgets.notification_center_is_open()
                && matches!(
                    key.as_str(),
                    "Named(ArrowLeft)"
                        | "Named(ArrowRight)"
                        | "Named(ArrowUp)"
                        | "Named(ArrowDown)"
                        | "Named(Tab)"
                ) =>
            {
                let direction = match key.as_str() {
                    "Named(ArrowLeft)" | "Named(ArrowUp)" => -1,
                    "Named(Tab)" if modifiers.shift => -1,
                    _ => 1,
                };
                if self.widgets.notification_panel_move(direction)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if !self.ime_composing
                && !self.widgets.has_text_focus()
                && !self.widgets.palette_focused()
                && !self.widgets.context_menu_open()
                && self.widgets.notification_center_is_open()
                && (key == "Named(Enter)" || key == "Named(Space)") =>
            {
                self.activate_notification_panel_focused();
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } if key == "Named(Tab)" => {
                self.widgets.release_focused_button();
                let scopes = self.declared_focus_scopes();
                if !self.ime_composing
                    && !self.widgets.keyboard_drag_active()
                    && self
                        .widgets
                        .move_focus_with_scopes(modifiers.shift, &scopes)
                {
                    self.release_canvas_focus();
                    self.notify_text_focus_transitions();
                    if self.widgets.has_text_focus() {
                        self.widgets.reset_caret_blink();
                        self.caret_blink_due = Some(
                            Instant::now()
                                + Duration::from_millis(
                                    crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                                ),
                        );
                    }
                    self.text_selection.selecting_text = false;
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            event => {
                if let Some(event_loop) = event_loop {
                    self.dispatch_ame_event_keys(event_loop, event);
                }
            }
        }
    }

    /// Replays a soft-keyboard backspace from a host text-input overlay.
    ///
    /// winit has no IME event for deletion, so the Android overlay bridge
    /// forwards the key through the same text-edit path as a hardware
    /// `Backspace` key press.
    pub(crate) fn dispatch_platform_backspace(&mut self, event_loop: Option<&ActiveEventLoop>) {
        let modifiers = KeyModifiers::default();
        self.dispatch_text_and_overlay_key_event(
            event_loop,
            &AmeEvent::Key {
                key: "Named(Backspace)".to_owned(),
                pressed: true,
                repeat: false,
                modifiers,
            },
        );
        if self.ime_composing {
            return;
        }
        let host_undo = self.app.integrates_text_edit_undo();
        self.widgets.set_host_text_undo_enabled(host_undo);
        if let Some((id, value)) = self.widgets.edit_key("Named(Backspace)", modifiers) {
            self.dispatch_text_change_immediate(id, value);
            if let Some(window) = self.window.clone() {
                self.widgets.reset_caret_blink();
                self.caret_blink_due = Some(
                    Instant::now()
                        + Duration::from_millis(
                            crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                        ),
                );
                self.sync_ime_cursor_area(&window);
                window.request_redraw();
            }
        }
        for (view_id, undo_action) in self.widgets.take_text_undo_requests() {
            if self.app.on_text_edit_undo_request(view_id, undo_action)
                && let Some(window) = &self.window
            {
                window.request_redraw();
            }
        }
    }
}
