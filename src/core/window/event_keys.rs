#[path = "event_keys_gestures.rs"]
mod event_keys_gestures;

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

    /// Sets how long a half-entered two-stroke shortcut may stay pending
    /// before it expires (#3185). Defaults to `shortcut_sequence::DEFAULT_SEQUENCE_TIMEOUT`.
    #[allow(dead_code)] // host configuration API
    pub(crate) fn set_shortcut_sequence_timeout(&mut self, timeout: std::time::Duration) {
        self.shortcut_sequences.set_timeout(timeout);
    }

    /// The current half-entered timeout for two-stroke shortcuts (#3185).
    #[allow(dead_code)] // host introspection API
    pub(crate) fn shortcut_sequence_timeout(&self) -> std::time::Duration {
        self.shortcut_sequences.timeout()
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
                target: crate::view::ViewId(crate::shortcut_sequence::SHORTCUT_SEQUENCE_TARGET),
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

    /// Dispatches a soft-keyboard [`crate::platform::ImeAction`] independently of
    /// hardware Enter (#1316).
    ///
    /// Guards against active IME composition and recent IME commit suppression,
    /// preserves multiline newline insertion for `ImeAction::Default`, advances
    /// focus within declared scopes for `ImeAction::Next`, and submits the
    /// focused field once for `Go` / `Search` / `Send` / `Done` / single-line `Default`.
    #[allow(dead_code)]
    pub(crate) fn handle_ime_action(&mut self, action: crate::platform::ImeAction) -> bool {
        if self.ime_composing {
            return false;
        }
        if super::logical_events::ime_commit_recently_suppressed(
            self.last_ime_commit_at,
            std::time::Instant::now(),
        ) {
            self.last_ime_commit_at = None;
            return false;
        }
        self.last_ime_commit_at = None;
        let Some(id) = self.widgets.focused_text_field_id() else {
            return false;
        };
        let multiline = self.widgets.focused_text_area();
        if action.should_insert_newline(multiline, self.ime_composing) {
            if let Some((id, value)) = self.widgets.insert_text("\n") {
                self.notify_text_change(id, value);
            }
            return true;
        }
        if action.advances_focus() {
            let scopes = self.declared_focus_scopes();
            let moved = self.widgets.move_focus_with_scopes(false, &scopes);
            if moved {
                self.widgets.reset_caret_blink();
                self.notify_text_focus_transitions();
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            return moved;
        }
        if action.submits_form() || matches!(action, crate::platform::ImeAction::Default) {
            self.submit_text(id);
            return true;
        }
        false
    }

    pub(crate) fn type_ahead_selection_from_char(
        &mut self,
        ch: char,
        modifiers: KeyModifiers,
    ) -> bool {
        if let Some((target, value)) = self.widgets.type_ahead_selection_focus(
            ch,
            crate::wasm_time::Instant::now(),
            modifiers,
            crate::platform::DesktopPlatform::current(),
        ) {
            self.notify_selection_action(target, value);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            true
        } else {
            false
        }
    }

    pub(crate) fn dispatch_ame_event_keys(&mut self, event: &AmeEvent) {
        if self.handle_clipboard_event(event) || self.feed_key_sequences(event) {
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
            } if key == "Named(Enter)"
                && !self.ime_composing
                && !super::logical_events::ime_commit_recently_suppressed(
                    self.last_ime_commit_at,
                    std::time::Instant::now(),
                )
                && self.widgets.palette_focused() =>
            {
                self.last_ime_commit_at = None;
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
                if super::logical_events::ime_commit_recently_suppressed(
                    self.last_ime_commit_at,
                    std::time::Instant::now(),
                ) {
                    self.last_ime_commit_at = None;
                    return;
                }
                self.last_ime_commit_at = None;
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
                } else if self
                    .widgets
                    .scroll_page(&mut self.view_state, key == "Named(PageUp)")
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
                } else if let Some((target, action_id, value)) =
                    self.widgets
                        .nudge_focused_item(key, modifiers.shift, modifiers.alt)
                {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                    if let Some(window) = &self.window {
                        window.request_redraw();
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
                    if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowUp)") {
                        -1
                    } else {
                        1
                    },
                ) {
                    self.notify_select_change(id, value);
                } else if let Some((id, value)) = self.widgets.adjust_focused_slider(
                    if self.widgets.text_direction().is_rtl() {
                        match key.as_str() {
                            "Named(ArrowLeft)" => 1.0,
                            "Named(ArrowRight)" => -1.0,
                            _ => direction,
                        }
                    } else {
                        direction
                    },
                    modifiers.shift,
                ) {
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
                } else if let Some((id, value)) =
                    self.widgets.adjust_focused_stepper(direction as i32)
                {
                    self.notify_stepper_change(id, value);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && let Some((id, family)) =
                        self.widgets.adjust_focused_font_picker(direction as i32)
                {
                    self.notify_font_change(id, family);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((id, css)) = self
                        .widgets
                        .adjust_focused_gradient_picker(direction as i32, modifiers.shift)
                {
                    self.notify_gradient_change(id, css);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, json)) = {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    self.widgets
                        .adjust_focused_curve_editor(dx, dy, modifiers.shift)
                } {
                    self.notify_curve_change(id, json);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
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
                    self.notify_color_change(id, color.clone());
                    self.notify_color_release(id, color);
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
                    let moved = self
                        .widgets
                        .move_focus_direction_with_scopes(dx, dy, &scopes);
                    let scrolled = !moved
                        && dy != 0
                        && self.widgets.scroll_focused_virtual_neighbor(
                            dy,
                            *modifiers,
                            crate::platform::DesktopPlatform::current(),
                        );
                    if moved {
                        self.widgets.reset_caret_blink();
                        self.notify_text_focus_transitions();
                        if self.widgets.has_text_focus() {
                            self.caret_blink_due = Some(
                                Instant::now()
                                    + Duration::from_millis(
                                        crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                                    ),
                            );
                        }
                        self.text_selection.selecting_text = false;
                    }
                    if (moved || scrolled)
                        && let Some(window) = self.window.clone()
                    {
                        if moved {
                            self.sync_ime_cursor_area(&window);
                        }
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
                if let Some(ch) = key.chars().next() {
                    self.type_ahead_selection_from_char(ch, *modifiers);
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
                if !self.ime_composing
                    && let Some((id, value)) = self.widgets.edit_key(key, *modifiers)
                {
                    if matches!(key.as_str(), "Named(Backspace)" | "Named(Delete)") {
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
                    } else {
                        self.notify_text_change(id, value);
                    }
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
                let is_select_all = crate::platform::DesktopPlatform::current()
                    .is_primary_modifier(*modifiers)
                    && key.eq_ignore_ascii_case("a");
                if !self.ime_composing
                    && (is_select_all
                        || matches!(
                            key.as_str(),
                            "Named(ArrowLeft)"
                                | "Named(ArrowRight)"
                                | "Named(ArrowUp)"
                                | "Named(ArrowDown)"
                                | "Named(Home)"
                                | "Named(End)"
                                | "Named(PageUp)"
                                | "Named(PageDown)"
                        ))
                    && let Some(window) = self.window.clone()
                {
                    self.widgets.reset_caret_blink();
                    if is_select_all {
                        self.widgets.invalidate_paint_cache();
                    }
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            event => self.handle_focus_and_gesture_event(event),
        }
    }
}

#[cfg(test)]
#[path = "event_keys_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "event_keys_shortcut_tests.rs"]
mod shortcut_tests;
