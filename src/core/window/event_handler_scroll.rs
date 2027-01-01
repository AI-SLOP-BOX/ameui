use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn consume_scroll_stop_event(&mut self, event: &AmeEvent) -> bool {
        use crate::event::PointerButton::Primary;
        match event {
            AmeEvent::PointerDown {
                button: Primary,
                x,
                y,
            } if !self.pointer_gestures.suppress_scroll_stop_click => {
                let stopped = self.widgets.stop_scroll_animation_at(*x, *y);
                if stopped {
                    self.pointer_gestures.suppress_scroll_stop_click = true;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                stopped
            }
            AmeEvent::PointerUp {
                button: Primary, ..
            } if self.pointer_gestures.suppress_scroll_stop_click => {
                self.pointer_gestures.suppress_scroll_stop_click = false;
                true
            }
            AmeEvent::PointerDown {
                button: Primary, ..
            } if self.pointer_gestures.suppress_scroll_stop_click => {
                self.pointer_gestures.suppress_scroll_stop_click = false;
                false
            }
            AmeEvent::Touch {
                phase: crate::event::TouchPhase::Cancelled,
                ..
            } => {
                self.reset_scroll_stop_suppression();
                self.widgets.cancel_pie_menu_drag();
                false
            }
            _ => false,
        }
    }

    /// Clears pending scroll-stop click suppression on touch cancellation or a new gesture (#1303).
    pub(super) fn reset_scroll_stop_suppression(&mut self) {
        self.pointer_gestures.suppress_scroll_stop_click = false;
    }
}

impl<A: super::super::App> super::super::AmeApplication<A> {
    pub(in crate::core::window) fn handle_accessibility_runtime_event(
        &mut self,
        event: super::super::AccessKitEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_none_or(|window| window.id() != event.window_id)
        {
            return;
        }
        match event.window_event {
            super::super::AccessKitWindowEvent::InitialTreeRequested => {
                self.accessibility_active = true;
                self.widgets.set_accessibility_enabled(true);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            super::super::AccessKitWindowEvent::AccessibilityDeactivated => {
                self.accessibility_active = false;
                self.widgets.set_accessibility_enabled(false);
            }
            super::super::AccessKitWindowEvent::ActionRequested(request) => {
                self.handle_accessibility_action(request);
            }
        }
    }
}
