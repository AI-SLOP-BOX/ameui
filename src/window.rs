#![allow(clippy::items_after_test_module)]

#[cfg(target_os = "android")]
use crate::wasm_time::Instant;
use std::collections::HashMap;
use std::{
    borrow::Cow,
    sync::Arc,
    time::Duration,
};

use accesskit_winit::{
    Adapter as AccessKitAdapter, Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent,
};
use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::{Color, Fill},
    util::{RenderContext, RenderSurface},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowAttributes, WindowId, WindowLevel},
};

use super::engine::{Engine, RenderError};
use crate::app::{App, CanvasContext, FrameMetrics, Viewport, WindowConfig};
use crate::event::{self, AmeEvent, ClipboardOperation, KeyModifiers};
use crate::state::{StateContext, ViewStateStore};
use crate::view::{ActionRegistry, PressEvent};
use crate::widgets::WidgetRenderer;

fn find_tree_disclosure(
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

fn find_tree_disclosure_for_focus(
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

pub(crate) enum RuntimeEvent {
    StateChanged,
    AppMessage(String),
    AssetReady(crate::asset::AssetKey),
    /// A background task changed status; delivered to the app and acknowledged
    /// so finished snapshots do not accumulate in the task manager.
    TaskUpdated(crate::task::TaskId),
    Accessibility(AccessKitEvent),
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    NativeMenuAction(String),
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    TrayIconActivated,
}

impl From<AccessKitEvent> for RuntimeEvent {
    fn from(event: AccessKitEvent) -> Self {
        Self::Accessibility(event)
    }
}

trait ClipboardAccess {
    fn get_text(&mut self) -> Result<Option<String>, String>;
    fn set_text(&mut self, text: String) -> Result<(), String>;
}


struct AmeApplication<A> {
    context: RenderContext,
    window: Option<Arc<Window>>,
    surface: Option<RenderSurface<'static>>,
    accesskit_adapter: Option<AccessKitAdapter>,
    event_loop_proxy: Option<EventLoopProxy<RuntimeEvent>>,
    app_event_sender_ready: bool,
    accessibility_active: bool,
    accessibility_window_title: String,
    pending_surface_size: Option<PhysicalSize<u32>>,
    engine: Option<Engine>,
    pointer_position: Option<(f64, f64)>,
    /// Last known touch position in logical pixels. Wheel and gesture events
    /// carry no position, so touch-first platforms (iOS, Android) deliver
    /// them at this location.
    last_touch_position: Option<(f64, f64)>,
    active_touch: Option<ActiveTouch>,
    #[cfg(target_os = "android")]
    touch_gestures: AndroidTouchGestures,
    ime_enabled: bool,
    ime_composing: bool,
    modifiers: KeyModifiers,
    selecting_text: bool,
    text_drag_origin: Option<(f64, f64)>,
    block_text_selection: bool,
    last_text_click: Option<TextClickState>,
    space_pan_active: bool,
    suppress_scroll_stop_click: bool,
    native_pointer_confined: bool,
    canvas_pointer_capture: Option<CanvasPointerCapture>,
    canvas_pointer_focus: Option<String>,
    last_canvas_click: Option<CanvasClickState>,
    last_focused_text: Option<crate::view::NodePath>,
    app: A,
    window_config: Option<WindowConfig>,
    applied_window_title: Option<String>,
    widgets: WidgetRenderer,
    actions: ActionRegistry,
    clipboard: Option<Box<dyn ClipboardAccess>>,
    state_context: StateContext,
    view_state: ViewStateStore,
    last_view_tree: Option<Arc<crate::view::ViewTree>>,
    view_dependencies_complete: bool,
    tracked_view_state_ids: std::collections::HashSet<crate::state::StateId>,
    last_node_count: usize,
    last_layout_scale_bits: Option<u32>,
    last_resize_redraw: Option<Instant>,
    resize_redraw_due: Option<Instant>,
    caret_blink_due: Option<Instant>,
    canvas_redraw_due: Option<Instant>,
    canvas_only_redraw: bool,
    frame_index: u64,
    last_presented_frame: Option<Instant>,
    last_frame_metrics: Option<FrameMetrics>,
    task_manager: Option<crate::task::TaskManager>,
    profile_pointer_dispatch: bool,
    pointer_dispatch_profile: PointerDispatchProfile,
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
    native_menu: Option<muda::Menu>,
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    tray_icon: Option<tray_icon::TrayIcon>,
}

#[derive(Clone, Copy)]
struct ActiveTouch {
    pointer_id: u64,
    start_x: f64,
    start_y: f64,
    last_x: f64,
    last_y: f64,
    move_delta_x: f64,
    move_delta_y: f64,
    scroll_candidate: bool,
    scrolling: bool,
    scroll_claimed: bool,
}

#[derive(Default)]


#[derive(Clone, Copy)]
struct TextClickState {
    at: Instant,
    x: f64,
    y: f64,
    field_id: crate::view::ViewId,
    count: u8,
}

struct CanvasPointerCapture {
    canvas_id: String,
    pointer_id: Option<u64>,
    kind: crate::app::CanvasPointerKind,
    last_x: f64,
    last_y: f64,
}

/// Bridges the renderer's canvas slots to the app: draws dirty slots and
/// reports cached-scene reuse for clean ones.
struct RuntimeCanvasDispatch<'a, 'b, 'c, A: App> {
    app: &'a mut A,
    context: &'a mut CanvasContext<'b>,
    viewport: Viewport,
    tree: &'c crate::view::ViewTree,
    record_ms: &'a mut f64,
}

impl<A: App> crate::app::CanvasSlotDispatch for RuntimeCanvasDispatch<'_, '_, '_, A> {
    fn draw(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        let started = Instant::now();
        self.app.draw_canvas(
            canvas_id,
            scene,
            bounds,
            self.context,
            self.viewport,
            self.tree,
        );
        *self.record_ms += started.elapsed().as_secs_f64() * 1000.0;
        for error in self.context.take_errors() {
            self.app.on_canvas_draw_error(canvas_id, &error);
            self.app.on_event(&AmeEvent::CanvasDrawError {
                canvas_id: canvas_id.to_owned(),
                error,
            });
        }
    }

    fn scene_dirty(&self, canvas_id: &str) -> bool {
        self.app.canvas_scene_dirty(canvas_id)
    }

    fn scene_revision(&self, canvas_id: &str) -> Option<u64> {
        self.app.canvas_scene_revision(canvas_id)
    }
}

/// Consecutive canvas click tracking for double/triple click delivery.
struct CanvasClickState {
    canvas_id: String,
    at: Instant,
    x: f64,
    y: f64,
    count: u32,
}


fn render_failure_frame(
    context: &RenderContext,
    surface: &mut RenderSurface<'static>,
    engine: &mut Engine,
    message: &str,
) {
    eprintln!("Ame UI frame failed: {message}");
    let width = f64::from(surface.config.width);
    let height = f64::from(surface.config.height);
    let mut scene = Scene::new();
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgb8(20, 21, 23),
        None,
        &Rect::new(0.0, 0.0, width, height),
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgb8(220, 72, 42),
        None,
        &Rect::new(0.0, 0.0, width, 4.0_f64.min(height)),
    );
    if let Err(error) = engine.render(context, surface, &scene, Color::from_rgb8(20, 21, 23)) {
        eprintln!("Ame UI could not draw its error frame: {error}");
    }
}

fn next_resize_redraw(last_frame: Option<Instant>, now: Instant) -> Instant {
    // Keep live resizing responsive on 60 Hz displays while still collapsing
    // the much higher frequency stream of native resize notifications.
    const RESIZE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
    last_frame.map_or(now, |last| last + RESIZE_FRAME_INTERVAL)
}

#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
fn validate_system_tray_config(config: &crate::app::SystemTrayConfig) -> Result<(), String> {
    if config.tooltip.trim().is_empty() {
        return Err("system-tray tooltip cannot be empty".to_owned());
    }
    let byte_count = config
        .icon_width
        .checked_mul(config.icon_height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "system-tray icon dimensions overflow".to_owned())?;
    if config.icon_width == 0
        || config.icon_height == 0
        || config.icon_width > 512
        || config.icon_height > 512
        || config.icon_rgba.len() != byte_count as usize
    {
        return Err(
            "system-tray icon must be 1..512 pixels with exactly width * height * 4 RGBA bytes"
                .to_owned(),
        );
    }
    if config.items.len() > 64 {
        return Err("system-tray menus are limited to 64 items".to_owned());
    }
    let mut ids = std::collections::HashSet::new();
    for item in &config.items {
        if item.id.trim().is_empty() || item.label.trim().is_empty() {
            return Err("system-tray item ids and labels cannot be empty".to_owned());
        }
        if item.id.starts_with("__ame_tray__") {
            return Err("system-tray item ids may not use the reserved event prefix".to_owned());
        }
        if !ids.insert(item.id.as_str()) {
            return Err(format!("duplicate system-tray action id `{}`", item.id));
        }
    }
    Ok(())
}

fn window_attributes(config: &WindowConfig) -> WindowAttributes {
    let attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_decorations(!config.titlebar_hidden)
        .with_transparent(config.transparent)
        .with_window_level(if config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_resizable(true)
        .with_maximized(false)
        .with_inner_size(LogicalSize::new(config.width, config.height))
        .with_min_inner_size(LogicalSize::new(config.min_width, config.min_height));
    if let Some(icon) = config.icon.as_ref().and_then(|i| i.to_winit_icon().ok()) {
        attrs.with_window_icon(Some(icon))
    } else {
        attrs
    }
}

fn to_logical_event(event: &AmeEvent, source: &WindowEvent, scale_factor: f64) -> AmeEvent {
    let scale_factor = valid_scale_factor(scale_factor);
    match event {
        AmeEvent::Resized { width, height } => AmeEvent::Resized {
            width: logical_size(*width, *height, scale_factor).0,
            height: logical_size(*width, *height, scale_factor).1,
        },
        AmeEvent::PointerMoved { x, y } => AmeEvent::PointerMoved {
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerDown { button, x, y } => AmeEvent::PointerDown {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerUp { button, x, y } => AmeEvent::PointerUp {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::Touch {
            pointer_id,
            phase,
            x,
            y,
        } => AmeEvent::Touch {
            pointer_id: *pointer_id,
            phase: *phase,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::Scroll { delta_x, delta_y } => {
            let pixel_delta = matches!(
                source,
                WindowEvent::MouseWheel {
                    delta: winit::event::MouseScrollDelta::PixelDelta(_),
                    ..
                }
            );
            let scale = if pixel_delta { scale_factor } else { 1.0 };
            AmeEvent::Scroll {
                delta_x: delta_x / scale,
                delta_y: delta_y / scale,
            }
        }
        AmeEvent::Pinch { delta, phase } => AmeEvent::Pinch {
            delta: *delta,
            phase: *phase,
        },
        AmeEvent::Pan {
            delta_x,
            delta_y,
            phase,
        } => AmeEvent::Pan {
            delta_x: delta_x / scale_factor,
            delta_y: delta_y / scale_factor,
            phase: *phase,
        },
        AmeEvent::Rotate {
            delta_degrees,
            phase,
        } => AmeEvent::Rotate {
            delta_degrees: *delta_degrees,
            phase: *phase,
        },
        AmeEvent::FileDragEntered { path, x, y } => AmeEvent::FileDragEntered {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        AmeEvent::FileDropped { path, x, y } => AmeEvent::FileDropped {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        _ => event.clone(),
    }
}

fn valid_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn logical_size(physical_width: u32, physical_height: u32, scale_factor: f64) -> (u32, u32) {
    let scale_factor = valid_scale_factor(scale_factor);
    const MAX_LOGICAL_WINDOW_DIMENSION: f64 = 32_768.0;
    (
        (f64::from(physical_width) / scale_factor)
            .round()
            .clamp(0.0, MAX_LOGICAL_WINDOW_DIMENSION) as u32,
        (f64::from(physical_height) / scale_factor)
            .round()
            .clamp(0.0, MAX_LOGICAL_WINDOW_DIMENSION) as u32,
    )
}

fn next_ime_composition_state(current: bool, event: &winit::event::Ime) -> bool {
    match event {
        winit::event::Ime::Preedit(text, _) => !text.is_empty(),
        winit::event::Ime::Commit(_) | winit::event::Ime::Disabled => false,
        winit::event::Ime::Enabled => current,
    }
}

fn should_submit_enter(key: &str, pressed: bool, repeat: bool, ime_composing: bool) -> bool {
    key == "Named(Enter)" && pressed && !repeat && !ime_composing
}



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

    let event_loop = EventLoop::<RuntimeEvent>::with_user_event()
        .with_android_app(android_app)
        .build()?;
    run_on_event_loop(event_loop, app_factory)
}

fn run_on_event_loop<A: App + 'static>(
    event_loop: EventLoop<RuntimeEvent>,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    tray_icon::menu::MenuEvent::set_event_handler(Some({
        let menu_proxy = proxy.clone();
        move |event: tray_icon::menu::MenuEvent| {
            let _ = menu_proxy.send_event(RuntimeEvent::NativeMenuAction(event.id.0));
        }
    }));
    #[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    tray_icon::TrayIconEvent::set_event_handler(Some({
        let tray_proxy = proxy.clone();
        move |event| {
            if matches!(
                event,
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) {
                let _ = tray_proxy.send_event(RuntimeEvent::TrayIconActivated);
            }
        }
    }));
    state_context.bind(proxy.clone());
    let app = app_factory(&state_context);
    let view_state = state_context.view_state_store();
    let mut application = AmeApplication::new(app, state_context, view_state);
    application.set_event_loop_proxy(proxy);
    event_loop.run_app(&mut application)
}

use application::PointerDispatchProfile;

mod actions;
mod application;
mod clipboard;
mod controls;
mod event_dispatch;
mod event_handler;
mod event_keys;
mod event_pointer;
mod pointer;
mod touch;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
