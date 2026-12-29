use super::*;
use crate::platform::{CaptureWindowHandle, PointerCaptureError, PointerCapturePhase};

impl<A: App> AmeApplication<A> {
    fn capture_window_handle(&self) -> Option<CaptureWindowHandle> {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let window = self.window.as_ref()?;
            let handle = window.window_handle().ok()?;
            if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                return Some(CaptureWindowHandle {
                    raw: handle.hwnd.get() as usize,
                });
            }
            None
        }
        #[cfg(not(windows))]
        {
            self.window.as_ref().map(|_| CaptureWindowHandle::default())
        }
    }

    /// Requests OS-level pointer capture when a DragSource transaction becomes
    /// active. A platform without a native backend logs nothing and leaves the
    /// in-window drag transaction as the fallback.
    pub(crate) fn begin_outbound_pointer_capture(&mut self) {
        if self.outbound_pointer_capture.is_active() {
            return;
        }
        let Some(handle) = self.capture_window_handle() else {
            return;
        };
        if let Err(error) = self.outbound_pointer_capture.start(handle) {
            match error {
                PointerCaptureError::Unsupported => {}
                other => eprintln!("Ame UI could not capture the pointer for drag: {other}"),
            }
        }
    }

    pub(crate) fn end_outbound_pointer_capture(&mut self) {
        self.outbound_pointer_capture.release();
    }

    /// Drains OS capture samples and routes them into the active drag
    /// transaction.
    pub(crate) fn drain_outbound_pointer_capture(&mut self) {
        let samples = self.outbound_pointer_capture.poll();
        for sample in samples {
            match sample.phase {
                PointerCapturePhase::Moved => self.handle_captured_pointer_move(sample.x, sample.y),
                PointerCapturePhase::Released => {
                    self.finish_outbound_drag_at(sample.x, sample.y);
                }
                PointerCapturePhase::Cancelled => {
                    self.widgets.cancel_pointer_drag();
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
        }
    }

    fn handle_captured_pointer_move(&mut self, x: f64, y: f64) {
        if let Some((id, action, payload)) = self.widgets.update_pointer_drag(x, y) {
            self.widgets.cancel_button_press();
            self.text_selection.selecting_text = false;
            self.notify_named_action(id, action, payload);
        }
        if self.widgets.pointer_drag_active() {
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn finish_outbound_drag_at(&mut self, x: f64, y: f64) {
        let (was_drag, drop_action, dragged_payload) = self.widgets.end_pointer_drag(x, y);
        if was_drag {
            self.widgets.cancel_button_press();
            if let Some((id, action, payload, position)) = drop_action {
                self.notify_drop_action(id, action, payload, position);
            } else if let Some(payload) = dragged_payload {
                let scale = self.detach_hook_scale_factor();
                let (origin_x, origin_y) = self.detach_hook_desktop_origin();
                let physical_x = origin_x + (x * scale).round() as i32;
                let physical_y = origin_y + (y * scale).round() as i32;
                self.app
                    .on_internal_drop_released_outside(&payload, physical_x, physical_y);
            }
        }
        self.outbound_pointer_capture.release();
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Cancels an active outbound capture and its drag transaction when the
    /// owning window is closed or torn down.
    pub(crate) fn cancel_outbound_pointer_capture(&mut self) {
        if self.outbound_pointer_capture.cancel() {
            self.widgets.cancel_pointer_drag();
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    /// Focus loss ends an active outbound capture and cancels its drag.
    pub(crate) fn cancel_outbound_capture_on_focus_loss(&mut self) {
        if self.outbound_pointer_capture.on_focus_lost() && self.widgets.pointer_drag_active() {
            self.widgets.cancel_pointer_drag();
            self.widgets.invalidate_paint_cache();
        }
    }
}
