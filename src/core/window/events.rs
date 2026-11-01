use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn notify_text_change(&mut self, id: crate::view::ViewId, value: String) {
        self.runtime.actions.invoke_text_change(id, value.clone());
        self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextChange,
                self.runtime
                    .widgets
                    .focused_text_value()
                    .map(event::ActionValue::Text),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    pub(super) fn notify_slider_change(&mut self, id: crate::view::ViewId, value: f32) {
        self.runtime.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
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

    pub(super) fn notify_split_pane_change(&mut self, id: crate::view::ViewId, ratio: f32) {
        self.runtime.widgets.invalidate_paint_cache();
        self.runtime.actions.invoke_split_pane_change(id, ratio);
        self.app
            .on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SplitPaneChange,
                Some(event::ActionValue::Number(f64::from(ratio))),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.runtime.window {
            window.request_redraw();
        }
    }

    pub(super) fn notify_named_action(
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
    }

    pub(super) fn notify_hover_actions(&mut self) {
        for (target, action_id) in self.runtime.widgets.take_hover_actions() {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
    }

    pub(super) fn notify_focus_actions(&mut self) {
        for (target, action_id) in self.runtime.widgets.take_focus_actions() {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
    }

    pub(super) fn notify_drop_action(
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
    }

    pub(super) fn notify_select_change(&mut self, id: crate::view::ViewId, value: String) {
        self.runtime.widgets.invalidate_paint_cache();
        self.runtime.actions.invoke_select_change(id, value.clone());
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SelectChange,
                Some(event::ActionValue::Text(value)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.runtime.window {
            window.request_redraw();
        }
    }

    pub(super) fn submit_text(&mut self, id: crate::view::ViewId) {
        self.runtime.actions.invoke_text_submit(id);
        if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextSubmit,
                self.runtime
                    .widgets
                    .focused_text_value()
                    .map(event::ActionValue::Text),
            )
        }) {
            self.app.on_event(&action);
        }
    }
}
