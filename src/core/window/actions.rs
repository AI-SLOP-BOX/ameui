use super::clipboard::{ClipboardCommand, SystemClipboard, clipboard_command};
use super::*;

#[path = "widget_notifications.rs"]
mod widget_notifications;

impl<A: App> AmeApplication<A> {
    pub(crate) fn deliver_unconsumed_gesture(&mut self, event: &AmeEvent) {
        self.app.on_event(event);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Left/Right fold toggles for Table rows with a disclosure button.
    /// A Table row rendered with `fold_action` carries a small "v"/"›" button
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
            "Named(ArrowLeft)" => "v",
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
            "Named(ArrowLeft)" => "v",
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
        if request.target_node.0 & (1_u64 << 63) != 0 {
            if let Some(target) =
                crate::widgets::accessibility::decode_synthetic_accessibility_target(
                    request.target_node,
                )
            {
                self.handle_synthetic_accessibility_action(target, &request);
                return;
            }
            let Some(raw_id) = (request.target_node.0 & !(1_u64 << 63)).checked_sub(1) else {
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
        let Some((id, kind)) = self.last_view_tree.as_ref().and_then(|tree| {
            find_view_by_stable_a11y_id(&tree.root, request.target_node)
                .map(|node| (node.id, node.kind.clone()))
        }) else {
            return;
        };
        match request.action {
            Action::Focus => {
                if self.widgets.focus_accessibility_node(id) {
                    self.ime_composing = false;
                    self.last_ime_commit_at = None;
                    self.widgets.cancel_preedit();
                    self.release_canvas_focus();
                    self.notify_text_focus_transitions();
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            Action::Click => {
                if let Some((x, y)) = self.widgets.accessibility_node_center(id) {
                    match kind {
                        crate::view::ViewKind::Button {
                            disabled: false, ..
                        }
                        | crate::view::ViewKind::Checkbox {
                            disabled: false, ..
                        }
                        | crate::view::ViewKind::Switch {
                            disabled: false, ..
                        }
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
                self.handle_accessibility_step(id, kind, request.action == Action::Increment);
            }
            Action::SetValue => {
                let editable = matches!(
                    kind,
                    crate::view::ViewKind::TextField {
                        disabled: false,
                        read_only: false,
                        ..
                    } | crate::view::ViewKind::TextArea {
                        read_only: false,
                        ..
                    }
                );
                if editable
                    && let Some(ActionData::Value(text)) = request.data
                    && self.widgets.focus_accessibility_node(id)
                {
                    self.ime_composing = false;
                    self.last_ime_commit_at = None;
                    self.release_canvas_focus();
                    self.notify_text_focus_transitions();
                    let host_undo = self.app.integrates_text_edit_undo();
                    self.widgets.set_host_text_undo_enabled(host_undo);
                    let raw = text.into_string();
                    if let Some((id, value)) = self.widgets.replace_focused_text(&raw) {
                        self.notify_text_change(id, value);
                    }
                    let _ = self.widgets.select_search_clear_preedit();
                    let _ = self.widgets.palette_clear_preedit();
                    self.widgets.cancel_preedit();
                    self.widgets.reset_caret_blink();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            Action::Expand | Action::Collapse => {
                let expanding = request.action == Action::Expand;
                if let Some((target, action_id, value)) =
                    self.accessibility_disclosure_target(id, expanding)
                {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(crate::event::ActionValue::Text(value)),
                    });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            Action::CustomAction => {
                if let Some(ActionData::CustomAction(index)) = request.data
                    && let Some(node) = self.last_view_tree.as_ref().and_then(|tree| tree.node(id))
                    && let Some(custom) = node
                        .accessibility
                        .as_ref()
                        .and_then(|props| props.custom_actions.get(index.max(0) as usize))
                {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target: id,
                        action_id: custom.action_id.clone(),
                        value: None,
                    });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_synthetic_accessibility_action(
        &mut self,
        target: crate::widgets::accessibility::SyntheticAccessibilityTarget,
        request: &accesskit::ActionRequest,
    ) {
        use crate::widgets::accessibility::SyntheticAccessibilityTarget as Target;
        let mut redraw = false;
        match target {
            Target::SelectOption {
                view_id,
                option_index,
            } => match request.action {
                accesskit::Action::Click => {
                    if let Some((id, value)) =
                        self.widgets.commit_select_option(view_id, option_index)
                    {
                        self.notify_select_change(id, value);
                        redraw = true;
                    }
                }
                accesskit::Action::Focus => {
                    redraw = self.widgets.focus_accessibility_node(view_id);
                }
                _ => {}
            },
            Target::PaletteQuery { view_id } => match request.action {
                accesskit::Action::Focus => {
                    redraw = self.widgets.focus_palette_by_id(view_id);
                    if redraw {
                        self.widgets.reset_caret_blink();
                    }
                }
                accesskit::Action::SetValue => {
                    if let Some(accesskit::ActionData::Value(text)) = request.data.as_ref() {
                        let raw = text.to_string();
                        if self
                            .widgets
                            .palette_set_query(&mut self.view_state, view_id, &raw)
                        {
                            self.deliver_palette_query();
                            redraw = true;
                        }
                    }
                }
                _ => {}
            },
            Target::PaletteCommand { view_id, row_index } => match request.action {
                accesskit::Action::Click => {
                    if let Some((id, command_id)) =
                        self.widgets
                            .palette_activate_row(&mut self.view_state, view_id, row_index)
                    {
                        self.notify_palette_selection(id, command_id);
                        redraw = true;
                    }
                }
                accesskit::Action::Focus => {
                    redraw = self.widgets.focus_palette_by_id(view_id);
                }
                _ => {}
            },
        }
        if (redraw || request.action == accesskit::Action::Focus)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }

    fn accessibility_disclosure_target(
        &self,
        target_id: crate::view::ViewId,
        expanding: bool,
    ) -> Option<(crate::view::ViewId, String, String)> {
        let tree = self.last_view_tree.as_ref()?;
        let node = tree.node(target_id)?;
        let key = match &node.kind {
            crate::view::ViewKind::Button {
                action_value: Some(value),
                ..
            } => value.clone(),
            crate::view::ViewKind::SelectionItem { key, .. } => key.clone(),
            _ => return None,
        };
        let expected = if expanding { "›" } else { "v" };
        let (target, action_id) = super::find_tree_disclosure(&tree.root, &key, expected)?;
        Some((target, action_id, key))
    }

    pub(crate) fn handle_clipboard_shortcut(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let Some(command) =
            clipboard_command(key, modifiers, crate::platform::DesktopPlatform::current())
        else {
            return false;
        };
        if !self.widgets.has_clipboard_target() {
            return false;
        }
        if matches!(command, ClipboardCommand::Copy | ClipboardCommand::Cut)
            && (self.widgets.searchable_select_open()
                || self.widgets.palette_focused()
                || !self.widgets.has_text_focus())
        {
            return true;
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
                    if self.widgets.searchable_select_open() {
                        let _ = self.widgets.select_search_append(kept);
                    } else if self.widgets.palette_focused() {
                        if self.widgets.palette_append_text(&mut self.view_state, kept) {
                            self.deliver_palette_query();
                        }
                    } else if let Some((id, value)) = self.widgets.insert_text(kept) {
                        self.notify_text_change(id, value);
                    }
                    self.ime_composing = false;
                    let _ = self.widgets.select_search_clear_preedit();
                    let _ = self.widgets.palette_clear_preedit();
                    self.widgets.cancel_preedit();
                    self.widgets.reset_caret_blink();
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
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
        self.flush_text_edit_records();
        self.actions.invoke_text_change(id, value.clone());
        self.app
            .on_event(&AmeEvent::TextFieldChanged(id, value.clone()));
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextChange,
                Some(event::ActionValue::Text(value)),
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

    /// Delivers a discrete text change (IME commit, Backspace/Delete) immediately,
    /// discarding any stale pending debounce for the same field so the next redraw
    /// does not revert the field via `synchronize_controlled_value`.
    pub(crate) fn dispatch_text_change_immediate(
        &mut self,
        id: crate::view::ViewId,
        value: String,
    ) {
        self.text_change_debounces.remove(&id);
        self.debounce_due = self
            .text_change_debounces
            .values()
            .map(|(due, _)| *due)
            .min();
        self.dispatch_text_change(id, value);
    }

    fn flush_text_edit_records(&mut self) {
        for record in self.widgets.take_text_edit_records() {
            self.app.on_text_edit_commit(record);
        }
    }

    pub(crate) fn notify_text_change(&mut self, id: crate::view::ViewId, value: String) {
        self.flush_text_edit_records();
        if let Some(ms) = self.debounce_ms_for_node(id).filter(|ms| *ms > 0) {
            let due =
                crate::wasm_time::Instant::now() + std::time::Duration::from_millis(u64::from(ms));
            self.text_change_debounces.insert(id, (due, value));
            self.debounce_due = self
                .text_change_debounces
                .values()
                .map(|(due, _)| *due)
                .min();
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
        let key = format!("color:{}", id.0);
        if !self.color_undo_coalescer.is_dragging(&key) {
            self.color_undo_coalescer.begin_drag(key.clone());
        }
        self.color_undo_coalescer.update(&key, color.clone());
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

    /// Delivers the one-per-gesture color commit (drag release or keyboard
    /// step) to the host's Rust callback. The binding update path is not
    /// re-fired: every intermediate color already updated the binding.
    pub(crate) fn notify_color_release(&mut self, id: crate::view::ViewId, color: String) {
        let key = format!("color:{}", id.0);
        self.color_undo_coalescer.update(&key, color.clone());
        if self.color_undo_coalescer.is_dragging(&key) {
            let _ = self.color_undo_coalescer.end_drag(&key);
            let _ = self.color_undo_coalescer.take_entries();
        }
        self.actions.invoke_color_release(id, color);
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
}

pub(super) fn find_view_by_stable_a11y_id(
    node: &crate::view::ViewNode,
    target: accesskit::NodeId,
) -> Option<&crate::view::ViewNode> {
    if crate::widgets::accessibility::stable_accesskit_id(&node.identity) == target {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_view_by_stable_a11y_id(child, target))
}
