use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn handle_accessibility_action(&mut self, request: accesskit::ActionRequest) {
        use accesskit::{Action, ActionData};
        if let Some(target) = self
            .runtime
            .widgets
            .context_menu_accessibility_target(request.target)
        {
            let (handled, action) = self
                .runtime
                .widgets
                .handle_context_menu_accessibility_action(&target, request.action);
            if let Some((target, action_id)) = action {
                self.app.on_event(&AmeEvent::ActionInvoked {
                    target,
                    action_id,
                    value: None,
                });
            }
            if handled && let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            if handled {
                return;
            }
        }
        let Some(raw_id) = request.target.0.checked_sub(1) else {
            return;
        };
        let id = crate::view::ViewId(raw_id);
        let kind = self
            .runtime
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        let Some(kind) = kind else {
            return;
        };
        if matches!(request.action, Action::Expand | Action::Collapse) {
            let Some(tree) = self.runtime.last_view_tree.as_ref() else {
                return;
            };
            let Some(tree_item) = tree.node(id) else {
                return;
            };
            let Some(properties) = tree_item.accessibility.as_ref() else {
                return;
            };
            if properties.role != Some(crate::view::AccessibilityRole::TreeItem)
                || properties.expanded != Some(request.action == Action::Collapse)
            {
                return;
            }
            fn first_button(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
                if matches!(node.kind, crate::view::ViewKind::Button { .. }) {
                    return Some(node.id);
                }
                node.children.iter().find_map(first_button)
            }
            if let Some(button_id) = first_button(tree_item)
                && let Some((x, y)) = self.runtime.widgets.accessibility_node_center(button_id)
            {
                self.activate_control(button_id, x, y);
            }
            return;
        }
        match request.action {
            Action::Focus => {
                if self.runtime.widgets.focus_accessibility_node(id) {
                    self.notify_focus_actions();
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            Action::Click => {
                if let Some((x, y)) = self.runtime.widgets.accessibility_node_center(id) {
                    match kind {
                        crate::view::ViewKind::Button { .. }
                        | crate::view::ViewKind::ActionCard { .. }
                        | crate::view::ViewKind::ActionArea { .. }
                        | crate::view::ViewKind::Checkbox { .. } => self.activate_control(id, x, y),
                        crate::view::ViewKind::Select { .. } => {
                            let (changed, value) = self.runtime.widgets.activate_select_at(x, y);
                            if let Some((target, value)) = value {
                                self.notify_select_change(target, value);
                            }
                            if changed && let Some(window) = &self.runtime.window {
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
                        crate::view::ViewKind::RadioButton {
                            action_id,
                            group,
                            key,
                            disabled: false,
                            ..
                        } => {
                            if let Some((target, value)) =
                                self.runtime.widgets.selection_action_for_data_mode(
                                    id,
                                    group,
                                    key,
                                    KeyModifiers::default(),
                                    crate::platform::DesktopPlatform::current(),
                                    true,
                                )
                            {
                                self.app.on_event(&AmeEvent::ActionInvoked {
                                    target,
                                    action_id,
                                    value: Some(value),
                                });
                            }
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
                    let step = ((max - min) / 100.0).max(f32::EPSILON);
                    self.notify_slider_change(id, (value + direction * step).clamp(min, max));
                }
            }
            Action::SetValue => {
                if matches!(
                    &kind,
                    crate::view::ViewKind::TextField { .. }
                        | crate::view::ViewKind::TextArea { .. }
                ) && let Some(ActionData::Value(text)) = request.data
                {
                    self.runtime.widgets.focus_accessibility_node(id);
                    self.notify_focus_actions();
                    if self
                        .runtime
                        .widgets
                        .set_accessibility_text_value(id, &text.into_string())
                    {
                        let value = self
                            .runtime
                            .widgets
                            .focused_text_value()
                            .unwrap_or_default();
                        self.notify_text_change(id, value);
                        self.runtime.ime_composing = false;
                        self.runtime.widgets.cancel_preedit();
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                }
            }
            Action::SetTextSelection => {
                if matches!(
                    kind,
                    crate::view::ViewKind::TextField { .. }
                        | crate::view::ViewKind::TextArea { .. }
                ) && let Some(ActionData::SetTextSelection(selection)) = request.data
                    && selection.anchor.node
                        == crate::widgets::WidgetRenderer::accessibility_text_run_id(id)
                    && selection.focus.node
                        == crate::widgets::WidgetRenderer::accessibility_text_run_id(id)
                    && self.runtime.widgets.set_accessibility_text_selection(
                        id,
                        selection.anchor.character_index,
                        selection.focus.character_index,
                    )
                {
                    self.notify_focus_actions();
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}
