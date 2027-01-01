use block2::StackBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventSubtype, NSEventType, NSPointingDeviceType, NSView, NSWindow,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::NonNull;
use winit::{event_loop::EventLoopProxy, window::Window};

use super::RuntimeEvent;

pub(crate) struct NativeStylusMonitor {
    token: Retained<AnyObject>,
}

impl NativeStylusMonitor {
    pub(crate) fn install(
        window: &Window,
        proxy: EventLoopProxy<RuntimeEvent>,
    ) -> Result<Self, String> {
        let Some(_mtm) = objc2_foundation::MainThreadMarker::new() else {
            return Err("installing the native stylus monitor requires the main thread".to_owned());
        };
        let handle = window
            .window_handle()
            .map_err(|error| format!("failed to get native window handle: {error}"))?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err("winit did not provide an AppKit window handle".to_owned());
        };

        // SAFETY: winit owns this live NSView for at least as long as Window.
        let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
        let native_window = view
            .window()
            .ok_or_else(|| "winit's AppKit view is not attached to a window".to_owned())?;
        // SAFETY: windowNumber is valid for this live AppKit window.
        let window_number = unsafe { native_window.windowNumber() };
        let view_addr = view as *const NSView as usize;
        let native_window_addr = (&*native_window as *const NSWindow) as usize;

        let mask = NSEventMask::LeftMouseDown
            | NSEventMask::LeftMouseUp
            | NSEventMask::RightMouseDown
            | NSEventMask::RightMouseUp
            | NSEventMask::OtherMouseDown
            | NSEventMask::OtherMouseUp
            | NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDragged
            | NSEventMask::RightMouseDragged
            | NSEventMask::OtherMouseDragged
            | NSEventMask::TabletPoint;
        let handler = StackBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit supplies a live event for the callback duration.
            let event = unsafe { event.as_ref() };
            if !is_stylus_event(event, window_number) {
                return event as *const NSEvent as *mut NSEvent;
            }
            // SAFETY: type and buttonNumber are metadata valid for every NSEvent.
            let (event_type, button_number) = unsafe { (event.r#type(), event.buttonNumber()) };
            let Some((phase, button)) = pointer_phase(event_type, button_number) else {
                return event as *const NSEvent as *mut NSEvent;
            };
            // SAFETY: pressure and tilt are valid for tablet-point events and
            // mouse events carrying the tablet-point subtype.
            let location = unsafe { event.locationInWindow() };
            // SAFETY: these properties are documented for the filtered events.
            let pressure = unsafe { event.pressure() };
            // SAFETY: this property is documented for tablet-point events.
            let tilt = unsafe { event.tilt() };
            let pressure = normalize_pressure(pressure);
            let tilt = normalize_tilt(tilt.x, tilt.y);
            // SAFETY: uniqueID is available on NSEvent instances.
            let pointer_id = unsafe { event.uniqueID() };
            // SAFETY: winit owns these live AppKit objects for at least as long
            // as the window and this monitor.
            let (x, y) = unsafe {
                let view = &*(view_addr as *const NSView);
                let native_window = &*(native_window_addr as *const NSWindow);
                let content_height = view.bounds().size.height;
                let scale = native_window.backingScaleFactor();
                super::geometry::native_stylus_window_point_to_physical(
                    location.x,
                    location.y,
                    content_height,
                    scale,
                )
            };
            if proxy
                .send_event(RuntimeEvent::NativeStylusPointer {
                    phase,
                    pointer_id,
                    x,
                    y,
                    button,
                    pressure,
                    tilt,
                })
                .is_ok()
            {
                std::ptr::null_mut()
            } else {
                event as *const NSEvent as *mut NSEvent
            }
        })
        .copy();

        // SAFETY: called on winit's main event-loop thread; AppKit retains the
        // copied block for the lifetime of the returned local monitor token.
        let token =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }
                .ok_or_else(|| "AppKit refused to install a local event monitor".to_owned())?;
        Ok(Self { token })
    }
}

impl Drop for NativeStylusMonitor {
    fn drop(&mut self) {
        // SAFETY: this token is the exact object returned by AppKit's monitor API.
        unsafe { NSEvent::removeMonitor(&self.token) };
    }
}

fn is_stylus_event(event: &NSEvent, window_number: isize) -> bool {
    // SAFETY: windowNumber, type, subtype and pointingDeviceType are event metadata.
    unsafe {
        event.windowNumber() == window_number
            && (event.r#type() == NSEventType::TabletPoint
                || event.subtype() == NSEventSubtype::TabletPoint)
            && matches!(
                event.pointingDeviceType(),
                NSPointingDeviceType::Pen | NSPointingDeviceType::Eraser
            )
    }
}

fn pointer_phase(
    event_type: NSEventType,
    button_number: isize,
) -> Option<(
    crate::event::StylusPointerPhase,
    Option<crate::event::PointerButton>,
)> {
    use crate::event::{PointerButton, StylusPointerPhase};
    let button = match button_number {
        0 => PointerButton::Primary,
        1 => PointerButton::Secondary,
        2 => PointerButton::Middle,
        number if number >= 0 => PointerButton::Other(u16::try_from(number).unwrap_or(u16::MAX)),
        _ => PointerButton::Primary,
    };
    match event_type {
        NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown => {
            Some((StylusPointerPhase::Down, Some(button)))
        }
        NSEventType::LeftMouseUp | NSEventType::RightMouseUp | NSEventType::OtherMouseUp => {
            Some((StylusPointerPhase::Up, Some(button)))
        }
        NSEventType::MouseMoved
        | NSEventType::LeftMouseDragged
        | NSEventType::RightMouseDragged
        | NSEventType::OtherMouseDragged
        | NSEventType::TabletPoint => Some((StylusPointerPhase::Moved, None)),
        _ => None,
    }
}

fn normalize_pressure(value: f32) -> Option<f32> {
    value.is_finite().then(|| value.clamp(0.0, 1.0))
}

fn normalize_tilt(x: f64, y: f64) -> Option<[f32; 2]> {
    (x.is_finite() && y.is_finite()).then(|| [x.clamp(-1.0, 1.0) as f32, y.clamp(-1.0, 1.0) as f32])
}

#[cfg(test)]
mod tests {
    use super::{normalize_pressure, normalize_tilt, pointer_phase};
    use crate::event::{PointerButton, StylusPointerPhase};
    use objc2_app_kit::NSEventType;

    #[test]
    fn tablet_mouse_lifecycle_maps_to_stylus_phases_and_buttons() {
        assert_eq!(
            pointer_phase(NSEventType::LeftMouseDown, 0),
            Some((StylusPointerPhase::Down, Some(PointerButton::Primary)))
        );
        assert_eq!(
            pointer_phase(NSEventType::LeftMouseUp, 0),
            Some((StylusPointerPhase::Up, Some(PointerButton::Primary)))
        );
        assert_eq!(
            pointer_phase(NSEventType::LeftMouseDragged, 0),
            Some((StylusPointerPhase::Moved, None))
        );
    }

    #[test]
    fn unrelated_appkit_events_are_not_mapped() {
        assert_eq!(pointer_phase(NSEventType::KeyDown, 0), None);
    }

    #[test]
    fn oversized_button_numbers_saturate_instead_of_wrapping() {
        use crate::event::PointerButton;
        assert_eq!(
            pointer_phase(NSEventType::OtherMouseDown, 70_000),
            Some((
                crate::event::StylusPointerPhase::Down,
                Some(PointerButton::Other(u16::MAX))
            ))
        );
    }

    #[test]
    fn native_measurements_are_clamped_and_invalid_values_stay_missing() {
        assert_eq!(normalize_pressure(1.2), Some(1.0));
        assert_eq!(normalize_pressure(f32::NAN), None);
        assert_eq!(normalize_tilt(-1.5, 0.25), Some([-1.0, 0.25]));
        assert_eq!(normalize_tilt(f64::INFINITY, 0.0), None);
    }
}
