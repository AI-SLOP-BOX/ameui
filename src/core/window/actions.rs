use super::clipboard::{ClipboardCommand, SystemClipboard, clipboard_command};
use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn deliver_unconsumed_gesture(&mut self, event: &AmeEvent) {
        self.app.on_event(event);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Left/Right fold toggles for Table rows with a disclosure button.
    /// A Table row rendered with `fold_action` carries a small "⌄"/"›" button
    /// in its first cell; the row itself is focusable (SelectionItem focus push).
    /// Pressing Left/Right on a focused fold row fires the sibling disclosure.
    pub(crate) fn focused_table_fold_action(
        &mut self,
        key: &str,
    ) -> Option<(crate::view::ViewId, String, String)> {
        let focused = self.widgets.focused_selection_bounds()?.0;
        let tree = self.last_view_tree.as_ref()?;
        let selected = tree.node(focused)?;
        let crate::view::ViewKind::SelectionItem { key: row_key, .. } = &selected.kind else {
            return None;
        };
        let expected_label = match key {
            "Named(ArrowRight)" => "›",
            "Named(ArrowLeft)" => "⌄",
            _ => return None,
        };
        // Table rows carry the disclosure inside the focused subtree
        // (h_stack of the first cell), unlike Tree rows where it is a
        // sibling of the label button. Prefer the inner lookup; fall back
        // to the sibling walk for completeness.
        let inner =
            crate::core::window::find_tree_disclosure(tree.node(focused)?, row_key, expected_label);
        if let Some((target, action_id)) = inner {
            return Some((target, action_id, row_key.clone()));
        }
        let (contains_focus, disclosure) = crate::core::window::find_tree_disclosure_for_focus(
            &tree.root,
            focused,
            row_key,
            expected_label,
        );
        if !contains_focus {
            return None;
        }
        let (target, action_id) = disclosure?;
        Some((target, action_id, row_key.clone()))
    }

    pub(crate) fn focused_tree_disclosure_action(
        &mut self,
        key: &str,
    ) -> Option<(crate::view::ViewId, String, String)> {
        let focused = self.widgets.focused_button_bounds()?.0;
        let tree = self.last_view_tree.as_ref()?;
        let selected = tree.node(focused)?;
        let crate::view::ViewKind::Button {
            selection_group: Some(_),
            selection_key: Some(row_key),
            ..
        } = &selected.kind
        else {
            return None;
        };
        let expected_label = match key {
            "Named(ArrowRight)" => "›",
            "Named(ArrowLeft)" => "⌄",
            _ => return None,
        };
        let (contains_focus, disclosure) =
            find_tree_disclosure_for_focus(&tree.root, focused, row_key, expected_label);
        if !contains_focus {
            return None;
        }
        let (target, action_id) = disclosure?;
        Some((target, action_id, row_key.clone()))
    }

    pub(crate) fn notify_selection_action(
        &mut self,
        target: crate::view::ViewId,
        value: event::ActionValue,
    ) {
        let action_id = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(target))
            .and_then(|node| match &node.kind {
                crate::view::ViewKind::Button {
                    action_id: Some(action_id),
                    ..
                } => Some(action_id.clone()),
                crate::view::ViewKind::SelectionItem { action_id, .. } => Some(action_id.clone()),
                _ => None,
            });
        if let Some(action_id) = action_id {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: Some(value),
            });
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    pub(crate) fn handle_clipboard_event(&mut self, event: &AmeEvent) -> bool {
        if self.ime_composing {
            return false;
        }
        let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        else {
            return false;
        };
        self.handle_clipboard_shortcut(key, *modifiers)
    }

    pub(crate) fn handle_accessibility_action(&mut self, request: accesskit::ActionRequest) {
        use accesskit::{Action, ActionData};
        if self.handle_canvas_accessibility_action(&request) {
            return;
        }
        if request.target.0 & (1_u64 << 63) != 0 {
            let Some(raw_id) = (request.target.0 & !(1_u64 << 63)).checked_sub(1) else {
                return;
            };
            if request.action == Action::Click
                && self
                    .widgets
                    .toggle_password_reveal_for(crate::view::ViewId(raw_id))
                && let Some(window) = &self.window
            {
                window.request_redraw();
            }
            return;
        }
        let Some(raw_id) = request.target.0.checked_sub(1) else {
            return;
        };
        let id = crate::view::ViewId(raw_id);
        let kind = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        let Some(kind) = kind else {
            return;
        };
        match request.action {
            Action::Focus => {
                if self.widgets.focus_accessibility_node(id)
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            Action::Click => {
                if let Some((x, y)) = self.widgets.accessibility_node_center(id) {
                    match kind {
                        crate::view::ViewKind::Button { .. }
                        | crate::view::ViewKind::Checkbox { .. }
                        | crate::view::ViewKind::AccessibleHitArea { .. } => {
                            self.activate_control(id, x, y)
                        }
                        crate::view::ViewKind::Select { .. } => {
                            let (changed, value) = self.widgets.activate_select_at(x, y);
                            if let Some((target, value)) = value {
                                self.notify_select_change(target, value);
                            }
                            if changed && let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target: id,
                                action_id,
                                value: Some(crate::event::ActionValue::Text(key)),
                            })
                        }
                        _ => {}
                    }
                }
            }
            Action::Increment | Action::Decrement => {
                if let crate::view::ViewKind::Slider {
                    value, min, max, ..
                } = kind
                {
                    let direction = if request.action == Action::Increment {
                        1.0
                    } else {
                        -1.0
                    };
                    if !value.is_finite() || !min.is_finite() || !max.is_finite() {
                        return;
                    }
                    let (lo, hi) = (min.min(max), min.max(max));
                    let step = ((hi - lo) / 100.0).max(f32::EPSILON);
                    let next = (value + direction * step).clamp(lo, hi);
                    self.notify_slider_change(id, next);
                    self.notify_slider_release(id, next);
                }
            }
            Action::SetValue => {
                if let Some(ActionData::Value(text)) = request.data {
                    self.widgets.focus_accessibility_node(id);
                    self.notify_text_change(id, text.into_string());
                    self.ime_composing = false;
                    self.widgets.cancel_preedit();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_clipboard_shortcut(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let Some(command) =
            clipboard_command(key, modifiers, crate::platform::DesktopPlatform::current())
        else {
            return false;
        };
        if !self.widgets.has_text_focus() {
            return false;
        }
        if matches!(command, ClipboardCommand::Copy | ClipboardCommand::Cut)
            && self.widgets.focused_field_is_password()
        {
            // Password values stay out of the system clipboard even when a
            // selection exists; paste remains available for password managers.
            return true;
        }
        match command {
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                let Some(text) = self.widgets.selected_text() else {
                    return true;
                };
                if let Err(message) = self.clipboard_set_text(text) {
                    self.app.on_event(&AmeEvent::ClipboardFailed {
                        operation: if command == ClipboardCommand::Copy {
                            ClipboardOperation::Copy
                        } else {
                            ClipboardOperation::Cut
                        },
                        message,
                    });
                    return true;
                }
                if command == ClipboardCommand::Cut
                    && let Some((id, value)) = self.widgets.delete_selection()
                {
                    self.notify_text_change(id, value);
                }
            }
            ClipboardCommand::Paste => match self.clipboard_get_text() {
                Ok(Some(text)) => {
                    // REQ-500: clamp before the text is copied into the field so a
                    // hostile clipboard cannot force an unbounded allocation.
                    let (kept, _) = crate::cap_policy::clamp_paste_text(&text);
                    if let Some(message) = crate::cap_policy::paste_clamp_diagnostic(&text, kept) {
                        self.app.on_event(&AmeEvent::ClipboardFailed {
                            operation: ClipboardOperation::Paste,
                            message,
                        });
                    }
                    if let Some((id, value)) = self.widgets.insert_text(kept) {
                        self.notify_text_change(id, value);
                    }
                }
                Ok(None) => {}
                Err(message) => self.app.on_event(&AmeEvent::ClipboardFailed {
                    operation: ClipboardOperation::Paste,
                    message,
                }),
            },
        }
        true
    }

    pub(crate) fn clipboard_set_text(&mut self, text: String) -> Result<(), String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .set_text(text)
    }

    pub(crate) fn clipboard_get_text(&mut self) -> Result<Option<String>, String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .get_text()
    }

    fn debounce_ms_for_node(&self, id: crate::view::ViewId) -> Option<u32> {
        self.last_view_tree.as_ref().and_then(|tree| {
            tree.node(id).and_then(|node| match &node.kind {
                crate::view::ViewKind::TextField { debounce_ms, .. } => *debounce_ms,
                _ => None,
            })
        })
    }

    /// Direct action dispatch for a text change; runs immediately unless the
    /// owning field declared `debounce_ms`. Call sites use `notify_text_change`
    /// which hands off here.
    pub(crate) fn dispatch_text_change(&mut self, id: crate::view::ViewId, value: String) {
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
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Fires any due (quiet-window-expired) debounced text changes.
    /// Returns true when at least one change was dispatched.
    pub(crate) fn flush_debounced_text_changes(&mut self, now: crate::wasm_time::Instant) -> bool {
        let due: Vec<crate::view::ViewId> = self
            .text_change_debounces
            .iter()
            .filter(|(_, (due, _))| *due <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in &due {
            let (_, value) = self.text_change_debounces.remove(id).unwrap_or_else(|| {
                // Node may have left the tree; an empty value is still harmless.
                (now, String::new())
            });
            self.dispatch_text_change(*id, value);
        }
        self.debounce_due = self
            .text_change_debounces
            .values()
            .map(|(due, _)| *due)
            .min();
        !due.is_empty()
    }

    pub(crate) fn notify_text_change(&mut self, id: crate::view::ViewId, value: String) {
        if let Some(ms) = self.debounce_ms_for_node(id).filter(|ms| *ms > 0) {
            let due = crate::wasm_time::Instant::now() + std::time::Duration::from_millis(u64::from(ms));
            self.text_change_debounces.insert(id, (due, value));
            self.debounce_due = Some(due);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return;
        }
        self.dispatch_text_change(id, value);
    }

    pub(crate) fn notify_stepper_change(&mut self, id: crate::view::ViewId, value: f32) {
        self.actions.invoke_stepper_change(id, value);
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::StepperChange,
                Some(event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_pagination_change(&mut self, id: crate::view::ViewId, page: i64) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::PaginationChange,
                Some(event::ActionValue::Number(page as f64)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_date_change(&mut self, id: crate::view::ViewId, date: String) {
        self.actions.invoke_date_change(id, date.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::DateChange,
                Some(event::ActionValue::Text(date)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_color_change(&mut self, id: crate::view::ViewId, color: String) {
        self.actions.invoke_color_change(id, color.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::ColorChange,
                Some(event::ActionValue::Text(color)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers the one-per-gesture slider commit (drag release or keyboard
    /// step) to the host's Rust callback. The binding update path is not
    /// re-fired: every intermediate value already updated the binding.
    pub(crate) fn notify_slider_release(&mut self, id: crate::view::ViewId, value: f32) {
        let key = format!("slider:{}", id.0);
        self.slider_undo_coalescer.update(&key, value);
        if self.slider_undo_coalescer.is_dragging(&key) {
            let _ = self.slider_undo_coalescer.end_drag(&key);
            let _ = self.slider_undo_coalescer.take_entries();
        }
        self.actions.invoke_slider_release(id, value);
    }

    /// Fires text-field `on_focus_change` callbacks when the focused field
    /// changed since the previous event, covering click, keyboard, and
    /// tree-removal transitions.
    pub(crate) fn notify_text_focus_transitions(&mut self) {
        let current = self.widgets.focused_text_field_identity().cloned();
        if current == self.last_focused_text {
            return;
        }
        if let Some(previous) = self.last_focused_text.take()
            && let Some(id) = self.widgets.text_field_id_for_identity(&previous)
        {
            self.actions.invoke_text_focus_change(id, false);
        }
        if let Some(identity) = current
            && let Some(id) = self.widgets.text_field_id_for_identity(&identity)
        {
            self.actions.invoke_text_focus_change(id, true);
            self.last_focused_text = Some(identity);
        }
    }

    /// Delivers a timeline scrub to the Rust callback and the language-neutral
    /// action path; implicit binding actions update the Float playhead state.
    pub(crate) fn notify_timeline_scrub(&mut self, id: crate::view::ViewId, time: f64) {
        self.actions.invoke_timeline_scrub(id, time);
        self.dispatch_timeline_action(id, event::TimelineInput::Scrub(time));
    }

    /// Delivers timeline navigation (zoom and pan offset) to attached Rust callbacks.
    pub(crate) fn notify_timeline_navigation(
        &mut self,
        id: crate::view::ViewId,
        zoom: f32,
        offset: f64,
    ) {
        self.actions.invoke_timeline_zoom(id, zoom);
        self.actions.invoke_timeline_pan(id, offset);
        self.actions.invoke_timeline_navigation(id, zoom, offset);
        self.dispatch_timeline_action(id, event::TimelineInput::Navigate { zoom, offset });
    }

    /// Delivers a marker flag drag to the host's `on_marker_move` callback.
    pub(crate) fn notify_timeline_marker_move(
        &mut self,
        id: crate::view::ViewId,
        index: usize,
        time: f64,
    ) {
        self.actions.invoke_timeline_marker_move(id, index, time);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerMove { index, time });
    }

    /// Delivers a ruler double-click add request to the host's `on_marker_add`.
    pub(crate) fn notify_timeline_marker_add(&mut self, id: crate::view::ViewId, time: f64) {
        self.actions.invoke_timeline_marker_add(id, time);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerAdd(time));
    }

    /// Delivers a marker flag double-click delete request to `on_marker_delete`.
    pub(crate) fn notify_timeline_marker_delete(&mut self, id: crate::view::ViewId, index: usize) {
        self.actions.invoke_timeline_marker_delete(id, index);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerDelete(index));
    }

    /// Delivers a loop region drag (resize or move) to `on_loop_region_change`.
    pub(crate) fn notify_timeline_loop_change(
        &mut self,
        id: crate::view::ViewId,
        start: f64,
        end: f64,
    ) {
        self.actions.invoke_timeline_loop_change(id, start, end);
        self.dispatch_timeline_action(id, event::TimelineInput::LoopChange { start, end });
    }

    /// Delivers a selection range drag (resize or move) to `on_selection_change`.
    pub(crate) fn notify_timeline_selection_change(
        &mut self,
        id: crate::view::ViewId,
        start: f64,
        end: f64,
    ) {
        self.actions
            .invoke_timeline_selection_change(id, start, end);
        self.dispatch_timeline_action(id, event::TimelineInput::SelectionChange { start, end });
    }

    fn dispatch_timeline_action(&mut self, id: crate::view::ViewId, input: event::TimelineInput) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::timeline_action_invoked(tree, id, input)
        }) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_slider_change(&mut self, id: crate::view::ViewId, value: f32) {
        let key = format!("slider:{}", id.0);
        if !self.slider_undo_coalescer.is_dragging(&key) {
            self.slider_undo_coalescer.begin_drag(key.clone());
        }
        self.slider_undo_coalescer.update(&key, value);
        self.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SliderChange,
                Some(event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_table_column_width_change(
        &mut self,
        id: crate::view::ViewId,
        column: u32,
        width: f32,
    ) {
        self.widgets.invalidate_paint_cache();
        self.app.on_event(&AmeEvent::TableColumnWidthChanged {
            target: id,
            column,
            width,
        });
    }

    pub(crate) fn notify_split_pane_change(&mut self, id: crate::view::ViewId, ratio: f32) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_split_pane_change(id, ratio);
        self.app
            .on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SplitPaneChange,
                Some(event::ActionValue::Number(f64::from(ratio))),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Dispatches queued hover enter/exit actions to the app.
    pub(crate) fn notify_hover_actions(&mut self) {
        for (target, action_id) in self.widgets.take_hover_actions() {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
    }

    pub(crate) fn notify_named_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Text(payload)),
        });
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_drop_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
        position: event::DropPosition,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Drop { payload, position }),
        });
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_select_change(&mut self, id: crate::view::ViewId, value: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_select_change(id, value.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SelectChange,
                Some(event::ActionValue::Text(value)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a curve edit to `on_change` and the declared action as the
    /// canonical JSON points string.
    pub(crate) fn notify_curve_change(&mut self, id: crate::view::ViewId, json: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_curve_change(id, json.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::CurveChange,
                Some(event::ActionValue::Text(json)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a gradient edit to `on_change` and the declared action as
    /// the canonical CSS string.
    pub(crate) fn notify_gradient_change(&mut self, id: crate::view::ViewId, css: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_gradient_change(id, css.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::GradientChange,
                Some(event::ActionValue::Text(css)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a chosen font family to `on_change` and the declared action.
    pub(crate) fn notify_font_change(&mut self, id: crate::view::ViewId, family: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_font_change(id, family.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::FontChange,
                Some(event::ActionValue::Text(family)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a command palette query edit to the host's `on_query` callback.
    pub(crate) fn notify_palette_query(&mut self, id: crate::view::ViewId, query: String) {
        self.actions.invoke_palette_query(id, query);
    }

    /// Reads the focused palette's query and delivers it to `on_query`.
    pub(crate) fn deliver_palette_query(&mut self) {
        if let Some((id, query)) = self.widgets.focused_palette_query(&mut self.view_state) {
            self.notify_palette_query(id, query);
        }
    }

    /// Delivers a chosen command to `on_change` and the declared action with
    /// the command's stable id as the text value.
    pub(crate) fn notify_palette_selection(&mut self, id: crate::view::ViewId, command_id: String) {
        self.widgets.invalidate_paint_cache();
        self.actions
            .invoke_palette_selection(id, command_id.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::CommandSelect,
                Some(event::ActionValue::Text(command_id)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn submit_text(&mut self, id: crate::view::ViewId) {
        self.actions.invoke_text_submit(id);
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextSubmit,
                self.widgets
                    .focused_text_value()
                    .map(event::ActionValue::Text),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
