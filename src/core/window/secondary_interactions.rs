use super::multi_window_host::SecondaryWindowState;
use super::*;

pub(super) fn secondary_slider_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    value: f32,
) {
    let key = format!("slider:{}", id.0);
    if !state.slider_undo_coalescer.is_dragging(&key) {
        state.slider_undo_coalescer.begin_drag(key.clone());
    }
    state.slider_undo_coalescer.update(&key, value);
    state.actions.invoke_slider_change(id, value);
    app.on_event(&AmeEvent::SliderChanged { target: id, value });
    emit_action(
        state,
        app,
        id,
        event::ActionKind::SliderChange,
        Some(event::ActionValue::Number(f64::from(value))),
    );
}

pub(super) fn secondary_slider_release(state: &mut SecondaryWindowState, id: crate::view::ViewId, value: f32) {
    let key = format!("slider:{}", id.0);
    state.slider_undo_coalescer.update(&key, value);
    if state.slider_undo_coalescer.is_dragging(&key) {
        let _ = state.slider_undo_coalescer.end_drag(&key);
        let _ = state.slider_undo_coalescer.take_entries();
    }
    state.actions.invoke_slider_release(id, value);
}

pub(super) fn secondary_split_pane_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    ratio: f32,
) {
    state.widgets.invalidate_paint_cache();
    state.actions.invoke_split_pane_change(id, ratio);
    app.on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
    emit_action(
        state,
        app,
        id,
        event::ActionKind::SplitPaneChange,
        Some(event::ActionValue::Number(f64::from(ratio))),
    );
    state.window.request_redraw();
}

pub(super) fn secondary_table_column_width_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    column: u32,
    width: f32,
) {
    state.widgets.invalidate_paint_cache();
    app.on_event(&AmeEvent::TableColumnWidthChanged { target: id, column, width });
}

pub(super) fn secondary_color_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    color: String,
) {
    let key = format!("color:{}", id.0);
    if !state.color_undo_coalescer.is_dragging(&key) {
        state.color_undo_coalescer.begin_drag(key.clone());
    }
    state.color_undo_coalescer.update(&key, color.clone());
    state.actions.invoke_color_change(id, color.clone());
    emit_action(
        state,
        app,
        id,
        event::ActionKind::ColorChange,
        Some(event::ActionValue::Text(color)),
    );
    state.window.request_redraw();
}

pub(super) fn secondary_color_release(state: &mut SecondaryWindowState, id: crate::view::ViewId, color: String) {
    let key = format!("color:{}", id.0);
    state.color_undo_coalescer.update(&key, color.clone());
    if state.color_undo_coalescer.is_dragging(&key) {
        let _ = state.color_undo_coalescer.end_drag(&key);
        let _ = state.color_undo_coalescer.take_entries();
    }
    state.actions.invoke_color_release(id, color);
}

pub(super) fn cancel_secondary_color_coalescer(state: &mut SecondaryWindowState) {
    if let Some((id, _)) = state.widgets.active_color_picker() {
        let key = format!("color:{}", id.0);
        state.color_undo_coalescer.cancel_drag(&key);
        let _ = state.color_undo_coalescer.take_entries();
    }
}

pub(super) fn emit_action<A: App + ?Sized>(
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

pub(super) fn emit_timeline_action<A: App + ?Sized>(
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
        if let crate::widgets::PalettePointerOutcome::Activated(id, command_id) = palette_outcome {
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
                let (id, val) = (*id, *val);
                secondary_slider_change(state, app, id, val);
            })
            .is_some();
    let split_started = !timeline_started
        && !slider_started
        && state
            .widgets
            .begin_split_pane_drag(lx, ly)
            .inspect(|(id, ratio)| {
                let (id, ratio) = (*id, *ratio);
                secondary_split_pane_change(state, app, id, ratio);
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
            secondary_color_change(state, app, id, color);
            true
        } else {
            false
        };
    let busy =
        timeline_started || slider_started || split_started || col_started || color_picker_started;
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
    if !busy && state.widgets.click_accordion(lx, ly).is_some() {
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
    if let Some((id, value)) = state.widgets.commit_preedit() {
        state.ime_composing = false;
        super::multi_window_host::events::notify_secondary_text_change(state, app, id, value);
    }
    state.widgets.set_focus_at(lx, ly);
    if state.widgets.has_text_focus() {
        state.widgets.reset_caret_blink();
    }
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

#[path = "secondary_interactions_events.rs"]
mod events;
pub(crate) use events::*;
