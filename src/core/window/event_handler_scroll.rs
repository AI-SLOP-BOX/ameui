use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn consume_scroll_stop_event(&mut self, event: &AmeEvent) -> bool {
        use crate::event::PointerButton::Primary;
        match event {
            AmeEvent::PointerDown { button: Primary, x, y }
                if !self.pointer_gestures.suppress_scroll_stop_click =>
            {
                let stopped = self.widgets.stop_scroll_animation_at(*x, *y);
                if stopped {
                    self.pointer_gestures.suppress_scroll_stop_click = true;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                stopped
            }
            AmeEvent::PointerUp { button: Primary, .. }
                if self.pointer_gestures.suppress_scroll_stop_click =>
            {
                self.pointer_gestures.suppress_scroll_stop_click = false;
                true
            }
            AmeEvent::PointerDown { button: Primary, .. }
                if self.pointer_gestures.suppress_scroll_stop_click =>
            {
                self.pointer_gestures.suppress_scroll_stop_click = false;
                false
            }
            _ => false,
        }
    }
}
