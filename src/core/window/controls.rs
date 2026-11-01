use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn activate_control(&mut self, id: crate::view::ViewId, x: f64, y: f64) {
        let dispatch_started = Instant::now();
        let kind = self
            .runtime
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        if matches!(
            kind.as_ref(),
            Some(crate::view::ViewKind::Button {
                disabled: false,
                loading: false,
                ..
            })
        ) && !self.runtime.widgets.begin_button_action(id)
        {
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            return;
        }
        match kind {
            // Loading buttons are intentionally inert until the host clears
            // their busy state, including activation paths outside hit tests.
            Some(crate::view::ViewKind::Button { disabled: true, .. })
            | Some(crate::view::ViewKind::Button { loading: true, .. }) => {}
            Some(crate::view::ViewKind::Checkbox { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::RadioButton { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::RadioButton {
                group,
                key,
                action_id,
                ..
            }) => {
                if let Some((target, value)) = self.runtime.widgets.selection_action_for_data_mode(
                    id,
                    group,
                    key,
                    self.runtime.modifiers,
                    crate::platform::DesktopPlatform::current(),
                    true,
                ) {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                }
            }
            Some(crate::view::ViewKind::SelectionItem {
                group,
                key,
                action_id,
                ..
            }) => {
                if let Some((target, value)) = self.runtime.widgets.selection_action_for_data(
                    id,
                    group,
                    key,
                    self.runtime.modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                }
            }
            Some(crate::view::ViewKind::Button {
                selection_group: Some(_),
                action_id: Some(action_id),
                ..
            }) => {
                if let Some((target, value)) = self.runtime.widgets.selection_action_for(
                    id,
                    self.runtime.modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                }
            }
            Some(crate::view::ViewKind::Button { .. }) => {
                let action_value = self
                    .runtime
                    .last_view_tree
                    .as_ref()
                    .and_then(|tree| tree.node(id))
                    .and_then(|node| {
                        if let crate::view::ViewKind::Button { action_value, .. } = &node.kind {
                            action_value.clone().map(event::ActionValue::Text)
                        } else {
                            None
                        }
                    });
                self.runtime.actions.invoke(id, PressEvent { x, y });
                self.app.on_event(&AmeEvent::ButtonClicked(id));
                if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(tree, id, event::ActionKind::ButtonPress, action_value)
                }) {
                    self.app.on_event(&action);
                }
            }
            Some(crate::view::ViewKind::ActionCard { action_id, .. }) => {
                self.app.on_event(&AmeEvent::ActionInvoked {
                    target: id,
                    action_id,
                    value: None,
                });
            }
            Some(crate::view::ViewKind::ActionArea { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::ActionArea { action_id, .. }) => {
                self.app.on_event(&AmeEvent::ActionInvoked {
                    target: id,
                    action_id,
                    value: None,
                });
            }
            Some(crate::view::ViewKind::Checkbox {
                checked,
                indeterminate,
                ..
            }) => {
                let next = if indeterminate { true } else { !checked };
                self.runtime.actions.invoke_checkbox_change(id, next);
                self.app.on_event(&AmeEvent::CheckboxChanged {
                    target: id,
                    checked: next,
                });
                if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(
                        tree,
                        id,
                        event::ActionKind::CheckboxChange,
                        Some(event::ActionValue::Checked(next)),
                    )
                }) {
                    self.app.on_event(&action);
                }
            }
            _ => {}
        }
        let dispatch_ms = dispatch_started.elapsed().as_secs_f64() * 1000.0;
        if dispatch_ms >= 20.0 && std::env::var_os("AME_UI_DIAGNOSTICS").is_some() {
            eprintln!(
                "Ame UI slow click dispatch: {dispatch_ms:.1}ms (view {})",
                id.0
            );
        }
    }

    pub(super) fn activate_overlay_dismiss(&mut self, id: crate::view::ViewId) {
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(tree, id, event::ActionKind::OverlayDismiss, None)
        }) {
            self.app.on_event(&action);
        }
    }

    pub(super) fn activate_focused_control_for_key(
        &mut self,
        key: &str,
        pressed: bool,
        repeat: bool,
        ime_composing: bool,
    ) -> bool {
        if !pressed || repeat || ime_composing {
            return false;
        }
        if !matches!(key, "Named(Enter)" | "Named(Space)") {
            return false;
        }
        if self.runtime.widgets.keyboard_drag_active() {
            if let Some((target, action, payload, position)) =
                self.runtime.widgets.finish_keyboard_drag()
            {
                self.notify_drop_action(target, action, payload, position);
            }
            self.runtime.widgets.invalidate_paint_cache();
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            return true;
        }
        if let Some((id, action, payload)) = self.runtime.widgets.begin_keyboard_drag() {
            self.notify_named_action(id, action, payload);
            self.runtime.widgets.invalidate_paint_cache();
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            return true;
        }
        let Some(id) = self.runtime.widgets.focused_button_id() else {
            return false;
        };
        let Some(kind) = self
            .runtime
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| &node.kind)
        else {
            return false;
        };
        let is_activatable = matches!(
            kind,
            crate::view::ViewKind::Button { .. }
                | crate::view::ViewKind::Checkbox { .. }
                | crate::view::ViewKind::SelectionItem { .. }
                | crate::view::ViewKind::ActionArea {
                    disabled: false,
                    ..
                }
        );
        if matches!(kind, crate::view::ViewKind::Select { .. })
            && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            let toggled = self.runtime.widgets.toggle_focused_select();
            if toggled {
                self.runtime.widgets.invalidate_paint_cache();
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            return toggled;
        }
        let should_activate = match key {
            "Named(Enter)" | "Named(Space)" => is_activatable,
            _ => false,
        };
        if should_activate {
            self.runtime.widgets.press_focused_button();
            self.activate_control(id, 0.0, 0.0);
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
        }
        should_activate
    }

    pub(super) fn sync_ime_cursor_area(&mut self, window: &Window) {
        let focused = self.runtime.widgets.focused_text_editable()
            || self.runtime.widgets.searchable_select_open();
        window.set_ime_allowed(focused);
        if focused {
            // Tell the OS this is secret input so native IMEs avoid learning
            // or suggesting password contents.
            let purpose = if self.runtime.widgets.focused_text_password() {
                winit::window::ImePurpose::Password
            } else {
                winit::window::ImePurpose::Normal
            };
            window.set_ime_purpose(purpose);
            if let Some((x, y, line_height)) = self
                .runtime
                .widgets
                .ime_cursor_geometry()
                .or_else(|| self.runtime.widgets.select_search_ime_cursor_geometry())
            {
                let scale = valid_scale_factor(window.scale_factor());
                window.set_ime_cursor_area(
                    PhysicalPosition::new(x * scale, y * scale),
                    PhysicalSize::new(scale.max(1.0), (line_height * scale).max(1.0)),
                );
            }
        }
    }
}
