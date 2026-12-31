use super::super::multi_window_host::{SecondaryWindowState, dispatch_secondary_control_release};
use super::super::*;
use super::{emit_action, emit_timeline_action};

pub(crate) fn handle_secondary_move<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    lx: f64,
    ly: f64,
) -> bool {
    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window).on_pointer_activity();
    state
        .widgets
        .sync_canvas_tooltip_for_point(lx, ly, |canvas_id, cx, cy| {
            app.canvas_tooltip(canvas_id, cx, cy)
        });
    let mut dirty = state.widgets.update_hover(lx, ly);
    dirty |= state.widgets.drag_scrollbar(view_state, lx, ly);
    if let Some((id, action, payload)) = state.widgets.update_pointer_drag(lx, ly) {
        state.widgets.cancel_button_press();
        state.selecting_text = false;
        super::super::multi_window_host::MultiWindowHost::begin_secondary_pointer_capture(state);
        app.on_event(&AmeEvent::ActionInvoked {
            target: id,
            action_id: action,
            value: Some(event::ActionValue::Text(payload)),
        });
        dirty = true;
    }
    if state.widgets.pointer_drag_active() {
        state.widgets.invalidate_paint_cache();
        dirty = true;
    }
    if let Some((id, color)) = state.widgets.update_color_picker_drag(lx, ly) {
        state.actions.invoke_color_change(id, color.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::ColorChange,
            Some(event::ActionValue::Text(color)),
        );
        dirty = true;
    }
    state
        .widgets
        .set_drag_value_modifiers(state.modifiers.shift, state.modifiers.alt);
    if let Some((id, json)) = state.widgets.update_curve_drag(lx, ly) {
        state.actions.invoke_curve_change(id, json.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::CurveChange,
            Some(event::ActionValue::Text(json)),
        );
        dirty = true;
    }
    if let Some((id, css)) = state.widgets.update_gradient_drag(lx) {
        state.actions.invoke_gradient_change(id, css.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::GradientChange,
            Some(event::ActionValue::Text(css)),
        );
        dirty = true;
    }
    if let Some(update) = state.widgets.update_timeline_drag(view_state, lx, ly) {
        if let Some(time) = update.scrub_time {
            state.actions.invoke_timeline_scrub(update.id, time);
            emit_timeline_action(state, app, update.id, event::TimelineInput::Scrub(time));
        }
        if let Some((zoom, offset)) = update.navigation {
            state.actions.invoke_timeline_zoom(update.id, zoom);
            state.actions.invoke_timeline_pan(update.id, offset);
            state
                .actions
                .invoke_timeline_navigation(update.id, zoom, offset);
            emit_timeline_action(
                state,
                app,
                update.id,
                event::TimelineInput::Navigate { zoom, offset },
            );
        }
        if let Some((index, time)) = update.marker_move {
            state
                .actions
                .invoke_timeline_marker_move(update.id, index, time);
            emit_timeline_action(
                state,
                app,
                update.id,
                event::TimelineInput::MarkerMove { index, time },
            );
        }
        if let Some((index, start, end)) = update.marker_range_change {
            state
                .actions
                .invoke_timeline_marker_range_change(update.id, index, start, end);
            emit_timeline_action(
                state,
                app,
                update.id,
                event::TimelineInput::MarkerRangeChange { index, start, end },
            );
        }
        if let Some((start, end)) = update.loop_change {
            state
                .actions
                .invoke_timeline_loop_change(update.id, start, end);
            emit_timeline_action(
                state,
                app,
                update.id,
                event::TimelineInput::LoopChange { start, end },
            );
        }
        if let Some((start, end)) = update.selection_change {
            state
                .actions
                .invoke_timeline_selection_change(update.id, start, end);
            emit_timeline_action(
                state,
                app,
                update.id,
                event::TimelineInput::SelectionChange { start, end },
            );
        }
        dirty = true;
    }
    if let Some((id, value)) = state.widgets.update_slider_drag(lx, ly) {
        state.actions.invoke_slider_change(id, value);
        app.on_event(&AmeEvent::SliderChanged { target: id, value });
        dirty = true;
    }
    if let Some((id, ratio)) = state.widgets.update_split_pane_drag(lx, ly) {
        state.actions.invoke_split_pane_change(id, ratio);
        app.on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        dirty = true;
    }
    if let Some((id, column, width)) = state.widgets.update_table_column_drag(lx) {
        app.on_event(&AmeEvent::TableColumnWidthChanged {
            target: id,
            column,
            width,
        });
        dirty = true;
    }
    if state.selecting_text {
        state.widgets.select_to_point(lx, ly);
        dirty = true;
    }
    dirty
}

pub(crate) fn handle_secondary_release<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    lx: f64,
    ly: f64,
) {
    state.selecting_text = false;
    state.widgets.end_scrollbar_drag();
    let (cm_hit, cm_act) = state.widgets.activate_context_menu_at(lx, ly);
    if cm_hit {
        state.widgets.end_curve_drag();
        state.widgets.end_gradient_drag();
        state.widgets.end_timeline_drag(view_state);
        state.widgets.cancel_slider_drag();
        state.widgets.cancel_split_pane_drag();
        state.widgets.end_table_column_drag();
        if state.widgets.active_color_picker().is_some() {
            let _ = state.widgets.end_color_picker_drag(lx, ly);
        }
        state.widgets.cancel_pointer_drag();
        state.widgets.cancel_button_press();
        if let Some((target, action_id)) = cm_act {
            app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id: action_id.clone(),
                value: None,
            });
            app.on_event(&AmeEvent::ContextMenuActivated {
                target,
                action_id,
                x: lx,
                y: ly,
            });
        }
        return;
    }
    state.widgets.end_curve_drag();
    state.widgets.end_gradient_drag();
    if let Some((id, Some(time))) = state.widgets.end_timeline_drag(view_state) {
        state.actions.invoke_timeline_scrub(id, time);
        emit_timeline_action(state, app, id, event::TimelineInput::Scrub(time));
    }
    if let Some((id, value)) = state.widgets.end_slider_drag() {
        state.actions.invoke_slider_release(id, value);
        app.on_event(&AmeEvent::SliderChanged { target: id, value });
    }
    state.widgets.end_split_pane_drag();
    state.widgets.end_table_column_drag();
    if state.widgets.active_color_picker().is_some() {
        let (changed, id, color) = state.widgets.end_color_picker_drag(lx, ly);
        if changed {
            state.actions.invoke_color_change(id, color.clone());
            emit_action(
                state,
                app,
                id,
                event::ActionKind::ColorChange,
                Some(event::ActionValue::Text(color.clone())),
            );
        }
        state.actions.invoke_color_release(id, color);
    }
    super::super::multi_window_host::MultiWindowHost::end_secondary_pointer_capture(state);
    let (was_drag, drop_action, _) = state.widgets.end_pointer_drag(lx, ly);
    if was_drag {
        state.widgets.cancel_button_press();
        if let Some((id, action, payload, position)) = drop_action {
            app.on_event(&AmeEvent::ActionInvoked {
                target: id,
                action_id: action,
                value: Some(event::ActionValue::Drop { payload, position }),
            });
        }
        return;
    }
    let menu_hit = state.widgets.select_menu_contains(lx, ly);
    let (_, sel) = state.widgets.activate_select_at(lx, ly);
    if let Some((id, value)) = sel {
        state.actions.invoke_select_change(id, value.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::SelectChange,
            Some(event::ActionValue::Text(value)),
        );
        state.widgets.cancel_button_press();
    } else if menu_hit {
        state.widgets.cancel_button_press();
    } else if let Some(dismiss_id) = state.widgets.end_overlay_dismiss(lx, ly) {
        state.widgets.cancel_button_press();
        emit_action(
            state,
            app,
            dismiss_id,
            event::ActionKind::OverlayDismiss,
            None,
        );
    } else if let Some(id) = state.widgets.end_button_press(lx, ly) {
        dispatch_secondary_control_release(state, app, id, lx, ly);
    }
}

pub(crate) fn handle_secondary_palette_text(
    state: &mut SecondaryWindowState,
    view_state: &mut ViewStateStore,
    text: &str,
) -> bool {
    if !state.widgets.palette_focused() {
        return false;
    }
    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window).on_typing_activity();
    if state.widgets.palette_append_text(view_state, text)
        && let Some((id, query)) = state.widgets.focused_palette_query(view_state)
    {
        state.actions.invoke_palette_query(id, query);
    }
    true
}

pub(crate) fn handle_secondary_palette_key<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    key_name: &str,
    repeat: bool,
) -> bool {
    if !state.widgets.palette_focused() {
        return false;
    }
    match key_name {
        "Named(ArrowDown)" | "Named(ArrowUp)" | "Named(PageDown)" | "Named(PageUp)"
        | "Named(Home)" | "Named(End)" => {
            let direction = match key_name {
                "Named(ArrowDown)" => 1,
                "Named(ArrowUp)" => -1,
                "Named(PageDown)" => 8,
                "Named(PageUp)" => -8,
                "Named(End)" => 10_000,
                _ => -10_000,
            };
            state.widgets.palette_move_selection(view_state, direction);
            true
        }
        "Named(Backspace)" => {
            if state.widgets.palette_backspace(view_state)
                && let Some((id, query)) = state.widgets.focused_palette_query(view_state)
            {
                state.actions.invoke_palette_query(id, query);
            }
            true
        }
        "Named(Escape)" => {
            if state.widgets.clear_palette_query(view_state) {
                if let Some((id, query)) = state.widgets.focused_palette_query(view_state) {
                    state.actions.invoke_palette_query(id, query);
                }
                true
            } else {
                state.widgets.blur_palette()
            }
        }
        "Named(Enter)" if !repeat => {
            if super::super::logical_events::ime_commit_recently_suppressed(
                state.last_ime_commit_at,
                std::time::Instant::now(),
            ) {
                state.last_ime_commit_at = None;
                return true;
            }
            state.last_ime_commit_at = None;
            if let Some((id, command_id)) = state.widgets.commit_palette(view_state) {
                state
                    .actions
                    .invoke_palette_selection(id, command_id.clone());
                emit_action(
                    state,
                    app,
                    id,
                    event::ActionKind::CommandSelect,
                    Some(event::ActionValue::Text(command_id)),
                );
            }
            true
        }
        _ => false,
    }
}
