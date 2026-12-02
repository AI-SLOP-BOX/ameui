#![allow(clippy::items_after_test_module)]

use std::{
    borrow::Cow,
    collections::HashMap,
    sync::Arc,
    time::Duration,
};
use crate::wasm_time::Instant;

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

/// Converts a native `Instant` deadline into the remaining `Duration`,
/// clamping an already-expired deadline to zero. This is the pure,
/// platform-independent part of the wasm wait-until conversion; extracting it
/// makes the headless-testable slice coverable on the host (REQ-385).
/// The production caller is the wasm-only arm of `set_wait_until`; on native
/// targets the helper is used by the unit pin only.
#[allow(dead_code)]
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

pub(crate) enum RuntimeEvent {
    StateChanged,
    AppMessage(String),
    AssetReady(crate::asset::AssetKey),
    /// A background task changed status; delivered to the app and acknowledged
    /// so finished snapshots do not accumulate in the task manager.
    TaskUpdated(crate::task::TaskId),
    Accessibility(AccessKitEvent),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    NativeMenuAction(String),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    TrayIconActivated,
    #[cfg(target_os = "macos")]
    NativeStylusPointer {
        phase: crate::event::StylusPointerPhase,
        pointer_id: u64,
        x: f64,
        y: f64,
        button: Option<crate::event::PointerButton>,
        pressure: Option<f32>,
        tilt: Option<[f32; 2]>,
    },
    /// An OS-global hotkey chord was pressed. Produced by
    /// `native_hotkey::NativeHotkeyMonitor` on macOS (AppKit monitor) and
    /// Linux (X11 `XGrabKey`); other targets never construct it, but the
    /// variant stays available for the shared handler.
    #[allow(dead_code)]
    GlobalHotkey { chord_id: u32 },
}

impl From<AccessKitEvent> for RuntimeEvent {
    fn from(event: AccessKitEvent) -> Self {
        Self::Accessibility(event)
    }
}

pub(crate) trait ClipboardAccess {
    fn get_text(&mut self) -> Result<Option<String>, String>;
    fn set_text(&mut self, text: String) -> Result<(), String>;

    /// HTML variant of the clipboard. Hosts that do not implement it return
    /// an error (the default); the system clipboard (macOS/Windows/Linux)
    /// delivers real `text/html` data. Plain-text paste intentionally stays
    /// on the text path (passwords must not bypass the text password guard),
    /// so the window pump does not call these yet — hosts use
    /// `ame_ui::clipboard::Clipboard::read_html` / `write_html`. They are kept
    /// on the trait so rich-paste hosts can implement the seam.
    #[allow(dead_code)]
    fn get_html(&mut self) -> Result<Option<String>, String> {
        Err("HTML clipboard is not implemented for this host".to_owned())
    }

    /// HTML variant of the clipboard. Hosts that do not implement it return
    /// an error (the default). See `get_html` for why the window pump does
    /// not call this yet.
    #[allow(dead_code)]
    fn set_html(&mut self, html: String) -> Result<(), String> {
        let _ = html;
        Err("HTML clipboard is not implemented for this host".to_owned())
    }
}

pub(crate) struct AmeApplication<A> {
    pub(crate) context: RenderContext,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) surface: Option<RenderSurface<'static>>,
    pub(crate) accesskit_adapter: Option<AccessKitAdapter>,
    pub(crate) event_loop_proxy: Option<EventLoopProxy<RuntimeEvent>>,
    #[cfg(target_os = "macos")]
    pub(crate) stylus_monitor: Option<native_stylus::NativeStylusMonitor>,
    #[cfg(target_os = "macos")]
    pub(crate) hotkey_monitor: Option<native_hotkey::NativeHotkeyMonitor>,
    pub(crate) app_event_sender_ready: bool,
    pub(crate) accessibility_active: bool,
    pub(crate) accessibility_window_title: String,
    pub(crate) pending_surface_size: Option<PhysicalSize<u32>>,
    pub(crate) engine: Option<Engine>,
    pub(crate) pointer_position: Option<(f64, f64)>,
    /// Last known touch position in logical pixels. Wheel and gesture events
    /// carry no position, so touch-first platforms (iOS, Android) deliver
    /// them at this location.
    #[cfg(target_os = "android")]
    pub(crate) touch_gestures: AndroidTouchGestures,
    pub(crate) ime_enabled: bool,
    pub(crate) ime_composing: bool,
    pub(crate) modifiers: KeyModifiers,
    /// REQ-461: per-window state for two-stroke, scope-filtered key sequences.
    pub(crate) key_sequences: crate::key_sequence::KeySequenceMatcher<String>,
    pub(crate) shortcut_sequences: crate::shortcut_sequence::SequenceMatcher<crate::event::Shortcut, String>, // REQ-461: scope-free sibling fed by the same live key stream
    /// Text-selection gesture machine (cancel as one unit on focus loss).
    pub(crate) text_selection: interaction_state::TextSelectionMachine,
    /// Space-pan / pointer-capture machine (cancel as one unit on focus loss).
    pub(crate) pointer_gestures: interaction_state::PointerGestureMachine,
    pub(crate) canvas_pointer_capture: Option<CanvasPointerCapture>,
    pub(crate) canvas_move_coalescer: crate::app::CanvasMoveCoalescer,
    pub(crate) canvas_move_window_start: Option<crate::wasm_time::Instant>,
    pub(crate) canvas_pointer_focus: Option<String>,
    pub(crate) hovered_canvas: Option<String>,
    pub(crate) last_canvas_click: Option<CanvasClickState>,
    pub(crate) last_focused_text: Option<crate::view::NodePath>,
    pub(crate) app: A,
    pub(crate) window_config: Option<WindowConfig>,
    pub(crate) applied_window_title: Option<String>,
    pub(crate) widgets: WidgetRenderer,
    pub(crate) actions: ActionRegistry,
    pub(crate) clipboard: Option<Box<dyn ClipboardAccess>>,
    pub(crate) state_context: StateContext,
    pub(crate) view_state: ViewStateStore,
    pub(crate) last_view_tree: Option<Arc<crate::view::ViewTree>>,
    pub(crate) view_dependencies_complete: bool,
    pub(crate) tracked_view_state_ids: std::collections::HashSet<crate::state::StateId>,
    pub(crate) last_node_count: usize,
    pub(crate) last_layout_scale_bits: Option<u32>,
    pub(crate) last_resize_redraw: Option<Instant>,
    pub(crate) resize_redraw_due: Option<Instant>,
    /// Last ime_allowed value pushed to the OS (REQ-393): repeated calls
    /// destabilize IME composition on some platforms.
    pub(crate) last_ime_allowed: Option<bool>,
    /// Last ime_cursor_area pushed to the OS (REQ-393), in physical pixels.
    pub(crate) last_ime_cursor_area: Option<(f64, f64, f64, f64)>,
    pub(crate) caret_blink_due: Option<Instant>,
    pub(crate) canvas_redraw_due: Option<Instant>,
    pub(crate) canvas_only_redraw: bool,
    pub(crate) window_occluded: bool,
    /// Expiry of the soonest `TextField` debounce window (`debounce_ms`).
    pub(crate) debounce_due: Option<Instant>,
    /// Latest pending debounced change per node id: `(expiries, value)`.
    pub(crate) text_change_debounces:
        std::collections::HashMap<crate::view::ViewId, (Instant, String)>,
    pub(crate) event_entry_instant: Instant,
    pub(crate) pending_input_releases: PendingInputReleaseStats,
    /// Pending custom cursor registrations: (name, rgba, width, height,
    /// hotspot_x, hotspot_y). Created on the event loop once a window exists.
    pub(crate) pending_custom_cursors: Vec<(String, Vec<u8>, u16, u16, u16, u16)>,
    /// Custom cursors created from `pending_custom_cursors`, keyed by name.
    pub(crate) custom_cursors: HashMap<String, winit::window::CustomCursor>,
    /// Active named cursor: (name, Cursor to apply before the window paints).
    pub(crate) frame_index: u64,
    pub(crate) last_presented_frame: Option<Instant>,
    pub(crate) last_frame_metrics: Option<FrameMetrics>,
    pub(crate) task_manager: Option<crate::task::TaskManager>,
    pub(crate) profile_pointer_dispatch: bool,
    pub(crate) pointer_dispatch_profile: PointerDispatchProfile,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) native_menu: Option<muda::Menu>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub(crate) tray_icon: Option<tray_icon::TrayIcon>,
}

#[derive(Clone, Copy)]
pub(crate) struct ActiveTouch {
    pub(crate) pointer_id: u64,
    pub(crate) pressure: Option<f32>,
    pub(crate) start_x: f64,
    pub(crate) start_y: f64,
    pub(crate) last_x: f64,
    pub(crate) last_y: f64,
    pub(crate) move_delta_x: f64,
    pub(crate) move_delta_y: f64,
    pub(crate) scroll_candidate: bool,
    pub(crate) scrolling: bool,
    pub(crate) scroll_claimed: bool,
}

/// One-frame window of primary pointer releases pending their first present
/// after the release; used to populate `FrameMetrics` latency fields in the
/// RedrawRequested path.
#[derive(Clone, Copy, Default)]
pub(crate) struct PendingInputReleaseStats {
    pub(crate) started: Option<Instant>,
    pub(crate) count: Option<u32>,
    pub(crate) dispatch_ms: Option<f64>,
    pub(crate) pre_dispatch_ms: Option<f64>,
    pub(crate) to_present_ms: Option<f64>,
    pub(crate) to_redraw_start_ms: Option<f64>,
    pub(crate) redraw_started: Option<Instant>,
    pub(crate) redraw_to_present_return_ms: Option<f64>,
}

impl PendingInputReleaseStats {
    pub(crate) fn record_release(
        &mut self,
        started: Instant,
        pre_dispatch_ms: f64,
        dispatch_ms: f64,
    ) {
        let first = self.started.unwrap_or(started);
        self.started = Some(first);
        self.count = Some(self.count.unwrap_or(0) + 1);
        self.dispatch_ms = Some(self.dispatch_ms.unwrap_or(0.0) + dispatch_ms);
        self.pre_dispatch_ms = Some(self.pre_dispatch_ms.unwrap_or(0.0) + pre_dispatch_ms);
    }

    /// Redraw callback began; freeze the release-to-redraw span.
    pub(crate) fn note_redraw_started(&mut self) {
        let redraw_started = Instant::now();
        self.redraw_started = Some(redraw_started);
        if let Some(started) = self.started {
            self.to_redraw_start_ms = Some(
                redraw_started
                    .saturating_duration_since(started)
                    .as_secs_f64()
                    * 1000.0,
            );
        }
    }

    /// Called when a frame is presented; freeze the spans that end here.
    pub(crate) fn note_presented(&mut self) {
        let now = Instant::now();
        if let Some(started) = self.started {
            self.to_present_ms =
                Some(now.saturating_duration_since(started).as_secs_f64() * 1000.0);
        }
        if let Some(redraw_started) = self.redraw_started {
            self.redraw_to_present_return_ms =
                Some(now.saturating_duration_since(redraw_started).as_secs_f64() * 1000.0);
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextClickState {
    pub(crate) at: Instant,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) field_id: crate::view::ViewId,
    pub(crate) count: u8,
}

#[derive(Clone)]
pub(crate) struct CanvasPointerCapture {
    pub(crate) canvas_id: String,
    pub(crate) pointer_id: Option<u64>,
    pub(crate) kind: crate::app::CanvasPointerKind,
    pub(crate) last_x: f64,
    pub(crate) last_y: f64,
    /// Accumulated raw `DeviceEvent::MouseMotion` delta awaiting delivery to
    /// the app while a canvas holds a locked pointer grab (REQ-543).
    pub(crate) raw_delta_x: f64,
    pub(crate) raw_delta_y: f64,
}

/// Bridges the renderer's canvas slots to the app: draws dirty slots and
/// reports cached-scene reuse for clean ones.
pub(crate) struct RuntimeCanvasDispatch<'a, 'b, 'c, A: App> {
    pub(crate) app: &'a mut A,
    pub(crate) context: &'a mut CanvasContext<'b>,
    pub(crate) viewport: Viewport,
    pub(crate) tree: &'c crate::view::ViewTree,
    pub(crate) record_ms: &'a mut f64,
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
    }

    fn scene_dirty(&self, canvas_id: &str) -> bool {
        self.app.canvas_scene_dirty(canvas_id)
    }

    fn accessibility_items(&self, canvas_id: &str) -> Vec<crate::app::CanvasAccessibilityItem> {
        self.app.canvas_accessibility_items(canvas_id)
    }
}

/// Consecutive canvas click tracking for double/triple click delivery.
pub(crate) struct CanvasClickState {
    pub(crate) canvas_id: String,
    pub(crate) at: Instant,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) count: u32,
}

pub(crate) fn render_failure_frame(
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

pub(crate) fn next_resize_redraw(last_frame: Option<Instant>, now: Instant) -> Instant {
    // Keep live resizing responsive on 60 Hz displays while still collapsing
    // the much higher frequency stream of native resize notifications.
    const RESIZE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
    last_frame.map_or(now, |last| last + RESIZE_FRAME_INTERVAL)
}

#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(crate) fn validate_system_tray_config(
    config: &crate::app::SystemTrayConfig,
) -> Result<(), String> {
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

pub(crate) fn window_attributes(config: &WindowConfig) -> WindowAttributes {
    let saved = config
        .restore_geometry
        .as_deref()
        .and_then(crate::app::WindowGeometry::load_from_path);
    let (width, height, maximized, position) = match saved {
        Some(g) => (
            g.width.max(config.min_width),
            g.height.max(config.min_height),
            g.maximized,
            g.x.zip(g.y),
        ),
        None => (config.width, config.height, false, None),
    };
    let mut attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_decorations(!config.titlebar_hidden)
        .with_transparent(config.transparent)
        .with_window_level(if config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_resizable(true)
        .with_maximized(maximized)
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(config.min_width, config.min_height));
    if let Some((x, y)) = position {
        attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(x, y));
    }
    if let Some(icon) = config.icon.as_ref().and_then(|i| i.to_winit_icon().ok()) {
        attrs.with_window_icon(Some(icon))
    } else {
        attrs
    }
}

pub(crate) fn persist_window_geometry(window: &Window, config: &WindowConfig) {
    let Some(path) = config.restore_geometry.as_deref() else {
        return;
    };
    let scale = valid_scale_factor(window.scale_factor());
    let inner = window.inner_size().to_logical::<f64>(scale);
    let pos = window.outer_position().ok();
    let geom = crate::app::WindowGeometry {
        width: inner.width,
        height: inner.height,
        x: pos.map(|p| p.x),
        y: pos.map(|p| p.y),
        maximized: window.is_maximized(),
    };
    let _ = geom.save_to_path(path);
}

pub(crate) fn to_logical_event(
    event: &AmeEvent,
    source: &WindowEvent,
    scale_factor: f64,
) -> AmeEvent {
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
        AmeEvent::StylusPointer {
            phase,
            pointer_id,
            x,
            y,
            button,
            pressure,
            tilt,
            coalesced_samples,
        } => AmeEvent::StylusPointer {
            phase: *phase,
            pointer_id: *pointer_id,
            x: x / scale_factor,
            y: y / scale_factor,
            button: *button,
            pressure: *pressure,
            tilt: *tilt,
            coalesced_samples: coalesced_samples
                .iter()
                .map(|sample| crate::app::CanvasPointerSample {
                    x: sample.x / scale_factor,
                    y: sample.y / scale_factor,
                    pressure: sample.pressure,
                    tilt: sample.tilt,
                })
                .collect(),
        },
        AmeEvent::Touch {
            pointer_id,
            phase,
            x,
            y,
            pressure,
        } => AmeEvent::Touch {
            pointer_id: *pointer_id,
            phase: *phase,
            x: x / scale_factor,
            y: y / scale_factor,
            pressure: *pressure,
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

pub(crate) fn valid_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

pub(crate) fn logical_size(
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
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

pub(crate) fn next_ime_composition_state(current: bool, event: &winit::event::Ime) -> bool {
    match event {
        winit::event::Ime::Preedit(text, _) => !text.is_empty(),
        winit::event::Ime::Commit(_) | winit::event::Ime::Disabled => false,
        winit::event::Ime::Enabled => current,
    }
}

pub(crate) fn should_submit_enter(
    key: &str,
    pressed: bool,
    repeat: bool,
    ime_composing: bool,
) -> bool {
    key == "Named(Enter)" && pressed && !repeat && !ime_composing
}

#[path = "window/occlusion.rs"]
mod occlusion;
#[path = "window/canvas_a11y.rs"]
mod canvas_a11y;
#[path = "window/canvas_dnd.rs"]
mod canvas_dnd;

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
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    tray_icon::menu::MenuEvent::set_event_handler(Some({
        let menu_proxy = proxy.clone();
        move |event: tray_icon::menu::MenuEvent| {
            let _ = menu_proxy.send_event(RuntimeEvent::NativeMenuAction(event.id.0));
        }
    }));
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
    // REQ-576: Linux/X11 has no `resumed`-time install hook (that path is
    // macOS-only), so grab Ctrl+Space here on a dedicated X connection. The
    // monitor lives to the end of this scope; its Drop ungrabs the key.
    #[cfg(target_os = "linux")]
    let mut hotkey_monitor = None;
    #[cfg(target_os = "linux")]
    native_hotkey::ensure_default_monitor(&mut hotkey_monitor, proxy.clone());
    application.set_event_loop_proxy(proxy);
    event_loop.run_app(&mut application)
}

use application::PointerDispatchProfile;
#[cfg(target_os = "android")]
use touch::AndroidTouchGestures;

mod actions;
mod application;
mod clipboard;
mod controls;
mod event_dispatch;
mod event_handler;
mod event_keys;
mod event_pointer;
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
mod touch;

pub(crate) use pointer_lock_device::ame_device_event_handler;

#[cfg(test)]
#[path = "window/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "window/pointer_lock_tests.rs"]
mod pointer_lock_tests;

/// Headless tests for the platform-independent wait-until deadline conversion.
/// Kept in this file (separate from the external `tests` module) so the pin
/// travels with the refactored helper it guards.
#[cfg(test)]
mod wait_until_tests {
    use super::*;

    #[test]
    fn wait_until_remaining_clamps_expired_deadline_and_preserves_future_duration() {
        // An already-expired deadline must clamp to zero, never wrap around.
        let expired = Instant::now() - Duration::from_secs(1);
        assert_eq!(wait_until_remaining(expired), Duration::ZERO);

        // A future deadline must yield (approximately) the full remaining
        // duration. A generous tolerance keeps this stable on busy CI while
        // still failing if the conversion collapses to zero.
        let known = Duration::from_millis(250);
        let tolerance = Duration::from_millis(100);
        let future = Instant::now() + known;
        let remaining = wait_until_remaining(future);
        assert!(
            remaining <= known,
            "remaining {remaining:?} must not exceed the known duration {known:?}"
        );
        assert!(
            known.saturating_sub(remaining) < tolerance,
            "remaining {remaining:?} should be approximately {known:?}"
        );
    }
}
