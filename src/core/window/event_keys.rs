use super::*;

impl<A: App> AmeApplication<A> {
    /// Declared `.focus_scope` boundaries from the last built tree. Empty for
    /// trees without the marker, so Tab/arrow navigation keeps its old
    /// behaviour. Kept here so the Tab handler only needs one call site.
    pub(crate) fn declared_focus_scopes(&self) -> Vec<crate::view::NodePath> {
        self.last_view_tree
            .as_ref()
            .map(|tree| crate::dsl_runtime_parity::focus_scopes(tree))
            .unwrap_or_default()
    }

    /// REQ-461: registers a focus-scoped two-stroke sequence. `first` and
    /// `second` use the shared shortcut grammar (e.g. `"Cmd+K"`).
    /// Returns an error for an invalid pattern or a duplicate binding; the
    /// first registration of a triple deterministically owns its action.
    #[allow(dead_code)] // host registration API; no default binding yet
    pub(crate) fn register_key_sequence(
        &mut self,
        first: &str,
        second: &str,
        scope: crate::key_sequence::SequenceScope,
        action_id: &str,
    ) -> Result<(), String> {
        let first = crate::event::Shortcut::parse(first)?;
        let second = crate::event::Shortcut::parse(second)?;
        let duplicate = format!("duplicate key sequence {first:?} -> {second:?} in {scope:?}");
        if !self
            .key_sequences
            .register(first, second, scope, action_id.to_owned())
        {
            return Err(duplicate);
        }
        Ok(())
    }

    /// The focus scope a key sequence should be matched against right now.
    /// More specific scopes take precedence over `Global`.
    pub(crate) fn current_sequence_scope(&self) -> crate::key_sequence::SequenceScope {
        use crate::key_sequence::SequenceScope as S;
        if self.widgets.palette_focused() {
            S::Palette
        } else if self.widgets.has_text_focus() {
            S::Text
        } else if self.widgets.focused_selection_identity().is_some() {
            S::Selection
        } else if self.canvas_pointer_focus.is_some() {
            S::Canvas
        } else {
            S::Global
        }
    }

    /// Feeds one fresh, non-IME key press to the REQ-461 sequence matcher.
    ///
    /// Returns `true` when the stroke was consumed by a sequence — either as
    /// the first stroke of a live binding or by completing one. On completion
    /// the bound action is delivered as a reserved-target `ActionInvoked`
    /// event; hosts can recognize it by `target == ViewId(KEY_SEQUENCE_TARGET)`.
    pub(crate) fn feed_key_sequence(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let now = crate::wasm_time::Instant::now();
        self.key_sequences.expire(now);
        let scope = self.current_sequence_scope();
        let stroke = crate::key_sequence::stroke(key, modifiers);
        let begins = self.key_sequences.begins_sequence(&stroke, scope);
        if let Some(action) = self.key_sequences.feed(&stroke, scope, now) {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target: crate::view::ViewId(crate::key_sequence::KEY_SEQUENCE_TARGET),
                action_id: action,
                value: None,
            });
            return true;
        }
        begins
    }

    /// REQ-461: registers a scope-free two-stroke shortcut sequence. Both
    /// strokes use the shared shortcut grammar (e.g. `"Ctrl+K"`), and the
    /// first registration of a `(first, second)` pair owns its action.
    #[allow(dead_code)] // host registration API; no default binding yet
    pub(crate) fn register_shortcut_sequence(
        &mut self,
        first: &str,
        second: &str,
        action_id: &str,
    ) -> Result<(), String> {
        let first = crate::event::Shortcut::parse(first)?;
        let second = crate::event::Shortcut::parse(second)?;
        let duplicate = format!("duplicate shortcut sequence {first:?} -> {second:?}");
        if !self
            .shortcut_sequences
            .register(first, second, action_id.to_owned())
        {
            return Err(duplicate);
        }
        Ok(())
    }

    /// Feeds one fresh, non-IME key press to the scope-free two-stroke matcher.
    ///
    /// Mirrors [`Self::feed_key_sequence`] but uses
    /// [`crate::shortcut_sequence::SequenceMatcher`]. On completion the action
    /// is delivered as a reserved-target `ActionInvoked` event tagged with
    /// [`crate::shortcut_sequence::SHORTCUT_SEQUENCE_TARGET`], so hosts can tell
    /// it apart from a `key_sequence` action. Returns `true` when the stroke was
    /// consumed (as a first stroke or a completion).
    pub(crate) fn feed_shortcut_sequence(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let stroke = crate::key_sequence::stroke(key, modifiers);
        let begins = self.shortcut_sequences.begins_sequence(&stroke);
        if let Some(action) = self.shortcut_sequences.feed(stroke) {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target: crate::view::ViewId(
                    crate::shortcut_sequence::SHORTCUT_SEQUENCE_TARGET,
                ),
                action_id: action,
                value: None,
            });
            return true;
        }
        begins
    }

    /// Single entry point used by the live dispatcher for fresh key presses.
    ///
    /// Both two-stroke matchers observe the same stroke stream: they are
    /// independent, so a chord registered in one never masks the other. A
    /// `true` result means a matcher consumed the stroke and the dispatcher
    /// must not also treat it as a single-stroke shortcut.
    pub(crate) fn feed_key_sequences(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        else {
            return false;
        };
        if self.ime_composing {
            return false;
        }
        let sequence_consumed = self.feed_key_sequence(key, *modifiers);
        let shortcut_consumed = self.feed_shortcut_sequence(key, *modifiers);
        sequence_consumed || shortcut_consumed
    }

    pub(crate) fn dispatch_ame_event_keys(
        &mut self,
        _event_loop: &ActiveEventLoop,
        event: &AmeEvent,
    ) {
        if self.dispatch_canvas_key(event)
            || self.handle_clipboard_event(event)
            || self.feed_key_sequences(event)
        {
            return;
        }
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
                } else if !self.pointer_gestures.space_pan_active {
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
                && !self.widgets.context_menu_open()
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
                && !self.widgets.context_menu_open()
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
                } else if self.widgets.scroll_page(&mut self.view_state, key == "Named(PageUp)")
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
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
                && !self.widgets.context_menu_open()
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
                } else if let Some((id, value)) = self.widgets.move_focused_select(
                    if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowUp)") { -1 } else { 1 },
                )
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
                } else if let Some((id, value)) = self.widgets.adjust_focused_stepper(direction as i32) {
                    self.notify_stepper_change(id, value);
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && let Some((id, family)) = self.widgets.adjust_focused_font_picker(direction as i32)
                {
                    self.notify_font_change(id, family);
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((id, css)) = self.widgets.adjust_focused_gradient_picker(direction as i32, modifiers.shift)
                {
                    self.notify_gradient_change(id, css);
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if let Some((id, json)) = {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    self.widgets.adjust_focused_curve_editor(dx, dy, modifiers.shift)
                } {
                    self.notify_curve_change(id, json);
                    if let Some(window) = &self.window { window.request_redraw(); }
                } else if let Some((id, color)) = {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    if dx != 0 || dy != 0 {
                        self.widgets
                            .adjust_focused_color_picker(dx, dy, modifiers.shift)
                    } else {
                        None
                    }
                } {
                    self.notify_color_change(id, color);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    let scopes = self.declared_focus_scopes();
                    let moved = self.widgets.move_focus_direction_with_scopes(dx, dy, &scopes);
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
                        crate::wasm_time::Instant::now(),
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
                let host_undo = self.app.integrates_text_edit_undo();
                self.widgets.set_host_text_undo_enabled(host_undo);
                let prev_text = host_undo
                    .then(|| self.widgets.focused_text_value())
                    .flatten();
                if !self.ime_composing
                    && let Some((id, value)) = self.widgets.edit_key(key, *modifiers)
                {
                    if host_undo {
                        self.app.on_text_edit_commit(crate::app::TextEditUndoRecord {
                            view_id: id,
                            previous_value: prev_text.unwrap_or_default(),
                            new_value: value.clone(),
                            can_merge: matches!(key.as_str(), "Named(Backspace)" | "Named(Delete)"),
                        });
                    }
                    self.notify_text_change(id, value);
                }
                for (view_id, undo_action) in self.widgets.take_text_undo_requests() {
                    if self.app.on_text_edit_undo_request(view_id, undo_action)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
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
                            | "Named(PageUp)"
                            | "Named(PageDown)"
                    )
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Focused(false) => {
                // REQ-461: losing window focus invalidates any half-entered
                // two-stroke sequence, just like a timeout or scope change.
                self.key_sequences.reset();
                self.shortcut_sequences.reset();
                self.handle_focus_lost();
            }
            AmeEvent::Focused(true) => {
                // Modal-style apps (command palette) opt in to focusing the
                // search field on summon so winit opens the XIM/IME connection.
                if self.app.autofocus_first_field() {
                    self.widgets.focus_first_editable_field();
                }
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            event @ (AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. }) => {
                let position = self.logical_pointer_position();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_sequence::{KEY_SEQUENCE_TARGET, SequenceScope};

    struct SeqApp {
        actions: Vec<String>,
        other_events: usize,
    }

    impl App for SeqApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                target, action_id, ..
            } = event
                && target.0 == KEY_SEQUENCE_TARGET
            {
                self.actions.push(action_id.clone());
            } else {
                self.other_events += 1;
            }
        }
    }

    fn seq_app() -> AmeApplication<SeqApp> {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            SeqApp {
                actions: Vec::new(),
                other_events: 0,
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        app.register_key_sequence("Cmd+K", "Cmd+S", SequenceScope::Global, "ame.sequence.save")
            .expect("registration succeeds");
        app
    }

    fn cmd_k() -> KeyModifiers {
        KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        }
    }

    /// PIN (REQ-461 / wiring): the dispatcher reserves the first stroke and
    /// emits the bound action only once the correct second stroke arrives.
    #[test]
    fn dispatched_two_stroke_sequence_emits_bound_action() {
        let mut app = seq_app();

        assert!(app.feed_key_sequence("k", cmd_k()), "first stroke consumed");
        assert!(
            app.app.actions.is_empty(),
            "first stroke alone fires no action"
        );

        assert!(
            app.feed_key_sequence("s", cmd_k()),
            "second stroke consumed"
        );
        assert_eq!(app.app.actions, ["ame.sequence.save"]);

        // The matcher is idle again; a lone second stroke does nothing.
        assert!(!app.feed_key_sequence("s", cmd_k()));
        assert_eq!(app.app.actions.len(), 1);
    }

    /// PIN (REQ-461 / wiring): a wrong second key cancels the dispatched
    /// sequence, so the correct key arriving later cannot fire the action.
    #[test]
    fn dispatched_wrong_second_key_cancels() {
        let mut app = seq_app();

        assert!(app.feed_key_sequence("k", cmd_k()));
        assert!(
            !app.feed_key_sequence("q", cmd_k()),
            "wrong key not consumed"
        );
        assert!(
            !app.feed_key_sequence("s", cmd_k()),
            "stale second not consumed"
        );
        assert!(
            app.app.actions.is_empty(),
            "no action fires after cancellation"
        );
    }

    /// PIN (REQ-461 / wiring): losing focus clears the pending stroke.
    #[test]
    fn focus_loss_clears_dispatched_pending() {
        let mut app = seq_app();

        assert!(app.feed_key_sequence("k", cmd_k()));
        app.key_sequences.reset();
        assert!(!app.feed_key_sequence("s", cmd_k()));
        assert!(app.app.actions.is_empty());
    }
}

#[cfg(test)]
#[path = "event_keys_shortcut_tests.rs"]
mod shortcut_tests;
