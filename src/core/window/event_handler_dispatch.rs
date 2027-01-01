use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn handle_ame_window_event(
        &mut self,
        ame_event: &AmeEvent,
        scale_factor: f64,
        precise_scroll: bool,
    ) {
        match &ame_event {
            AmeEvent::PointerMoved { x, y } => {
                if let Some(window) = &self.window {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                        .on_pointer_activity();
                }
                self.maybe_confine_text_selection(*x, *y);
                if self.widgets.update_marquee_drag(*x, *y)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
                if self.widgets.update_pie_menu_drag(*x, *y)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
                let _ = self.dispatch_canvas_pointer(ame_event);
                self.widgets
                    .sync_canvas_tooltip_for_point(*x, *y, |canvas_id, lx, ly| {
                        self.app.canvas_tooltip(canvas_id, lx, ly)
                    });
                if self.widgets.update_bottom_sheet_drag(*x, *y) {
                    self.widgets.cancel_button_press();
                    self.widgets.cancel_pointer_drag();
                    self.text_selection.selecting_text = false;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                if self.widgets.update_deck_switcher_drag(*x, *y) {
                    self.widgets.cancel_button_press();
                    self.widgets.cancel_pointer_drag();
                    self.text_selection.selecting_text = false;
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                let hover_changed = self.widgets.update_hover(*x, *y);
                self.notify_hover_actions();
                if let Some((id, action_id, payload)) = self.widgets.update_rating_drag(*x, *y) {
                    self.notify_named_action(id, action_id, payload);
                }
                let inspector_changed = self.app.show_layout_inspector_overlay()
                    && self.widgets.update_inspector_pointer(*x as f32, *y as f32);
                if (hover_changed || inspector_changed)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
                if self.widgets.drag_scrollbar(&mut self.view_state, *x, *y)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
                self.widgets.move_external_file_drag(*x, *y);
                if let Some((id, action, payload)) = self.widgets.update_pointer_drag(*x, *y) {
                    self.widgets.cancel_button_press();
                    self.text_selection.selecting_text = false;
                    self.notify_named_action(id, action, payload);
                    self.begin_outbound_pointer_capture();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                if self.widgets.pointer_drag_active() {
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                if let Some(update) =
                    self.widgets
                        .update_timeline_drag(&mut self.view_state, *x, *y)
                {
                    if let Some(time) = update.scrub_time {
                        self.notify_timeline_scrub(update.id, time);
                    }
                    if let Some((zoom, offset)) = update.navigation {
                        self.notify_timeline_navigation(update.id, zoom, offset);
                    }
                    if let Some((index, time)) = update.marker_move {
                        self.notify_timeline_marker_move(update.id, index, time);
                    }
                    if let Some((index, start, end)) = update.marker_range_change {
                        self.notify_timeline_marker_range_change(update.id, index, start, end);
                    }
                    if let Some((start, end)) = update.loop_change {
                        self.notify_timeline_loop_change(update.id, start, end);
                    }
                    if let Some((start, end)) = update.selection_change {
                        self.notify_timeline_selection_change(update.id, start, end);
                    }
                    // Optimistic drag feedback lives in the widget bounds;
                    // repaint even when the host callback keeps state put.
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                if let Some((id, css)) = self.widgets.update_gradient_drag(*x) {
                    self.notify_gradient_change(id, css);
                }
                if let Some((id, json)) = self.widgets.update_curve_drag(*x, *y) {
                    self.notify_curve_change(id, json);
                }
                self.widgets.set_slider_fine_scrub(self.modifiers.shift);
                if let Some((id, value)) = self.widgets.update_slider_drag(*x, *y) {
                    self.notify_slider_change(id, value);
                }
                if let Some((id, color)) = self.widgets.update_color_picker_drag(*x, *y) {
                    self.notify_color_change(id, color);
                }
                if let Some((id, ratio)) = self.widgets.update_split_pane_drag(*x, *y) {
                    self.notify_split_pane_change(id, ratio);
                }
                if let Some((id, column, width)) = self.widgets.update_table_column_drag(*x) {
                    self.notify_table_column_width_change(id, column, width);
                }
                if self.text_selection.selecting_text {
                    let sel_changed = if self.text_selection.block_text_selection {
                        self.widgets.update_block_selection(*x, *y)
                    } else {
                        let origin = self.text_selection.text_drag_origin.unwrap_or((*x, *y));
                        self.widgets.select_to_point_with_granularity(
                            *x,
                            *y,
                            origin,
                            self.text_selection.selection_granularity,
                        )
                    };
                    if sel_changed {
                        self.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                }
            }
            AmeEvent::PointerLeft => {
                self.widgets.cancel_bottom_sheet_drag();
                self.widgets.cancel_deck_switcher_drag();
                self.widgets.clear_hover();
                self.widgets.clear_hover_immediately();
                self.notify_hover_actions();
                let inspector_changed = self.widgets.clear_inspector_pointer();
                self.widgets.cancel_pointer_drag();
                if inspector_changed && let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::FileDragEntered { path, x, y } => {
                let point = (*x).zip(*y).or_else(|| {
                    self.pointer_position
                        .map(|(x, y)| (x / scale_factor, y / scale_factor))
                });
                if let Some((x, y)) = point {
                    self.widgets.update_external_file_drag(path.clone(), x, y);
                }
            }
            AmeEvent::FileDragExited => {
                self.widgets.clear_external_file_drag();
            }
            AmeEvent::FileDropped { .. } => {
                self.widgets.cancel_pointer_drag();
                self.widgets.clear_external_file_drag();
            }
            AmeEvent::Scroll { delta_x, delta_y } => {
                if self.dispatch_canvas_scroll(ame_event) {
                    // The canvas under the pointer consumed the wheel;
                    // underlying scroll containers must not also scroll.
                } else if self.dispatch_timeline_scroll(ame_event) {
                    // A timeline consumed the wheel (pan or modifier zoom).
                } else if let Some((x, y)) = self.pointer_position {
                    let (x, y) = (x / scale_factor, y / scale_factor);
                    let inspector_scrolled = self.app.show_layout_inspector_overlay()
                        && self
                            .widgets
                            .scroll_inspector_at(x as f32, y as f32, *delta_y);
                    let menu_scrolled =
                        !inspector_scrolled && self.widgets.scroll_select_menu_at(x, y, *delta_y);
                    let (scroll_dx, scroll_dy) = if *delta_x == 0.0 && self.modifiers.shift {
                        (*delta_y, 0.0)
                    } else {
                        (*delta_x, *delta_y)
                    };
                    let content_scrolled = !inspector_scrolled
                        && !menu_scrolled
                        && self.widgets.scroll_at_with_axes(
                            x,
                            y,
                            scroll_dx,
                            scroll_dy,
                            precise_scroll,
                        );
                    if inspector_scrolled || menu_scrolled || content_scrolled {
                        if menu_scrolled {
                            self.widgets.invalidate_paint_cache();
                        }
                        if let Some(window) = self.window.clone() {
                            self.sync_ime_cursor_area(&window);
                            window.request_redraw();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Cancels all active widget drag captures and text/canvas drag state
    /// without terminating an ongoing touch scroll.
    pub(crate) fn cancel_active_widget_drags(&mut self) {
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        self.text_selection.selecting_text = false;
        self.text_selection.text_drag_origin = None;
        self.cancel_all_widget_drags(false);
    }

    pub(crate) fn emit_cancelled_primary_touch(&mut self) -> bool {
        let Some(active) = self.pointer_gestures.active_touch.take() else {
            return false;
        };
        self.app.on_event(&AmeEvent::Touch {
            pointer_id: active.pointer_id,
            phase: crate::event::TouchPhase::Cancelled,
            x: active.last_x,
            y: active.last_y,
            pressure: active.pressure,
        });
        true
    }

    pub(crate) fn cancel_active_primary_touch(&mut self) {
        self.cancel_active_widget_drags();
        self.widgets.end_touch_scroll();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn dispatch_synthetic_touch_pointer(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        event: &AmeEvent,
    ) {
        if self.dispatch_canvas_pointer(event) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return;
        }
        self.dispatch_ame_event_pointer_inner(event_loop, event);
    }

    pub(crate) fn dispatch_primary_touch_event(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        pointer_id: u64,
        phase: crate::event::TouchPhase,
        x: f64,
        y: f64,
    ) {
        let Some(active) = self
            .pointer_gestures
            .active_touch
            .filter(|active| active.pointer_id == pointer_id)
        else {
            return;
        };
        match phase {
            crate::event::TouchPhase::Started => {
                let down = AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    x,
                    y,
                };
                if self.consume_scroll_stop_event(&down) {
                    return;
                }
                // Defer synthetic PointerDown inside scrollable containers until a tap
                // or child-axis drag wins over scroll slop so text focus and IME never
                // activate on the start of a scroll gesture (#1313).
                if active.scroll_can_x || active.scroll_can_y {
                    return;
                }
                if let Some(slot) = self.pointer_gestures.active_touch.as_mut() {
                    slot.down_dispatched = true;
                }
                self.dispatch_synthetic_touch_pointer(event_loop, &down);
            }
            crate::event::TouchPhase::Moved => {
                if active.scrolling {
                    // Scrolling takes ownership of the touch so a tap never fires on lift.
                    self.pointer_gestures.suppress_scroll_stop_click = false;
                    self.cancel_active_widget_drags();
                    let scrolled = self.widgets.touch_scroll_at_with_axes(
                        x,
                        y,
                        active.move_delta_x,
                        active.move_delta_y,
                    );
                    if scrolled && let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if !self.pointer_gestures.suppress_scroll_stop_click {
                    if !active.down_dispatched && !(active.scroll_can_x || active.scroll_can_y) {
                        let down = AmeEvent::PointerDown {
                            button: crate::event::PointerButton::Primary,
                            x: active.start_x,
                            y: active.start_y,
                        };
                        if let Some(slot) = self.pointer_gestures.active_touch.as_mut() {
                            slot.down_dispatched = true;
                        }
                        self.dispatch_synthetic_touch_pointer(event_loop, &down);
                    }
                    if active.down_dispatched || !(active.scroll_can_x || active.scroll_can_y) {
                        let moved = AmeEvent::PointerMoved { x, y };
                        self.handle_ame_window_event(&moved, 1.0, false);
                    }
                }
            }
            crate::event::TouchPhase::Ended => {
                if active.scrolling {
                    self.pointer_gestures.suppress_scroll_stop_click = false;
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    if self.pointer_gestures.suppress_scroll_stop_click {
                        self.pointer_gestures.suppress_scroll_stop_click = false;
                        return;
                    }
                    if !active.down_dispatched {
                        let down = AmeEvent::PointerDown {
                            button: crate::event::PointerButton::Primary,
                            x: active.start_x,
                            y: active.start_y,
                        };
                        if !self.consume_scroll_stop_event(&down) {
                            if let Some(slot) = self.pointer_gestures.active_touch.as_mut() {
                                slot.down_dispatched = true;
                            }
                            self.dispatch_synthetic_touch_pointer(event_loop, &down);
                        }
                    }
                    let up = AmeEvent::PointerUp {
                        button: crate::event::PointerButton::Primary,
                        x,
                        y,
                    };
                    if self.consume_scroll_stop_event(&up) {
                        return;
                    }
                    self.dispatch_synthetic_touch_pointer(event_loop, &up);
                }
            }
            crate::event::TouchPhase::Cancelled => {
                self.pointer_gestures.suppress_scroll_stop_click = false;
                self.cancel_active_primary_touch();
            }
        }
    }
}
