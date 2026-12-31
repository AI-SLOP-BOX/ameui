use std::{collections::HashMap, sync::Arc, time::Duration};

use accesskit_winit::{
    Adapter as AccessKitAdapter, Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent,
};
use vello::{
    Scene,
    kurbo::Affine,
    util::{RenderContext, RenderSurface},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

use super::engine::Engine;
use crate::app::{App, CanvasContext, FrameMetrics, Viewport, WindowConfig};
use crate::event::{self, AmeEvent, ClipboardOperation, KeyModifiers};
use crate::state::{StateContext, ViewStateStore};
use crate::view::{ActionRegistry, PressEvent};
use crate::wasm_time::Instant;
use crate::widgets::WidgetRenderer;

#[path = "window/types.rs"]
mod types;
pub(crate) use types::*;

#[path = "window/geometry.rs"]
mod geometry;
pub(crate) use geometry::*;

#[path = "window/logical_events.rs"]
mod logical_events;
pub(crate) use logical_events::*;

/// Converts a native `Instant` deadline into the remaining `Duration`,
/// clamping an already-expired deadline to zero. This is the pure,
/// platform-independent part of the wasm wait-until conversion; extracting it
/// makes the headless-testable slice coverable on the host (REQ-385).
/// The production caller is the wasm-only arm of `set_wait_until`; on native
/// targets the helper is used by the unit pin only.
#[cfg(any(target_arch = "wasm32", test))]
fn wait_until_remaining(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// Sets the event loop to wait until `deadline` (a native `crate::wasm_time::Instant`).
/// On wasm, winit's `ControlFlow::WaitUntil` expects a `web_time::Instant`,
/// which shares the monotonic clock with `crate::wasm_time::Instant` only via a
/// remaining-duration conversion.
#[cfg(target_arch = "wasm32")]
pub(crate) fn set_wait_until(event_loop: &ActiveEventLoop, deadline: Instant) {
    let remaining = wait_until_remaining(deadline);
    event_loop.set_control_flow(ControlFlow::WaitUntil(web_time::Instant::now() + remaining));
}

/// Native counterpart of [`set_wait_until`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_wait_until(event_loop: &ActiveEventLoop, deadline: Instant) {
    event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
}

pub(crate) fn find_tree_disclosure(
    node: &crate::view::ViewNode,
    key: &str,
    expected_label: &str,
) -> Option<(crate::view::ViewId, String)> {
    if let crate::view::ViewKind::Button {
        label,
        action_id: Some(action_id),
        action_value: Some(action_value),
        ..
    } = &node.kind
        && action_value == key
        && label == expected_label
    {
        return Some((node.id, action_id.clone()));
    }
    node.children
        .iter()
        .find_map(|child| find_tree_disclosure(child, key, expected_label))
}

pub(crate) fn find_tree_disclosure_for_focus(
    node: &crate::view::ViewNode,
    focused: crate::view::ViewId,
    key: &str,
    expected_label: &str,
) -> (bool, Option<(crate::view::ViewId, String)>) {
    if node.id == focused {
        return (true, None);
    }
    let mut focused_child_id = None;
    let mut nested_disclosure = None;
    for child in &node.children {
        let (contains_focus, disclosure) =
            find_tree_disclosure_for_focus(child, focused, key, expected_label);
        if contains_focus {
            focused_child_id = Some(child.id);
            nested_disclosure = disclosure;
            break;
        }
    }
    let Some(focused_child_id) = focused_child_id else {
        return (false, find_tree_disclosure(node, key, expected_label));
    };
    let sibling_disclosure = node.children.iter().find_map(|sibling| {
        (sibling.id != focused_child_id)
            .then(|| find_tree_disclosure(sibling, key, expected_label))
            .flatten()
    });
    (true, sibling_disclosure.or(nested_disclosure))
}

#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(any(feature = "tray", test))]
pub(crate) use tray_sync::validate_system_tray_config;

#[path = "window/canvas_a11y.rs"]
mod canvas_a11y;
#[path = "window/canvas_dnd.rs"]
mod canvas_dnd;
#[path = "window/event_dispatch_context_menu.rs"]
mod event_dispatch_context_menu;
#[path = "window/host_hooks.rs"]
mod host_hooks;
#[path = "window/multi_window_host.rs"]
pub(crate) mod multi_window_host;
#[path = "window/occlusion.rs"]
mod occlusion;

/// Starts the native winit event loop and displays the first Vello frame.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    run_with(|_| app)
}

pub fn run_with<A: App + 'static>(
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event().build()?;
    run_on_event_loop(event_loop, app_factory)
}

#[cfg(target_os = "android")]
pub fn run_android<A: App + 'static>(
    android_app: crate::app::AndroidApp,
    app: A,
) -> Result<(), winit::error::EventLoopError> {
    run_with_android(android_app, |_| app)
}

#[cfg(target_os = "android")]
pub fn run_with_android<A: App + 'static>(
    android_app: crate::app::AndroidApp,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    crate::platform::android::register_android_app(android_app.clone());
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event()
        .with_android_app(android_app)
        .build()?;
    run_on_event_loop(event_loop, app_factory)
}

pub(crate) fn run_on_event_loop<A: App + 'static>(
    event_loop: EventLoop<RuntimeEvent>,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    install_tray_handlers(&proxy);
    install_overlay_ime_listener(&proxy);
    state_context.bind(proxy.clone());
    let app = app_factory(&state_context);
    let view_state = state_context.view_state_store();
    let mut application = AmeApplication::new(app, state_context, view_state);
    application.set_event_loop_proxy(proxy);
    let result = event_loop.run_app(&mut application);
    application.finish_event_loop(result)
}

/// Routes host overlay IME events (for example an Android InputConnection
/// shim) back into the event loop as [`RuntimeEvent::ImeInput`].
pub(crate) fn install_overlay_ime_listener(proxy: &EventLoopProxy<RuntimeEvent>) {
    let proxy = proxy.clone();
    crate::platform::set_android_ime_event_listener(Some(std::sync::Arc::new(move |event| {
        let _ = proxy.send_event(RuntimeEvent::ImeInput(event));
    })));
}

pub(crate) fn run_on_event_loop_with_smoke<A: App + 'static>(
    event_loop: EventLoop<RuntimeEvent>,
    app_factory: impl FnOnce(&StateContext) -> A,
    session: smoke::NativeSmokeSession,
) -> Result<SmokeReport, winit::error::EventLoopError> {
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    install_tray_handlers(&proxy);
    install_overlay_ime_listener(&proxy);
    state_context.bind(proxy.clone());
    let app = app_factory(&state_context);
    let view_state = state_context.view_state_store();
    let mut application = AmeApplication::new(app, state_context, view_state);
    application.set_event_loop_proxy(proxy);
    application.smoke = Some(session);
    let result = event_loop.run_app(&mut application);
    application.finish_event_loop(result)?;
    Ok(application
        .smoke
        .take()
        .expect("smoke session present")
        .into_report())
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn finish_event_loop(
        &mut self,
        result: Result<(), winit::error::EventLoopError>,
    ) -> Result<(), winit::error::EventLoopError> {
        if result.is_ok() {
            if let Some(error) = self.startup_error.take() {
                eprintln!("Ame UI terminated before startup completed: {error}");
                return Err(winit::error::EventLoopError::ExitFailure(1));
            }
            if self.window.is_none() && self.smoke.is_none() {
                eprintln!(
                    "Ame UI event loop exited before creating a window; no native window was registered"
                );
                return Err(winit::error::EventLoopError::ExitFailure(1));
            }
        }
        result
    }
}

use application::PointerDispatchProfile;
#[cfg(any(target_os = "android", target_os = "ios"))]
use touch::TwoFingerTouchGestures;

mod actions;
mod application;
mod clipboard;
pub(crate) mod controls;
mod event_dispatch;
mod event_handler;
mod event_keys;
#[path = "window/interaction_state.rs"]
mod interaction_state;
/// REQ-576: public pure chord encoding/matcher plus the OS-global monitor.
/// Exposed so hosts and offscreen pins can exercise the platform-independent
/// logic without a live display server.
pub mod native_hotkey;
#[cfg(target_os = "macos")]
mod native_stylus;
mod pointer;
mod pointer_hover;
mod pointer_lock_device;
#[path = "window/primary_render.rs"]
mod primary_render;
#[path = "window/secondary_canvas.rs"]
mod secondary_canvas;
#[path = "window/secondary_interactions.rs"]
mod secondary_interactions;
#[path = "window/smoke.rs"]
pub mod smoke;
pub use smoke::{
    NATIVE_TIMING_SCOPE, SmokeFlow, SmokeLatencySummary, SmokeReport, SmokeStep, SmokeStepReport,
    SmokeWindowInfo, run_with_smoke, summarize_native_latencies,
};
mod touch;
#[path = "window/tray_handlers.rs"]
mod tray_handlers;
#[path = "window/tray_sync.rs"]
mod tray_sync;
use tray_handlers::install_tray_handlers;

pub(crate) use pointer_lock_device::ame_device_event_handler;

#[cfg(test)]
#[path = "window/pointer_lock_tests.rs"]
mod pointer_lock_tests;
#[cfg(test)]
#[path = "window/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "window/wait_until_tests.rs"]
mod wait_until_tests;
