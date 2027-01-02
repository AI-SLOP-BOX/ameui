//! Public entry point for building Ame UI applications.

use std::{
    cell::Cell,
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::asset::AssetStore;
use crate::event::AmeEvent;
use crate::theme::Theme;
use crate::view::{View, ViewTree};

pub use crate::state::{State, StateContext, StateStoreError, ViewStateStore};

#[path = "app/window_manager.rs"]
pub(crate) mod window_manager;

pub use window_manager::{
    PRIMARY_WINDOW_KEY, WindowCommand, WindowManager, center_position, center_position_in,
};

mod canvas;
mod canvas_cursor;
mod canvas_events;
pub(crate) use canvas_events::canvas_button_action_at;
mod canvas_text;
#[cfg(test)]
#[path = "app/tests/canvas_text_tests.rs"]
mod canvas_text_tests;
mod canvas_vector_text;
mod config;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) use config::native_menu_accelerator;
pub(crate) mod gpu_ready;
mod locale;
pub mod pointer_lock;
mod traits;

pub use canvas::{CanvasBounds, CanvasContext, CanvasTextVAlign, CanvasTexture};
pub use canvas_cursor::{CanvasCursorSpec, CursorChoice, choose_cursor};
pub use canvas_events::{
    CacheMetrics, CanvasAccessibilityAction, CanvasAccessibilityItem, CanvasCaret,
    CanvasGestureEvent, CanvasGestureKind, CanvasImeEvent, CanvasItemRole, CanvasKeyEvent,
    CanvasMoveCoalescer, CanvasPointerEvent, CanvasPointerKind, CanvasPointerPhase,
    CanvasPointerSample, CanvasScrollEvent, FrameMetrics,
};
pub use canvas_vector_text::{CanvasTextAlign, CanvasTextStyle};
pub use config::{
    NativeMenu, NativeMenuItem, PresentModePreference, SystemTrayConfig, TrayMenuItem, Viewport,
    WindowConfig, WindowGeometry, WindowIcon, WindowPlacement, WindowRuntimeConfig,
};
pub use window_manager::{
    ChildViewBounds, EmbeddedChildView, PlatformWindowHandle, TaskbarProgressState,
};

pub use crate::locale_negotiation::{
    LocalDateTime, Locale, TranslationCatalog, format_date_time, format_number,
};
#[doc(inline)]
pub use config::CustomCursorSpec;
pub use gpu_ready::{GpuReadyNotifier, notify_gpu_ready};
pub use locale::{LocaleCatalogs, negotiate_locale, preferred_locales};
pub use pointer_lock::{
    CANVAS_POINTER_LOCK_MARKER, accumulate_delta, is_finite_delta, should_lock,
    translate_device_mouse_motion,
};
pub use traits::{
    App, CanvasSlotDispatch, ClosureCanvasDispatch, TextEditUndoAction, TextEditUndoRecord,
    UndoHistoryState,
};

/// Logical-pixel bounds assigned to a `NativeSurface` embed slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeSurfaceBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale_factor: f32,
}

/// Thread-safe sender for messages delivered to an app on Ame's native event
/// loop. Use it when a background operation must return data to app state.
#[derive(Clone)]
pub struct AppEventSender {
    send: Arc<dyn Fn(String) -> bool + Send + Sync>,
}

impl AppEventSender {
    pub(crate) fn new(send: impl Fn(String) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
        }
    }

    /// Queues a message for `App::on_event`; returns false if the event loop
    /// has already stopped.
    pub fn send(&self, message: impl Into<String>) -> bool {
        (self.send)(message.into())
    }

    /// Forwards a raw `ame://...` URL from a host's OS-level URL handler or
    /// single-instance IPC callback. Safe to call from any thread: the URL is
    /// routed through the native event loop, parsed there, and delivered to
    /// [`App::on_deep_link`] and [`AmeEvent::DeepLink`]. Returns false if the
    /// event loop has already stopped. Malformed URLs are reported on the loop
    /// as a stderr diagnostic rather than delivered to the app.
    pub fn send_deep_link(&self, url: &str) -> bool {
        self.send(crate::deep_link::encode_deep_link_message(url))
    }

    /// Validates `url` as an `ame://...` deep link before queueing it onto the
    /// native event loop. Returns `Err` without sending when malformed.
    pub fn try_send_deep_link(&self, url: &str) -> Result<bool, crate::deep_link::DeepLinkError> {
        crate::deep_link::validate_deep_link_for_scheme(url, crate::deep_link::AME_SCHEME)?;
        Ok(self.send_deep_link(url))
    }
}

impl std::fmt::Debug for AppEventSender {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AppEventSender { .. }")
    }
}

/// Android's NativeActivity handle required when starting the winit event loop.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

/// Start an Ame application using the native winit event loop.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run(app)
}

/// Start an Android application using the `AndroidApp` supplied to
/// `android_main`. Android hosts must pass this handle so winit can bind its
/// event loop to the NativeActivity lifecycle and native surface.
#[cfg(target_os = "android")]
pub fn run_android<A: App + 'static>(
    android_app: AndroidApp,
    app: A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_android(android_app, app)
}

/// Start an Android app whose state is initialized from Ame's event context.
#[cfg(target_os = "android")]
pub fn run_with_android<A: App + 'static>(
    android_app: AndroidApp,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with_android(android_app, app_factory)
}

/// Start an app factory with a state context connected to the event loop.
pub fn run_with<A: App + 'static>(
    app: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with(app)
}

/// Vector geometry and colors available to app implementations.
pub use vello::{kurbo, peniko};
