use super::*;

impl<A: App> UiTestHarness<A> {
    /// Pans or zooms a timeline under a logical pointer position, mirroring
    /// the window runtime's wheel routing. `zoom_modifier` enables Ctrl/⌘
    /// style zoom-around-cursor.
    pub fn scroll_timeline_at(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        zoom_modifier: bool,
    ) -> Result<bool, UiTestError> {
        let (consumed, nav) = self.renderer.scroll_timeline_at(
            &mut self.state,
            x,
            y,
            delta_x,
            delta_y,
            zoom_modifier,
        );
        if consumed {
            if let Some((id, zoom, offset)) = nav {
                self.notify_timeline_navigation(id, zoom, offset);
            }
            self.rebuild()?;
        }
        Ok(consumed)
    }

    /// Drags a timeline from `from` to `to` in logical viewport coordinates,
    /// mirroring the window runtime's pointer-down/move/up routing: ruler
    /// drags scrub, marker flags and region boundary handles deliver edit
    /// callbacks, painted region bands in the track area move whole regions,
    /// and remaining track drags pan. Returns whether a timeline owned the
    /// gesture.
    pub fn drag_timeline(&mut self, from: (f64, f64), to: (f64, f64)) -> Result<bool, UiTestError> {
        self.renderer.set_focus_at(from.0, from.1);
        let Some(outcome) = self
            .renderer
            .begin_timeline_drag(&mut self.state, from.0, from.1)
        else {
            return Ok(false);
        };
        let (id, time) = match outcome {
            crate::widgets::TimelinePressOutcome::Drag { id, scrub_time } => (id, scrub_time),
            crate::widgets::TimelinePressOutcome::MarkerAdd { id, time } => {
                self.notify_timeline_marker_add(id, time);
                self.rebuild()?;
                return Ok(true);
            }
            crate::widgets::TimelinePressOutcome::MarkerDelete { id, index } => {
                self.notify_timeline_marker_delete(id, index);
                self.rebuild()?;
                return Ok(true);
            }
        };
        if let Some(time) = time {
            self.notify_timeline_scrub(id, time);
        }
        if let Some(update) = self
            .renderer
            .update_timeline_drag(&mut self.state, to.0, to.1)
        {
            if let Some(time) = update.scrub_time {
                self.notify_timeline_scrub(update.id, time);
            }
            if let Some((zoom, offset)) = update.navigation {
                self.notify_timeline_navigation(update.id, zoom, offset);
            }
            if let Some((index, time)) = update.marker_move {
                self.actions
                    .invoke_timeline_marker_move(update.id, index, time);
                self.dispatch_timeline_action(
                    update.id,
                    crate::event::TimelineInput::MarkerMove { index, time },
                );
            }
            if let Some((start, end)) = update.loop_change {
                self.actions
                    .invoke_timeline_loop_change(update.id, start, end);
                self.dispatch_timeline_action(
                    update.id,
                    crate::event::TimelineInput::LoopChange { start, end },
                );
            }
            if let Some((start, end)) = update.selection_change {
                self.actions
                    .invoke_timeline_selection_change(update.id, start, end);
                self.dispatch_timeline_action(
                    update.id,
                    crate::event::TimelineInput::SelectionChange { start, end },
                );
            }
        }
        if let Some((id, Some(final_time))) = self.renderer.end_timeline_drag(&mut self.state) {
            self.notify_timeline_scrub(id, final_time);
        }
        self.rebuild()?;
        Ok(true)
    }

    /// Fires text-field `on_focus_change` callbacks when the focused field
    /// changed since the previous interaction, mirroring the window runtime.
    pub(crate) fn notify_text_focus_transitions(&mut self) {
        let current = self.renderer.focused_text_field_identity().cloned();
        if current == self.last_focused_text {
            return;
        }
        if let Some(previous) = self.last_focused_text.take()
            && let Some(id) = self.renderer.text_field_id_for_identity(&previous)
        {
            self.actions.invoke_text_focus_change(id, false);
        }
        if let Some(identity) = current {
            let id = self.renderer.text_field_id_for_identity(&identity);
            if let Some(id) = id {
                self.actions.invoke_text_focus_change(id, true);
                self.last_focused_text = Some(identity);
            }
        }
    }

    /// Insert committed text into the focused field and dispatch the same
    /// change callbacks/events as the native runtime.
    pub fn type_text(&mut self, text: &str) -> Result<bool, UiTestError> {
        if self.renderer.searchable_select_open() {
            if self.renderer.select_search_append(text) {
                self.draw_current()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.renderer.palette_focused() {
            if self.renderer.palette_append_text(&mut self.state, text) {
                if let Some((id, query)) = self.renderer.focused_palette_query(&mut self.state) {
                    self.actions.invoke_palette_query(id, query);
                }
                self.rebuild()?;
                return Ok(true);
            }
            return Ok(false);
        }
        let Some((id, value)) = self.renderer.insert_text(text) else {
            return Ok(false);
        };
        self.notify_text_change(id, value);
        self.renderer.invalidate_paint_cache();
        self.rebuild()?;
        Ok(true)
    }

    /// Read the current text value of the focused text field, if any.
    pub fn focused_text_value(&mut self) -> Option<String> {
        self.renderer.focused_text_value()
    }

    /// Send an IME preedit update to the focused text field.
    ///
    /// The committed field value remains unchanged until [`Self::ime_commit`]
    /// is called, matching the native composition lifecycle.
    pub fn ime_preedit(
        &mut self,
        text: String,
        cursor_range: Option<(usize, usize)>,
    ) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::ImePreedit {
            text: text.clone(),
            cursor_range,
        });
        // REQ-394: mirror the native window runtime — palette / searchable
        // select route to their own preedit, the ordinary input path falls
        // back to the text field's inline composition.
        if self.renderer.searchable_select_open()
            && self.renderer.select_search_update_preedit(&text)
        {
            self.draw_current()?;
            return Ok(true);
        }
        if self.renderer.palette_focused() && self.renderer.palette_update_preedit(&text) {
            self.draw_current()?;
            return Ok(true);
        }
        let changed = self.renderer.update_preedit(text, cursor_range);
        if changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// Commit text produced by an IME and dispatch the normal text-change path.
    pub fn ime_commit(&mut self, text: &str) -> Result<bool, UiTestError> {
        self.app
            .on_event(&crate::event::AmeEvent::ImeCommit(text.to_owned()));
        if text.is_empty() {
            let changed = if self.renderer.searchable_select_open() {
                self.renderer.select_search_clear_preedit()
            } else if self.renderer.palette_focused() {
                self.renderer.palette_clear_preedit()
            } else {
                self.renderer.cancel_preedit()
            };
            if changed {
                self.draw_current()?;
            }
            return Ok(changed);
        }
        if self.renderer.searchable_select_open() && self.renderer.select_search_append(text) {
            self.rebuild()?;
            return Ok(true);
        }
        if self.renderer.palette_focused() {
            if self.renderer.palette_append_text(&mut self.state, text) {
                if let Some((id, query)) = self.renderer.focused_palette_query(&mut self.state) {
                    self.actions.invoke_palette_query(id, query);
                }
                self.rebuild()?;
                return Ok(true);
            }
            return Ok(false);
        }
        let Some((id, value)) = self.renderer.insert_text(text) else {
            return Ok(false);
        };
        self.notify_text_change(id, value);
        self.renderer.invalidate_paint_cache();
        self.rebuild()?;
        Ok(true)
    }

    /// Return the logical rectangle for a built-in button target.
    pub fn button_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.renderer.button_bounds(id)
    }

    /// Press and release at logical coordinates. Local Rust callbacks execute
    /// through the current action registry; the view is then rebuilt so callers
    /// can inspect the resulting state and tree.
    pub fn click(&mut self, x: f64, y: f64) -> Result<Option<ViewId>, UiTestError> {
        let result = self.click_inner(x, y);
        self.notify_text_focus_transitions();
        result
    }

    pub(crate) fn click_inner(&mut self, x: f64, y: f64) -> Result<Option<ViewId>, UiTestError> {
        self.renderer.set_focus_at(x, y);
        // Command palettes own the pointer first, mirroring the window
        // runtime: the query row takes keyboard focus and a command row
        // dispatches its id before button logic runs.
        match self.renderer.palette_pointer_down(&mut self.state, x, y) {
            crate::widgets::PalettePointerOutcome::Activated(id, command_id) => {
                self.actions.invoke_palette_selection(id, command_id);
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(Some(id));
            }
            crate::widgets::PalettePointerOutcome::Focused(_) => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::PalettePointerOutcome::Blurred => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
            }
            crate::widgets::PalettePointerOutcome::None => {}
        }
        // Timeline gestures own the ruler first, mirroring the window
        // runtime: a click in the ruler moves the playhead (or grabs a marker
        // flag / region handle) before button logic runs, and a double-click
        // requests a marker add/delete instead of starting a drag.
        if let Some(outcome) = self.renderer.begin_timeline_drag(&mut self.state, x, y) {
            match outcome {
                crate::widgets::TimelinePressOutcome::Drag { id, scrub_time } => {
                    if let Some(time) = scrub_time {
                        self.notify_timeline_scrub(id, time);
                    }
                    if let Some((id, Some(final_time))) =
                        self.renderer.end_timeline_drag(&mut self.state)
                    {
                        self.notify_timeline_scrub(id, final_time);
                    }
                }
                crate::widgets::TimelinePressOutcome::MarkerAdd { id, time } => {
                    self.notify_timeline_marker_add(id, time);
                }
                crate::widgets::TimelinePressOutcome::MarkerDelete { id, index } => {
                    self.notify_timeline_marker_delete(id, index);
                }
            }
            self.rebuild()?;
            return Ok(None);
        }
        // Notification center owns the pointer-down first, mirroring the
        // window runtime: retry pills dispatch NotificationRetry before the
        // widget chain; the panel toggle/chips/clear/dismiss are consumed too.
        if let Some(action_id) = self.renderer.notification_center_cancel_hit(x, y) {
            self.app
                .on_event(&crate::event::AmeEvent::NotificationCancel { action_id });
            self.rebuild()?;
            return Ok(None);
        }
        if let Some(action_id) = self.renderer.notification_center_retry_hit(x, y) {
            self.app
                .on_event(&crate::event::AmeEvent::NotificationRetry { action_id });
            self.rebuild()?;
            return Ok(None);
        }
        if self.renderer.notification_center_consume_click(x, y) {
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        // Pagination owns the pointer-down first, mirroring the window
        // runtime: the ◀/▶ buttons dispatch the bound page update before
        // other interaction logic runs.
        if let Some((id, page)) = self.renderer.click_pagination(x, y) {
            self.notify_pagination_change(id, page);
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        if let Some(id) = self.renderer.click_accordion(x, y) {
            self.renderer.invalidate_paint_cache();
            self.draw_current()?;
            return Ok(Some(id));
        }
        if let Some((id, value)) = self.renderer.click_stepper(x, y) {
            self.notify_stepper_change(id, value);
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(None);
        }
        // Date pickers own the pointer-down first, mirroring the window
        // runtime: navigation shifts the displayed month locally and a day
        // click dispatches the change before button logic runs.
        match self.renderer.click_date_picker(x, y) {
            crate::widgets::DatePickOutcome::Picked { id, date } => {
                self.notify_date_change(id, date);
                self.rebuild()?;
                return Ok(Some(id));
            }
            crate::widgets::DatePickOutcome::Navigate {
                identity,
                direction,
            } => {
                self.renderer.shift_displayed_month(&identity, direction);
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::DatePickOutcome::Repaint => {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(None);
            }
            crate::widgets::DatePickOutcome::Missed => {}
        }
        let Some(pressed) = self.renderer.begin_button_press(x, y) else {
            return Ok(None);
        };
        let Some(target) = self.renderer.end_button_press(x, y) else {
            return Ok(None);
        };
        if target != pressed {
            return Ok(None);
        }
        match self.tree.node(target).map(|node| &node.kind) {
            Some(crate::view::ViewKind::Switch { disabled: true, .. }) => return Ok(None),
            Some(crate::view::ViewKind::Switch { checked, .. }) => {
                let next = !*checked;
                self.actions.invoke_checkbox_change(target, next);
                self.app.on_event(&crate::event::AmeEvent::CheckboxChanged {
                    target,
                    checked: next,
                });
                if let Some(action) = crate::event::action_invoked(
                    &self.tree,
                    target,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                ) {
                    self.app.on_event(&action);
                }
            }
            Some(crate::view::ViewKind::Checkbox {
                checked,
                indeterminate,
                ..
            }) => {
                let next = if *indeterminate { true } else { !*checked };
                self.actions.invoke_checkbox_change(target, next);
                self.app.on_event(&crate::event::AmeEvent::CheckboxChanged {
                    target,
                    checked: next,
                });
                if let Some(action) = crate::event::action_invoked(
                    &self.tree,
                    target,
                    crate::event::ActionKind::CheckboxChange,
                    Some(crate::event::ActionValue::Checked(next)),
                ) {
                    self.app.on_event(&action);
                }
            }
            _ => {
                let handling = self.actions.press_handling(target);
                if handling != crate::view::ButtonPressHandling::ActionOnly {
                    self.actions
                        .invoke(target, crate::view::PressEvent { x, y });
                }
                if handling != crate::view::ButtonPressHandling::LocalOnly {
                    self.app
                        .on_event(&crate::event::AmeEvent::ButtonClicked(target));
                    let action_value = self.tree.node(target).and_then(|node| match &node.kind {
                        crate::view::ViewKind::Button { action_value, .. } => {
                            action_value.clone().map(crate::event::ActionValue::Text)
                        }
                        _ => None,
                    });
                    if let Some(action) = crate::event::action_invoked(
                        &self.tree,
                        target,
                        crate::event::ActionKind::ButtonPress,
                        action_value,
                    ) {
                        self.app.on_event(&action);
                    }
                }
            }
        }
        self.rebuild()?;
        Ok(Some(target))
    }

    /// Toggle a `Select` frame or pick an option from the open menu at the
    /// given logical coordinates — mirrors the window runtime's pointer
    /// release path for selects.
    #[doc(hidden)]
    pub fn select_tap(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        let (changed, value) = self.renderer.activate_select_at(x, y);
        if let Some((target, value)) = value {
            self.renderer.invalidate_paint_cache();
            self.actions.invoke_select_change(target, value.clone());
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SelectChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
        }
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    /// Click the visible (clip-intersected) center of a button identified from
    /// the current tree (#126).
    pub fn click_button(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        let center = match self.renderer.button_visible_center(id) {
            Some(pt) => Some(pt),
            None => {
                // After a repainting handler or scroll update, refresh once so
                // newly mounted or revealed buttons resolve against fresh bounds.
                self.rebuild()?;
                self.renderer.button_visible_center(id)
            }
        };
        let Some((x, y)) = center else {
            return Ok(false);
        };
        Ok(self.click(x, y)? == Some(id))
    }

    /// Click the visible (clip-intersected) center of a checkbox or switch
    /// identified from the current tree (#126).
    pub fn click_checkbox(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        let Some((x, y)) = self.renderer.button_visible_center(id) else {
            return Ok(false);
        };
        Ok(self.click(x, y)? == Some(id))
    }

    /// Drag a slider with Shift-style fine (0.1x) sensitivity (REQ-400).
    pub fn drag_slider_to_fine(&mut self, id: ViewId, fraction: f32) -> Result<bool, UiTestError> {
        self.renderer.set_slider_fine_scrub(true);
        let result = self.drag_slider_to(id, fraction);
        self.renderer.set_slider_fine_scrub(false);
        result
    }

    /// Drag a slider from its center to a normalized horizontal position.
    /// Every value change is routed through the app callback and host event
    /// path, then the tree is rebuilt when the drag ends.
    pub fn drag_slider_to(&mut self, id: ViewId, fraction: f32) -> Result<bool, UiTestError> {
        let Some([x, y, width, height]) = self.renderer.slider_paint_bounds(id) else {
            return Ok(false);
        };
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            return Ok(false);
        };
        let start_x = f64::from(x + width * 0.5);
        let center_y = f64::from(y + height * 0.5);
        let mut changed = false;
        if let Some((target, value)) = self.renderer.begin_slider_drag(start_x, center_y) {
            self.notify_slider_change(target, value);
            changed = true;
        }
        let target_x = x + 8.0 + (width - 16.0).max(1.0) * fraction;
        if let Some((target, value)) = self
            .renderer
            .update_slider_drag(f64::from(target_x), center_y)
        {
            self.notify_slider_change(target, value);
            changed = true;
        }
        if let Some((target, value)) = self.renderer.end_slider_drag() {
            // One commit per gesture, matching the native window runtime.
            self.actions.invoke_slider_release(target, value);
        }
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    /// Drive a split-pane drag from (x0, y0) to (x1, y1), mirroring the
    /// window runtime's pointer-down / pointer-move / pointer-up sequence.
    /// Returns whether the drag actually engaged the divider.
    #[doc(hidden)]
    pub fn split_pane_drag(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> Result<bool, UiTestError> {
        let start = self.renderer.begin_split_pane_drag(x0, y0);
        if let Some((target, ratio)) = start {
            self.actions.invoke_split_pane_change(target, ratio);
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SplitPaneChange,
                Some(crate::event::ActionValue::Number(f64::from(ratio))),
            ) {
                self.app.on_event(&action);
            }
        }
        let moved = self.renderer.update_split_pane_drag(x1, y1);
        if let Some((target, ratio)) = moved {
            self.actions.invoke_split_pane_change(target, ratio);
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                target,
                crate::event::ActionKind::SplitPaneChange,
                Some(crate::event::ActionValue::Number(f64::from(ratio))),
            ) {
                self.app.on_event(&action);
            }
        }
        let _ = self.renderer.end_split_pane_drag();
        self.rebuild()?;
        Ok(moved.is_some() || start.is_some())
    }
}
