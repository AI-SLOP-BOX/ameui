use super::multi_window_host::{SecondaryWindowState, dispatch_secondary_control_release};
use super::*;

fn emit_action<A: App + ?Sized>(
    state: &SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    kind: event::ActionKind,
    value: Option<event::ActionValue>,
) {
    if let Some(tree) = state.last_view_tree.as_ref()
        && let Some(action) = event::action_invoked(tree, id, kind, value)
    {
        app.on_event(&action);
    }
}

fn emit_timeline_action<A: App + ?Sized>(
    state: &SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    input: event::TimelineInput,
) {
    if let Some(tree) = state.last_view_tree.as_ref()
        && let Some(action) = event::timeline_action_invoked(tree, id, input)
    {
        app.on_event(&action);
    }
}

pub(crate) fn notify_secondary_text_focus_transitions(state: &mut SecondaryWindowState) {
    let current = state.widgets.focused_text_field_identity().cloned();
    if current == state.last_focused_text {
        return;
    }
    if let Some(previous) = state.last_focused_text.take()
        && let Some(id) = state.widgets.text_field_id_for_identity(&previous)
    {
        state.actions.invoke_text_focus_change(id, false);
    }
    if let Some(identity) = current
        && let Some(id) = state.widgets.text_field_id_for_identity(&identity)
    {
        state.actions.invoke_text_focus_change(id, true);
        state.last_focused_text = Some(identity);
    }
}

fn track_secondary_text_click(state: &mut SecondaryWindowState, x: f64, y: f64) -> u8 {
    let Some(field_id) = state.widgets.focused_text_field_id() else {
        state.last_text_click = None;
        return 1;
    };
    let now = Instant::now();
    let count = state.last_text_click.map_or(1, |prev| {
        let within_time = now.saturating_duration_since(prev.at) <= Duration::from_millis(500);
        let dx = x - prev.x;
        let dy = y - prev.y;
        if prev.field_id == field_id && within_time && (dx * dx + dy * dy <= 16.0) {
            if prev.count >= 3 { 3 } else { prev.count + 1 }
        } else {
            1
        }
    });
    state.last_text_click = Some(TextClickState {
        at: now,
        x,
        y,
        field_id,
        count,
    });
    count
}

pub(crate) fn handle_secondary_press<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    lx: f64,
    ly: f64,
) {
    state
        .widgets
        .set_drag_value_modifiers(state.modifiers.shift, state.modifiers.alt);
    let notification_cancel = state.widgets.notification_center_cancel_hit(lx, ly);
    let notification_retry = if notification_cancel.is_some() {
        None
    } else {
        state.widgets.notification_center_retry_hit(lx, ly)
    };
    let notification_consumed = notification_cancel.is_none()
        && notification_retry.is_none()
        && state.widgets.notification_center_consume_click(lx, ly);
    let palette_outcome = state.widgets.palette_pointer_down(view_state, lx, ly);

    if let Some(action_id) = notification_cancel {
        state.selecting_text = false;
        app.on_event(&AmeEvent::NotificationCancel { action_id });
        return;
    }
    if let Some(action_id) = notification_retry {
        state.selecting_text = false;
        app.on_event(&AmeEvent::NotificationRetry { action_id });
        return;
    }
    if notification_consumed || state.widgets.toggle_password_reveal_at(lx, ly) {
        state.selecting_text = false;
        return;
    }
    if state.widgets.context_menu_open() || state.widgets.select_menu_contains(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }
    if state.widgets.open_menubar_context_menu_at(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }
    if state.widgets.begin_scrollbar_drag(view_state, lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }
    if state.widgets.begin_curve_drag(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }
    if let Some((id, json)) = state.widgets.click_curve_preset(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        state.actions.invoke_curve_change(id, json.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::CurveChange,
            Some(event::ActionValue::Text(json)),
        );
        return;
    }
    if let Some((id, json)) = state.widgets.click_curve_canvas(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        state.actions.invoke_curve_change(id, json.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::CurveChange,
            Some(event::ActionValue::Text(json)),
        );
        return;
    }
    if state.widgets.begin_gradient_drag(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }
    if let Some((id, css)) = state.widgets.click_gradient_track(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        state.actions.invoke_gradient_change(id, css.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::GradientChange,
            Some(event::ActionValue::Text(css)),
        );
        return;
    }
    if let Some((id, family)) = state.widgets.click_font_picker(lx, ly) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        state.actions.invoke_font_change(id, family.clone());
        emit_action(
            state,
            app,
            id,
            event::ActionKind::FontChange,
            Some(event::ActionValue::Text(family)),
        );
        return;
    }
    if !matches!(palette_outcome, crate::widgets::PalettePointerOutcome::None) {
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        if let crate::widgets::PalettePointerOutcome::Activated(id, command_id) = palette_outcome
        {
            state.actions.invoke_palette_selection(id, command_id.clone());
            emit_action(
                state,
                app,
                id,
                event::ActionKind::CommandSelect,
                Some(event::ActionValue::Text(command_id)),
            );
        }
        return;
    }
    if state.widgets.pointer_blocked_by_overlay(lx, ly) {
        state.widgets.begin_overlay_dismiss(lx, ly);
        state.selecting_text = false;
        state.widgets.cancel_button_press();
        return;
    }

    state.widgets.begin_overlay_dismiss(lx, ly);
    state.widgets.release_focused_button();
    let timeline_started = match state.widgets.begin_timeline_drag(view_state, lx, ly) {
        Some(crate::widgets::TimelinePressOutcome::Drag { id, scrub_time }) => {
            if let Some(time) = scrub_time {
                state.actions.invoke_timeline_scrub(id, time);
                emit_timeline_action(state, app, id, event::TimelineInput::Scrub(time));
            }
            true
        }
        Some(crate::widgets::TimelinePressOutcome::MarkerAdd { id, time }) => {
            state.actions.invoke_timeline_marker_add(id, time);
            emit_timeline_action(state, app, id, event::TimelineInput::MarkerAdd(time));
            true
        }
        Some(crate::widgets::TimelinePressOutcome::MarkerDelete { id, index }) => {
            state.actions.invoke_timeline_marker_delete(id, index);
            emit_timeline_action(state, app, id, event::TimelineInput::MarkerDelete(index));
            true
        }
        None => false,
    };
    let slider_started = !timeline_started
        && state
            .widgets
            .begin_slider_drag(lx, ly)
            .inspect(|(id, val)| {
                state.actions.invoke_slider_change(*id, *val);
                app.on_event(&AmeEvent::SliderChanged {
                    target: *id,
                    value: *val,
                });
            })
            .is_some();
    let split_started = !timeline_started
        && !slider_started
        && state
            .widgets
            .begin_split_pane_drag(lx, ly)
            .inspect(|(id, ratio)| {
                state.actions.invoke_split_pane_change(*id, *ratio);
                app.on_event(&AmeEvent::SplitPaneChanged {
                    target: *id,
                    ratio: *ratio,
                });
            })
            .is_some();
    let col_started = !timeline_started
        && !slider_started
        && !split_started
        && state.widgets.begin_table_column_drag(lx, ly);
    let color_picker_started = !timeline_started
        && !slider_started
        && !split_started
        && !col_started
        && if let Some((id, color)) = state.widgets.begin_color_picker_drag(lx, ly) {
            state.actions.invoke_color_change(id, color.clone());
            emit_action(
                state,
                app,
                id,
                event::ActionKind::ColorChange,
                Some(event::ActionValue::Text(color)),
            );
            true
        } else {
            false
        };
    let busy = timeline_started
        || slider_started
        || split_started
        || col_started
        || color_picker_started;
    if !busy && let Some((id, page)) = state.widgets.click_pagination(lx, ly) {
        emit_action(
            state,
            app,
            id,
            event::ActionKind::PaginationChange,
            Some(event::ActionValue::Number(page as f64)),
        );
        return;
    }
    if !busy && state.widgets.click_accordion(lx, ly) {
        return;
    }
    if !busy && let Some((id, value)) = state.widgets.click_stepper(lx, ly) {
        state.actions.invoke_stepper_change(id, value);
        emit_action(
            state,
            app,
            id,
            event::ActionKind::StepperChange,
            Some(event::ActionValue::Number(f64::from(value))),
        );
        return;
    }
    if !busy {
        match state.widgets.click_date_picker(lx, ly) {
            crate::widgets::DatePickOutcome::Picked { id, date } => {
                state.actions.invoke_date_change(id, date.clone());
                emit_action(
                    state,
                    app,
                    id,
                    event::ActionKind::DateChange,
                    Some(event::ActionValue::Text(date)),
                );
                return;
            }
            crate::widgets::DatePickOutcome::Navigate {
                identity,
                direction,
            } => {
                state.widgets.shift_displayed_month(&identity, direction);
                return;
            }
            crate::widgets::DatePickOutcome::Missed | crate::widgets::DatePickOutcome::Repaint => {}
        }
    }

    if !busy {
        let _ = state.widgets.begin_pointer_drag(lx, ly);
    }
    state.widgets.set_focus_at(lx, ly);
    notify_secondary_text_focus_transitions(state);
    if !busy && state.widgets.has_text_focus() {
        let clicks = track_secondary_text_click(state, lx, ly);
        if clicks == 2 {
            let _ = state.widgets.select_word_at(lx, ly);
            state.selecting_text = false;
        } else if clicks >= 3 {
            let _ = state.widgets.select_line_at(lx, ly);
            state.selecting_text = false;
        } else {
            state.selecting_text = true;
        }
    } else {
        state.last_text_click = None;
        state.selecting_text = false;
    }
    if !busy {
        let _ = state.widgets.begin_button_press(lx, ly);
    }
}

pub(crate) fn handle_secondary_move<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    view_state: &mut ViewStateStore,
    lx: f64,
    ly: f64,
) -> bool {
    let mut dirty = state.widgets.update_hover(lx, ly);
    dirty |= state.widgets.drag_scrollbar(view_state, lx, ly);
    if let Some((id, action, payload)) = state.widgets.update_pointer_drag(lx, ly) {
        state.widgets.cancel_button_press();
        state.selecting_text = false;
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
                Some(event::ActionValue::Text(color)),
            );
        }
    }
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
                false
            }
        }
        "Named(Enter)" if !repeat => {
            if let Some((id, command_id)) = state.widgets.commit_palette(view_state) {
                state.actions.invoke_palette_selection(id, command_id.clone());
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
