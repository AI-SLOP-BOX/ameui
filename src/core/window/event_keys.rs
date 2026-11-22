use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn dispatch_ame_event_keys(
        &mut self,
        _event_loop: &ActiveEventLoop,
        event: &AmeEvent,
    ) {
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if key.eq_ignore_ascii_case("r")
                && modifiers.alt
                && !self.ime_composing
                && self.widgets.toggle_focused_password_reveal() =>
            {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: false,
                ..
            } if key == "Named(Enter)" || key == "Named(Space)" => {
                self.widgets.release_focused_button();
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat,
                ..
            } if key == "Named(Space)" && !self.ime_composing => {
                if self.widgets.has_text_focus() {
                    if let Some((id, value)) = self.widgets.insert_text(" ") {
                        self.notify_text_change(id, value);
                    }
                } else if !self.space_pan_active {
                    self.activate_focused_control_for_key(key, true, *repeat, self.ime_composing);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Enter)" && !self.ime_composing && self.widgets.palette_focused() => {
                if let Some((id, command_id)) = self.widgets.commit_palette(&mut self.view_state) {
                    self.notify_palette_selection(id, command_id);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed,
                repeat,
                modifiers,
            } if should_submit_enter(key, *pressed, *repeat, self.ime_composing) => {
                if let Some(id) = self.widgets.focused_text_field_id() {
                    if self.widgets.focused_text_area()
                        && !crate::platform::DesktopPlatform::current()
                            .is_primary_modifier(*modifiers)
                    {
                        if let Some((id, value)) = self.widgets.insert_text("\n") {
                            self.notify_text_change(id, value);
                        }
                    } else {
                        self.submit_text(id);
                    }
                } else {
                    self.activate_focused_control_for_key(
                        key,
                        *pressed,
                        *repeat,
                        self.ime_composing,
                    );
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if !self.ime_composing
                && !repeat
                && !self.widgets.has_text_focus()
                && matches!(key.as_str(), "Named(Home)" | "Named(End)") =>
            {
                if let Some((target, value)) = self.widgets.move_focused_selection_to_edge(
                    key == "Named(Home)",
                    *modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.notify_selection_action(target, value);
                } else if let Some((id, time)) = self
                    .widgets
                    .seek_focused_timeline(&mut self.view_state, key == "Named(Home)")
                {
                    self.notify_timeline_scrub(id, time);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !self.ime_composing
                && !self.widgets.has_text_focus()
                && matches!(key.as_str(), "Named(PageUp)" | "Named(PageDown)") =>
            {
                if let Some((target, value)) = self.widgets.move_focused_selection_by(
                    if key == "Named(PageUp)" { -1 } else { 1 },
                    10,
                    *modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.notify_selection_action(target, value);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !self.ime_composing
                && self.widgets.has_text_focus()
                && !self.widgets.focused_text_area()
                && matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)") =>
            {
                // Search-box arrows (REQ-235): Up/Down navigate the selection
                // list while the single-line search TextField is focused.
                if let Some((target, value)) = self.widgets.move_search_selection_focus(
                    if key == "Named(ArrowDown)" { 1 } else { -1 },
                    *modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.notify_selection_action(target, value);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !self.ime_composing
                && !self.widgets.has_text_focus()
                && matches!(
                    key.as_str(),
                    "Named(ArrowLeft)"
                        | "Named(ArrowDown)"
                        | "Named(ArrowRight)"
                        | "Named(ArrowUp)"
                ) =>
            {
                let direction = if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowDown)") {
                    -1.0
                } else {
                    1.0
                };
                if self.widgets.keyboard_drag_active() {
                    let drop_direction = match key.as_str() {
                        "Named(ArrowUp)" => -1,
                        "Named(ArrowDown)" => 1,
                        _ => 0,
                    };
                    if self.widgets.move_keyboard_drag(drop_direction) {
                        self.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((target, page)) = self.widgets.adjust_focused_pagination(
                        if key.as_str() == "Named(ArrowLeft)" {
                            -1
                        } else {
                            1
                        },
                    )
                {
                    // Pagination focused — arrow keys page like the ◀▶ buttons.
                    self.notify_pagination_change(target, page);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((target, action_id, row_key)) = self
                        .focused_table_fold_action(key)
                        .or_else(|| self.focused_tree_disclosure_action(key))
                {
                    // Tree rows are selectable too, so handle disclosure before generic selection arrows.
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(event::ActionValue::Text(row_key)),
                    });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && let Some((target, value)) = self.widgets.move_focused_selection(
                        if key == "Named(ArrowUp)" { -1 } else { 1 },
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    self.notify_selection_action(target, value);
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && self.widgets.scroll_focused_virtual_neighbor(
                        if key == "Named(ArrowUp)" { -1 } else { 1 },
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    // Virtual lists only build a viewport-sized row window.
                    // Reveal the adjacent row and replay this move after the
                    // redraw has materialized its normal focus/action target.
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.widgets.move_focused_select(direction as i32)
                {
                    self.notify_select_change(id, value);
                } else if let Some((id, value)) = self
                    .widgets
                    .adjust_focused_slider(direction, modifiers.shift)
                {
                    self.notify_slider_change(id, value);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, time)) = self.widgets.adjust_focused_timeline(
                    &mut self.view_state,
                    direction as f64,
                    modifiers.shift,
                ) {
                    self.notify_timeline_scrub(id, time);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, ratio)) = self
                    .widgets
                    .adjust_focused_split_pane(direction, modifiers.shift)
                {
                    self.notify_split_pane_change(id, ratio);
                } else {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    let moved = self.widgets.move_focus_direction(dx, dy);
                    let scrolled = !moved
                        && dy != 0
                        && self.widgets.scroll_focused_virtual_neighbor(
                            dy,
                            *modifiers,
                            crate::platform::DesktopPlatform::current(),
                        );
                    if (moved || scrolled)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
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
                && !modifiers.control
                && !modifiers.alt
                && !modifiers.super_key
                && key.chars().count() == 1
                && !key.chars().next().is_some_and(char::is_control) =>
            {
                // REQ-526: printable keys drive type-ahead when a selection
                // group (e.g. a virtual list / grid row) has focus.
                if let Some(ch) = key.chars().next()
                    && let Some((target, value)) = self.widgets.type_ahead_selection_focus(
                        ch,
                        std::time::Instant::now(),
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    self.notify_selection_action(target, value);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if !self.ime_composing
                    && let Some((id, value)) = self.widgets.edit_key(key, *modifiers)
                {
                    self.actions.invoke_text_change(id, value.clone());
                    self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
                    if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                        event::action_invoked(
                            tree,
                            id,
                            event::ActionKind::TextChange,
                            self.widgets
                                .focused_text_value()
                                .map(event::ActionValue::Text),
                        )
                    }) {
                        self.app.on_event(&action);
                    }
                }
                // Cursor-only moves (Arrow keys, Home/End, Cmd+A, Delete/Backspace
                // on a selection, etc.) produce no value change but still need
                // to refresh the caret glyph and sync IME cursor area.
                if !self.ime_composing
                    && matches!(
                        key.as_str(),
                        "Named(ArrowLeft)"
                            | "Named(ArrowRight)"
                            | "Named(ArrowUp)"
                            | "Named(ArrowDown)"
                            | "Named(Home)"
                            | "Named(End)"
                    )
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Focused(false) => {
                self.handle_focus_lost();
            }
            AmeEvent::Focused(true) => {
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            event @ (AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. }) => {
                let position = self.pointer_position.or(self.last_touch_position);
                let consumed = position.is_some_and(|(x, y)| {
                    let Some(surface) = self.widgets.gesture_surface_at(x, y) else {
                        return false;
                    };
                    let mut delivered = false;
                    match event {
                        AmeEvent::Pinch { delta, .. } => {
                            if let Some(binding) = &surface.pinch_binding {
                                self.app.on_event(&AmeEvent::ActionInvoked {
                                    target: surface.id,
                                    action_id: format!(
                                        "{}{binding}",
                                        crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX
                                    ),
                                    value: Some(crate::event::ActionValue::Number(*delta)),
                                });
                                delivered = true;
                            }
                        }
                        AmeEvent::Pan {
                            delta_x, delta_y, ..
                        } => {
                            for (binding, delta) in [
                                (&surface.pan_x_binding, *delta_x),
                                (&surface.pan_y_binding, *delta_y),
                            ] {
                                if let Some(binding) = binding {
                                    self.app.on_event(&AmeEvent::ActionInvoked {
                                        target: surface.id,
                                        action_id: format!(
                                            "{}{binding}",
                                            crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX
                                        ),
                                        value: Some(crate::event::ActionValue::Number(delta)),
                                    });
                                    delivered = true;
                                }
                            }
                        }
                        _ => {}
                    }
                    delivered
                });
                if consumed {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.deliver_unconsumed_gesture(event);
                }
            }
            _ => {}
        }
    }
}
