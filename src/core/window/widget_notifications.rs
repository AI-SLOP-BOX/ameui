use super::super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn notify_timeline_navigation(
        &mut self,
        id: crate::view::ViewId,
        zoom: f32,
        offset: f64,
    ) {
        self.actions.invoke_timeline_zoom(id, zoom);
        self.actions.invoke_timeline_pan(id, offset);
        self.actions.invoke_timeline_navigation(id, zoom, offset);
        self.dispatch_timeline_action(id, event::TimelineInput::Navigate { zoom, offset });
    }

    /// Delivers a marker flag drag to the host's `on_marker_move` callback.
    pub(crate) fn notify_timeline_marker_move(
        &mut self,
        id: crate::view::ViewId,
        index: usize,
        time: f64,
    ) {
        self.actions.invoke_timeline_marker_move(id, index, time);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerMove { index, time });
    }

    pub(crate) fn notify_timeline_marker_range_change(
        &mut self,
        id: crate::view::ViewId,
        index: usize,
        start: f64,
        end: f64,
    ) {
        self.actions
            .invoke_timeline_marker_range_change(id, index, start, end);
        self.dispatch_timeline_action(
            id,
            event::TimelineInput::MarkerRangeChange { index, start, end },
        );
    }

    /// Delivers a ruler double-click add request to the host's `on_marker_add`.
    pub(crate) fn notify_timeline_marker_add(&mut self, id: crate::view::ViewId, time: f64) {
        self.actions.invoke_timeline_marker_add(id, time);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerAdd(time));
    }

    /// Delivers a marker flag double-click delete request to `on_marker_delete`.
    pub(crate) fn notify_timeline_marker_delete(&mut self, id: crate::view::ViewId, index: usize) {
        self.actions.invoke_timeline_marker_delete(id, index);
        self.dispatch_timeline_action(id, event::TimelineInput::MarkerDelete(index));
    }

    /// Delivers a loop region drag (resize or move) to `on_loop_region_change`.
    pub(crate) fn notify_timeline_loop_change(
        &mut self,
        id: crate::view::ViewId,
        start: f64,
        end: f64,
    ) {
        self.actions.invoke_timeline_loop_change(id, start, end);
        self.dispatch_timeline_action(id, event::TimelineInput::LoopChange { start, end });
    }

    /// Delivers a selection range drag (resize or move) to `on_selection_change`.
    pub(crate) fn notify_timeline_selection_change(
        &mut self,
        id: crate::view::ViewId,
        start: f64,
        end: f64,
    ) {
        self.actions
            .invoke_timeline_selection_change(id, start, end);
        self.dispatch_timeline_action(id, event::TimelineInput::SelectionChange { start, end });
    }

    pub(super) fn dispatch_timeline_action(
        &mut self,
        id: crate::view::ViewId,
        input: event::TimelineInput,
    ) {
        if let Some(action) = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| event::timeline_action_invoked(tree, id, input))
        {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_slider_change(&mut self, id: crate::view::ViewId, value: f32) {
        let key = format!("slider:{}", id.0);
        if !self.slider_undo_coalescer.is_dragging(&key) {
            self.slider_undo_coalescer.begin_drag(key.clone());
        }
        self.slider_undo_coalescer.update(&key, value);
        self.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SliderChange,
                Some(event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_table_column_width_change(
        &mut self,
        id: crate::view::ViewId,
        column: u32,
        width: f32,
    ) {
        self.widgets.invalidate_paint_cache();
        self.app.on_event(&AmeEvent::TableColumnWidthChanged {
            target: id,
            column,
            width,
        });
    }

    pub(crate) fn notify_split_pane_change(&mut self, id: crate::view::ViewId, ratio: f32) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_split_pane_change(id, ratio);
        self.app
            .on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SplitPaneChange,
                Some(event::ActionValue::Number(f64::from(ratio))),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Dispatches queued hover enter/exit actions to the app.
    pub(crate) fn notify_hover_actions(&mut self) {
        for (target, action_id) in self.widgets.take_hover_actions() {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
    }

    pub(crate) fn notify_named_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Text(payload)),
        });
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_drop_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
        position: event::DropPosition,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Drop { payload, position }),
        });
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn dispatch_text_action(
        &mut self,
        id: crate::view::ViewId,
        kind: event::ActionKind,
        value: Option<String>,
    ) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(tree, id, kind, value.map(event::ActionValue::Text))
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn notify_select_change(&mut self, id: crate::view::ViewId, value: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_select_change(id, value.clone());
        self.dispatch_text_action(id, event::ActionKind::SelectChange, Some(value));
    }

    /// Delivers a curve edit to `on_change` and the declared action as the
    /// canonical JSON points string.
    pub(crate) fn notify_curve_change(&mut self, id: crate::view::ViewId, json: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_curve_change(id, json.clone());
        self.dispatch_text_action(id, event::ActionKind::CurveChange, Some(json));
    }

    /// Delivers a gradient edit to `on_change` and the declared action as
    /// the canonical CSS string.
    pub(crate) fn notify_gradient_change(&mut self, id: crate::view::ViewId, css: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_gradient_change(id, css.clone());
        self.dispatch_text_action(id, event::ActionKind::GradientChange, Some(css));
    }

    /// Delivers a chosen font family to `on_change` and the declared action.
    pub(crate) fn notify_font_change(&mut self, id: crate::view::ViewId, family: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_font_change(id, family.clone());
        self.dispatch_text_action(id, event::ActionKind::FontChange, Some(family));
    }

    /// Delivers a command palette query edit to the host's `on_query` callback.
    pub(crate) fn notify_palette_query(&mut self, id: crate::view::ViewId, query: String) {
        self.actions.invoke_palette_query(id, query);
    }

    /// Reads the focused palette's query and delivers it to `on_query`.
    pub(crate) fn deliver_palette_query(&mut self) {
        if let Some((id, query)) = self.widgets.focused_palette_query(&mut self.view_state) {
            self.notify_palette_query(id, query);
        }
    }

    /// Delivers a chosen command to `on_change` and the declared action with
    /// the command's stable id as the text value.
    pub(crate) fn notify_palette_selection(&mut self, id: crate::view::ViewId, command_id: String) {
        self.widgets.invalidate_paint_cache();
        self.actions
            .invoke_palette_selection(id, command_id.clone());
        self.dispatch_text_action(id, event::ActionKind::CommandSelect, Some(command_id));
    }

    pub(crate) fn submit_text(&mut self, id: crate::view::ViewId) {
        if let Some((_, pending)) = self.text_change_debounces.remove(&id) {
            self.debounce_due = self
                .text_change_debounces
                .values()
                .map(|(due, _)| *due)
                .min();
            self.dispatch_text_change(id, pending);
        }
        let value = self.widgets.focused_text_value();
        self.actions
            .invoke_text_submit_with_value(id, value.clone());
        self.dispatch_text_action(id, event::ActionKind::TextSubmit, value);
    }
}
