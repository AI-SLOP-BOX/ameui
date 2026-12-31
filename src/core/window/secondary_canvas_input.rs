use super::*;
use crate::app::{
    App, CanvasAccessibilityAction, CanvasImeEvent, CanvasItemRole, CanvasKeyEvent, choose_cursor,
};

pub(crate) fn dispatch_key(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    key: &str,
    pressed: bool,
    repeat: bool,
    modifiers: KeyModifiers,
) -> bool {
    let Some(canvas_id) = state.canvas_pointer_focus.clone() else {
        return false;
    };
    if state.widgets.canvas_bounds(&canvas_id).is_none() {
        release_focus(state, app);
        return false;
    }
    if state.widgets.focused_text_editable() {
        return false;
    }
    let consumed = app.on_canvas_key_event(
        &canvas_id,
        CanvasKeyEvent {
            key: key.to_owned(),
            pressed,
            repeat,
            modifiers,
        },
    );
    if consumed {
        if pressed {
            crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                .on_typing_activity();
        }
        state.window.request_redraw();
        return true;
    }
    if !pressed {
        return false;
    }
    let items = app.canvas_accessibility_items(&canvas_id);
    if items.is_empty() {
        return false;
    }
    if key == "Named(Tab)" {
        let current = state
            .widgets
            .focused_canvas_item
            .as_ref()
            .filter(|(id, _)| id == &canvas_id)
            .map(|(_, idx)| *idx);
        if let Some(next_idx) =
            super::canvas_a11y::step_canvas_item_focus(items.len(), current, modifiers.shift)
            && let Some(item) = items.get(next_idx)
        {
            state.widgets.focused_canvas_item = Some((canvas_id.clone(), next_idx));
            let _ = app.on_canvas_item_action(
                &canvas_id,
                next_idx,
                item,
                CanvasAccessibilityAction::Focus,
            );
            state.window.request_redraw();
            return true;
        }
        return false;
    }
    let Some((focused_id, idx)) = state.widgets.focused_canvas_item.clone() else {
        return false;
    };
    if focused_id != canvas_id {
        return false;
    }
    let Some(item) = items.get(idx).cloned() else {
        return false;
    };
    let action = match (key, item.role) {
        ("Named(Enter)" | "Named(Space)", CanvasItemRole::Button | CanvasItemRole::CheckBox) => {
            Some(CanvasAccessibilityAction::Click)
        }
        ("Named(ArrowUp)" | "Named(ArrowRight)", CanvasItemRole::Slider) => {
            Some(CanvasAccessibilityAction::Increment)
        }
        ("Named(ArrowDown)" | "Named(ArrowLeft)", CanvasItemRole::Slider) => {
            Some(CanvasAccessibilityAction::Decrement)
        }
        _ => None,
    };
    if let Some(action) = action {
        let handled = app.on_canvas_item_action(&canvas_id, idx, &item, action);
        if handled {
            state.window.request_redraw();
        }
        return handled;
    }
    false
}

pub(crate) fn dispatch_ime(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    ime: &winit::event::Ime,
) -> bool {
    let (ime_event, cancel_preedit) = match ime {
        winit::event::Ime::Preedit(text, cursor_range) => (
            CanvasImeEvent::Preedit {
                text: text.clone(),
                cursor_range: *cursor_range,
            },
            false,
        ),
        winit::event::Ime::Commit(text) => (CanvasImeEvent::Commit(text.clone()), text.is_empty()),
        _ => return false,
    };
    let Some(canvas_id) = state.canvas_pointer_focus.clone() else {
        return false;
    };
    if state.widgets.canvas_bounds(&canvas_id).is_none() {
        release_focus(state, app);
        return false;
    }
    if state.widgets.focused_text_editable() {
        return false;
    }
    let consumed = app.on_canvas_ime_event(&canvas_id, ime_event);
    if consumed {
        if cancel_preedit {
            state.ime_composing = false;
        } else if matches!(ime, winit::event::Ime::Commit(text) if !text.is_empty()) {
            crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                .on_typing_activity();
        }
        state.window.request_redraw();
    }
    consumed
}

pub(crate) fn handle_a11y_action(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    request: &accesskit::ActionRequest,
) -> bool {
    let Some((canvas_id, item_index)) = state
        .widgets
        .canvas_item_a11y_targets
        .get(&request.target_node)
        .cloned()
    else {
        return false;
    };
    let items = app.canvas_accessibility_items(&canvas_id);
    let Some(item) = items.get(item_index).cloned() else {
        return false;
    };
    let Some(mapped) =
        super::canvas_a11y::map_accesskit_action_to_canvas(request.action, request.data.as_ref())
    else {
        return false;
    };
    if matches!(mapped, CanvasAccessibilityAction::Focus) {
        state.widgets.focused_canvas_item = Some((canvas_id.clone(), item_index));
        state.canvas_pointer_focus = Some(canvas_id.clone());
    }
    let handled = app.on_canvas_item_action(&canvas_id, item_index, &item, mapped);
    if handled || matches!(request.action, accesskit::Action::Focus) {
        state.window.request_redraw();
    }
    true
}

pub(crate) fn cursor_for_pointer(
    state: &mut SecondaryWindowState,
    app: &dyn App,
    lx: f64,
    ly: f64,
) -> winit::window::Cursor {
    let canvas = state
        .widgets
        .canvas_at(lx, ly)
        .map(|(id, _)| id.to_owned())
        .and_then(|canvas_id| {
            let (local_x, local_y) = state.widgets.canvas_local_point(&canvas_id, lx, ly);
            app.canvas_cursor_spec(&canvas_id, local_x, local_y)
        });
    let widget_named =
        crate::widgets::named_cursor_at(&state.widgets.cursor_bounds, lx as f32, ly as f32);
    let widget_icon = state.widgets.cursor_icon_at(lx, ly);
    match choose_cursor(canvas, widget_named.as_deref(), widget_icon, |_| false) {
        crate::app::CursorChoice::Icon(i) => winit::window::Cursor::Icon(i),
        _ => winit::window::Cursor::Icon(winit::window::CursorIcon::Default),
    }
}

pub(crate) fn handle_secondary_clipboard_shortcut(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    key: &str,
    modifiers: KeyModifiers,
) -> bool {
    use super::clipboard::{ClipboardCommand as C, SystemClipboard, clipboard_command};
    let Some(command) =
        clipboard_command(key, modifiers, crate::platform::DesktopPlatform::current())
    else {
        return false;
    };
    if !state.widgets.has_clipboard_target() {
        return false;
    }
    if matches!(command, C::Copy | C::Cut)
        && (state.widgets.searchable_select_open()
            || state.widgets.palette_focused()
            || !state.widgets.has_text_focus())
    {
        return true;
    }
    if matches!(command, C::Copy | C::Cut) && state.widgets.focused_field_is_password() {
        return true;
    }
    let op = match command {
        C::Copy => event::ClipboardOperation::Copy,
        C::Cut => event::ClipboardOperation::Cut,
        C::Paste => event::ClipboardOperation::Paste,
    };
    if state.clipboard.is_none() {
        match SystemClipboard::new() {
            Ok(cb) => state.clipboard = Some(Box::new(cb)),
            Err(message) => {
                app.on_event(&AmeEvent::ClipboardFailed {
                    operation: op,
                    message,
                });
                return true;
            }
        }
    }
    let Some(clipboard) = state.clipboard.as_mut() else {
        return true;
    };
    match command {
        C::Copy | C::Cut => {
            let Some(text) = state.widgets.selected_text() else {
                return true;
            };
            if let Err(message) = clipboard.set_text(text) {
                app.on_event(&AmeEvent::ClipboardFailed {
                    operation: op,
                    message,
                });
                return true;
            }
            if command == C::Cut
                && let Some((id, value)) = state.widgets.delete_selection()
            {
                super::multi_window_host::events::notify_secondary_text_change(
                    state, app, id, value,
                );
            }
        }
        C::Paste => match clipboard.get_text() {
            Ok(Some(text)) => {
                let (kept, _) = crate::cap_policy::clamp_paste_text(&text);
                if let Some(message) = crate::cap_policy::paste_clamp_diagnostic(&text, kept) {
                    app.on_event(&AmeEvent::ClipboardFailed {
                        operation: op,
                        message,
                    });
                }
                if state.widgets.searchable_select_open() {
                    let _ = state.widgets.select_search_append(kept);
                } else if state.widgets.palette_focused() {
                    if let Some(view_state) = state.view_state.as_mut()
                        && state.widgets.palette_append_text(view_state, kept)
                        && let Some((id, query)) = state.widgets.focused_palette_query(view_state)
                    {
                        state.actions.invoke_palette_query(id, query);
                    }
                } else if let Some((id, value)) = state.widgets.insert_text(kept) {
                    super::multi_window_host::events::notify_secondary_text_change(
                        state, app, id, value,
                    );
                }
                state.ime_composing = false;
                state.widgets.clear_search_preedits();
                state.widgets.cancel_preedit();
            }
            Ok(None) => {}
            Err(message) => app.on_event(&AmeEvent::ClipboardFailed {
                operation: op,
                message,
            }),
        },
    }
    true
}

pub(crate) fn secondary_focus_scopes(state: &SecondaryWindowState) -> Vec<crate::view::NodePath> {
    state
        .last_view_tree
        .as_ref()
        .map(|tree| crate::dsl_runtime_parity::focus_scopes(tree))
        .unwrap_or_default()
}

pub(crate) fn handle_secondary_arrow_key(
    state: &mut SecondaryWindowState,
    app: &mut dyn App,
    key_name: &str,
    modifiers: KeyModifiers,
) -> bool {
    let (dx, dy, dir) = match key_name {
        "Named(ArrowLeft)" => (-1, 0, -1.0_f32),
        "Named(ArrowRight)" => (1, 0, 1.0_f32),
        "Named(ArrowUp)" => (0, -1, 1.0_f32),
        "Named(ArrowDown)" => (0, 1, -1.0_f32),
        _ => return false,
    };
    let emit = |app: &mut dyn App, id, kind, val| {
        if let Some(tree) = state.last_view_tree.as_ref()
            && let Some(action) = event::action_invoked(tree, id, kind, Some(val))
        {
            app.on_event(&action);
        }
    };
    let select_dir = if dy != 0 { dy } else { dx };
    if let Some((id, value)) = state.widgets.move_focused_select(select_dir) {
        state.actions.invoke_select_change(id, value.clone());
        emit(
            app,
            id,
            event::ActionKind::SelectChange,
            event::ActionValue::Text(value),
        );
    } else if let Some((id, value)) = state.widgets.adjust_focused_slider(
        if state.widgets.text_direction().is_rtl() {
            match key_name {
                "Named(ArrowLeft)" => 1.0,
                "Named(ArrowRight)" => -1.0,
                _ => dir,
            }
        } else {
            dir
        },
        modifiers.shift,
    ) {
        state.actions.invoke_slider_change(id, value);
        app.on_event(&AmeEvent::SliderChanged { target: id, value });
        emit(
            app,
            id,
            event::ActionKind::SliderChange,
            event::ActionValue::Number(f64::from(value)),
        );
    } else if let Some((id, ratio)) = state
        .widgets
        .adjust_focused_split_pane(dir, modifiers.shift)
    {
        state.actions.invoke_split_pane_change(id, ratio);
        app.on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        emit(
            app,
            id,
            event::ActionKind::SplitPaneChange,
            event::ActionValue::Number(f64::from(ratio)),
        );
    } else {
        let scopes = secondary_focus_scopes(state);
        if state
            .widgets
            .move_focus_direction_with_scopes(dx, dy, &scopes)
        {
            state.widgets.reset_caret_blink();
            super::super::secondary_interactions::notify_secondary_text_focus_transitions(state);
        }
    }
    true
}
