//! Primary-window Secondary press, MenuBar click, and Canvas context menus (#114, #115).

use super::*;

impl<A: App> AmeApplication<A> {
    /// Routes `PointerButton::Secondary` in the primary window (#114, #115):
    /// 1. Delivers the secondary press to `App::on_canvas_pointer_event` (if over a Canvas).
    /// 2. Queries `App::on_canvas_context_menu(canvas_id, local_x, local_y)` for
    ///    hit-bound dynamic items at right-click time.
    /// 3. Falls back to `WidgetRenderer::open_context_menu_at(x, y)` for `.context_menu()`.
    pub(crate) fn handle_secondary_pointer_down(&mut self, x: f64, y: f64) {
        self.text_selection.selecting_text = false;
        self.widgets.cancel_pointer_drag();
        self.widgets.cancel_button_press();

        let secondary_event = AmeEvent::PointerDown {
            button: crate::event::PointerButton::Secondary,
            x,
            y,
        };
        if self.dispatch_canvas_pointer(&secondary_event) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return;
        }

        if let Some((canvas_id, bounds)) = self
            .widgets
            .canvas_at(x, y)
            .map(|(id, b)| (id.to_owned(), b))
        {
            let local_x = x - f64::from(bounds.x);
            let local_y = y - f64::from(bounds.y);
            let items = self
                .app
                .on_canvas_context_menu(&canvas_id, local_x, local_y);
            if !items.is_empty()
                && self
                    .widgets
                    .open_dynamic_context_menu_at(crate::view::ViewId(0), x, y, items)
            {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return;
            }
        }

        if self.widgets.open_context_menu_at(x, y)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }
}

impl<A: App> AmeApplication<A> {
    pub(super) fn activate_notification_panel_focused(&mut self) {
        match self.widgets.notification_panel_activate_focused() {
            Some(crate::widgets::toast_overlay::NotificationPanelAction::Retry(action_id)) => {
                self.app
                    .on_event(&crate::event::AmeEvent::NotificationRetry { action_id });
            }
            Some(crate::widgets::toast_overlay::NotificationPanelAction::Cancel(action_id)) => {
                self.app
                    .on_event(&crate::event::AmeEvent::NotificationCancel { action_id });
            }
            Some(_) | None => {}
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl<A: App> AmeApplication<A> {
    /// Opens a declarative `.context_menu()` at `(x, y)` in response to a
    /// touch long-press, cancelling any in-flight press/drag so the subsequent
    /// finger release does not activate the underlying row (#1447).
    #[allow(dead_code)]
    pub(crate) fn handle_touch_long_press(&mut self, x: f64, y: f64) -> bool {
        self.text_selection.selecting_text = false;
        self.widgets.cancel_pointer_drag();
        self.widgets.cancel_button_press();
        self.pointer_gestures.suppress_scroll_stop_click = true;
        if self.widgets.open_context_menu_at(x, y) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            true
        } else {
            self.pointer_gestures.suppress_scroll_stop_click = false;
            false
        }
    }
}

#[cfg(test)]
mod touch_long_press_tests {
    use super::*;

    #[test]
    fn touch_long_press_returns_false_without_menu_and_clears_suppression() {
        let state_context = crate::state::StateContext::default();
        let mut app = AmeApplication::new(
            {
                struct DummyApp;
                impl App for DummyApp {}
                DummyApp
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        assert!(!app.handle_touch_long_press(50.0, 50.0));
        assert!(!app.pointer_gestures.suppress_scroll_stop_click);
    }
}
