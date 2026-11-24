/// Adds `ApplicationHandler::device_event` to `AmeApplication` without
/// inflating `event_handler.rs` past the 800-line budget. REQ-543: raw
/// relative motion is a winit `DeviceEvent`, and the routing/filtering lives
/// in `pointer.rs::handle_device_mouse_motion`.
macro_rules! ame_device_event_handler {
    () => {
        fn device_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            _device_id: winit::event::DeviceId,
            event: winit::event::DeviceEvent,
        ) {
            if let winit::event::DeviceEvent::MouseMotion { delta } = event {
                self.handle_device_mouse_motion(delta);
            }
        }
    };
}

pub(crate) use ame_device_event_handler;
