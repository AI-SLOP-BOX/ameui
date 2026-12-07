use super::application::csd_native;
use super::*;

/// Test-only override for the logical-to-physical scale used by the detach
/// hook. A native `Window` (and its `scale_factor`) cannot be constructed in a
/// unit test, so tests inject the scale the OS would have reported. The actual
/// scaling math stays in the production hook path.
#[cfg(test)]
pub(crate) mod detach_scale_override {
    use std::cell::Cell;

    thread_local! {
        pub(crate) static SCALE: Cell<Option<f64>> = Cell::new(None);
        pub(crate) static ORIGIN: Cell<Option<(i32, i32)>> = Cell::new(None);
    }
}

impl<A: App> AmeApplication<A> {
    /// Scale reported by the surface the pointer events came from. In tests a
    /// synthetic scale can be injected; in production this is the window's
    /// DPI scale factor (or 1.0 when there is no window yet).
    pub(crate) fn dispatch_ame_event_pointer(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: &AmeEvent,
    ) {
        self.dispatch_ame_event_pointer_inner(Some(event_loop), event)
    }

    /// Drives the exact same pointer routing as the native window loop without
    /// needing a live `ActiveEventLoop`. Pointer events never take the final
    /// key fallback, so it is a no-op on this path.
    #[cfg(test)]
    pub(crate) fn dispatch_pointer_event_for_test(&mut self, event: &AmeEvent) {
        self.dispatch_ame_event_pointer_inner(None, event)
    }

    fn dispatch_ame_event_pointer_inner(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        event: &AmeEvent,
    ) {
        match event {
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.text_selection.text_drag_origin = None;
                self.widgets.end_rating_drag();
                self.widgets.begin_rating_drag(*x, *y);
                // Notification center clicks (INBOX pill toggle, per-row
                // dismiss, clear-all) are consumed before the widget chain.
                let notification_cancel = self.widgets.notification_center_cancel_hit(*x, *y);
                let notification_retry = if notification_cancel.is_some() {
                    None
                } else {
                    self.widgets.notification_center_retry_hit(*x, *y)
                };
                let notification_center_consumed = notification_cancel.is_none()
                    && notification_retry.is_none()
                    && self.widgets.notification_center_consume_click(*x, *y);
                // Palette clicks (focus query row, activate a command row) and
                // outside clicks that blur a focused palette are consumed
                // before button/selection logic runs.
                let palette_outcome =
                    self.widgets
                        .palette_pointer_down(&mut self.view_state, *x, *y);
                if let Some(action_id) = notification_cancel {
                    self.text_selection.selecting_text = false;
                    self.app
                        .on_event(&AmeEvent::NotificationCancel { action_id });
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if let Some(action_id) = notification_retry {
                    self.text_selection.selecting_text = false;
                    self.app
                        .on_event(&AmeEvent::NotificationRetry { action_id });
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if notification_center_consumed {
                    self.text_selection.selecting_text = false;
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.toggle_password_reveal_at(*x, *y)
                    || (self.app.show_layout_inspector_overlay()
                        && self.widgets.select_inspector_at(*x as f32, *y as f32))
                {
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.context_menu_open() {
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self.widgets.open_menubar_context_menu_at(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.select_menu_contains(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self.widgets.begin_scrollbar_drag(&mut self.view_state, *x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.begin_curve_drag(*x, *y)
                    || self
                        .widgets
                        .click_curve_preset(*x, *y)
                        .is_some_and(|(id, json)| {
                            self.notify_curve_change(id, json);
                            true
                        })
                    || self
                        .widgets
                        .click_curve_canvas(*x, *y)
                        .is_some_and(|(id, json)| {
                            self.notify_curve_change(id, json);
                            true
                        })
                    || self.widgets.begin_gradient_drag(*x, *y)
                    || self
                        .widgets
                        .click_gradient_track(*x, *y)
                        .is_some_and(|(id, css)| {
                            self.notify_gradient_change(id, css);
                            true
                        })
                {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if let Some((id, family)) = self.widgets.click_font_picker(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    self.notify_font_change(id, family);
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if !matches!(palette_outcome, crate::widgets::PalettePointerOutcome::None) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let crate::widgets::PalettePointerOutcome::Activated(id, command_id) =
                        palette_outcome
                    {
                        self.notify_palette_selection(id, command_id);
                    }
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.pointer_blocked_by_overlay(*x, *y) {
                    self.widgets.begin_overlay_dismiss(*x, *y);
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else {
                    self.widgets.begin_overlay_dismiss(*x, *y);
                    self.widgets.release_focused_button();
                    let timeline_press =
                        self.widgets
                            .begin_timeline_drag(&mut self.view_state, *x, *y);
                    let mut timeline_drag_started = false;
                    match timeline_press {
                        Some(crate::widgets::TimelinePressOutcome::Drag { id, scrub_time }) => {
                            timeline_drag_started = true;
                            if let Some(time) = scrub_time {
                                self.notify_timeline_scrub(id, time);
                            }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerAdd { id, time }) => {
                            self.notify_timeline_marker_add(id, time);
                            if let Some(window) = &self.window { window.request_redraw(); }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerDelete { id, index }) => {
                            self.notify_timeline_marker_delete(id, index);
                            if let Some(window) = &self.window { window.request_redraw(); }
                        }
                        None => {}
                    }
                    self.widgets.set_drag_value_modifiers(self.modifiers.shift, self.modifiers.alt);
                    let slider_drag_started =
                        if let Some((id, value)) = self.widgets.begin_slider_drag(*x, *y) {
                            // REQ-400: a double-click on a DragValue slider
                            // opens its numeric text input for direct entry.
                            if self.track_slider_click(id, *x, *y) >= 2
                                && self.widgets.focus_drag_value_input(*x, *y)
                            {
                                self.widgets.cancel_slider_drag();
                            }
                            self.notify_slider_change(id, value);
                            true
                        } else {
                            self.text_selection.last_slider_click = None;
                            false
                        };
                    let split_drag_started = if !slider_drag_started
                        && let Some((id, ratio)) = self.widgets.begin_split_pane_drag(*x, *y)
                    {
                        self.notify_split_pane_change(id, ratio);
                        true
                    } else {
                        false
                    };
                    let table_column_drag_started = !slider_drag_started
                        && !split_drag_started
                        && self.widgets.begin_table_column_drag(*x, *y);
                    let pagination_clicked = if !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                    {
                        self.widgets.click_pagination(*x, *y)
                    } else {
                        None
                    };
                    if let Some((id, page)) = pagination_clicked {
                        self.notify_pagination_change(id, page);
                    }
                    let accordion_toggled = if pagination_clicked.is_none()
                        && !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                    {
                        self.widgets.click_accordion(*x, *y)
                    } else {
                        false
                    };
                    if accordion_toggled && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    let stepper_clicked = if !accordion_toggled
                        && !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                    {
                        self.widgets.click_stepper(*x, *y)
                    } else {
                        None
                    };
                    if let Some((id, value)) = stepper_clicked {
                        self.notify_stepper_change(id, value);
                    }
                    let (date_picker_handled, date_picker_repaint) = if stepper_clicked.is_none()
                        && !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                    {
                        match self.widgets.click_date_picker(*x, *y) {
                            crate::widgets::DatePickOutcome::Picked { id, date } => {
                                self.notify_date_change(id, date);
                                (true, true)
                            }
                            crate::widgets::DatePickOutcome::Navigate {
                                identity,
                                direction,
                            } => {
                                self.widgets.shift_displayed_month(&identity, direction);
                                (true, true)
                            }
                            crate::widgets::DatePickOutcome::Repaint => (true, true),
                            crate::widgets::DatePickOutcome::Missed => (false, false),
                        }
                    } else {
                        (false, false)
                    };
                    let pointer_drag_armed = if !accordion_toggled
                        && stepper_clicked.is_none()
                        && !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                        && !date_picker_handled
                    {
                        self.widgets.begin_pointer_drag(*x, *y)
                    } else {
                        false
                    };
                    let interaction_started = accordion_toggled
                        || stepper_clicked.is_some()
                        || timeline_drag_started
                        || slider_drag_started
                        || split_drag_started
                        || table_column_drag_started
                        || pointer_drag_armed;
                    if date_picker_repaint && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    if interaction_started {
                        self.confine_pointer_for_drag();
                    }
                    if split_drag_started || table_column_drag_started {
                        self.widgets.set_focus_at(*x, *y);
                        self.notify_text_focus_transitions();
                        self.text_selection.selecting_text = false;
                    } else {
                        let focus_changed = self.widgets.set_focus_at_with_modifiers(*x, *y, self.modifiers.shift);
                        self.notify_text_focus_transitions();
                        self.text_selection.selecting_text = self.widgets.has_text_focus();
                        if self.widgets.has_text_focus() {
                            self.text_selection.text_drag_origin = Some((*x, *y));
                            self.text_selection.block_text_selection = self.modifiers.alt
                                && self.widgets.focused_text_area()
                                && self.widgets.begin_block_selection(*x, *y);
                            let click_count = self.track_text_click(*x, *y);
                            self.text_selection.selection_granularity = click_count.clamp(1, 3) as u8;
                            let selected = if self.text_selection.block_text_selection {
                                false
                            } else {
                                match click_count {
                                    2 => self.widgets.select_word_at(*x, *y),
                                    3 => self.widgets.select_line_at(*x, *y),
                                    _ => false,
                                }
                            };
                            if selected && let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        } else {
                            self.text_selection.text_drag_origin = None;
                            self.text_selection.last_text_click = None;
                        }
                        if let Some(window) = self.window.clone() {
                            self.sync_ime_cursor_area(&window);
                            if focus_changed {
                                window.request_redraw();
                            }
                        }
                        let button_pressed = self.widgets.begin_button_press(*x, *y).is_some();
                        // CSD drag: only a press that no interactive widget
                        // consumed may move the native window. Controls always
                        // swallow the press, so normal interaction is intact.
                        let widget_hit = interaction_started
                            || button_pressed
                            || self.widgets.has_text_focus()
                            || accordion_toggled
                            || stepper_clicked.is_some()
                            || date_picker_handled
                            || pagination_clicked.is_some()
                            || self.widgets.select_menu_contains(*x, *y);
                        let (win_w, win_h) = self.current_logical_window_size();
                        let start_drag = self.window_config.as_ref().is_some_and(|config| {
                            csd_native::should_start_drag(
                                config.csd && config.titlebar_hidden,
                                csd_native::spec_from_config(config),
                                win_w,
                                win_h,
                                *x,
                                *y,
                                widget_hit,
                                true,
                            )
                        });
                        if start_drag && let Some(window) = &self.window {
                            let _ = window.drag_window();
                        }
                    }
                }
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Secondary,
                x,
                y,
            } => {
                if !self.widgets.pointer_blocked_by_overlay(*x, *y) {
                    self.handle_secondary_pointer_down(*x, *y);
                }
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                let release_started = Instant::now();
                let pre_dispatch_ms = release_started
                    .saturating_duration_since(self.event_entry_instant)
                    .as_secs_f64()
                    * 1000.0;
                self.release_pointer_after_drag();
                self.widgets.end_scrollbar_drag();
                self.widgets.end_rating_drag();
                let _ = self.widgets.end_block_selection(*x, *y);
                self.text_selection.text_drag_origin = None;
                self.text_selection.block_text_selection = false;
                self.text_selection.selection_granularity = 1;
                let (context_menu_consumed, context_action) =
                    self.widgets.activate_context_menu_at(*x, *y);
                if context_menu_consumed {
                    if let Some((target, action_id)) = context_action {
                        self.app.on_event(&AmeEvent::ActionInvoked {
                            target,
                            action_id: action_id.clone(),
                            value: None,
                        });
                        self.app.on_event(&AmeEvent::ContextMenuActivated {
                            target,
                            action_id,
                            x: *x,
                            y: *y,
                        });
                    }
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else {
                    self.text_selection.selecting_text = false;
                    if let Some((id, Some(time))) =
                        self.widgets.end_timeline_drag(&mut self.view_state)
                    {
                        self.notify_timeline_scrub(id, time);
                    }
                    if let Some((id, value)) = self.widgets.end_slider_drag() {
                        self.notify_slider_release(id, value);
                    }
                    self.widgets.end_split_pane_drag();
                    self.widgets.end_table_column_drag();
                    if self.widgets.active_color_picker().is_some() {
                        let (changed, id, color) = self.widgets.end_color_picker_drag(*x, *y);
                        if changed {
                            self.notify_color_change(id, color);
                        }
                    }
                    let (was_drag, drop_action, dragged_payload) =
                        self.widgets.end_pointer_drag(*x, *y);
                    // REQ-259: a released drag can leave a brief pseudo-stretch
                    // for the source's next paint; guarantee that paint happens.
                    if self.widgets.has_pending_drag_release_stretch()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    if was_drag {
                        self.widgets.cancel_button_press();
                        if let Some((id, action, payload, position)) = drop_action {
                            self.notify_drop_action(id, action, payload, position);
                        } else if let Some(payload) = dragged_payload {
                            // A managed internal drag released outside every
                            // target: apps may detach it into a floating
                            // window or discard it.
                            let scale = self.detach_hook_scale_factor();
                            let (origin_x, origin_y) = self.detach_hook_desktop_origin();
                            let physical_x = origin_x + (*x * scale).round() as i32;
                            let physical_y = origin_y + (*y * scale).round() as i32;
                            self.app.on_internal_drop_released_outside(
                                &payload, physical_x, physical_y,
                            );
                        }
                    } else {
                        if (self.widgets.end_gradient_drag() || self.widgets.end_curve_drag())
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                        let menu_hit = self.widgets.select_menu_contains(*x, *y);
                        let (select_changed, select_value) =
                            self.widgets.activate_select_at(*x, *y);
                        if let Some(window) = &self.window
                            && select_changed
                        {
                            self.widgets.invalidate_paint_cache();
                            window.request_redraw();
                        }
                        if let Some((id, value)) = select_value {
                            self.notify_select_change(id, value);
                        } else if menu_hit {
                            self.widgets.cancel_button_press();
                        } else if let Some((target, value)) = self.widgets.selection_action_at(
                            *x,
                            *y,
                            self.modifiers,
                            crate::platform::DesktopPlatform::current(),
                        ) && let Some(action_id) = self
                            .last_view_tree
                            .as_ref()
                            .and_then(|tree| tree.node(target))
                            .and_then(|node| match &node.kind {
                                crate::view::ViewKind::Button {
                                    action_id: Some(action_id),
                                    ..
                                } => Some(action_id.clone()),
                                crate::view::ViewKind::SelectionItem { action_id, .. } => {
                                    Some(action_id.clone())
                                }
                                _ => None,
                            })
                        {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target,
                                action_id,
                                value: Some(value),
                            });
                            if let Some(window) = &self.window { window.request_redraw(); }
                            self.widgets.cancel_button_press();
                        } else if let Some(id) = self.widgets.end_button_press(*x, *y) {
                            self.activate_control(id, *x, *y);
                        } else if let Some(id) = self.widgets.end_overlay_dismiss(*x, *y) {
                            self.activate_overlay_dismiss(id);
                        }
                    }
                }
                self.pending_input_releases.record_release(
                    release_started,
                    pre_dispatch_ms,
                    release_started.elapsed().as_secs_f64() * 1000.0,
                );
            }
            AmeEvent::TextInput(text) => {
                if self.widgets.context_menu_open() {
                    if self.widgets.jump_context_menu_by_prefix(text)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_append(text) {
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if self.widgets.palette_focused() {
                    if self.widgets.palette_append_text(&mut self.view_state, text) {
                        self.deliver_palette_query();
                        if let Some(window) = &self.window {     window.request_redraw(); }
                    }
                } else if let Some((id, value)) = self.widgets.insert_text(text) {
                    self.notify_text_change(id, value);
                }
                // No widget consumed the text (e.g. a panel with no focused
                // TextField). `window_event` has already delivered the event
                // to `App::on_event`; do NOT deliver it a second time here.
                // It requests a redraw for keyboard events so the host's view
                // change becomes visible even with no focused widget.
            }
            AmeEvent::ImeCommit(text) => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if text.is_empty() {
                    if self.widgets.searchable_select_open() {
                        self.widgets.select_search_clear_preedit();
                    } else if !self.widgets.palette_clear_preedit() {
                        self.widgets.cancel_preedit();
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_append(text) {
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
                    self.notify_text_change(id, value);
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
                // See `TextInput`: the host already received this event in
                // `window_event`, which also schedules the redraw.
            }
            AmeEvent::ImePreedit { text, cursor_range } => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if self.widgets.searchable_select_open() {
                    if text.is_empty() {
                        self.widgets.select_search_clear_preedit();
                    } else {
                        self.widgets.select_search_update_preedit(&text);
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
                let mut cancelled = self.widgets.cancel_keyboard_drag();
                if let Some((id, value)) = self.widgets.cancel_slider_drag() {
                    self.notify_slider_change(id, value);
                    cancelled = true;
                }
                if let Some((id, ratio)) = self.widgets.cancel_split_pane_drag() {
                    self.notify_split_pane_change(id, ratio);
                    cancelled = true;
                }
                if self.text_selection.text_drag_origin.is_some()
                    || (self.text_selection.selecting_text && self.pointer_gestures.native_pointer_confined)
                {
                    self.text_selection.text_drag_origin = None;
                    self.text_selection.block_text_selection = false;
                    self.text_selection.selecting_text = false;
                    cancelled = true;
                }
                cancelled |= self.widgets.cancel_pointer_drag();
                if !cancelled {
                    if self.widgets.close_context_menu() {
                        cancelled = true;
                    } else if self.widgets.close_select_menu() {
                        cancelled = true;
                    } else if self.widgets.clear_palette_query(&mut self.view_state) {
                        cancelled = true;
                    } else if self.widgets.close_notification_center() {
                        cancelled = true;
                    } else if self.widgets.clear_inspector_selection() {
                        cancelled = true;
                    }
                }
                if cancelled {
                    self.widgets.cancel_button_press();
                    self.release_pointer_after_drag();
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if let Some(id) = self.widgets.active_overlay_dismiss_target() {
                    self.activate_overlay_dismiss(id);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                ..
            } if self.widgets.palette_focused() && !self.ime_composing
                && matches!(key.as_str(), "Named(ArrowDown)" | "Named(ArrowUp)" | "Named(PageDown)" | "Named(PageUp)" | "Named(Home)" | "Named(End)") => {
                let direction = match key.as_str() {
                    "Named(ArrowDown)" => 1, "Named(ArrowUp)" => -1,
                    "Named(PageDown)" => 8, "Named(PageUp)" => -8,
                    "Named(End)" => 10_000, _ => -10_000,
                };
                self.widgets
                    .palette_move_selection(&mut self.view_state, direction);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                ..
            } if key == "Named(Backspace)" && !self.ime_composing && (self.widgets.palette_focused() || self.widgets.searchable_select_open()) => {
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
                key,
                pressed: true,
                ..
            } if self.widgets.context_menu_open() => {
                if self.handle_context_menu_key(key) && let Some(window) = &self.window {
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
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: None,
                    });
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
                    && self.widgets.move_focus_with_scopes(modifiers.shift, &scopes)
                {
                    self.notify_text_focus_transitions();
                    self.text_selection.selecting_text = false;
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Resized { .. } => {
                if let Some(event_loop) = event_loop {
                    self.schedule_resize_redraw(event_loop);
                }
            }
            AmeEvent::RedrawRequested => self.render_primary_window(event_loop),
            AmeEvent::CloseRequested => self.handle_primary_close_requested(event_loop),
            event => {
                if let Some(event_loop) = event_loop {
                    self.dispatch_ame_event_keys(event_loop, event);
                }
            }
        }
    }
}
