use super::application::csd_native;
use super::*;

#[path = "event_dispatch_text_keys.rs"]
mod event_dispatch_text_keys;

impl<A: App> AmeApplication<A> {
    /// Scale reported by the surface the pointer events came from. In tests a
    /// synthetic scale can be injected; in production this is the window's
    /// DPI scale factor (or 1.0 when there is no window yet).
    pub(crate) fn dispatch_ame_event_pointer(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: &AmeEvent,
    ) {
        self.dispatch_ame_event_pointer_inner(Some(event_loop), event)
    }

    /// Drives the exact same pointer routing as the native window loop without
    /// needing a live `ActiveEventLoop`. Pointer events never take the final
    /// key fallback, so it is a no-op on this path.
    #[cfg(test)]
    pub(crate) fn dispatch_pointer_event_for_test(&mut self, event: &AmeEvent) {
        self.dispatch_ame_event_pointer_inner(None, event)
    }

    pub(super) fn dispatch_ame_event_pointer_inner(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        event: &AmeEvent,
    ) {
        match event {
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.text_selection.text_drag_origin = None;
                self.widgets.end_rating_drag();
                self.widgets.begin_rating_drag(*x, *y);
                // Notification center clicks (INBOX pill toggle, per-row
                // dismiss, clear-all) are consumed before the widget chain.
                let notification_cancel = self.widgets.notification_center_cancel_hit(*x, *y);
                let notification_retry = if notification_cancel.is_some() {
                    None
                } else {
                    self.widgets.notification_center_retry_hit(*x, *y)
                };
                let notification_center_consumed = notification_cancel.is_none()
                    && notification_retry.is_none()
                    && self.widgets.notification_center_consume_click(*x, *y);
                // Palette clicks (focus query row, activate a command row) and
                // outside clicks that blur a focused palette are consumed
                // before button/selection logic runs.
                let palette_outcome =
                    self.widgets
                        .palette_pointer_down(&mut self.view_state, *x, *y);
                if let Some(action_id) = notification_cancel {
                    self.text_selection.selecting_text = false;
                    self.app
                        .on_event(&AmeEvent::NotificationCancel { action_id });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some(action_id) = notification_retry {
                    self.text_selection.selecting_text = false;
                    self.app
                        .on_event(&AmeEvent::NotificationRetry { action_id });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if notification_center_consumed {
                    self.text_selection.selecting_text = false;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.toggle_password_reveal_at(*x, *y)
                    || (self.app.show_layout_inspector_overlay()
                        && self.widgets.select_inspector_at(*x as f32, *y as f32))
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.context_menu_open() {
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self.widgets.open_menubar_context_menu_at(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.select_menu_contains(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self
                    .widgets
                    .begin_scrollbar_drag(&mut self.view_state, *x, *y)
                    || self.widgets.begin_curve_drag(*x, *y)
                    || self
                        .widgets
                        .click_curve_preset(*x, *y)
                        .is_some_and(|(id, json)| {
                            self.notify_curve_change(id, json);
                            true
                        })
                    || self
                        .widgets
                        .click_curve_canvas(*x, *y)
                        .is_some_and(|(id, json)| {
                            self.notify_curve_change(id, json);
                            true
                        })
                    || self.widgets.begin_gradient_drag(*x, *y)
                    || self
                        .widgets
                        .click_gradient_track(*x, *y)
                        .is_some_and(|(id, css)| {
                            self.notify_gradient_change(id, css);
                            true
                        })
                {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, family)) = self.widgets.click_font_picker(*x, *y) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    self.notify_font_change(id, family);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if !matches!(palette_outcome, crate::widgets::PalettePointerOutcome::None) {
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let crate::widgets::PalettePointerOutcome::Activated(id, command_id) =
                        palette_outcome
                    {
                        self.notify_palette_selection(id, command_id);
                    }
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.pointer_blocked_by_overlay(*x, *y) {
                    self.widgets.begin_overlay_dismiss(*x, *y);
                    self.text_selection.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.widgets.begin_overlay_dismiss(*x, *y);
                    self.widgets.release_focused_button();
                    let _ = self.widgets.begin_deck_switcher_drag(*x, *y);
                    let _ = self.widgets.begin_bottom_sheet_drag(*x, *y);
                    let timeline_press =
                        self.widgets
                            .begin_timeline_drag(&mut self.view_state, *x, *y);
                    let mut timeline_drag_started = false;
                    match timeline_press {
                        Some(crate::widgets::TimelinePressOutcome::Drag { id, scrub_time }) => {
                            timeline_drag_started = true;
                            if let Some(time) = scrub_time {
                                self.notify_timeline_scrub(id, time);
                            }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerAdd { id, time }) => {
                            self.notify_timeline_marker_add(id, time);
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerDelete { id, index }) => {
                            self.notify_timeline_marker_delete(id, index);
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        None => {}
                    }
                    self.widgets
                        .set_drag_value_modifiers(self.modifiers.shift, self.modifiers.alt);
                    let slider_drag_started =
                        if let Some((id, value)) = self.widgets.begin_slider_drag(*x, *y) {
                            // REQ-400: a double-click on a DragValue slider
                            // opens its numeric text input for direct entry.
                            if self.track_slider_click(id, *x, *y) >= 2
                                && self.widgets.focus_drag_value_input(*x, *y)
                            {
                                self.widgets.cancel_slider_drag();
                            }
                            self.notify_slider_change(id, value);
                            true
                        } else {
                            self.text_selection.last_slider_click = None;
                            false
                        };
                    let split_drag_started = if !slider_drag_started
                        && let Some((id, ratio)) = self.widgets.begin_split_pane_drag(*x, *y)
                    {
                        self.notify_split_pane_change(id, ratio);
                        true
                    } else {
                        false
                    };
                    let table_column_drag_started = !slider_drag_started
                        && !split_drag_started
                        && self.widgets.begin_table_column_drag(*x, *y);
                    let color_picker_drag_started = !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                        && self
                            .widgets
                            .begin_color_picker_drag(*x, *y)
                            .map(|(id, c)| self.notify_color_change(id, c))
                            .is_some();
                    let busy_drag = slider_drag_started
                        || split_drag_started
                        || table_column_drag_started
                        || color_picker_drag_started;
                    let pagination_clicked = if !busy_drag {
                        self.widgets.click_pagination(*x, *y)
                    } else {
                        None
                    };
                    if let Some((id, page)) = pagination_clicked {
                        self.notify_pagination_change(id, page);
                    }
                    let accordion_toggled = if pagination_clicked.is_none() && !busy_drag {
                        self.widgets.click_accordion(*x, *y).is_some()
                    } else {
                        false
                    };
                    if accordion_toggled && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    let stepper_clicked = if !accordion_toggled && !busy_drag {
                        self.widgets.click_stepper(*x, *y)
                    } else {
                        None
                    };
                    if let Some((id, value)) = stepper_clicked {
                        self.notify_stepper_change(id, value);
                    }
                    let (date_picker_handled, date_picker_repaint) =
                        if stepper_clicked.is_none() && !busy_drag {
                            match self.widgets.click_date_picker(*x, *y) {
                                crate::widgets::DatePickOutcome::Picked { id, date } => {
                                    self.notify_date_change(id, date);
                                    (true, true)
                                }
                                crate::widgets::DatePickOutcome::Navigate {
                                    identity,
                                    direction,
                                } => {
                                    self.widgets.shift_displayed_month(&identity, direction);
                                    (true, true)
                                }
                                crate::widgets::DatePickOutcome::Repaint => (true, true),
                                crate::widgets::DatePickOutcome::Missed => (false, false),
                            }
                        } else {
                            (false, false)
                        };
                    let pie_menu_drag_started = if !accordion_toggled
                        && stepper_clicked.is_none()
                        && !busy_drag
                        && !date_picker_handled
                    {
                        let started = self.widgets.begin_pie_menu_drag(*x, *y).is_some();
                        if started && let Some(window) = &self.window {
                            window.request_redraw();
                        }
                        started
                    } else {
                        false
                    };
                    let pointer_drag_armed = if !accordion_toggled
                        && stepper_clicked.is_none()
                        && !busy_drag
                        && !date_picker_handled
                        && !pie_menu_drag_started
                    {
                        self.widgets.begin_pointer_drag(*x, *y)
                    } else {
                        false
                    };
                    let interaction_started = accordion_toggled
                        || stepper_clicked.is_some()
                        || timeline_drag_started
                        || busy_drag
                        || pie_menu_drag_started
                        || pointer_drag_armed;
                    if date_picker_repaint && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    if interaction_started {
                        self.confine_pointer_for_drag();
                    }
                    if let Some((id, value)) = self.widgets.commit_preedit() {
                        self.ime_composing = false;
                        self.notify_text_change(id, value);
                    }
                    if split_drag_started || table_column_drag_started {
                        self.widgets.set_focus_at(*x, *y);
                        self.notify_text_focus_transitions();
                        self.text_selection.selecting_text = false;
                    } else {
                        let focus_changed =
                            self.widgets
                                .set_focus_at_with_modifiers(*x, *y, self.modifiers.shift);
                        self.notify_text_focus_transitions();
                        self.text_selection.selecting_text = self.widgets.has_text_focus();
                        if self.widgets.has_text_focus() {
                            self.widgets.reset_caret_blink();
                            self.caret_blink_due = Some(
                                Instant::now()
                                    + Duration::from_millis(
                                        crate::caret_scroll::CaretBlink::DEFAULT.period_ms() / 2,
                                    ),
                            );
                            self.text_selection.text_drag_origin = Some((*x, *y));
                            self.text_selection.block_text_selection = self.modifiers.alt
                                && self.widgets.focused_text_area()
                                && self.widgets.begin_block_selection(*x, *y);
                            let click_count = self.track_text_click(*x, *y);
                            self.text_selection.selection_granularity = click_count.clamp(1, 3);
                            let selected = if self.text_selection.block_text_selection {
                                false
                            } else {
                                match click_count {
                                    2 => self.widgets.select_word_at(*x, *y),
                                    3 => self.widgets.select_line_at(*x, *y),
                                    _ => false,
                                }
                            };
                            if selected && let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        } else {
                            self.text_selection.text_drag_origin = None;
                            self.text_selection.last_text_click = None;
                        }
                        if let Some(window) = self.window.clone() {
                            self.sync_ime_cursor_area(&window);
                            if focus_changed || self.widgets.has_text_focus() {
                                window.request_redraw();
                            }
                        }
                        let button_pressed = self.widgets.begin_button_press(*x, *y).is_some();
                        // CSD drag: only a press that no interactive widget
                        // consumed may move the native window. Controls always
                        // swallow the press, so normal interaction is intact.
                        let widget_hit = interaction_started
                            || button_pressed
                            || self.widgets.has_text_focus()
                            || accordion_toggled
                            || stepper_clicked.is_some()
                            || date_picker_handled
                            || pagination_clicked.is_some()
                            || self.widgets.select_menu_contains(*x, *y);
                        if !widget_hit {
                            let _ = self.widgets.begin_marquee_drag(*x, *y);
                        }
                        let (win_w, win_h) = self.current_logical_window_size();
                        let csd_active = self
                            .window_config
                            .as_ref()
                            .is_some_and(|config| config.csd && config.titlebar_hidden);
                        let resize_dir = if !widget_hit {
                            csd_native::resize_direction_at(csd_active, win_w, win_h, *x, *y)
                        } else {
                            None
                        };
                        if let Some(direction) = resize_dir
                            && let Some(window) = &self.window
                        {
                            let _ = window.drag_resize_window(direction);
                        } else {
                            let start_drag = self.window_config.as_ref().is_some_and(|config| {
                                csd_native::should_start_drag(csd_native::DragStartQuery {
                                    csd_active: config.csd && config.titlebar_hidden,
                                    spec: csd_native::spec_from_config(config),
                                    width: win_w,
                                    height: win_h,
                                    x: *x,
                                    y: *y,
                                    widget_hit,
                                    left_button: true,
                                })
                            });
                            if start_drag && let Some(window) = &self.window {
                                let _ = window.drag_window();
                            }
                        }
                    }
                }
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Secondary,
                x,
                y,
            } => {
                if !self.widgets.pointer_blocked_by_overlay(*x, *y) {
                    self.handle_secondary_pointer_down(*x, *y);
                }
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                let pie_menu_active = self.widgets.pie_menu_drag_active();
                let pie_menu_pick = if pie_menu_active {
                    self.widgets.end_pie_menu_drag(*x, *y)
                } else {
                    None
                };
                if pie_menu_active {
                    self.widgets.cancel_button_press();
                    self.widgets.cancel_pointer_drag();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                if let Some(pick) = pie_menu_pick
                    && let Some(action_id) = pick.action_id
                {
                    self.notify_named_action(pick.id, action_id, pick.label);
                }
                let marquee_active = self.widgets.marquee_drag_rect().is_some();
                let marquee_actions = if marquee_active {
                    self.widgets.finish_marquee_drag(*x, *y)
                } else {
                    Vec::new()
                };
                if marquee_active {
                    for (target, value) in &marquee_actions {
                        if let Some(action_id) = self
                            .last_view_tree
                            .as_ref()
                            .and_then(|tree| tree.node(*target))
                            .and_then(|node| match &node.kind {
                                crate::view::ViewKind::Button {
                                    action_id: Some(action_id),
                                    ..
                                } => Some(action_id.clone()),
                                crate::view::ViewKind::SelectionItem { action_id, .. } => {
                                    Some(action_id.clone())
                                }
                                _ => None,
                            })
                        {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target: *target,
                                action_id,
                                value: Some(value.clone()),
                            });
                        }
                    }
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                let release_started = Instant::now();
                let pre_dispatch_ms = release_started
                    .saturating_duration_since(self.event_entry_instant)
                    .as_secs_f64()
                    * 1000.0;
                if let Some(release) = self.widgets.end_bottom_sheet_drag(*x, *y)
                    && release.dismissed
                {
                    if let Some(action) = release.dismiss_action {
                        self.notify_named_action(release.id, action, "dismissed".to_owned());
                    }
                    self.widgets.cancel_button_press();
                    self.widgets.cancel_pointer_drag();
                }
                let deck_release = self.widgets.end_deck_switcher_drag(*x, *y);
                if let Some(release) = &deck_release {
                    if let (Some(action), Some(index)) =
                        (release.dismiss_action.clone(), release.dismiss_index)
                    {
                        self.notify_named_action(release.id, action, index.to_string());
                    }
                    if let (Some(action), Some(index)) =
                        (release.change_action.clone(), release.active_index)
                    {
                        self.notify_named_action(release.id, action, index.to_string());
                    }
                    if release.moved {
                        self.widgets.cancel_button_press();
                        self.widgets.cancel_pointer_drag();
                    }
                }
                self.release_pointer_after_drag();
                self.widgets.end_scrollbar_drag();
                self.widgets.end_rating_drag();
                let _ = self.widgets.end_block_selection(*x, *y);
                self.text_selection.text_drag_origin = None;
                self.text_selection.block_text_selection = false;
                self.text_selection.selection_granularity = 1;
                let (context_menu_consumed, context_action) =
                    self.widgets.activate_context_menu_at(*x, *y);
                if context_menu_consumed {
                    if let Some((target, action_id)) = context_action {
                        self.dispatch_context_menu_action(target, action_id, Some((*x, *y)));
                    }
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.text_selection.selecting_text = false;
                    if let Some((id, Some(time))) =
                        self.widgets.end_timeline_drag(&mut self.view_state)
                    {
                        self.notify_timeline_scrub(id, time);
                    }
                    if let Some((id, value)) = self.widgets.end_slider_drag() {
                        self.notify_slider_release(id, value);
                    }
                    self.widgets.end_split_pane_drag();
                    self.widgets.end_table_column_drag();
                    if self.widgets.active_color_picker().is_some() {
                        let (changed, id, color) = self.widgets.end_color_picker_drag(*x, *y);
                        if changed {
                            self.notify_color_change(id, color.clone());
                        }
                        self.notify_color_release(id, color);
                    }
                    self.end_outbound_pointer_capture();
                    let (was_drag, drop_action, dragged_payload) =
                        self.widgets.end_pointer_drag(*x, *y);
                    // REQ-259: a released drag can leave a brief pseudo-stretch
                    // for the source's next paint; guarantee that paint happens.
                    if self.widgets.has_pending_drag_release_stretch()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    if was_drag {
                        self.widgets.cancel_button_press();
                        if let Some((id, action, payload, position)) = drop_action {
                            self.notify_drop_action(id, action, payload, position);
                        } else if let Some(payload) = dragged_payload {
                            // A managed internal drag released outside every
                            // target: apps may detach it into a floating
                            // window or discard it.
                            let scale = self.detach_hook_scale_factor();
                            let (origin_x, origin_y) = self.detach_hook_desktop_origin();
                            let physical_x = origin_x + (*x * scale).round() as i32;
                            let physical_y = origin_y + (*y * scale).round() as i32;
                            self.app.on_internal_drop_released_outside(
                                &payload, physical_x, physical_y,
                            );
                        }
                    } else {
                        if (self.widgets.end_gradient_drag() || self.widgets.end_curve_drag())
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                        let menu_hit = self.widgets.select_menu_contains(*x, *y);
                        let (select_changed, select_value) = if marquee_active {
                            (false, None)
                        } else {
                            self.widgets.activate_select_at(*x, *y)
                        };
                        if let Some(window) = &self.window
                            && select_changed
                        {
                            self.widgets.invalidate_paint_cache();
                            window.request_redraw();
                        }
                        if let Some((id, value)) = select_value {
                            self.notify_select_change(id, value);
                        } else if menu_hit {
                            self.widgets.cancel_button_press();
                        } else if !marquee_active
                            && let Some((target, value)) = self.widgets.selection_action_at(
                                *x,
                                *y,
                                self.modifiers,
                                crate::platform::DesktopPlatform::current(),
                            )
                            && let Some(action_id) = self
                                .last_view_tree
                                .as_ref()
                                .and_then(|tree| tree.node(target))
                                .and_then(|node| match &node.kind {
                                    crate::view::ViewKind::Button {
                                        action_id: Some(action_id),
                                        ..
                                    } => Some(action_id.clone()),
                                    crate::view::ViewKind::SelectionItem { action_id, .. } => {
                                        Some(action_id.clone())
                                    }
                                    _ => None,
                                })
                        {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target,
                                action_id,
                                value: Some(value),
                            });
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                            self.widgets.cancel_button_press();
                        } else if let Some(id) = self.widgets.end_button_press(*x, *y) {
                            self.activate_control(id, *x, *y);
                        } else if let Some(id) = self.widgets.end_overlay_dismiss(*x, *y) {
                            self.activate_overlay_dismiss(id);
                        }
                    }
                }
                self.pending_input_releases.record_release(
                    release_started,
                    pre_dispatch_ms,
                    release_started.elapsed().as_secs_f64() * 1000.0,
                );
            }
            AmeEvent::Resized { .. } => {
                if let Some(event_loop) = event_loop {
                    self.schedule_resize_redraw(event_loop);
                }
            }
            AmeEvent::RedrawRequested => self.render_primary_window(event_loop),
            AmeEvent::Touch {
                pointer_id,
                phase,
                x,
                y,
                ..
            } => {
                self.dispatch_primary_touch_event(event_loop, *pointer_id, *phase, *x, *y);
            }
            AmeEvent::CloseRequested => self.handle_primary_close_requested(event_loop),
            event => {
                self.dispatch_text_and_overlay_key_event(event_loop, event);
            }
        }
    }
}

/// Test-only override for the logical-to-physical scale used by the detach
/// hook. A native `Window` (and its `scale_factor`) cannot be constructed in a
/// unit test, so tests inject the scale the OS would have reported. The actual
/// scaling math stays in the production hook path.
#[cfg(test)]
pub(crate) mod detach_scale_override {
    use std::cell::Cell;

    thread_local! {
        pub(crate) static SCALE: Cell<Option<f64>> = const { Cell::new(None) };
        pub(crate) static ORIGIN: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    }
}

#[cfg(test)]
mod touch_routing_tests {
    use super::*;
    use crate::event::TouchPhase;

    fn make_button_app() -> (AmeApplication<crate::lang::AmeRuntime>, (f64, f64)) {
        let source = r#"
app TouchButtonProbe {
  window { title: "Touch" size: 320, 200 min_size: 200, 160 }
  action go_action {}
  view {
    Padding(16) {
      Button("Go", action: go_action)
    }
  }
}
"#;
        let runtime = crate::lang::compile("touch_button.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree lowers");
        let context = StateContext::default();
        let view_state = context.view_state_store();
        let mut app = AmeApplication::new(runtime, context, view_state);
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &tree,
                Viewport {
                    width: 320,
                    height: 200,
                },
                &mut app.view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws button");
        fn find_button_id(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
            if matches!(node.kind, crate::view::ViewKind::Button { .. }) {
                return Some(node.id);
            }
            node.children.iter().find_map(find_button_id)
        }
        let button_id = find_button_id(&tree.root).expect("button node exists");
        let [bx, by, bw, bh] = app
            .widgets
            .button_bounds(button_id)
            .expect("button bounds rendered");
        let (x, y) = (f64::from(bx + bw * 0.5), f64::from(by + bh * 0.5));
        app.last_view_tree = Some(std::sync::Arc::new(tree));
        (app, (x, y))
    }

    fn seed_active_touch(
        app: &mut AmeApplication<crate::lang::AmeRuntime>,
        id: u64,
        x: f64,
        y: f64,
        pressure: Option<f32>,
        scrolling: bool,
    ) {
        app.pointer_gestures.active_touch = Some(ActiveTouch {
            pointer_id: id,
            pressure,
            start_x: x,
            start_y: y,
            last_x: x,
            last_y: y,
            move_delta_x: 0.0,
            move_delta_y: 12.0,
            scroll_can_x: false,
            scroll_can_y: scrolling,
            down_dispatched: false,
            scrolling,
        });
    }

    #[test]
    fn primary_touch_tap_activates_button_once() {
        let (mut app, (x, y)) = make_button_app();
        seed_active_touch(&mut app, 7, x, y, Some(0.5), false);
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 7,
            phase: TouchPhase::Started,
            x,
            y,
            pressure: Some(0.5),
        });
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 7,
            phase: TouchPhase::Ended,
            x,
            y,
            pressure: Some(0.5),
        });
        assert_eq!(app.app.take_pending_action().as_deref(), Some("go_action"));
        assert!(app.app.take_pending_action().is_none());
    }

    #[test]
    fn primary_touch_cancel_and_scroll_do_not_activate_button() {
        let (mut app, (x, y)) = make_button_app();
        seed_active_touch(&mut app, 9, x, y, None, false);
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 9,
            phase: TouchPhase::Started,
            x,
            y,
            pressure: None,
        });
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 9,
            phase: TouchPhase::Cancelled,
            x,
            y,
            pressure: None,
        });
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 9,
            phase: TouchPhase::Ended,
            x,
            y,
            pressure: None,
        });
        assert!(app.app.take_pending_action().is_none());

        // Scroll transition also suppresses button activation on lift.
        seed_active_touch(&mut app, 11, x, y, None, true);
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 11,
            phase: TouchPhase::Ended,
            x,
            y,
            pressure: None,
        });
        assert!(app.app.take_pending_action().is_none());
    }

    #[test]
    fn secondary_unaccepted_touch_is_ignored() {
        let (mut app, (x, y)) = make_button_app();
        seed_active_touch(&mut app, 1, x, y, None, false);
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 2,
            phase: TouchPhase::Started,
            x,
            y,
            pressure: None,
        });
        app.dispatch_pointer_event_for_test(&AmeEvent::Touch {
            pointer_id: 2,
            phase: TouchPhase::Ended,
            x,
            y,
            pressure: None,
        });
        assert!(app.app.take_pending_action().is_none());
    }
}
