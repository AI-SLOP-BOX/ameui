use super::*;

pub(super) fn should_focus_secondary_on_open(kind: WindowKind, nonactivating: bool) -> bool {
    kind != WindowKind::Popup && !nonactivating
}

pub(super) fn command_target_key(command: &WindowCommand) -> Option<&str> {
    match command {
        WindowCommand::MoveToPhysical { key, .. }
        | WindowCommand::SetBounds { key, .. }
        | WindowCommand::Center { key }
        | WindowCommand::SetFullscreen { key, .. }
        | WindowCommand::SetMaximized { key, .. }
        | WindowCommand::SetMinimized { key, .. }
        | WindowCommand::SetIcon { key, .. }
        | WindowCommand::SetProgress { key, .. }
        | WindowCommand::SetBadgeLabel { key, .. }
        | WindowCommand::SetRepresentedFile { key, .. }
        | WindowCommand::SetAlwaysOnTop { key, .. }
        | WindowCommand::SetCursorHittest { key, .. } => Some(key.as_str()),
        _ => None,
    }
}

pub(crate) fn route_secondary_ime_event(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    view_state: &mut ViewStateStore,
    ime: &winit::event::Ime,
) {
    match ime {
        winit::event::Ime::Enabled => state.ime_enabled = true,
        winit::event::Ime::Disabled => {
            state.ime_enabled = false;
            state.widgets.clear_search_preedits();
            state.widgets.cancel_preedit();
        }
        winit::event::Ime::Preedit(text, cursor) => {
            if state.widgets.searchable_select_open() {
                if text.is_empty() {
                    state.widgets.select_search_clear_preedit();
                } else {
                    state.widgets.select_search_update_preedit(text);
                }
            } else if state.widgets.palette_focused() {
                state.widgets.palette_update_preedit(text);
            } else {
                state.widgets.update_preedit(text.clone(), *cursor);
            }
        }
        winit::event::Ime::Commit(text) => {
            if text.is_empty() {
                state.widgets.clear_search_preedits();
                state.widgets.cancel_preedit();
            } else if state.widgets.searchable_select_open() {
                let _ = state.widgets.select_search_append(text);
            } else if state.widgets.palette_focused() {
                if state.widgets.palette_append_text(view_state, text)
                    && let Some((id, query)) = state.widgets.focused_palette_query(view_state)
                {
                    state.actions.invoke_palette_query(id, query);
                }
            } else if let Some((id, value)) = state.widgets.insert_text(text) {
                events::notify_secondary_text_change(state, app, id, value);
            }
        }
    }
}

pub(crate) fn handle_secondary_select_activate<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
) -> bool {
    let Some(id) = state.widgets.focused_button_id() else {
        return false;
    };
    let is_select = state
        .last_view_tree
        .as_ref()
        .and_then(|tree| tree.node(id))
        .is_some_and(|node| matches!(node.kind, crate::view::ViewKind::Select { .. }));
    if !is_select {
        return false;
    }
    if state.widgets.focused_select_menu_open() {
        if let Some((target_id, value)) = state.widgets.commit_open_select() {
            state.actions.invoke_select_change(target_id, value.clone());
            if let Some(tree) = state.last_view_tree.as_ref()
                && let Some(action) = event::action_invoked(
                    tree,
                    target_id,
                    event::ActionKind::SelectChange,
                    Some(event::ActionValue::Text(value)),
                )
            {
                app.on_event(&action);
            }
        }
        state.widgets.invalidate_paint_cache();
        state.window.request_redraw();
        return true;
    }
    if state.widgets.toggle_focused_select() {
        state.widgets.invalidate_paint_cache();
        state.window.request_redraw();
        return true;
    }
    false
}

pub(crate) fn dispatch_secondary_control_release<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    lx: f64,
    ly: f64,
) {
    let kind = state
        .last_view_tree
        .as_ref()
        .and_then(|tree| tree.node(id))
        .map(|node| node.kind.clone());
    match kind {
        Some(crate::view::ViewKind::Switch { disabled: true, .. })
        | Some(crate::view::ViewKind::Checkbox { disabled: true, .. })
        | Some(crate::view::ViewKind::Button { disabled: true, .. }) => {}
        Some(crate::view::ViewKind::Switch { checked, .. }) => {
            let next = !checked;
            state.actions.invoke_checkbox_change(id, next);
            app.on_event(&AmeEvent::CheckboxChanged {
                target: id,
                checked: next,
            });
            if let Some(action) = state.last_view_tree.as_ref().and_then(|tree| {
                crate::event::action_invoked(
                    tree,
                    id,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                )
            }) {
                app.on_event(&action);
            }
        }
        Some(crate::view::ViewKind::Checkbox {
            checked,
            indeterminate,
            ..
        }) => {
            let next = if indeterminate { true } else { !checked };
            state.actions.invoke_checkbox_change(id, next);
            app.on_event(&AmeEvent::CheckboxChanged {
                target: id,
                checked: next,
            });
            if let Some(action) = state.last_view_tree.as_ref().and_then(|tree| {
                crate::event::action_invoked(
                    tree,
                    id,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                )
            }) {
                app.on_event(&action);
            }
        }
        _ => {
            state.actions.invoke(id, PressEvent { x: lx, y: ly });
            app.on_event(&AmeEvent::ButtonClicked(id));
        }
    }
}
