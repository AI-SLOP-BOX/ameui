use super::super::*;

fn activate_secondary_focused_control<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
) -> bool {
    state.widgets.press_focused_button();
    let Some(id) = state.widgets.focused_button_id() else {
        return false;
    };
    super::super::multi_window_host::dispatch_secondary_control_release(state, app, id, 0.0, 0.0);
    state.widgets.invalidate_paint_cache();
    state.window.request_redraw();
    true
}

pub(crate) fn sync_secondary_ime_cursor_area<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &A,
) {
    let text_focused = state.widgets.focused_text_editable();
    let canvas_focused = !text_focused && super::super::secondary_canvas::ime_active(state, app);
    let focused = text_focused
        || canvas_focused
        || state.widgets.searchable_select_open()
        || state.widgets.palette_focused();
    if state.last_ime_allowed != Some(focused) {
        state.window.set_ime_allowed(focused);
        state.last_ime_allowed = Some(focused);
        state.last_ime_cursor_area = None;
        state.last_ime_purpose = None;
    }
    if !focused {
        state.ime_composing = false;
        state.widgets.cancel_preedit();
        let _ = state.widgets.select_search_clear_preedit();
        let _ = state.widgets.palette_clear_preedit();
        state.last_ime_cursor_area = None;
        state.last_ime_purpose = None;
        return;
    }
    let purpose = crate::core::window::controls::ime_purpose_for_input_hint(
        text_focused,
        state.widgets.focused_field_input_hint(),
    );
    if state.last_ime_purpose != Some(purpose) {
        state.window.set_ime_purpose(purpose);
        state.last_ime_purpose = Some(purpose);
    }
    let scale = valid_scale_factor(state.window.scale_factor());
    let area = if text_focused {
        state.widgets.ime_cursor_geometry().map(|(x, y, w, h)| {
            (
                x * scale,
                y * scale,
                (w * scale).max(1.0),
                (h * scale).max(1.0),
            )
        })
    } else if canvas_focused {
        super::super::secondary_canvas::ime_cursor_area(state, app, scale)
    } else {
        let geom = if state.widgets.palette_focused() {
            state.widgets.palette_ime_cursor_geometry()
        } else {
            state.widgets.select_ime_cursor_geometry()
        };
        geom.map(|(x, y, w, h)| {
            (
                f64::from(x) * scale,
                f64::from(y) * scale,
                f64::from(w) * scale,
                f64::from(h) * scale,
            )
        })
    };
    if let Some((x, y, w, h)) = area {
        let os_height = (h + 4.0 * scale).max(1.0);
        if state.last_ime_cursor_area != Some((x, y, w, os_height)) {
            state.window.set_ime_cursor_area(
                PhysicalPosition::new(x, y),
                PhysicalSize::new(w.max(1.0), os_height),
            );
            state.last_ime_cursor_area = Some((x, y, w, os_height));
        }
    }
}

pub(crate) fn notify_secondary_text_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    value: String,
) {
    state.actions.invoke_text_change(id, value.clone());
    app.on_event(&AmeEvent::TextFieldChanged(id, value.clone()));
    if let Some(tree) = state.last_view_tree.as_ref()
        && let Some(action) = event::action_invoked(
            tree,
            id,
            event::ActionKind::TextChange,
            Some(event::ActionValue::Text(value)),
        )
    {
        app.on_event(&action);
    }
    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window).on_typing_activity();
    state.widgets.reset_caret_blink();
    state.widgets.invalidate_paint_cache();
    sync_secondary_ime_cursor_area(state, app);
    state.window.request_redraw();
}

pub(super) fn handle_secondary_ime<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    ime: &winit::event::Ime,
) {
    match ime {
        winit::event::Ime::Disabled => {
            state.last_ime_commit_at = None;
        }
        winit::event::Ime::Preedit(text, _) if !text.is_empty() => {
            state.last_ime_commit_at = None;
        }
        winit::event::Ime::Preedit(text, _) if text.is_empty() && state.ime_composing => {
            state.last_ime_commit_at = Some(std::time::Instant::now());
        }
        winit::event::Ime::Commit(text) if !text.is_empty() || state.ime_composing => {
            crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                .on_typing_activity();
            state.last_ime_commit_at = Some(std::time::Instant::now());
        }
        _ => {}
    }
    if !super::super::secondary_canvas::dispatch_ime(state, app, ime) {
        route_secondary_ime_event(state, app, view_state, ime);
    }
    state.ime_composing = next_ime_composition_state(state.ime_composing, ime);
    sync_secondary_ime_cursor_area(state, app);
    state.widgets.invalidate_paint_cache();
    state.window.request_redraw();
}

pub(super) fn handle_secondary_keyboard_input<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    event: &WindowEvent,
) {
    let scale = valid_scale_factor(state.window.scale_factor());
    let capture_keys = crate::core::window::logical_events::text_input_is_captured(
        state.ime_composing,
        app.captures_keyboard_input(),
        state.widgets.accepts_text_input(),
        app.has_global_shortcuts(),
    );
    let Some(physical) = event::translate_with_modifiers(
        event,
        state.pointer_position,
        capture_keys,
        state.modifiers,
    ) else {
        return;
    };
    let logical = to_logical_event(&physical, event, scale);
    app.on_event(&logical);
    match &logical {
        AmeEvent::TextInput(text) => {
            crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                .on_typing_activity();
            if state.widgets.context_menu_open() {
                state.widgets.jump_context_menu_by_prefix(text);
            } else if !state.ime_composing && state.widgets.searchable_select_open() {
                if state.widgets.select_search_append(text) {
                    state.widgets.reset_caret_blink();
                }
            } else if !state.ime_composing
                && super::super::secondary_interactions::handle_secondary_palette_text(
                    state, view_state, text,
                )
            {
                state.widgets.reset_caret_blink();
            } else if !state.ime_composing
                && let Some((id, value)) = state.widgets.insert_text(text)
            {
                notify_secondary_text_change(state, app, id, value);
            }
            state.widgets.invalidate_paint_cache();
            state.window.request_redraw();
        }
        AmeEvent::Key {
            key: key_name,
            pressed: true,
            repeat,
            modifiers,
        } if !state.ime_composing => {
            if super::super::secondary_canvas::dispatch_key(
                state, app, key_name, true, *repeat, *modifiers,
            ) {
                sync_secondary_ime_cursor_area(state, app);
                state.window.request_redraw();
            } else if super::super::secondary_canvas::handle_secondary_clipboard_shortcut(
                state, app, key_name, *modifiers,
            ) || (!state.widgets.focused_text_editable()
                && app.has_global_shortcuts()
                && if *repeat {
                    app.on_shortcut_repeat(key_name, *modifiers)
                } else {
                    app.on_shortcut(key_name, *modifiers)
                })
            {
                state.window.request_redraw();
            } else if state.widgets.context_menu_open() {
                match key_name.as_str() {
                    "Named(Escape)" => {
                        state.widgets.close_or_pop_context_menu();
                    }
                    "Named(ArrowDown)" => {
                        state.widgets.move_context_menu_selection(1);
                    }
                    "Named(ArrowUp)" => {
                        state.widgets.move_context_menu_selection(-1);
                    }
                    "Named(ArrowRight)" => {
                        state.widgets.enter_context_menu_submenu();
                    }
                    "Named(ArrowLeft)" => {
                        state.widgets.pop_context_menu_submenu();
                    }
                    "Named(Home)" => {
                        state.widgets.move_context_menu_edge(true);
                    }
                    "Named(End)" => {
                        state.widgets.move_context_menu_edge(false);
                    }
                    "Named(Enter)" | "Named(Space)" => {
                        if let Some((target, action_id)) =
                            state.widgets.activate_context_menu_selection()
                        {
                            app.on_event(&AmeEvent::ActionInvoked {
                                target,
                                action_id,
                                value: None,
                            });
                        }
                    }
                    _ => {}
                }
            } else if super::super::secondary_interactions::handle_secondary_palette_key(
                state, app, view_state, key_name, *repeat,
            ) {
            } else if key_name == "Named(Tab)" {
                let scopes = super::super::secondary_canvas::secondary_focus_scopes(state);
                state
                    .widgets
                    .move_focus_with_scopes(modifiers.shift, &scopes);
                state.widgets.reset_caret_blink();
                super::super::secondary_interactions::notify_secondary_text_focus_transitions(
                    state,
                );
            } else if key_name == "Named(Escape)" {
                let cancelled = state.widgets.close_context_menu()
                    || state.widgets.close_select_menu()
                    || state.widgets.cancel_pointer_drag();
                if !cancelled
                    && let Some(id) = state.widgets.active_overlay_dismiss_target()
                    && let Some(tree) = state.last_view_tree.as_ref()
                    && let Some(action) =
                        event::action_invoked(tree, id, event::ActionKind::OverlayDismiss, None)
                {
                    app.on_event(&action);
                }
            } else if key_name == "Named(Space)" {
                if state.widgets.has_text_focus() {
                    if let Some((id, value)) = state.widgets.insert_text(" ") {
                        notify_secondary_text_change(state, app, id, value);
                    }
                } else if !super::super::multi_window_host::handle_secondary_select_activate(
                    state, app,
                ) && !activate_secondary_focused_control(state, app)
                {
                }
            } else if should_submit_enter(key_name, true, *repeat, state.ime_composing) {
                if ime_commit_recently_suppressed(
                    state.last_ime_commit_at,
                    std::time::Instant::now(),
                ) {
                    state.last_ime_commit_at = None;
                    return;
                }
                state.last_ime_commit_at = None;
                if let Some(id) = state.widgets.focused_text_field_id() {
                    if state.widgets.focused_text_area()
                        && !crate::platform::DesktopPlatform::current()
                            .is_primary_modifier(*modifiers)
                    {
                        if let Some((id, value)) = state.widgets.insert_text("\n") {
                            notify_secondary_text_change(state, app, id, value);
                        }
                    } else {
                        let value = state.widgets.focused_text_value();
                        state
                            .actions
                            .invoke_text_submit_with_value(id, value.clone());
                        if let Some(tree) = state.last_view_tree.as_ref()
                            && let Some(action) = event::action_invoked(
                                tree,
                                id,
                                event::ActionKind::TextSubmit,
                                value.map(event::ActionValue::Text),
                            )
                        {
                            app.on_event(&action);
                        }
                    }
                } else if super::super::multi_window_host::handle_secondary_select_activate(
                    state, app,
                ) || activate_secondary_focused_control(state, app)
                {
                    state.window.request_redraw();
                }
            } else if !state.widgets.has_text_focus()
                && super::super::secondary_canvas::handle_secondary_arrow_key(
                    state, app, key_name, *modifiers,
                )
            {
            } else {
                let edited = state.widgets.edit_key(key_name, *modifiers);
                if state.widgets.has_text_focus() {
                    state.widgets.reset_caret_blink();
                }
                if let Some((id, value)) = edited {
                    notify_secondary_text_change(state, app, id, value);
                }
            }
            sync_secondary_ime_cursor_area(state, app);
            state.widgets.invalidate_paint_cache();
            state.window.request_redraw();
        }
        AmeEvent::Key {
            key: key_name,
            pressed: false,
            repeat,
            modifiers,
        } => {
            if super::super::secondary_canvas::dispatch_key(
                state, app, key_name, false, *repeat, *modifiers,
            ) || (!state.ime_composing
                && app.has_global_shortcuts()
                && app.on_shortcut_release(key_name, *modifiers))
            {
                state.window.request_redraw();
            } else if key_name == "Named(Enter)" || key_name == "Named(Space)" {
                state.widgets.release_focused_button();
                state.window.request_redraw();
            }
        }
        _ => {}
    }
}
