#![allow(clippy::items_after_test_module)]

#[cfg(target_os = "android")]
use std::collections::HashMap;
use std::{
    borrow::Cow,
    sync::Arc,
    time::{Duration, Instant},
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
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    NativeMenuAction(String),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
struct SystemClipboard(arboard::Clipboard);

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl SystemClipboard {
    fn new() -> Result<Self, String> {
        arboard::Clipboard::new()
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        match self.0.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        self.0.set_text(text).map_err(|error| error.to_string())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
struct SystemClipboard;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl SystemClipboard {
    fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Err("system clipboard is not available on this platform".to_owned())
    }

    fn set_text(&mut self, _text: String) -> Result<(), String> {
        Err("system clipboard is not available on this platform".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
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
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_menu: Option<muda::Menu>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
struct PointerDispatchProfile {
    samples: u16,
    total_ms: f64,
    max_ms: f64,
    over_budget: u16,
}

impl PointerDispatchProfile {
    fn record(&mut self, elapsed_ms: f64) {
        self.samples += 1;
        self.total_ms += elapsed_ms;
        self.max_ms = self.max_ms.max(elapsed_ms);
        if elapsed_ms > 0.1 {
            self.over_budget += 1;
        }
        if self.samples == 120 {
            // Aggregate high-frequency pointer events instead of printing in
            // the hot path, which would distort the latency being measured.
            eprintln!(
                "ame-ui pointer dispatch: avg={:.3}ms max={:.3}ms over_0.1ms={}/120",
                self.total_ms / f64::from(self.samples),
                self.max_ms,
                self.over_budget,
            );
            *self = Self::default();
        }
    }
}

#[derive(Clone, Copy)]
struct TextClickState {
    at: Instant,
    x: f64,
    y: f64,
    field_id: crate::view::ViewId,
    count: u8,
}

/// Derives platform-neutral two-finger gestures from Android touch points.
/// The first touch still drives the existing widget pointer path; these events
/// are an additional app-level stream for canvases and other custom surfaces.
#[cfg(target_os = "android")]
#[derive(Default)]
struct AndroidTouchGestures {
    points: HashMap<u64, (f64, f64)>,
    previous: Option<TouchGestureSample>,
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
struct TouchGestureSample {
    center_x: f64,
    center_y: f64,
    distance: f64,
    angle: f64,
}

#[cfg(target_os = "android")]
impl AndroidTouchGestures {
    fn update(
        &mut self,
        id: u64,
        phase: winit::event::TouchPhase,
        x: f64,
        y: f64,
    ) -> Vec<AmeEvent> {
        let gesture_was_active = self.previous.is_some();
        match phase {
            winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                self.points.insert(id, (x, y));
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.points.remove(&id);
            }
        }

        let mut points = self.points.values().copied();
        let Some((x1, y1)) = points.next() else {
            self.previous = None;
            return if gesture_was_active {
                Self::phase_events(match phase {
                    winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    _ => crate::event::TouchPhase::Ended,
                })
            } else {
                Vec::new()
            };
        };
        let Some((x2, y2)) = points.next() else {
            self.previous = None;
            return if gesture_was_active {
                Self::phase_events(match phase {
                    winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    _ => crate::event::TouchPhase::Ended,
                })
            } else {
                Vec::new()
            };
        };

        let dx = x2 - x1;
        let dy = y2 - y1;
        let current = TouchGestureSample {
            center_x: (x1 + x2) * 0.5,
            center_y: (y1 + y2) * 0.5,
            distance: dx.hypot(dy),
            angle: dy.atan2(dx),
        };
        let previous = self.previous.replace(current);
        let Some(previous) = previous else {
            return Self::phase_events(crate::event::TouchPhase::Started);
        };
        if previous.distance <= f64::EPSILON {
            return Vec::new();
        };
        if !current.distance.is_finite() || current.distance <= f64::EPSILON {
            return Vec::new();
        }

        let mut events = Vec::with_capacity(3);
        let pinch_delta = (current.distance / previous.distance) - 1.0;
        if pinch_delta.is_finite() && pinch_delta.abs() > f64::EPSILON {
            events.push(AmeEvent::Pinch {
                delta: pinch_delta,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        let pan_x = current.center_x - previous.center_x;
        let pan_y = current.center_y - previous.center_y;
        if pan_x.is_finite() && pan_y.is_finite() && (pan_x != 0.0 || pan_y != 0.0) {
            events.push(AmeEvent::Pan {
                delta_x: pan_x,
                delta_y: pan_y,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        let mut rotation = (current.angle - previous.angle).to_degrees();
        if rotation > 180.0 {
            rotation -= 360.0;
        } else if rotation < -180.0 {
            rotation += 360.0;
        }
        if rotation.is_finite() && rotation != 0.0 {
            events.push(AmeEvent::Rotate {
                delta_degrees: rotation as f32,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        events
    }

    fn phase_events(phase: crate::event::TouchPhase) -> Vec<AmeEvent> {
        vec![
            AmeEvent::Pinch { delta: 0.0, phase },
            AmeEvent::Pan {
                delta_x: 0.0,
                delta_y: 0.0,
                phase,
            },
            AmeEvent::Rotate {
                delta_degrees: 0.0,
                phase,
            },
        ]
    }

    fn clear(&mut self) -> bool {
        let was_active = self.previous.take().is_some();
        self.points.clear();
        was_active
    }
}

#[derive(Clone)]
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
    }

    fn scene_dirty(&self, canvas_id: &str) -> bool {
        self.app.canvas_scene_dirty(canvas_id)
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

impl<A: App> AmeApplication<A> {
    fn sync_window_title(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let mut title = self.app.window_config().title;
        if self.app.window_modified() {
            title.push_str(" *");
        }
        if self.applied_window_title.as_deref() != Some(title.as_str()) {
            window.set_title(&title);
            self.accessibility_window_title.clone_from(&title);
            self.applied_window_title = Some(title);
        }
    }

    fn new(app: A, state_context: StateContext, view_state: ViewStateStore) -> Self {
        let mut widgets = WidgetRenderer::new();
        widgets.set_scroll_physics(app.scroll_physics());
        widgets.set_max_content_width(app.content_max_width());
        for font in app.font_data() {
            if let Err(error) = widgets.load_font_data(font) {
                eprintln!("Ame UI ignored an app font that could not be registered: {error}");
            }
        }
        widgets.set_font_family(app.font_family());
        widgets.set_font_profile(app.font_profile());
        widgets.set_full_bleed(app.full_bleed_layout());
        Self {
            context: RenderContext::new(),
            window: None,
            surface: None,
            accesskit_adapter: None,
            event_loop_proxy: None,
            app_event_sender_ready: false,
            accessibility_active: false,
            accessibility_window_title: String::new(),
            pending_surface_size: None,
            engine: None,
            pointer_position: None,
            last_touch_position: None,
            active_touch: None,
            #[cfg(target_os = "android")]
            touch_gestures: AndroidTouchGestures::default(),
            ime_enabled: false,
            ime_composing: false,
            modifiers: KeyModifiers::default(),
            selecting_text: false,
            text_drag_origin: None,
            block_text_selection: false,
            last_text_click: None,
            space_pan_active: false,
            suppress_scroll_stop_click: false,
            native_pointer_confined: false,
            canvas_pointer_capture: None,
            canvas_pointer_focus: None,
            last_canvas_click: None,
            last_focused_text: None,
            app,
            window_config: None,
            applied_window_title: None,
            widgets,
            actions: ActionRegistry::default(),
            clipboard: None,
            state_context,
            view_state,
            last_view_tree: None,
            view_dependencies_complete: false,
            tracked_view_state_ids: std::collections::HashSet::new(),
            last_node_count: 0,
            last_layout_scale_bits: None,
            last_resize_redraw: None,
            resize_redraw_due: None,
            caret_blink_due: None,
            canvas_redraw_due: None,
            canvas_only_redraw: false,
            frame_index: 0,
            last_presented_frame: None,
            last_frame_metrics: None,
            task_manager: None,
            profile_pointer_dispatch: std::env::var_os("AME_UI_PROFILE_INPUT").is_some(),
            pointer_dispatch_profile: PointerDispatchProfile::default(),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_menu: None,
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            tray_icon: None,
        }
    }

    fn set_event_loop_proxy(&mut self, proxy: EventLoopProxy<RuntimeEvent>) {
        self.event_loop_proxy = Some(proxy);
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fn install_system_tray(&mut self) -> Result<(), String> {
        use tray_icon::{
            Icon, TrayIconBuilder,
            menu::{IsMenuItem, Menu, MenuItem},
        };

        let Some(config) = self.app.system_tray() else {
            return Ok(());
        };
        validate_system_tray_config(&config)?;
        let mut items = Vec::with_capacity(config.items.len());
        for item in config.items {
            items.push(MenuItem::with_id(
                format!("__ame_tray__{}", item.id),
                item.label,
                item.enabled,
                None,
            ));
        }
        let menu = Menu::new();
        let item_refs: Vec<&dyn IsMenuItem> =
            items.iter().map(|item| item as &dyn IsMenuItem).collect();
        menu.append_items(&item_refs)
            .map_err(|error| format!("failed to create system-tray menu: {error}"))?;
        let icon = Icon::from_rgba(config.icon_rgba, config.icon_width, config.icon_height)
            .map_err(|error| format!("invalid system-tray icon: {error}"))?;
        self.tray_icon = Some(
            TrayIconBuilder::new()
                .with_tooltip(config.tooltip)
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|error| format!("failed to create system-tray icon: {error}"))?,
        );
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn install_system_tray(&mut self) -> Result<(), String> {
        if self.app.system_tray().is_some() {
            Err("system-tray icons are available only on desktop platforms".to_owned())
        } else {
            Ok(())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        use muda::{IsMenuItem, Menu, MenuItem, Submenu};
        use std::collections::HashSet;

        let groups = self.app.native_menus();
        if groups.is_empty() {
            return Ok(());
        }
        let mut ids = HashSet::new();
        let menu = Menu::new();
        let mut has_items = false;
        for group in groups {
            if group.title.trim().is_empty() {
                return Err("native menu titles cannot be empty".to_owned());
            }
            if group.items.is_empty() {
                continue;
            }
            let mut items = Vec::with_capacity(group.items.len());
            for item in group.items {
                if item.id.trim().is_empty() || item.label.trim().is_empty() {
                    return Err("native menu item ids and labels cannot be empty".to_owned());
                }
                if item.id.starts_with("__ame_tray__") {
                    return Err(
                        "native menu item ids may not use the reserved system-tray prefix"
                            .to_owned(),
                    );
                }
                if !ids.insert(item.id.clone()) {
                    return Err(format!("duplicate native menu action id `{}`", item.id));
                }
                items.push(MenuItem::with_id(item.id, item.label, item.enabled, None));
            }
            let item_refs: Vec<&dyn IsMenuItem> =
                items.iter().map(|item| item as &dyn IsMenuItem).collect();
            let submenu = Submenu::with_items(group.title, true, &item_refs)
                .map_err(|error| format!("failed to create native menu: {error}"))?;
            menu.append(&submenu)
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
            has_items = true;
        }
        if !has_items {
            return Ok(());
        }

        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();

        #[cfg(target_os = "windows")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = _window
                .window_handle()
                .map_err(|error| format!("failed to get native window handle: {error}"))?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return Err("winit did not provide a Win32 window handle".to_owned());
            };
            // SAFETY: `window` remains owned by the application for at least as
            // long as the attached menu, and its HWND came from winit.
            unsafe { menu.init_for_hwnd(handle.hwnd.get() as isize) }
                .map_err(|error| format!("failed to attach native menu: {error}"))?;
        }
        self.native_menu = Some(menu);
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars are not supported on this platform".to_owned())
        }
    }

    #[cfg(target_os = "linux")]
    fn install_native_menu(&mut self, _window: &Window) -> Result<(), String> {
        if self.app.native_menus().is_empty() {
            Ok(())
        } else {
            Err("native menu bars require a GTK-backed window; this winit backend does not expose one".to_owned())
        }
    }

    fn initialize(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        if self.window.is_some() {
            return Ok(());
        }

        let mut config = self.app.window_config();
        // Automatically adapt window size to active display work area so developers
        // don't have to manually adjust sizes per monitor.
        let monitor = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next());
        if let Some(monitor) = monitor {
            let scale = valid_scale_factor(monitor.scale_factor());
            let mon_phys = monitor.size();
            let mon_width = (f64::from(mon_phys.width) / scale).max(320.0);
            let mon_height = (f64::from(mon_phys.height) / scale).max(240.0);
            // Allow up to ~94% of screen width and ~88% of screen height (leaving room for menu bar/dock/taskbars)
            let max_w = (mon_width * 0.94).floor();
            let max_h = (mon_height * 0.88).floor();
            if config.width > max_w {
                config.width = max_w;
            }
            if config.height > max_h {
                config.height = max_h;
            }
        }
        self.window_config = Some(config.clone());
        let window = Arc::new(
            event_loop
                .create_window(window_attributes(&config).with_visible(false))
                .map_err(|error| format!("failed to create Ame UI window: {error}"))?,
        );
        #[cfg(target_os = "ios")]
        {
            use winit::platform::ios::WindowExtIOS;
            window.recognize_pinch_gesture(true);
            window.recognize_rotation_gesture(true);
            window.recognize_pan_gesture(true, 2, 2);
        }
        self.install_native_menu(&window)?;
        self.accesskit_adapter = self.event_loop_proxy.as_ref().map(|proxy| {
            AccessKitAdapter::with_event_loop_proxy(event_loop, &window, proxy.clone())
        });
        self.accessibility_active = false;
        self.widgets.set_accessibility_enabled(false);
        self.accessibility_window_title = config.title.clone();
        window.set_visible(true);
        window.set_fullscreen(None);
        window.set_maximized(false);
        let _ = window.request_inner_size(LogicalSize::new(config.width, config.height));
        let size = window.inner_size();
        let scale_factor = valid_scale_factor(window.scale_factor());
        self.app.on_event(&AmeEvent::Resized {
            width: (f64::from(size.width) / scale_factor).round() as u32,
            height: (f64::from(size.height) / scale_factor).round() as u32,
        });
        let surface = pollster::block_on(self.context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            vello::wgpu::PresentMode::AutoVsync,
        ))
        .map_err(|error| format!("failed to create wgpu surface: {error}"))?;

        let device = &self.context.devices[surface.dev_id].device;
        let engine =
            Engine::new(device).map_err(|error| format!("failed to initialize Vello: {error}"))?;

        self.install_system_tray()?;

        window.request_redraw();
        self.window = Some(window);
        self.sync_window_title();
        self.surface = Some(surface);
        self.engine = Some(engine);
        Ok(())
    }
}

impl<A: App> ApplicationHandler<RuntimeEvent> for AmeApplication<A> {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let canvas_interval = self.window.as_ref().and_then(|_| {
            self.app
                .canvas_frame_interval()
                .map(|interval| interval.max(Duration::from_millis(8)))
        });
        if canvas_interval.is_none() {
            self.canvas_redraw_due = None;
        } else if self.canvas_redraw_due.is_none() {
            self.canvas_redraw_due = canvas_interval.map(|interval| now + interval);
        }
        let caret_tick = if self.widgets.has_text_focus() {
            Some(
                *self
                    .caret_blink_due
                    .get_or_insert(now + Duration::from_millis(530)),
            )
        } else {
            self.caret_blink_due = None;
            None
        };
        let drag_tick = self
            .widgets
            .has_drag_autoscroll_candidate()
            .then_some(now + Duration::from_millis(16));
        let tooltip_tick = self.widgets.tooltip_deadline();
        let animation_tick = self
            .widgets
            .has_active_animations()
            .then_some(now + Duration::from_millis(16));
        if self.widgets.activate_hover_exits_if_due(now) {
            self.notify_hover_actions();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let deadline = [
            self.resize_redraw_due,
            drag_tick,
            caret_tick,
            self.canvas_redraw_due,
            tooltip_tick,
            animation_tick,
            self.widgets.hover_exit_deadline(),
            self.task_manager
                .as_ref()
                .and_then(|tasks| tasks.next_deadline()),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(tasks) = &self.task_manager
            && tasks.expire_due(now)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        if let Some(deadline) = deadline {
            if now >= deadline {
                if self.resize_redraw_due.is_some_and(|resize| resize <= now) {
                    self.resize_redraw_due = None;
                }
                if self.caret_blink_due.is_some_and(|caret| caret <= now) {
                    self.widgets.toggle_caret_visibility();
                    self.caret_blink_due = Some(now + Duration::from_millis(530));
                }
                if self.canvas_redraw_due.is_some_and(|canvas| canvas <= now)
                    && let Some(interval) = canvas_interval
                {
                    self.canvas_only_redraw = true;
                    self.canvas_redraw_due = Some(now + interval);
                }
                self.widgets.activate_tooltip_if_due(now);
                event_loop.set_control_flow(ControlFlow::Wait);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.initialize(event_loop) {
            eprintln!("Ame UI could not start: {error}");
            event_loop.exit();
        } else {
            if !self.app_event_sender_ready
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                self.app
                    .on_event_loop_ready(crate::app::AppEventSender::new(move |message| {
                        proxy.send_event(RuntimeEvent::AppMessage(message)).is_ok()
                    }));
                self.app_event_sender_ready = true;
            }
            if self.task_manager.is_none()
                && let Some(proxy) = self.event_loop_proxy.clone()
            {
                let tasks = crate::task::TaskManager::new(move |task_id| {
                    let _ = proxy.send_event(RuntimeEvent::TaskUpdated(task_id));
                });
                self.task_manager = Some(tasks.clone());
                self.app.on_task_manager_ready(tasks);
            }
            self.app.on_event(&AmeEvent::AppResumed);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.handle_focus_lost();
        self.canvas_redraw_due = None;
        self.canvas_only_redraw = false;
        self.accesskit_adapter = None;
        self.accessibility_active = false;
        self.widgets.set_accessibility_enabled(false);
        self.pointer_position = None;
        self.active_touch = None;
        #[cfg(target_os = "android")]
        if self.touch_gestures.clear() {
            for gesture in AndroidTouchGestures::phase_events(crate::event::TouchPhase::Cancelled) {
                self.app.on_event(&gesture);
            }
        }
        // Drop the surface before the window so mobile platforms can release
        // drawable resources while the app is in the background.
        self.surface = None;
        self.engine = None;
        self.window = None;
        self.app.on_event(&AmeEvent::AppSuspended);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        self.canvas_only_redraw = false;
        match event {
            RuntimeEvent::AppMessage(message) => {
                self.app.on_event(&AmeEvent::AppMessage(message));
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::StateChanged => {
                self.canvas_only_redraw = false;
                let (changed_states, requires_full_rebuild) =
                    self.state_context.take_pending_changes();
                let Some(_) = self.last_view_tree.as_deref() else {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return;
                };
                let relevant = requires_full_rebuild
                    || !changed_states.is_empty()
                        && (!self.view_dependencies_complete
                            || changed_states
                                .iter()
                                .any(|state| self.tracked_view_state_ids.contains(state)));
                if !relevant {
                    return;
                }
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::AssetReady(key) => {
                self.canvas_only_redraw = false;
                self.widgets.invalidate_asset(&key);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::TaskUpdated(task_id) => {
                // Let the app read the final status/progress snapshot before
                // acknowledging the notification removes a finished task.
                self.app.on_event(&AmeEvent::TaskUpdated {
                    task_id: task_id.get(),
                });
                if let Some(tasks) = &self.task_manager {
                    tasks.acknowledge(task_id);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            RuntimeEvent::Accessibility(event) => {
                if self
                    .window
                    .as_ref()
                    .is_none_or(|window| window.id() != event.window_id)
                {
                    return;
                }
                match event.window_event {
                    AccessKitWindowEvent::InitialTreeRequested => {
                        self.accessibility_active = true;
                        self.widgets.set_accessibility_enabled(true);
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    AccessKitWindowEvent::AccessibilityDeactivated => {
                        self.accessibility_active = false;
                        self.widgets.set_accessibility_enabled(false);
                    }
                    AccessKitWindowEvent::ActionRequested(request) => {
                        self.handle_accessibility_action(request);
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::NativeMenuAction(id) => {
                if let Some(id) = id.strip_prefix("__ame_tray__") {
                    self.app.on_tray_menu_action(id);
                } else {
                    self.app.on_native_menu_action(&id);
                }
                if self.app.exit_requested() {
                    _event_loop.exit();
                    return;
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            RuntimeEvent::TrayIconActivated => {
                if let Some(window) = &self.window {
                    window.set_visible(true);
                    window.focus_window();
                    window.request_redraw();
                }
                self.app.on_tray_icon_activated();
            }
        }
        self.sync_window_title();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_none_or(|window| window.id() != window_id)
        {
            return;
        }
        self.canvas_only_redraw = false;
        if let (Some(adapter), Some(window)) =
            (self.accesskit_adapter.as_mut(), self.window.as_ref())
        {
            adapter.process_event(window, &event);
        }
        if matches!(
            &event,
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
        ) && self.widgets.has_text_focus()
        {
            self.widgets.reset_caret_blink();
            self.caret_blink_due = Some(Instant::now() + Duration::from_millis(530));
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let scale_factor = self
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        let precise_scroll = matches!(
            &event,
            WindowEvent::MouseWheel {
                delta: winit::event::MouseScrollDelta::PixelDelta(_),
                ..
            }
        );

        if let WindowEvent::CursorMoved { position, .. } = &event {
            self.pointer_position = Some((position.x, position.y));
            let scale = self
                .window
                .as_ref()
                .map_or(1.0, |window| window.scale_factor())
                .max(0.001);
            let (x, y) = (position.x / scale, position.y / scale);
            let cursor = self.cursor_icon_for_pointer(x, y);
            if let Some(window) = &self.window {
                window.set_cursor(cursor);
            }
        } else if matches!(event, WindowEvent::CursorLeft { .. }) {
            self.pointer_position = None;
            self.handle_pointer_left();
            if let Some(window) = &self.window {
                window.set_cursor(winit::window::CursorIcon::Default);
            }
        }

        let mut finish_touch_after_dispatch = false;
        #[cfg(target_os = "android")]
        let mut mobile_gesture_events = Vec::new();
        #[cfg(target_os = "android")]
        let touch_is_multi = if let WindowEvent::Touch(touch) = &event {
            let logical_x = touch.location.x / scale_factor;
            let logical_y = touch.location.y / scale_factor;
            mobile_gesture_events =
                self.touch_gestures
                    .update(touch.id, touch.phase, logical_x, logical_y);
            let is_multi = self.touch_gestures.points.len() > 1
                && touch.phase == winit::event::TouchPhase::Started;
            if is_multi {
                // A second finger turns the interaction into a gesture; don't
                // leave a widget captured by the first finger.
                self.widgets.cancel_button_press();
                if let Some((id, value)) = self.widgets.end_slider_drag() {
                    self.notify_slider_release(id, value);
                }
                self.widgets.cancel_timeline_drag();
                self.widgets.end_split_pane_drag();
                self.widgets.cancel_pointer_drag();
                self.selecting_text = false;
                self.cancel_canvas_pointer_capture();
                self.widgets.end_touch_scroll();
                self.active_touch = None;
            }
            is_multi
        } else {
            false
        };
        #[cfg(not(target_os = "android"))]
        let touch_is_multi = false;
        let touch_event = match &event {
            WindowEvent::Touch(touch) => {
                let logical_x = touch.location.x / scale_factor;
                let logical_y = touch.location.y / scale_factor;
                match touch.phase {
                    winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                        self.last_touch_position = Some((logical_x, logical_y));
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        // Keep the last position: an ending touch often fires a
                        // follow-up gesture whose delivery needs a location.
                    }
                }
                let accepted = match touch.phase {
                    winit::event::TouchPhase::Started
                        if self.active_touch.is_none() && !touch_is_multi =>
                    {
                        self.active_touch = Some(ActiveTouch {
                            pointer_id: touch.id,
                            start_x: logical_x,
                            start_y: logical_y,
                            last_x: logical_x,
                            last_y: logical_y,
                            move_delta_x: 0.0,
                            move_delta_y: 0.0,
                            scroll_candidate: self
                                .widgets
                                .touch_scrollable_at(logical_x, logical_y),
                            scrolling: false,
                            scroll_claimed: false,
                        });
                        true
                    }
                    winit::event::TouchPhase::Moved => {
                        if let Some(active) = self
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id)
                        {
                            let previous_x = active.last_x;
                            let previous_y = active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            if active.scroll_candidate && !active.scrolling {
                                let dx = logical_x - active.start_x;
                                let dy = logical_y - active.start_y;
                                active.scrolling = dx * dx + dy * dy >= 64.0;
                                if active.scrolling {
                                    active.move_delta_x = dx;
                                    active.move_delta_y = dy;
                                } else {
                                    active.move_delta_x = logical_x - previous_x;
                                    active.move_delta_y = logical_y - previous_y;
                                }
                            } else {
                                active.move_delta_x = logical_x - previous_x;
                                active.move_delta_y = logical_y - previous_y;
                            }
                            true
                        } else {
                            false
                        }
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        let active = self
                            .active_touch
                            .as_mut()
                            .filter(|active| active.pointer_id == touch.id);
                        if let Some(active) = active {
                            active.move_delta_x = logical_x - active.last_x;
                            active.move_delta_y = logical_y - active.last_y;
                            active.last_x = logical_x;
                            active.last_y = logical_y;
                            finish_touch_after_dispatch = true;
                            true
                        } else {
                            false
                        }
                    }
                    winit::event::TouchPhase::Started => false,
                };
                if accepted {
                    self.pointer_position = Some((touch.location.x, touch.location.y));
                    let phase = match touch.phase {
                        winit::event::TouchPhase::Started => crate::event::TouchPhase::Started,
                        winit::event::TouchPhase::Moved => crate::event::TouchPhase::Moved,
                        winit::event::TouchPhase::Ended => crate::event::TouchPhase::Ended,
                        winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    };
                    let translated = AmeEvent::Touch {
                        pointer_id: touch.id,
                        phase,
                        x: touch.location.x,
                        y: touch.location.y,
                    };
                    Some(translated)
                } else {
                    None
                }
            }
            _ => None,
        };

        #[cfg(target_os = "android")]
        if !mobile_gesture_events.is_empty() {
            for gesture in &mobile_gesture_events {
                self.app.on_event(gesture);
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }

        match &event {
            WindowEvent::Ime(ime) => {
                if matches!(ime, winit::event::Ime::Enabled) {
                    self.ime_enabled = true;
                } else if matches!(ime, winit::event::Ime::Disabled) {
                    self.ime_enabled = false;
                    self.widgets.cancel_preedit();
                }
                self.ime_composing = next_ime_composition_state(self.ime_composing, ime);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = KeyModifiers {
                    shift: state.shift_key(),
                    control: state.control_key(),
                    alt: state.alt_key(),
                    super_key: state.super_key(),
                };
            }
            _ => {}
        }

        if matches!(event, WindowEvent::ScaleFactorChanged { .. })
            && let Some(window) = &self.window
        {
            let size = window.inner_size();
            self.pending_surface_size =
                Some(PhysicalSize::new(size.width.max(1), size.height.max(1)));
            window.request_redraw();
        }

        if let Some(physical_event) = touch_event.or_else(|| {
            event::translate_with_modifiers(
                &event,
                self.pointer_position,
                self.ime_enabled
                    || (!self.widgets.focused_text_editable() && self.app.has_global_shortcuts()),
                self.modifiers,
            )
        }) {
            if let AmeEvent::Resized { width, height } = &physical_event
                && *width > 0
                && *height > 0
            {
                self.pending_surface_size = Some(PhysicalSize::new(*width, *height));
            }
            let ame_event = to_logical_event(&physical_event, &event, scale_factor);
            match &ame_event {
                AmeEvent::PointerMoved { x, y } => {
                    self.maybe_confine_text_selection(*x, *y);
                    let hover_changed = self.widgets.update_hover(*x, *y);
                    self.notify_hover_actions();
                    if let Some((id, action_id, payload)) = self.widgets.update_rating_drag(*x, *y)
                    {
                        self.notify_named_action(id, action_id, payload);
                    }
                    let inspector_changed = self.app.show_layout_inspector_overlay()
                        && self.widgets.update_inspector_pointer(*x as f32, *y as f32);
                    if (hover_changed || inspector_changed)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    self.widgets.move_external_file_drag(*x, *y);
                    if let Some((id, action, payload)) = self.widgets.update_pointer_drag(*x, *y) {
                        self.widgets.cancel_button_press();
                        self.selecting_text = false;
                        self.notify_named_action(id, action, payload);
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if self.widgets.pointer_drag_active() {
                        self.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if let Some(update) =
                        self.widgets
                            .update_timeline_drag(&mut self.view_state, *x, *y)
                    {
                        if let Some(time) = update.scrub_time {
                            self.notify_timeline_scrub(update.id, time);
                        }
                        if let Some((zoom, offset)) = update.navigation {
                            self.notify_timeline_navigation(update.id, zoom, offset);
                        }
                        if let Some((index, time)) = update.marker_move {
                            self.notify_timeline_marker_move(update.id, index, time);
                        }
                        if let Some((start, end)) = update.loop_change {
                            self.notify_timeline_loop_change(update.id, start, end);
                        }
                        if let Some((start, end)) = update.selection_change {
                            self.notify_timeline_selection_change(update.id, start, end);
                        }
                        // Optimistic drag feedback lives in the widget bounds;
                        // repaint even when the host callback keeps state put.
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    if let Some((id, css)) = self.widgets.update_gradient_drag(*x) {
                        self.notify_gradient_change(id, css);
                    }
                    if let Some((id, json)) = self.widgets.update_curve_drag(*x, *y) {
                        self.notify_curve_change(id, json);
                    }
                    if let Some((id, value)) = self.widgets.update_slider_drag(*x, *y) {
                        self.notify_slider_change(id, value);
                    }
                    if let Some((id, color)) = self.widgets.update_color_picker_drag(*x, *y) {
                        self.notify_color_change(id, color);
                    }
                    if let Some((id, ratio)) = self.widgets.update_split_pane_drag(*x, *y) {
                        self.notify_split_pane_change(id, ratio);
                    }
                    if self.selecting_text {
                        if self.block_text_selection {
                            self.widgets.update_block_selection(*x, *y);
                        } else {
                            self.widgets.select_to_point(*x, *y);
                        }
                    }
                }
                AmeEvent::PointerLeft => {
                    self.widgets.clear_hover();
                    self.widgets.clear_hover_immediately();
                    self.notify_hover_actions();
                    let inspector_changed = self.widgets.clear_inspector_pointer();
                    self.widgets.cancel_pointer_drag();
                    if inspector_changed && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                AmeEvent::FileDragEntered { path, x, y } => {
                    let point = (*x).zip(*y).or_else(|| {
                        self.pointer_position
                            .map(|(x, y)| (x / scale_factor, y / scale_factor))
                    });
                    if let Some((x, y)) = point {
                        self.widgets.update_external_file_drag(path.clone(), x, y);
                    }
                }
                AmeEvent::FileDragExited => {
                    self.widgets.clear_external_file_drag();
                }
                AmeEvent::FileDropped { .. } => {
                    self.widgets.cancel_pointer_drag();
                }
                AmeEvent::Scroll { delta_x, delta_y } => {
                    if self.dispatch_canvas_scroll(&ame_event) {
                        // The canvas under the pointer consumed the wheel;
                        // underlying scroll containers must not also scroll.
                    } else if self.dispatch_timeline_scroll(&ame_event) {
                        // A timeline consumed the wheel (pan or modifier zoom).
                    } else if let Some((x, y)) = self.pointer_position {
                        let (x, y) = (x / scale_factor, y / scale_factor);
                        let inspector_scrolled = self.app.show_layout_inspector_overlay()
                            && self
                                .widgets
                                .scroll_inspector_at(x as f32, y as f32, *delta_y);
                        let menu_scrolled = !inspector_scrolled
                            && self.widgets.scroll_select_menu_at(x, y, *delta_y);
                        let content_scrolled = !inspector_scrolled
                            && !menu_scrolled
                            && self.widgets.scroll_at_with_axes(
                                x,
                                y,
                                if *delta_x == 0.0 && self.modifiers.shift {
                                    *delta_y
                                } else {
                                    *delta_x
                                },
                                *delta_y,
                                precise_scroll,
                            );
                        if inspector_scrolled || menu_scrolled || content_scrolled {
                            if menu_scrolled {
                                self.widgets.invalidate_paint_cache();
                            }
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                    }
                }
                _ => {}
            }
            let stop_scroll_only = match &ame_event {
                AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    x,
                    y,
                } if !self.suppress_scroll_stop_click => {
                    let stopped = self.widgets.stop_scroll_animation_at(*x, *y);
                    if stopped {
                        self.suppress_scroll_stop_click = true;
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                    stopped
                }
                AmeEvent::PointerUp {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.suppress_scroll_stop_click => {
                    self.suppress_scroll_stop_click = false;
                    true
                }
                AmeEvent::PointerDown {
                    button: crate::event::PointerButton::Primary,
                    ..
                } if self.suppress_scroll_stop_click => {
                    // A release can be lost when the pointer leaves the native
                    // window. Do not let that stale suppression swallow the
                    // release of a later, unrelated click.
                    self.suppress_scroll_stop_click = false;
                    false
                }
                _ => false,
            };
            if !stop_scroll_only {
                self.app.on_event(&ame_event);
                self.handle_ame_event(event_loop, &ame_event);
                if self.app.exit_requested() {
                    event_loop.exit();
                    return;
                }
            }
        }
        if finish_touch_after_dispatch {
            self.widgets.end_touch_scroll();
            self.active_touch = None;
            self.pointer_position = None;
        }
        self.sync_window_title();
    }
}

impl<A: App> AmeApplication<A> {
    fn cancel_canvas_pointer_capture(&mut self) {
        let Some(capture) = self.canvas_pointer_capture.take() else {
            return;
        };
        self.app.on_canvas_pointer_event(
            &capture.canvas_id,
            crate::app::CanvasPointerEvent {
                phase: crate::app::CanvasPointerPhase::Cancelled,
                kind: capture.kind,
                pointer_id: capture.pointer_id,
                x: capture.last_x,
                y: capture.last_y,
                button: None,
                modifiers: self.modifiers,
                click_count: 1,
                space_pressed: self.space_pan_active,
            },
        );
    }

    fn dispatch_canvas_pointer(&mut self, event: &AmeEvent) -> bool {
        let (phase, x, y, button) = match event {
            AmeEvent::PointerMoved { x, y } => {
                (crate::app::CanvasPointerPhase::Moved, *x, *y, None)
            }
            AmeEvent::PointerDown { button, x, y } => {
                (crate::app::CanvasPointerPhase::Down, *x, *y, Some(*button))
            }
            AmeEvent::PointerUp { button, x, y } => {
                (crate::app::CanvasPointerPhase::Up, *x, *y, Some(*button))
            }
            _ => return false,
        };
        let (kind, pointer_id) = self
            .active_touch
            .map_or((crate::app::CanvasPointerKind::Mouse, None), |touch| {
                (crate::app::CanvasPointerKind::Touch, Some(touch.pointer_id))
            });
        let capture = self.canvas_pointer_capture.clone();
        if let Some(capture) = &capture
            && (capture.kind != kind || capture.pointer_id != pointer_id)
        {
            return false;
        }
        let target = if let Some(capture) = &capture {
            self.widgets
                .canvas_bounds(&capture.canvas_id)
                .map(|bounds| (capture.canvas_id.as_str(), bounds))
        } else {
            self.widgets.canvas_at(x, y)
        };
        let Some((canvas_id, bounds)) = target else {
            if capture.is_some() {
                self.cancel_canvas_pointer_capture();
                return true;
            }
            if phase == crate::app::CanvasPointerPhase::Down {
                // A press outside every canvas slot releases canvas keyboard
                // focus so global shortcuts and widgets work again.
                self.release_canvas_focus();
            }
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let local_x = x - f64::from(bounds.x);
        let local_y = y - f64::from(bounds.y);
        let click_count = if phase == crate::app::CanvasPointerPhase::Down {
            self.track_canvas_click(&canvas_id, local_x, local_y)
        } else {
            1
        };
        let consumed = self.app.on_canvas_pointer_event(
            &canvas_id,
            crate::app::CanvasPointerEvent {
                phase,
                kind,
                pointer_id,
                x: local_x,
                y: local_y,
                button,
                modifiers: self.modifiers,
                click_count,
                space_pressed: self.space_pan_active,
            },
        );
        if phase == crate::app::CanvasPointerPhase::Down {
            if consumed {
                if self.canvas_pointer_focus.as_deref() != Some(canvas_id.as_str()) {
                    if let Some(previous) = self.canvas_pointer_focus.take() {
                        self.app.on_canvas_focus_changed(&previous, false);
                    }
                    self.canvas_pointer_focus = Some(canvas_id.clone());
                    self.app.on_canvas_focus_changed(&canvas_id, true);
                }
            } else {
                // A press that no canvas consumes releases canvas keyboard
                // focus so global shortcuts and widgets work again.
                self.release_canvas_focus();
            }
        }
        if phase == crate::app::CanvasPointerPhase::Down && consumed {
            self.canvas_pointer_capture = Some(CanvasPointerCapture {
                canvas_id: canvas_id.to_owned(),
                pointer_id,
                kind,
                last_x: local_x,
                last_y: local_y,
            });
        } else if capture.is_some() {
            if let Some(active) = self.canvas_pointer_capture.as_mut() {
                active.last_x = local_x;
                active.last_y = local_y;
            }
            if phase == crate::app::CanvasPointerPhase::Up {
                self.canvas_pointer_capture = None;
            }
        }
        let captured =
            capture.is_some() || (phase == crate::app::CanvasPointerPhase::Down && consumed);
        if (consumed || captured)
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        consumed || captured
    }

    /// Picks the cursor icon for a logical pointer position: a host-declared
    /// canvas cursor wins inside a canvas slot, otherwise widget cursors and
    /// the default apply.
    fn cursor_icon_for_pointer(&mut self, x: f64, y: f64) -> winit::window::CursorIcon {
        if let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) {
            let local_x = x - f64::from(bounds.x);
            let local_y = y - f64::from(bounds.y);
            if let Some(icon) = self.app.canvas_cursor(canvas_id, local_x, local_y) {
                return icon;
            }
        }
        self.widgets.cursor_icon_at(x, y)
    }

    /// Delivers wheel input to a timeline under the pointer before scroll
    /// containers scroll: plain wheel pans, Ctrl/⌘+wheel zooms in place.
    fn dispatch_timeline_scroll(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Scroll { delta_x, delta_y } = event else {
            return false;
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let zoom_modifier =
            self.modifiers.control || self.modifiers.super_key || self.modifiers.alt;
        let (consumed, nav) = self.widgets.scroll_timeline_at(
            &mut self.view_state,
            x,
            y,
            *delta_x,
            *delta_y,
            zoom_modifier,
        );
        if consumed {
            if let Some((id, zoom, offset)) = nav {
                self.notify_timeline_navigation(id, zoom, offset);
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            true
        } else {
            false
        }
    }

    /// Delivers scroll-wheel input to a canvas under the pointer before any
    /// scroll container scrolls. Coordinates are slot-local logical pixels.
    fn dispatch_canvas_scroll(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Scroll { delta_x, delta_y } = event else {
            return false;
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let scroll = crate::app::CanvasScrollEvent {
            x: x - f64::from(bounds.x),
            y: y - f64::from(bounds.y),
            delta_x: *delta_x,
            delta_y: *delta_y,
            modifiers: self.modifiers,
        };
        let consumed = self.app.on_canvas_scroll(canvas_id, scroll);
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
        consumed
    }

    /// Delivers native multi-touch gestures (pinch/pan/rotate) to a canvas at
    /// the last known pointer position.
    fn dispatch_canvas_gesture(&mut self, event: &AmeEvent) -> bool {
        let gesture = match event {
            AmeEvent::Pinch { delta, phase } => crate::app::CanvasGestureKind::Pinch {
                delta: *delta,
                phase: *phase,
            },
            AmeEvent::Pan {
                delta_x,
                delta_y,
                phase,
            } => crate::app::CanvasGestureKind::Pan {
                delta_x: *delta_x,
                delta_y: *delta_y,
                phase: *phase,
            },
            AmeEvent::Rotate {
                delta_degrees,
                phase,
            } => crate::app::CanvasGestureKind::Rotate {
                delta_degrees: *delta_degrees,
                phase: *phase,
            },
            _ => return false,
        };
        let Some((pointer_x, pointer_y)) = self.pointer_position.or(self.last_touch_position)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        let (x, y) = (pointer_x / scale, pointer_y / scale);
        let Some((canvas_id, bounds)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let gesture_event = crate::app::CanvasGestureEvent {
            x: x - f64::from(bounds.x),
            y: y - f64::from(bounds.y),
            gesture,
            modifiers: self.modifiers,
        };
        let consumed = self.app.on_canvas_gesture(canvas_id, gesture_event);
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
        consumed
    }

    /// Delivers keyboard input to the canvas holding pointer focus, before
    /// text editing and other widget key handling consume the key.
    fn dispatch_canvas_key(&mut self, event: &AmeEvent) -> bool {
        let AmeEvent::Key {
            key,
            pressed,
            repeat,
            modifiers,
        } = event
        else {
            return false;
        };
        let Some(canvas_id) = self.canvas_pointer_focus.clone() else {
            return false;
        };
        if self.widgets.canvas_bounds(&canvas_id).is_none() {
            // The focused canvas left the tree; drop the stale focus silently.
            self.release_canvas_focus();
            return false;
        }
        if self.widgets.focused_text_editable() {
            return false;
        }
        let key_event = crate::app::CanvasKeyEvent {
            key: key.clone(),
            pressed: *pressed,
            repeat: *repeat,
            modifiers: *modifiers,
        };
        let consumed = self.app.on_canvas_key_event(&canvas_id, key_event);
        if consumed && let Some(window) = &self.window {
            window.request_redraw();
        }
        consumed
    }

    /// Delivers IME composition or committed text to a canvas slot that holds
    /// pointer focus. Returning `true` consumes the event.
    fn dispatch_canvas_ime(&mut self, event: &AmeEvent) -> bool {
        let (ime_event, cancel_preedit) = match event {
            AmeEvent::ImePreedit { text, cursor_range } => (
                crate::app::CanvasImeEvent::Preedit {
                    text: text.clone(),
                    cursor_range: *cursor_range,
                },
                false,
            ),
            AmeEvent::ImeCommit(text) => (
                crate::app::CanvasImeEvent::Commit(text.clone()),
                text.is_empty(),
            ),
            _ => return false,
        };
        let Some(canvas_id) = self.canvas_pointer_focus.clone() else {
            return false;
        };
        if self.widgets.canvas_bounds(&canvas_id).is_none() {
            self.release_canvas_focus();
            return false;
        }
        if self.widgets.focused_text_editable() {
            return false;
        }
        let consumed = self.app.on_canvas_ime_event(&canvas_id, ime_event);
        if consumed {
            if cancel_preedit {
                self.ime_composing = false;
            }
            if let Some(window) = self.window.clone() {
                self.sync_ime_cursor_area(&window);
                window.request_redraw();
            }
        }
        consumed
    }

    fn track_text_click(&mut self, x: f64, y: f64) -> u8 {
        let Some(field_id) = self.widgets.focused_text_field_id() else {
            self.last_text_click = None;
            return 1;
        };
        let now = Instant::now();
        let count = self.last_text_click.map_or(1, |previous| {
            let within_time =
                now.saturating_duration_since(previous.at) <= Duration::from_millis(500);
            let dx = x - previous.x;
            let dy = y - previous.y;
            let within_distance = dx * dx + dy * dy <= 16.0;
            if previous.field_id == field_id && within_time && within_distance {
                if previous.count >= 3 {
                    1
                } else {
                    previous.count + 1
                }
            } else {
                1
            }
        });
        self.last_text_click = Some(TextClickState {
            at: now,
            x,
            y,
            field_id,
            count,
        });
        count
    }

    /// Counts consecutive pointer presses on one canvas for double/triple
    /// click delivery, mirroring the text-field click cadence (500ms and
    /// 2 logical px between presses).
    fn track_canvas_click(&mut self, canvas_id: &str, x: f64, y: f64) -> u32 {
        let now = Instant::now();
        let count = self.last_canvas_click.as_ref().map_or(1, |previous| {
            let within_time =
                now.saturating_duration_since(previous.at) <= Duration::from_millis(500);
            let dx = x - previous.x;
            let dy = y - previous.y;
            let within_distance = dx * dx + dy * dy <= 4.0;
            if previous.canvas_id == canvas_id && within_time && within_distance {
                if previous.count >= 3 {
                    1
                } else {
                    previous.count + 1
                }
            } else {
                1
            }
        });
        self.last_canvas_click = Some(CanvasClickState {
            canvas_id: canvas_id.to_owned(),
            at: now,
            x,
            y,
            count,
        });
        count
    }

    /// Releases canvas keyboard focus, notifying the host only on a change.
    fn release_canvas_focus(&mut self) {
        if let Some(previous) = self.canvas_pointer_focus.take() {
            self.app.on_canvas_focus_changed(&previous, false);
            if let Some(window) = &self.window {
                self.sync_ime_cursor_area(&window.clone());
            }
        }
    }

    fn confine_pointer_for_drag(&mut self) {
        if self.native_pointer_confined {
            return;
        }
        if let Some(window) = &self.window
            && window
                .set_cursor_grab(winit::window::CursorGrabMode::Confined)
                .is_ok()
        {
            self.native_pointer_confined = true;
        }
    }

    fn maybe_confine_text_selection(&mut self, x: f64, y: f64) {
        let Some((start_x, start_y)) = self.text_drag_origin else {
            return;
        };
        if !self.selecting_text || !self.widgets.focused_text_editable() {
            self.text_drag_origin = None;
            return;
        }
        let dx = x - start_x;
        let dy = y - start_y;
        if dx * dx + dy * dy >= 9.0 {
            self.text_drag_origin = None;
            self.confine_pointer_for_drag();
        }
    }

    fn release_pointer_after_drag(&mut self) {
        if !self.native_pointer_confined {
            return;
        }
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
        }
        self.native_pointer_confined = false;
    }

    fn handle_focus_lost(&mut self) {
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        self.selecting_text = false;
        self.text_drag_origin = None;
        self.last_text_click = None;
        self.space_pan_active = false;
        self.suppress_scroll_stop_click = false;
        self.ime_enabled = false;
        self.ime_composing = false;
        self.widgets.cancel_preedit();
        self.widgets.clear_hover();
        self.widgets.release_focused_button();
        if let Some((id, value)) = self.widgets.end_slider_drag() {
            self.notify_slider_release(id, value);
        }
        self.widgets.cancel_timeline_drag();
        self.widgets.end_split_pane_drag();
        self.widgets.cancel_pointer_drag();
        if let Some(window) = &self.window {
            window.set_ime_allowed(false);
            window.request_redraw();
        }
    }

    /// Ends pointer-owned interactions if the platform does not deliver a
    /// release event before the cursor leaves the window. Pointer confinement
    /// is best-effort on some window systems, so CursorLeft is a final guard.
    fn handle_pointer_left(&mut self) {
        self.release_pointer_after_drag();
        self.cancel_canvas_pointer_capture();
        self.selecting_text = false;
        self.text_drag_origin = None;
        self.suppress_scroll_stop_click = false;
        if let Some((id, value)) = self.widgets.end_slider_drag() {
            self.notify_slider_release(id, value);
        }
        self.widgets.cancel_timeline_drag();
        self.widgets.end_split_pane_drag();
        self.widgets.cancel_pointer_drag();
        self.widgets.cancel_button_press();
        self.widgets.invalidate_paint_cache();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn handle_ame_event(&mut self, event_loop: &ActiveEventLoop, event: &AmeEvent) {
        let is_pointer = matches!(
            event,
            AmeEvent::PointerMoved { .. }
                | AmeEvent::PointerDown { .. }
                | AmeEvent::PointerUp { .. }
        );
        if !self.profile_pointer_dispatch || !is_pointer {
            self.handle_ame_event_inner(event_loop, event);
            self.notify_text_focus_transitions();
            return;
        }
        let started = Instant::now();
        self.handle_ame_event_inner(event_loop, event);
        self.notify_text_focus_transitions();
        self.pointer_dispatch_profile
            .record(started.elapsed().as_secs_f64() * 1000.0);
    }

    fn handle_ame_event_inner(&mut self, event_loop: &ActiveEventLoop, event: &AmeEvent) {
        if !matches!(event, AmeEvent::RedrawRequested) {
            // Any intervening input/state event must rebuild the app view;
            // a pending canvas tick may not hide newly changed UI state.
            self.canvas_only_redraw = false;
        }
        // Pointer motion is frequent (especially while resizing or dragging).
        // Hover and selection changes publish their own StateChanged event, so
        // invalidating here would repaint even when the pointer crosses empty
        // space and none of the retained widgets changed.
        if !matches!(
            event,
            AmeEvent::RedrawRequested | AmeEvent::PointerMoved { .. } | AmeEvent::PointerLeft
        ) {
            self.widgets.invalidate_paint_cache();
        }
        if let AmeEvent::Key { key, pressed, .. } = event
            && key == "Named(Space)"
        {
            if !pressed {
                self.space_pan_active = false;
            } else {
                let pointer_over_canvas = self.pointer_position.is_some_and(|(x, y)| {
                    self.window.as_ref().is_some_and(|window| {
                        let scale = valid_scale_factor(window.scale_factor());
                        self.widgets.canvas_at(x / scale, y / scale).is_some()
                    })
                });
                self.space_pan_active =
                    pointer_over_canvas && !self.ime_composing && !self.widgets.has_text_focus();
            }
        }
        if let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
            && !self.ime_composing
            && !self.widgets.focused_text_editable()
            && self.app.on_shortcut(key, *modifiers)
        {
            if key == "Named(Space)" {
                // The host consumed Space as a shortcut (for example play/pause
                // in a DAW); the framework's space-pan must not also engage.
                self.space_pan_active = false;
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return;
        }
        if self.handle_clipboard_event(event) {
            return;
        }
        if self.dispatch_canvas_key(event) {
            return;
        }
        if self.dispatch_canvas_pointer(event) {
            return;
        }
        if self.dispatch_canvas_gesture(event) {
            return;
        }
        match event {
            AmeEvent::Touch {
                pointer_id,
                phase,
                x,
                y,
            } => match phase {
                crate::event::TouchPhase::Started => self.handle_ame_event(
                    event_loop,
                    &AmeEvent::PointerDown {
                        button: crate::event::PointerButton::Primary,
                        x: *x,
                        y: *y,
                    },
                ),
                crate::event::TouchPhase::Moved => {
                    if self.canvas_pointer_capture.is_some() {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                        return;
                    }
                    let touch_scroll = self.active_touch.as_mut().and_then(|active| {
                        if active.scrolling {
                            let claim = !active.scroll_claimed;
                            active.scroll_claimed = true;
                            Some((
                                active.start_x,
                                active.start_y,
                                active.move_delta_x,
                                active.move_delta_y,
                                claim,
                            ))
                        } else {
                            None
                        }
                    });
                    if let Some((scroll_x, scroll_y, delta_x, delta_y, claim)) = touch_scroll {
                        if claim {
                            self.selecting_text = false;
                            self.widgets.cancel_button_press();
                            self.widgets.cancel_pointer_drag();
                            if let Some((id, value)) = self.widgets.end_slider_drag() {
                                self.notify_slider_release(id, value);
                            }
                            self.widgets.end_split_pane_drag();
                        }
                        if self
                            .widgets
                            .touch_scroll_at_with_axes(scroll_x, scroll_y, delta_x, delta_y)
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                    } else {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                    }
                }
                crate::event::TouchPhase::Ended => {
                    if self.canvas_pointer_capture.is_some()
                        || !self.active_touch.is_some_and(|active| {
                            active.pointer_id == *pointer_id && active.scrolling
                        })
                    {
                        self.handle_ame_event(
                            event_loop,
                            &AmeEvent::PointerUp {
                                button: crate::event::PointerButton::Primary,
                                x: *x,
                                y: *y,
                            },
                        );
                    }
                }
                crate::event::TouchPhase::Cancelled => {
                    self.handle_focus_lost();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            },
            AmeEvent::CloseRequested => {
                #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
                if self.app.close_to_tray() && self.tray_icon.is_some() {
                    if let Some(window) = &self.window {
                        window.set_visible(false);
                    }
                    return;
                }
                if self.app.on_close_requested() || self.app.exit_requested() {
                    event_loop.exit();
                } else if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::FileDropped { path, x, y } => {
                let target = (*x)
                    .zip(*y)
                    .and_then(|(x, y)| self.widgets.external_drop_target_at(x, y, path));
                self.widgets.clear_external_file_drag();
                if let Some((target, action, position)) = target {
                    self.notify_drop_action(target, action, path.clone(), position);
                }
            }
            AmeEvent::Resized { width, height } if *width > 0 && *height > 0 => {
                self.schedule_resize_redraw(event_loop);
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Secondary,
                x,
                y,
            } => {
                self.widgets.open_context_menu_at(*x, *y);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::RedrawRequested => {
                let frame_started = Instant::now();
                self.resize_redraw_due = None;
                self.last_resize_redraw = Some(Instant::now());
                if self.widgets.advance_scroll_animations(Instant::now()) {
                    self.widgets.invalidate_paint_cache();
                }
                self.widgets.advance_drag_autoscroll(Instant::now());
                if let (Some(surface), Some(engine)) = (&mut self.surface, &mut self.engine) {
                    if let Some(size) = self.pending_surface_size.take()
                        && size.width > 0
                        && size.height > 0
                        && (surface.config.width != size.width
                            || surface.config.height != size.height)
                    {
                        self.context
                            .resize_surface(surface, size.width, size.height);
                    }
                    let mut scene = Scene::new();
                    let tree_build_started = Instant::now();
                    let canvas_only_frame = std::mem::take(&mut self.canvas_only_redraw)
                        && self.last_view_tree.is_some();
                    let mut shared_tree_storage = None;
                    let (tree_storage, is_shared_tree, built_actions) = if canvas_only_frame {
                        let Some(tree) = self.last_view_tree.as_ref() else {
                            return;
                        };
                        (Cow::Borrowed(tree.as_ref()), false, None)
                    } else {
                        if let Ok(ranges) = self
                            .widgets
                            .requested_virtual_list_ranges(&mut self.view_state)
                        {
                            self.app.set_virtual_list_ranges(&ranges);
                        }
                        let shared_tree = match self.app.try_shared_view_tree_arc() {
                            Ok(tree) => tree,
                            Err(error) => {
                                render_failure_frame(
                                    &self.context,
                                    surface,
                                    engine,
                                    &format!("failed to build shared view tree: {error}"),
                                );
                                return;
                            }
                        };
                        if let Some(tree) = shared_tree {
                            // Foreign ViewTrees do not carry proof that every
                            // `State::get` read was captured by `track_view`.
                            self.view_dependencies_complete = false;
                            shared_tree_storage = Some(tree);
                            let Some(tree) = shared_tree_storage.as_deref() else {
                                return;
                            };
                            (Cow::Borrowed(tree), true, Some(ActionRegistry::default()))
                        } else {
                            let (build_result, dependencies_complete) =
                                crate::state::track_view_build(|| {
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        self.app.view_with_state(&mut self.view_state).build()
                                    }))
                                });
                            self.view_dependencies_complete = dependencies_complete;
                            match build_result {
                                Ok(Ok(view)) => (Cow::Owned(view.tree), false, Some(view.actions)),
                                Ok(Err(error)) => {
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("invalid view tree: {error}"),
                                    );
                                    return;
                                }
                                Err(panic_payload) => {
                                    let message = if let Some(s) =
                                        panic_payload.downcast_ref::<&str>()
                                    {
                                        s.to_string()
                                    } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                                        s.clone()
                                    } else {
                                        "unknown panic in view()".to_string()
                                    };
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("panic in view(): {message}"),
                                    );
                                    return;
                                }
                            }
                        }
                    };
                    let tree = tree_storage.as_ref();
                    let tree_build_ms = tree_build_started.elapsed().as_secs_f64() * 1000.0;
                    let (same_tree, node_count) = if canvas_only_frame {
                        (true, self.last_node_count)
                    } else if shared_tree_storage
                        .as_ref()
                        .zip(self.last_view_tree.as_ref())
                        .is_some_and(|(current, previous)| Arc::ptr_eq(current, previous))
                    {
                        // The language runtime returns the same Arc until its
                        // state or virtual-list window changes, so avoid a
                        // full structural comparison on an unchanged frame.
                        (true, self.last_node_count)
                    } else if is_shared_tree {
                        match tree.compare_with_limits(self.last_view_tree.as_deref()) {
                            Ok(result) => result,
                            Err(error) => {
                                render_failure_frame(
                                    &self.context,
                                    surface,
                                    engine,
                                    &format!("invalid shared view tree: {error}"),
                                );
                                return;
                            }
                        }
                    } else {
                        (
                            self.last_view_tree.as_deref() == Some(tree),
                            tree.node_paths().count(),
                        )
                    };
                    if !canvas_only_frame
                        && is_shared_tree
                        && !same_tree
                        && let Err(error) = tree.validate()
                    {
                        render_failure_frame(
                            &self.context,
                            surface,
                            engine,
                            &format!("invalid shared view tree: {error}"),
                        );
                        return;
                    }
                    if !canvas_only_frame && !same_tree {
                        let active_paths = tree.node_paths().cloned().collect();
                        self.view_state.retain_paths(&active_paths);
                    }
                    if !canvas_only_frame && let Some(actions) = built_actions {
                        self.actions = actions;
                    }
                    let scale_factor = self
                        .window
                        .as_ref()
                        .map_or(1.0, |window| window.scale_factor());
                    let (width, height) =
                        logical_size(surface.config.width, surface.config.height, scale_factor);
                    let viewport = Viewport { width, height };
                    let reuse_layout = same_tree
                        && self.last_layout_scale_bits == Some((scale_factor as f32).to_bits())
                        && !self.widgets.has_active_animations();
                    let theme = self.app.theme();
                    // Host-declared insets plus the OS safe area (iOS notch /
                    // home indicator), re-evaluated per frame so rotation
                    // updates land.
                    let host_insets = self.app.viewport_insets();
                    let safe = crate::platform::safe_area_insets();
                    let combined_insets = crate::view::EdgeInsets {
                        top: host_insets.top.saturating_add(safe.top),
                        right: host_insets.right.saturating_add(safe.right),
                        bottom: host_insets.bottom.saturating_add(safe.bottom),
                        left: host_insets.left.saturating_add(safe.left),
                    };
                    let inspect_layout = self.app.show_layout_inspector_overlay();
                    self.widgets.set_layout_inspector_enabled(inspect_layout);
                    self.widgets.set_viewport_insets(combined_insets);
                    let mut logical_scene = vello::Scene::new();
                    let assets = self.app.asset_store();
                    let mut canvas_record_ms = 0.0;
                    let (
                        draw_result,
                        canvas_texture_draws,
                        canvas_texture_bytes_referenced,
                        canvas_scenes_reused,
                    ) = {
                        let device_handle = &self.context.devices[surface.dev_id];
                        let mut canvas_context = CanvasContext::new(
                            &device_handle.device,
                            &device_handle.queue,
                            engine,
                            &theme,
                            &self.app.font_data(),
                        );
                        let mut dispatch = RuntimeCanvasDispatch {
                            app: &mut self.app,
                            context: &mut canvas_context,
                            viewport,
                            tree,
                            record_ms: &mut canvas_record_ms,
                        };
                        let result = self.widgets.draw_with_assets_and_canvas(
                            &mut logical_scene,
                            tree,
                            viewport,
                            &mut self.view_state,
                            &theme,
                            scale_factor as f32,
                            reuse_layout,
                            &assets,
                            &self.state_context,
                            &mut dispatch,
                        );
                        let usage = canvas_context.texture_usage();
                        (
                            result,
                            usage.0,
                            usage.1,
                            self.widgets.canvas_scene_reuse_count(),
                        )
                    };
                    if let Err(error) = draw_result {
                        render_failure_frame(
                            &self.context,
                            surface,
                            engine,
                            &format!("widget layout failed: {error}"),
                        );
                        return;
                    }
                    if self.widgets.take_followup_redraw_request()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    for key in self.widgets.take_asset_requests() {
                        self.app.on_event(&AmeEvent::AssetRequested {
                            asset_id: key.id,
                            revision: key.revision,
                        });
                    }
                    if let Some(window) = &self.window {
                        let text_focused = self.widgets.focused_text_editable();
                        let canvas_focused = !text_focused
                            && self.canvas_pointer_focus.as_ref().is_some_and(|canvas_id| {
                                self.widgets.canvas_bounds(canvas_id).is_some()
                                    && self.app.canvas_ime_cursor_area(canvas_id).is_some()
                            });
                        let focused = text_focused || canvas_focused;
                        window.set_ime_allowed(focused);
                        if focused {
                            window.set_ime_purpose(winit::window::ImePurpose::Normal);
                            let scale = valid_scale_factor(window.scale_factor());
                            if text_focused {
                                if let Some((x, y)) = self.widgets.ime_cursor_location() {
                                    window.set_ime_cursor_area(
                                        PhysicalPosition::new(x * scale, y * scale),
                                        PhysicalSize::new(scale.max(1.0), 24.0 * scale),
                                    );
                                }
                            } else if canvas_focused
                                && let Some(canvas_id) = &self.canvas_pointer_focus
                                && let Some(bounds) = self.widgets.canvas_bounds(canvas_id)
                                && let Some((lx, ly, lw, lh)) =
                                    self.app.canvas_ime_cursor_area(canvas_id)
                            {
                                let window_x = (f64::from(bounds.x) + lx) * scale;
                                let window_y = (f64::from(bounds.y) + ly) * scale;
                                window.set_ime_cursor_area(
                                    PhysicalPosition::new(window_x, window_y),
                                    PhysicalSize::new((lw * scale).max(1.0), (lh * scale).max(1.0)),
                                );
                            }
                        }
                    }
                    self.app.draw_with_state(
                        &mut logical_scene,
                        viewport,
                        tree,
                        &mut self.view_state,
                    );
                    if self.accessibility_active {
                        let mut canvas_items = std::collections::HashMap::new();
                        for (canvas_id, _) in self.widgets.canvas_slots() {
                            canvas_items.insert(
                                canvas_id.clone(),
                                self.app.canvas_accessibility_items(canvas_id),
                            );
                        }
                        let update = self.widgets.accessibility_tree_update(
                            tree,
                            &self.accessibility_window_title,
                            &canvas_items,
                        );
                        if let Some(adapter) = &mut self.accesskit_adapter {
                            adapter.update_if_active(|| update);
                        }
                    }
                    if self.app.show_frame_metrics_overlay() {
                        self.widgets.draw_frame_metrics_overlay(
                            &mut logical_scene,
                            viewport,
                            self.last_frame_metrics.unwrap_or_default(),
                            &theme,
                        );
                    }
                    if inspect_layout {
                        self.widgets.draw_layout_inspector_overlay(
                            &mut logical_scene,
                            viewport,
                            &theme,
                        );
                    }
                    if let Some(message) = self.app.development_error_overlay_message() {
                        self.widgets.draw_development_error_overlay(
                            &mut logical_scene,
                            viewport,
                            message,
                        );
                    }
                    scene.append(
                        &logical_scene,
                        Some(vello::kurbo::Affine::scale(scale_factor)),
                    );
                    let ui_record_ms = (frame_started.elapsed().as_secs_f64() * 1000.0
                        - tree_build_ms
                        - canvas_record_ms)
                        .max(0.0);
                    let gpu_started = Instant::now();
                    let background = if self
                        .window_config
                        .as_ref()
                        .is_some_and(|config| config.transparent)
                    {
                        Color::from_rgba8(0, 0, 0, 0)
                    } else {
                        theme.background
                    };
                    let presented = match engine.render(&self.context, surface, &scene, background)
                    {
                        Ok(presented) => presented,
                        Err(error) => {
                            if matches!(error, RenderError::SurfaceLost) {
                                engine.recover_surface(&self.context, surface);
                                if let Some(window) = &self.window {
                                    window.request_redraw();
                                }
                                return;
                            }
                            render_failure_frame(
                                &self.context,
                                surface,
                                engine,
                                &format!("render failed: {error}"),
                            );
                            return;
                        }
                    };
                    if !presented {
                        return;
                    }
                    let gpu_submit_ms = gpu_started.elapsed().as_secs_f64() * 1000.0;
                    let presented_at = Instant::now();
                    let frame_interval_ms = self.last_presented_frame.map_or(0.0, |last| {
                        presented_at.duration_since(last).as_secs_f64() * 1000.0
                    });
                    self.last_presented_frame = Some(presented_at);
                    self.frame_index = self.frame_index.saturating_add(1);
                    let cache = self.widgets.cache_metrics();
                    let metrics = FrameMetrics {
                        frame_index: self.frame_index,
                        frames_per_second: if frame_interval_ms > 0.0 {
                            1000.0 / frame_interval_ms
                        } else {
                            0.0
                        },
                        frame_interval_ms,
                        tree_build_ms,
                        ui_record_ms,
                        canvas_record_ms,
                        reused_view_tree: canvas_only_frame,
                        canvas_texture_draws,
                        canvas_scenes_reused,
                        canvas_texture_bytes_referenced,
                        gpu_submit_ms,
                        node_count,
                        cache,
                        slow_frame: frame_interval_ms > 16.67
                            || tree_build_ms + ui_record_ms + canvas_record_ms + gpu_submit_ms
                                > 16.67,
                    };
                    self.app.on_frame_metrics(metrics);
                    self.last_frame_metrics = Some(metrics);
                    if metrics.frame_index == 1
                        && self.app.show_frame_metrics_overlay()
                        && let Some(window) = &self.window
                    {
                        // One follow-up paint replaces the initial "waiting"
                        // HUD with the first completed frame's measurements.
                        self.last_presented_frame = None;
                        window.request_redraw();
                    }
                    if self.widgets.has_active_scroll_animation()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    if let Some(tree) = shared_tree_storage {
                        if !self
                            .last_view_tree
                            .as_ref()
                            .is_some_and(|previous| Arc::ptr_eq(previous, &tree))
                        {
                            self.tracked_view_state_ids = tree.dependency_ids();
                        }
                        self.last_view_tree = Some(tree);
                    } else if let Cow::Owned(tree) = tree_storage {
                        self.tracked_view_state_ids = tree.dependency_ids();
                        self.last_view_tree = Some(Arc::new(tree));
                    }
                    if let Some((direction, modifiers, platform)) =
                        self.widgets.take_pending_virtual_navigation()
                    {
                        if let Some((target, value)) = self
                            .widgets
                            .move_focused_selection(direction, modifiers, platform)
                        {
                            self.notify_selection_action(target, value);
                        } else if self.widgets.move_focus_direction(0, direction)
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                    }
                    if !canvas_only_frame {
                        self.last_node_count = node_count;
                    }
                    self.last_layout_scale_bits = Some((scale_factor as f32).to_bits());
                }
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.text_drag_origin = None;
                self.widgets.end_rating_drag();
                self.widgets.begin_rating_drag(*x, *y);
                // Palette clicks (focus query row, activate a command row) and
                // outside clicks that blur a focused palette are consumed
                // before button/selection logic runs.
                let palette_outcome =
                    self.widgets
                        .palette_pointer_down(&mut self.view_state, *x, *y);
                if self.widgets.toggle_password_reveal_at(*x, *y)
                    || (self.app.show_layout_inspector_overlay()
                        && self.widgets.select_inspector_at(*x as f32, *y as f32))
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.context_menu_open() {
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self.widgets.select_menu_contains(*x, *y) {
                    self.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                } else if self.widgets.begin_curve_drag(*x, *y)
                    || self
                        .widgets
                        .click_curve_canvas(*x, *y)
                        .is_some_and(|(id, json)| {
                            self.notify_curve_change(id, json);
                            true
                        })
                    || self.widgets.begin_gradient_drag(*x, *y)
                    || self
                        .widgets
                        .click_gradient_track(*x, *y)
                        .is_some_and(|(id, css)| {
                            self.notify_gradient_change(id, css);
                            true
                        })
                {
                    self.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, family)) = self.widgets.click_font_picker(*x, *y) {
                    self.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    self.notify_font_change(id, family);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if !matches!(palette_outcome, crate::widgets::PalettePointerOutcome::None) {
                    self.selecting_text = false;
                    self.widgets.cancel_pointer_drag();
                    self.widgets.cancel_button_press();
                    if let crate::widgets::PalettePointerOutcome::Activated(id, command_id) =
                        palette_outcome
                    {
                        self.notify_palette_selection(id, command_id);
                    }
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.widgets.begin_overlay_dismiss(*x, *y);
                    self.widgets.release_focused_button();
                    let timeline_press =
                        self.widgets
                            .begin_timeline_drag(&mut self.view_state, *x, *y);
                    let mut timeline_drag_started = false;
                    match timeline_press {
                        Some(crate::widgets::TimelinePressOutcome::Drag { id, scrub_time }) => {
                            timeline_drag_started = true;
                            if let Some(time) = scrub_time {
                                self.notify_timeline_scrub(id, time);
                            }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerAdd { id, time }) => {
                            self.notify_timeline_marker_add(id, time);
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        Some(crate::widgets::TimelinePressOutcome::MarkerDelete { id, index }) => {
                            self.notify_timeline_marker_delete(id, index);
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        None => {}
                    }
                    let slider_drag_started =
                        if let Some((id, value)) = self.widgets.begin_slider_drag(*x, *y) {
                            self.notify_slider_change(id, value);
                            true
                        } else {
                            false
                        };
                    let split_drag_started = if !slider_drag_started
                        && let Some((id, ratio)) = self.widgets.begin_split_pane_drag(*x, *y)
                    {
                        self.notify_split_pane_change(id, ratio);
                        true
                    } else {
                        false
                    };
                    let pagination_clicked = if !slider_drag_started && !split_drag_started {
                        self.widgets.click_pagination(*x, *y)
                    } else {
                        None
                    };
                    if let Some((id, page)) = pagination_clicked {
                        self.notify_pagination_change(id, page);
                    }
                    let accordion_toggled = if pagination_clicked.is_none()
                        && !slider_drag_started
                        && !split_drag_started
                    {
                        self.widgets.click_accordion(*x, *y)
                    } else {
                        false
                    };
                    if accordion_toggled && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    let stepper_clicked =
                        if !accordion_toggled && !slider_drag_started && !split_drag_started {
                            self.widgets.click_stepper(*x, *y)
                        } else {
                            None
                        };
                    if let Some((id, value)) = stepper_clicked {
                        self.notify_stepper_change(id, value);
                    }
                    let (date_picker_handled, date_picker_repaint) =
                        if stepper_clicked.is_none() && !slider_drag_started && !split_drag_started
                        {
                            match self.widgets.click_date_picker(*x, *y) {
                                crate::widgets::DatePickOutcome::Picked { id, date } => {
                                    self.notify_date_change(id, date);
                                    (true, true)
                                }
                                crate::widgets::DatePickOutcome::Navigate {
                                    identity,
                                    direction,
                                } => {
                                    self.widgets.shift_displayed_month(&identity, direction);
                                    (true, true)
                                }
                                crate::widgets::DatePickOutcome::Repaint => (true, true),
                                crate::widgets::DatePickOutcome::Missed => (false, false),
                            }
                        } else {
                            (false, false)
                        };
                    let pointer_drag_armed = if !accordion_toggled
                        && stepper_clicked.is_none()
                        && !slider_drag_started
                        && !split_drag_started
                        && !date_picker_handled
                    {
                        self.widgets.begin_pointer_drag(*x, *y)
                    } else {
                        false
                    };
                    let interaction_started = accordion_toggled
                        || stepper_clicked.is_some()
                        || timeline_drag_started
                        || slider_drag_started
                        || split_drag_started
                        || pointer_drag_armed;
                    if date_picker_repaint && let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    if interaction_started {
                        self.confine_pointer_for_drag();
                    }
                    if split_drag_started {
                        self.widgets.set_focus_at(*x, *y);
                        self.selecting_text = false;
                    } else {
                        let focus_changed = self.widgets.set_focus_at(*x, *y);
                        self.selecting_text = self.widgets.has_text_focus();
                        if self.widgets.focused_text_editable() {
                            self.text_drag_origin = Some((*x, *y));
                            self.block_text_selection = self.modifiers.alt
                                && self.widgets.focused_text_area()
                                && self.widgets.begin_block_selection(*x, *y);
                            let click_count = self.track_text_click(*x, *y);
                            let selected = if self.block_text_selection {
                                false
                            } else {
                                match click_count {
                                    2 => self.widgets.select_word_at(*x, *y),
                                    3 => self.widgets.select_line_at(*x, *y),
                                    _ => false,
                                }
                            };
                            if selected && let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        } else {
                            self.text_drag_origin = None;
                            self.last_text_click = None;
                        }
                        if let Some(window) = self.window.clone() {
                            self.sync_ime_cursor_area(&window);
                            if focus_changed {
                                window.request_redraw();
                            }
                        }
                        self.widgets.begin_button_press(*x, *y);
                    }
                }
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.release_pointer_after_drag();
                self.widgets.end_rating_drag();
                self.text_drag_origin = None;
                self.block_text_selection = false;
                let (context_menu_consumed, context_action) =
                    self.widgets.activate_context_menu_at(*x, *y);
                if context_menu_consumed {
                    if let Some((target, action_id)) = context_action {
                        self.app.on_event(&AmeEvent::ActionInvoked {
                            target,
                            action_id,
                            value: None,
                        });
                    }
                    self.widgets.cancel_button_press();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.selecting_text = false;
                    if let Some((id, Some(time))) =
                        self.widgets.end_timeline_drag(&mut self.view_state)
                    {
                        self.notify_timeline_scrub(id, time);
                    }
                    if let Some((id, value)) = self.widgets.end_slider_drag() {
                        self.notify_slider_release(id, value);
                    }
                    self.widgets.end_split_pane_drag();
                    if self.widgets.active_color_picker().is_some() {
                        let (changed, id, color) = self.widgets.end_color_picker_drag(*x, *y);
                        if changed {
                            self.notify_color_change(id, color);
                        }
                    }
                    let (was_drag, drop_action, dragged_payload) =
                        self.widgets.end_pointer_drag(*x, *y);
                    if was_drag {
                        self.widgets.cancel_button_press();
                        if let Some((id, action, payload, position)) = drop_action {
                            self.notify_drop_action(id, action, payload, position);
                        } else if let Some(payload) = dragged_payload {
                            // A managed internal drag released outside every
                            // target: apps may detach it into a floating
                            // window or discard it.
                            let scale = self
                                .window
                                .as_ref()
                                .map_or(1.0, |window| window.scale_factor());
                            let physical_x = (*x * scale).round() as i32;
                            let physical_y = (*y * scale).round() as i32;
                            self.app.on_internal_drop_released_outside(
                                &payload, physical_x, physical_y,
                            );
                        }
                    } else {
                        if (self.widgets.end_gradient_drag() || self.widgets.end_curve_drag())
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                        let menu_hit = self.widgets.select_menu_contains(*x, *y);
                        let (select_changed, select_value) =
                            self.widgets.activate_select_at(*x, *y);
                        if let Some(window) = &self.window
                            && select_changed
                        {
                            self.widgets.invalidate_paint_cache();
                            window.request_redraw();
                        }
                        if let Some((id, value)) = select_value {
                            self.notify_select_change(id, value);
                        } else if menu_hit {
                            self.widgets.cancel_button_press();
                        } else if let Some((target, value)) = self.widgets.selection_action_at(
                            *x,
                            *y,
                            self.modifiers,
                            crate::platform::DesktopPlatform::current(),
                        ) && let Some(action_id) = self
                            .last_view_tree
                            .as_ref()
                            .and_then(|tree| tree.node(target))
                            .and_then(|node| match &node.kind {
                                crate::view::ViewKind::Button {
                                    action_id: Some(action_id),
                                    ..
                                } => Some(action_id.clone()),
                                crate::view::ViewKind::SelectionItem { action_id, .. } => {
                                    Some(action_id.clone())
                                }
                                _ => None,
                            })
                        {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target,
                                action_id,
                                value: Some(value),
                            });
                            self.widgets.cancel_button_press();
                        } else if let Some(id) = self.widgets.end_button_press(*x, *y) {
                            self.activate_control(id, *x, *y);
                        } else if let Some(id) = self.widgets.end_overlay_dismiss(*x, *y) {
                            self.activate_overlay_dismiss(id);
                        }
                    }
                }
            }
            AmeEvent::TextInput(text) => {
                if self.widgets.select_search_append(text) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    if self.widgets.palette_append_text(&mut self.view_state, text) {
                        self.deliver_palette_query();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                } else if let Some((id, value)) = self.widgets.insert_text(text) {
                    self.notify_text_change(id, value);
                }
            }
            AmeEvent::ImeCommit(text) => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if text.is_empty() {
                    if !self.widgets.palette_clear_preedit() {
                        self.widgets.cancel_preedit();
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_append(text) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    if self.widgets.palette_append_text(&mut self.view_state, text) {
                        self.deliver_palette_query();
                    }
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.widgets.insert_text(text) {
                    self.notify_text_change(id, value);
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                    }
                }
            }
            AmeEvent::ImePreedit { text, cursor_range } => {
                if self.dispatch_canvas_ime(event) {
                    return;
                }
                if self.widgets.searchable_select_open() {
                    // Searchable select queries render preedit inline without
                    // a caret model; the text preview is enough for v1.
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.palette_focused() {
                    self.widgets.palette_update_preedit(text);
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.widgets.update_preedit(text.clone(), *cursor_range)
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Escape)" && !self.ime_composing => {
                let mut cancelled = self.widgets.cancel_keyboard_drag();
                if let Some((id, value)) = self.widgets.cancel_slider_drag() {
                    self.notify_slider_change(id, value);
                    cancelled = true;
                }
                if let Some((id, ratio)) = self.widgets.cancel_split_pane_drag() {
                    self.notify_split_pane_change(id, ratio);
                    cancelled = true;
                }
                if self.text_drag_origin.is_some()
                    || (self.selecting_text && self.native_pointer_confined)
                {
                    self.text_drag_origin = None;
                    self.block_text_selection = false;
                    self.selecting_text = false;
                    cancelled = true;
                }
                cancelled |= self.widgets.cancel_pointer_drag();
                cancelled |= self.widgets.clear_palette_query(&mut self.view_state);
                cancelled |= self.widgets.close_select_menu();
                cancelled |= self.widgets.close_context_menu();
                cancelled |= self.widgets.clear_inspector_selection();
                if cancelled {
                    self.widgets.cancel_button_press();
                    self.release_pointer_after_drag();
                    self.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some(id) = self.widgets.active_overlay_dismiss_target() {
                    self.activate_overlay_dismiss(id);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.widgets.palette_focused()
                && !self.ime_composing
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                self.widgets
                    .palette_move_selection(&mut self.view_state, direction);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Backspace)" && !self.ime_composing => {
                if self.widgets.palette_focused() {
                    if self.widgets.palette_backspace(&mut self.view_state) {
                        self.deliver_palette_query();
                    }
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if self.widgets.select_search_backspace()
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.widgets.context_menu_open()
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                self.widgets.move_context_menu_selection(direction);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if self.app.show_layout_inspector_overlay()
                && !self.ime_composing
                && !self.widgets.has_text_focus()
                && !self.widgets.context_menu_open()
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                if self.widgets.move_inspector_selection(direction)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.widgets.context_menu_open()
                && (key == "Named(Enter)" || key == "Named(Space)") =>
            {
                if let Some((target, action_id)) = self.widgets.activate_context_menu_selection() {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: None,
                    });
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } if key == "Named(Tab)" => {
                self.widgets.release_focused_button();
                if !self.ime_composing
                    && !self.widgets.keyboard_drag_active()
                    && self.widgets.move_focus(modifiers.shift)
                {
                    self.selecting_text = false;
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if key.eq_ignore_ascii_case("r")
                && modifiers.alt
                && !self.ime_composing
                && self.widgets.toggle_focused_password_reveal() =>
            {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: false,
                ..
            } if key == "Named(Enter)" || key == "Named(Space)" => {
                self.widgets.release_focused_button();
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat,
                ..
            } if key == "Named(Space)" && !self.ime_composing => {
                if self.widgets.has_text_focus() {
                    if let Some((id, value)) = self.widgets.insert_text(" ") {
                        self.notify_text_change(id, value);
                    }
                } else if !self.space_pan_active {
                    self.activate_focused_control_for_key(key, true, *repeat, self.ime_composing);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Enter)" && !self.ime_composing && self.widgets.palette_focused() => {
                if let Some((id, command_id)) = self.widgets.commit_palette(&mut self.view_state) {
                    self.notify_palette_selection(id, command_id);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed,
                repeat,
                modifiers,
            } if should_submit_enter(key, *pressed, *repeat, self.ime_composing) => {
                if let Some(id) = self.widgets.focused_text_field_id() {
                    if self.widgets.focused_text_area()
                        && !crate::platform::DesktopPlatform::current()
                            .is_primary_modifier(*modifiers)
                    {
                        if let Some((id, value)) = self.widgets.insert_text("\n") {
                            self.notify_text_change(id, value);
                        }
                    } else {
                        self.submit_text(id);
                    }
                } else {
                    self.activate_focused_control_for_key(
                        key,
                        *pressed,
                        *repeat,
                        self.ime_composing,
                    );
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if !self.ime_composing
                && !repeat
                && !self.widgets.has_text_focus()
                && matches!(key.as_str(), "Named(Home)" | "Named(End)") =>
            {
                if let Some((id, time)) = self
                    .widgets
                    .seek_focused_timeline(&mut self.view_state, key == "Named(Home)")
                {
                    self.notify_timeline_scrub(id, time);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !self.ime_composing
                && !self.widgets.has_text_focus()
                && matches!(
                    key.as_str(),
                    "Named(ArrowLeft)"
                        | "Named(ArrowDown)"
                        | "Named(ArrowRight)"
                        | "Named(ArrowUp)"
                ) =>
            {
                let direction = if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowDown)") {
                    -1.0
                } else {
                    1.0
                };
                if self.widgets.keyboard_drag_active() {
                    let drop_direction = match key.as_str() {
                        "Named(ArrowUp)" => -1,
                        "Named(ArrowDown)" => 1,
                        _ => 0,
                    };
                    if self.widgets.move_keyboard_drag(drop_direction) {
                        self.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((target, action_id, row_key)) =
                        self.focused_tree_disclosure_action(key)
                {
                    // Tree rows are selectable too, so handle disclosure before generic selection arrows.
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(event::ActionValue::Text(row_key)),
                    });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && let Some((target, value)) = self.widgets.move_focused_selection(
                        if key == "Named(ArrowUp)" { -1 } else { 1 },
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    self.notify_selection_action(target, value);
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && self.widgets.scroll_focused_virtual_neighbor(
                        if key == "Named(ArrowUp)" { -1 } else { 1 },
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    // Virtual lists only build a viewport-sized row window.
                    // Reveal the adjacent row and replay this move after the
                    // redraw has materialized its normal focus/action target.
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.widgets.move_focused_select(direction as i32)
                {
                    self.notify_select_change(id, value);
                } else if let Some((id, value)) = self
                    .widgets
                    .adjust_focused_slider(direction, modifiers.shift)
                {
                    self.notify_slider_change(id, value);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, time)) = self.widgets.adjust_focused_timeline(
                    &mut self.view_state,
                    direction as f64,
                    modifiers.shift,
                ) {
                    self.notify_timeline_scrub(id, time);
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else if let Some((id, ratio)) = self
                    .widgets
                    .adjust_focused_split_pane(direction, modifiers.shift)
                {
                    self.notify_split_pane_change(id, ratio);
                } else {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => (0, 0),
                    };
                    let moved = self.widgets.move_focus_direction(dx, dy);
                    let scrolled = !moved
                        && dy != 0
                        && self.widgets.scroll_focused_virtual_neighbor(
                            dy,
                            *modifiers,
                            crate::platform::DesktopPlatform::current(),
                        );
                    if (moved || scrolled)
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if !self.ime_composing
                    && let Some((id, value)) = self.widgets.edit_key(key, *modifiers)
                {
                    self.actions.invoke_text_change(id, value.clone());
                    self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
                    if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                        event::action_invoked(
                            tree,
                            id,
                            event::ActionKind::TextChange,
                            self.widgets
                                .focused_text_value()
                                .map(event::ActionValue::Text),
                        )
                    }) {
                        self.app.on_event(&action);
                    }
                }
            }
            AmeEvent::Focused(false) => {
                self.handle_focus_lost();
            }
            AmeEvent::Focused(true) => {
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            event @ (AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. }) => {
                self.deliver_unconsumed_gesture(event);
            }
            _ => {}
        }
    }

    /// Native platform gestures (iOS recognizers, macOS trackpad pinch)
    /// reach the app when no canvas consumed them, matching the Android
    /// multi-touch stream.
    fn deliver_unconsumed_gesture(&mut self, event: &AmeEvent) {
        self.app.on_event(event);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn focused_tree_disclosure_action(
        &mut self,
        key: &str,
    ) -> Option<(crate::view::ViewId, String, String)> {
        let focused = self.widgets.focused_button_bounds()?.0;
        let tree = self.last_view_tree.as_ref()?;
        let selected = tree.node(focused)?;
        let crate::view::ViewKind::Button {
            selection_group: Some(_),
            selection_key: Some(row_key),
            ..
        } = &selected.kind
        else {
            return None;
        };
        let expected_label = match key {
            "Named(ArrowRight)" => "›",
            "Named(ArrowLeft)" => "⌄",
            _ => return None,
        };
        let (contains_focus, disclosure) =
            find_tree_disclosure_for_focus(&tree.root, focused, row_key, expected_label);
        if !contains_focus {
            return None;
        }
        let (target, action_id) = disclosure?;
        Some((target, action_id, row_key.clone()))
    }

    fn notify_selection_action(&mut self, target: crate::view::ViewId, value: event::ActionValue) {
        let action_id = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(target))
            .and_then(|node| match &node.kind {
                crate::view::ViewKind::Button {
                    action_id: Some(action_id),
                    ..
                } => Some(action_id.clone()),
                crate::view::ViewKind::SelectionItem { action_id, .. } => Some(action_id.clone()),
                _ => None,
            });
        if let Some(action_id) = action_id {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: Some(value),
            });
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn handle_clipboard_event(&mut self, event: &AmeEvent) -> bool {
        if self.ime_composing {
            return false;
        }
        let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        else {
            return false;
        };
        self.handle_clipboard_shortcut(key, *modifiers)
    }

    fn handle_accessibility_action(&mut self, request: accesskit::ActionRequest) {
        use accesskit::{Action, ActionData};
        if request.target.0 & (1_u64 << 63) != 0 {
            let Some(raw_id) = (request.target.0 & !(1_u64 << 63)).checked_sub(1) else {
                return;
            };
            if request.action == Action::Click
                && self
                    .widgets
                    .toggle_password_reveal_for(crate::view::ViewId(raw_id))
                && let Some(window) = &self.window
            {
                window.request_redraw();
            }
            return;
        }
        let Some(raw_id) = request.target.0.checked_sub(1) else {
            return;
        };
        let id = crate::view::ViewId(raw_id);
        let kind = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        let Some(kind) = kind else {
            return;
        };
        match request.action {
            Action::Focus => {
                if self.widgets.focus_accessibility_node(id)
                    && let Some(window) = self.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            Action::Click => {
                if let Some((x, y)) = self.widgets.accessibility_node_center(id) {
                    match kind {
                        crate::view::ViewKind::Button { .. }
                        | crate::view::ViewKind::Checkbox { .. } => self.activate_control(id, x, y),
                        crate::view::ViewKind::Select { .. } => {
                            let (changed, value) = self.widgets.activate_select_at(x, y);
                            if let Some((target, value)) = value {
                                self.notify_select_change(target, value);
                            }
                            if changed && let Some(window) = &self.window {
                                window.request_redraw();
                            }
                        }
                        crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target: id,
                                action_id,
                                value: Some(crate::event::ActionValue::Text(key)),
                            })
                        }
                        _ => {}
                    }
                }
            }
            Action::Increment | Action::Decrement => {
                if let crate::view::ViewKind::Slider {
                    value, min, max, ..
                } = kind
                {
                    let direction = if request.action == Action::Increment {
                        1.0
                    } else {
                        -1.0
                    };
                    let step = ((max - min) / 100.0).max(f32::EPSILON);
                    let next = (value + direction * step).clamp(min, max);
                    self.notify_slider_change(id, next);
                    self.notify_slider_release(id, next);
                }
            }
            Action::SetValue => {
                if let Some(ActionData::Value(text)) = request.data {
                    self.widgets.focus_accessibility_node(id);
                    self.notify_text_change(id, text.into_string());
                    self.ime_composing = false;
                    self.widgets.cancel_preedit();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_clipboard_shortcut(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let Some(command) =
            clipboard_command(key, modifiers, crate::platform::DesktopPlatform::current())
        else {
            return false;
        };
        if !self.widgets.has_text_focus() {
            return false;
        }
        if matches!(command, ClipboardCommand::Copy | ClipboardCommand::Cut)
            && self.widgets.focused_field_is_password()
        {
            // Password values stay out of the system clipboard even when a
            // selection exists; paste remains available for password managers.
            return true;
        }
        match command {
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                let Some(text) = self.widgets.selected_text() else {
                    return true;
                };
                if let Err(message) = self.clipboard_set_text(text) {
                    self.app.on_event(&AmeEvent::ClipboardFailed {
                        operation: if command == ClipboardCommand::Copy {
                            ClipboardOperation::Copy
                        } else {
                            ClipboardOperation::Cut
                        },
                        message,
                    });
                    return true;
                }
                if command == ClipboardCommand::Cut
                    && let Some((id, value)) = self.widgets.delete_selection()
                {
                    self.notify_text_change(id, value);
                }
            }
            ClipboardCommand::Paste => match self.clipboard_get_text() {
                Ok(Some(text)) => {
                    if let Some((id, value)) = self.widgets.insert_text(&text) {
                        self.notify_text_change(id, value);
                    }
                }
                Ok(None) => {}
                Err(message) => self.app.on_event(&AmeEvent::ClipboardFailed {
                    operation: ClipboardOperation::Paste,
                    message,
                }),
            },
        }
        true
    }

    fn clipboard_set_text(&mut self, text: String) -> Result<(), String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .set_text(text)
    }

    fn clipboard_get_text(&mut self) -> Result<Option<String>, String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .get_text()
    }

    fn notify_text_change(&mut self, id: crate::view::ViewId, value: String) {
        self.actions.invoke_text_change(id, value.clone());
        self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextChange,
                self.widgets
                    .focused_text_value()
                    .map(event::ActionValue::Text),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn notify_stepper_change(&mut self, id: crate::view::ViewId, value: f32) {
        self.actions.invoke_stepper_change(id, value);
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::StepperChange,
                Some(event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn notify_pagination_change(&mut self, id: crate::view::ViewId, page: i64) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::PaginationChange,
                Some(event::ActionValue::Number(page as f64)),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn notify_date_change(&mut self, id: crate::view::ViewId, date: String) {
        self.actions.invoke_date_change(id, date.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::DateChange,
                Some(event::ActionValue::Text(date)),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn notify_color_change(&mut self, id: crate::view::ViewId, color: String) {
        self.actions.invoke_color_change(id, color.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::ColorChange,
                Some(event::ActionValue::Text(color)),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    /// Delivers the one-per-gesture slider commit (drag release or keyboard
    /// step) to the host's Rust callback. The binding update path is not
    /// re-fired: every intermediate value already updated the binding.
    fn notify_slider_release(&mut self, id: crate::view::ViewId, value: f32) {
        self.actions.invoke_slider_release(id, value);
    }

    /// Fires text-field `on_focus_change` callbacks when the focused field
    /// changed since the previous event, covering click, keyboard, and
    /// tree-removal transitions.
    fn notify_text_focus_transitions(&mut self) {
        let current = self.widgets.focused_text_field_identity().cloned();
        if current == self.last_focused_text {
            return;
        }
        if let Some(previous) = self.last_focused_text.take()
            && let Some(id) = self.widgets.text_field_id_for_identity(&previous)
        {
            self.actions.invoke_text_focus_change(id, false);
        }
        if let Some(identity) = current
            && let Some(id) = self.widgets.text_field_id_for_identity(&identity)
        {
            self.actions.invoke_text_focus_change(id, true);
            self.last_focused_text = Some(identity);
        }
    }

    /// Delivers a timeline scrub to the Rust callback and the language-neutral
    /// action path; implicit binding actions update the Float playhead state.
    fn notify_timeline_scrub(&mut self, id: crate::view::ViewId, time: f64) {
        self.actions.invoke_timeline_scrub(id, time);
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TimelineScrub,
                Some(event::ActionValue::Number(time)),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    /// Delivers timeline navigation (zoom and pan offset) to attached Rust callbacks.
    fn notify_timeline_navigation(&mut self, id: crate::view::ViewId, zoom: f32, offset: f64) {
        self.actions.invoke_timeline_zoom(id, zoom);
        self.actions.invoke_timeline_pan(id, offset);
        self.actions.invoke_timeline_navigation(id, zoom, offset);
    }

    /// Delivers a marker flag drag to the host's `on_marker_move` callback.
    fn notify_timeline_marker_move(&mut self, id: crate::view::ViewId, index: usize, time: f64) {
        self.actions.invoke_timeline_marker_move(id, index, time);
    }

    /// Delivers a ruler double-click add request to the host's `on_marker_add`.
    fn notify_timeline_marker_add(&mut self, id: crate::view::ViewId, time: f64) {
        self.actions.invoke_timeline_marker_add(id, time);
    }

    /// Delivers a marker flag double-click delete request to `on_marker_delete`.
    fn notify_timeline_marker_delete(&mut self, id: crate::view::ViewId, index: usize) {
        self.actions.invoke_timeline_marker_delete(id, index);
    }

    /// Delivers a loop region drag (resize or move) to `on_loop_region_change`.
    fn notify_timeline_loop_change(&mut self, id: crate::view::ViewId, start: f64, end: f64) {
        self.actions.invoke_timeline_loop_change(id, start, end);
    }

    /// Delivers a selection range drag (resize or move) to `on_selection_change`.
    fn notify_timeline_selection_change(&mut self, id: crate::view::ViewId, start: f64, end: f64) {
        self.actions
            .invoke_timeline_selection_change(id, start, end);
    }

    fn notify_slider_change(&mut self, id: crate::view::ViewId, value: f32) {
        self.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SliderChange,
                Some(event::ActionValue::Number(f64::from(value))),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn notify_split_pane_change(&mut self, id: crate::view::ViewId, ratio: f32) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_split_pane_change(id, ratio);
        self.app
            .on_event(&AmeEvent::SplitPaneChanged { target: id, ratio });
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SplitPaneChange,
                Some(event::ActionValue::Number(f64::from(ratio))),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Dispatches queued hover enter/exit actions to the app.
    fn notify_hover_actions(&mut self) {
        for (target, action_id) in self.widgets.take_hover_actions() {
            self.app.on_event(&AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
    }

    fn notify_named_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Text(payload)),
        });
    }

    fn notify_drop_action(
        &mut self,
        target: crate::view::ViewId,
        action_id: String,
        payload: String,
        position: event::DropPosition,
    ) {
        self.app.on_event(&AmeEvent::ActionInvoked {
            target,
            action_id,
            value: Some(event::ActionValue::Drop { payload, position }),
        });
    }

    fn notify_select_change(&mut self, id: crate::view::ViewId, value: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_select_change(id, value.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::SelectChange,
                Some(event::ActionValue::Text(value)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a curve edit to `on_change` and the declared action as the
    /// canonical JSON points string.
    fn notify_curve_change(&mut self, id: crate::view::ViewId, json: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_curve_change(id, json.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::CurveChange,
                Some(event::ActionValue::Text(json)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a gradient edit to `on_change` and the declared action as
    /// the canonical CSS string.
    fn notify_gradient_change(&mut self, id: crate::view::ViewId, css: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_gradient_change(id, css.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::GradientChange,
                Some(event::ActionValue::Text(css)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a chosen font family to `on_change` and the declared action.
    fn notify_font_change(&mut self, id: crate::view::ViewId, family: String) {
        self.widgets.invalidate_paint_cache();
        self.actions.invoke_font_change(id, family.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::FontChange,
                Some(event::ActionValue::Text(family)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Delivers a command palette query edit to the host's `on_query` callback.
    fn notify_palette_query(&mut self, id: crate::view::ViewId, query: String) {
        self.actions.invoke_palette_query(id, query);
    }

    /// Reads the focused palette's query and delivers it to `on_query`.
    fn deliver_palette_query(&mut self) {
        if let Some((id, query)) = self.widgets.focused_palette_query(&mut self.view_state) {
            self.notify_palette_query(id, query);
        }
    }

    /// Delivers a chosen command to `on_change` and the declared action with
    /// the command's stable id as the text value.
    fn notify_palette_selection(&mut self, id: crate::view::ViewId, command_id: String) {
        self.widgets.invalidate_paint_cache();
        self.actions
            .invoke_palette_selection(id, command_id.clone());
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::CommandSelect,
                Some(event::ActionValue::Text(command_id)),
            )
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn submit_text(&mut self, id: crate::view::ViewId) {
        self.actions.invoke_text_submit(id);
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(
                tree,
                id,
                event::ActionKind::TextSubmit,
                self.widgets
                    .focused_text_value()
                    .map(event::ActionValue::Text),
            )
        }) {
            self.app.on_event(&action);
        }
    }

    fn activate_control(&mut self, id: crate::view::ViewId, x: f64, y: f64) {
        let kind = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        match kind {
            Some(crate::view::ViewKind::Button { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::Checkbox { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::Button {
                selection_group: Some(_),
                action_id: Some(action_id),
                ..
            }) => {
                if let Some((target, value)) = self.widgets.selection_action_for(
                    id,
                    self.modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                }
            }
            Some(crate::view::ViewKind::Button { .. }) => {
                let action_value = self
                    .last_view_tree
                    .as_ref()
                    .and_then(|tree| tree.node(id))
                    .and_then(|node| {
                        if let crate::view::ViewKind::Button { action_value, .. } = &node.kind {
                            action_value.clone().map(event::ActionValue::Text)
                        } else {
                            None
                        }
                    });
                self.actions.invoke(id, PressEvent { x, y });
                self.app.on_event(&AmeEvent::ButtonClicked(id));
                if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(tree, id, event::ActionKind::ButtonPress, action_value)
                }) {
                    self.app.on_event(&action);
                }
            }
            Some(crate::view::ViewKind::Checkbox {
                checked,
                indeterminate,
                ..
            }) => {
                let next = if indeterminate { true } else { !checked };
                self.actions.invoke_checkbox_change(id, next);
                self.app.on_event(&AmeEvent::CheckboxChanged {
                    target: id,
                    checked: next,
                });
                if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(
                        tree,
                        id,
                        event::ActionKind::CheckboxChange,
                        Some(event::ActionValue::Checked(next)),
                    )
                }) {
                    self.app.on_event(&action);
                }
            }
            _ => {}
        }
    }

    fn activate_overlay_dismiss(&mut self, id: crate::view::ViewId) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(tree, id, event::ActionKind::OverlayDismiss, None)
        }) {
            self.app.on_event(&action);
        }
    }

    fn activate_focused_control_for_key(
        &mut self,
        key: &str,
        pressed: bool,
        repeat: bool,
        ime_composing: bool,
    ) -> bool {
        if !pressed || repeat || ime_composing {
            return false;
        }
        if !matches!(key, "Named(Enter)" | "Named(Space)") {
            return false;
        }
        if self.widgets.keyboard_drag_active() {
            if let Some((target, action, payload, position)) = self.widgets.finish_keyboard_drag() {
                self.notify_drop_action(target, action, payload, position);
            }
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return true;
        }
        if let Some((id, action, payload)) = self.widgets.begin_keyboard_drag() {
            self.notify_named_action(id, action, payload);
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return true;
        }
        let Some(id) = self.widgets.focused_button_id() else {
            return false;
        };
        let Some(kind) = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| &node.kind)
        else {
            return false;
        };
        let is_activatable = matches!(
            kind,
            crate::view::ViewKind::Button { .. } | crate::view::ViewKind::Checkbox { .. }
        );
        if matches!(kind, crate::view::ViewKind::Select { .. })
            && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            let toggled = self.widgets.toggle_focused_select();
            if toggled {
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            return toggled;
        }
        let should_activate = match key {
            "Named(Enter)" | "Named(Space)" => is_activatable,
            _ => false,
        };
        if should_activate {
            self.widgets.press_focused_button();
            self.activate_control(id, 0.0, 0.0);
        }
        should_activate
    }

    fn canvas_ime_active(&self) -> bool {
        let Some(canvas_id) = &self.canvas_pointer_focus else {
            return false;
        };
        if self.widgets.canvas_bounds(canvas_id).is_none() {
            return false;
        }
        self.app.canvas_ime_cursor_area(canvas_id).is_some()
    }

    fn sync_ime_cursor_area(&mut self, window: &Window) {
        let text_focused = self.widgets.focused_text_editable();
        let canvas_focused = !text_focused && self.canvas_ime_active();
        let focused = text_focused || canvas_focused;
        window.set_ime_allowed(focused);
        if !focused {
            return;
        }
        window.set_ime_purpose(winit::window::ImePurpose::Normal);
        let scale = valid_scale_factor(window.scale_factor());
        if text_focused {
            if let Some((x, y)) = self.widgets.ime_cursor_location() {
                window.set_ime_cursor_area(
                    PhysicalPosition::new(x * scale, y * scale),
                    PhysicalSize::new(scale.max(1.0), 24.0 * scale),
                );
            }
        } else if canvas_focused
            && let Some(canvas_id) = &self.canvas_pointer_focus
            && let Some(bounds) = self.widgets.canvas_bounds(canvas_id)
            && let Some((lx, ly, lw, lh)) = self.app.canvas_ime_cursor_area(canvas_id)
        {
            let window_x = (f64::from(bounds.x) + lx) * scale;
            let window_y = (f64::from(bounds.y) + ly) * scale;
            window.set_ime_cursor_area(
                PhysicalPosition::new(window_x, window_y),
                PhysicalSize::new((lw * scale).max(1.0), (lh * scale).max(1.0)),
            );
        }
    }
}

impl<A: App> AmeApplication<A> {
    fn schedule_resize_redraw(&mut self, event_loop: &ActiveEventLoop) {
        // Coalesce live-resize events so expensive layout and GPU work stays
        // bounded while the pointer is moving along the window edge.
        let now = Instant::now();
        let next_frame = next_resize_redraw(self.last_resize_redraw, now);
        if next_frame <= now {
            self.resize_redraw_due = None;
            self.last_resize_redraw = Some(now);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        } else {
            self.resize_redraw_due = Some(next_frame);
            event_loop.set_control_flow(ControlFlow::WaitUntil(next_frame));
        }
    }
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
    Window::default_attributes()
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
        .with_min_inner_size(LogicalSize::new(config.min_width, config.min_height))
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

fn clipboard_command(
    key: &str,
    modifiers: KeyModifiers,
    platform: crate::platform::DesktopPlatform,
) -> Option<ClipboardCommand> {
    if !platform.is_primary_modifier(modifiers) || modifiers.alt {
        return None;
    }
    match key {
        "c" | "C" => Some(ClipboardCommand::Copy),
        "x" | "X" => Some(ClipboardCommand::Cut),
        "v" | "V" => Some(ClipboardCommand::Paste),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        event::{AmeEvent, KeyModifiers},
        view::{ButtonView, CheckboxView, TextAreaView, View},
    };
    use winit::dpi::PhysicalSize;

    #[test]
    fn system_tray_config_rejects_bad_pixels_and_duplicate_commands() {
        use crate::app::{SystemTrayConfig, TrayMenuItem};

        let valid = || {
            SystemTrayConfig::new(
                "Ame UI",
                vec![255; 16 * 16 * 4],
                16,
                16,
                vec![TrayMenuItem::new("show", "Show")],
            )
        };
        assert!(validate_system_tray_config(&valid()).is_ok());

        let mut bad_icon = valid();
        bad_icon.icon_rgba.pop();
        assert!(validate_system_tray_config(&bad_icon).is_err());

        let mut duplicate = valid();
        duplicate
            .items
            .push(TrayMenuItem::new("show", "Show Again"));
        assert!(validate_system_tray_config(&duplicate).is_err());

        let mut reserved = valid();
        reserved.items[0].id = "__ame_tray__nested".to_owned();
        assert!(validate_system_tray_config(&reserved).is_err());
    }

    struct RecordingApp {
        events: Vec<AmeEvent>,
    }

    #[derive(Default)]
    struct MemoryClipboard {
        text: Option<String>,
        fail_writes: bool,
    }

    impl ClipboardAccess for MemoryClipboard {
        fn get_text(&mut self) -> Result<Option<String>, String> {
            Ok(self.text.clone())
        }

        fn set_text(&mut self, text: String) -> Result<(), String> {
            if self.fail_writes {
                return Err("clipboard is read-only".to_owned());
            }
            self.text = Some(text);
            Ok(())
        }
    }

    impl App for RecordingApp {
        fn on_event(&mut self, event: &AmeEvent) {
            self.events.push(event.clone());
        }
    }

    #[test]
    fn physical_resize_and_pointer_coordinates_use_logical_pixels() {
        assert_eq!(logical_size(1800, 1200, 1.5), (1200, 800));
        let event = AmeEvent::PointerMoved { x: 301.0, y: 99.0 };
        let source = WindowEvent::Resized(PhysicalSize::new(1800, 1200));
        assert_eq!(
            to_logical_event(&event, &source, 2.0),
            AmeEvent::PointerMoved { x: 150.5, y: 49.5 }
        );
    }

    #[test]
    fn sub_one_scale_factor_is_not_clamped_to_one() {
        assert_eq!(logical_size(800, 480, 0.8), (1000, 600));
    }

    #[test]
    fn resize_redraws_are_immediate_then_coalesced_to_about_60_fps() {
        let now = Instant::now();
        assert_eq!(next_resize_redraw(None, now), now);

        let last_frame = now - std::time::Duration::from_millis(5);
        assert_eq!(
            next_resize_redraw(Some(last_frame), now),
            last_frame + std::time::Duration::from_millis(16)
        );

        let last_frame = now - std::time::Duration::from_millis(20);
        assert!(next_resize_redraw(Some(last_frame), now) <= now);
    }

    #[test]
    fn enter_is_not_submitted_while_ime_is_composing() {
        assert!(!should_submit_enter("Named(Enter)", true, false, true));
        assert!(should_submit_enter("Named(Enter)", true, false, false));
        assert!(!should_submit_enter("Named(Enter)", false, false, false));
        assert!(!should_submit_enter("Named(Enter)", true, true, false));
    }

    #[test]
    fn ime_enabled_and_active_preedit_are_tracked_separately() {
        use winit::event::Ime;

        let mut composing = false;
        composing = next_ime_composition_state(composing, &Ime::Enabled);
        assert!(!composing, "enabling the platform IME is not composition");
        composing = next_ime_composition_state(composing, &Ime::Preedit("にほん".into(), None));
        assert!(composing);
        composing = next_ime_composition_state(composing, &Ime::Preedit(String::new(), None));
        assert!(!composing, "an empty preedit cancels composition");
        composing = next_ime_composition_state(composing, &Ime::Preedit("日本語".into(), None));
        composing = next_ime_composition_state(composing, &Ime::Commit("日本語".into()));
        assert!(!composing, "commit ends composition");
    }

    #[test]
    fn focus_loss_cancels_text_area_preedit_without_losing_selection() {
        let value = "予定の確認\n議事録を作る";
        let context = StateContext::default();
        let built = View::TextArea(TextAreaView::new(value, "").height(180))
            .build()
            .expect("TextArea builds");
        let mut app = AmeApplication::new(
            RecordingApp { events: Vec::new() },
            context.clone(),
            context.view_state_store(),
        );
        app.last_view_tree = Some(Arc::new(built.tree.clone()));
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 520,
                    height: 320,
                },
                &mut context.view_state_store(),
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("TextArea draws");
        assert!(app.widgets.move_focus(false));
        assert!(
            app.widgets
                .edit_key(
                    "Named(ArrowLeft)",
                    KeyModifiers {
                        shift: true,
                        ..Default::default()
                    }
                )
                .is_none()
        );
        assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
        assert!(
            app.widgets
                .update_preedit("変更中".to_owned(), Some((0, 3)))
        );
        app.ime_enabled = true;
        app.ime_composing = true;

        app.handle_focus_lost();

        assert!(!app.ime_composing);
        assert!(!app.ime_enabled);
        assert!(app.widgets.has_text_focus());
        assert_eq!(app.widgets.focused_text_value().as_deref(), Some(value));
        assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
    }

    #[test]
    fn clipboard_shortcuts_follow_platform_modifier_conventions() {
        assert_eq!(
            clipboard_command(
                "c",
                KeyModifiers {
                    control: true,
                    ..Default::default()
                },
                crate::platform::DesktopPlatform::Linux,
            ),
            Some(ClipboardCommand::Copy)
        );
        assert_eq!(
            clipboard_command(
                "v",
                KeyModifiers {
                    super_key: true,
                    ..Default::default()
                },
                crate::platform::DesktopPlatform::MacOs,
            ),
            Some(ClipboardCommand::Paste)
        );
        assert_eq!(
            clipboard_command(
                "x",
                KeyModifiers {
                    control: true,
                    ..Default::default()
                },
                crate::platform::DesktopPlatform::MacOs,
            ),
            None,
            "macOS uses Command rather than Control"
        );
        assert_eq!(
            clipboard_command(
                "c",
                KeyModifiers {
                    control: true,
                    alt: true,
                    ..Default::default()
                },
                crate::platform::DesktopPlatform::Windows,
            ),
            None
        );
    }

    #[test]
    fn copy_cut_and_paste_operate_on_the_focused_text_selection() {
        let context = StateContext::default();
        let value = context.state("Ame UI".to_owned());
        let callback = value.clone();
        let built = View::TextField(
            crate::view::TextFieldView::new(value.get(), "Note")
                .on_change(move |text| callback.set(text)),
        )
        .build()
        .expect("view builds");
        let mut app = AmeApplication::new(
            RecordingApp { events: Vec::new() },
            context.clone(),
            context.view_state_store(),
        );
        app.last_view_tree = Some(Arc::new(built.tree.clone()));
        app.actions = built.actions;
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 360,
                    height: 160,
                },
                &mut context.view_state_store(),
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("field draws");
        assert!(app.widgets.move_focus(false));
        let primary = if crate::platform::DesktopPlatform::current()
            == crate::platform::DesktopPlatform::MacOs
        {
            KeyModifiers {
                super_key: true,
                ..Default::default()
            }
        } else {
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        };
        assert_eq!(app.widgets.edit_key("a", primary), None);
        app.clipboard = Some(Box::new(MemoryClipboard::default()));

        app.ime_enabled = true;
        app.ime_composing = false;
        assert!(app.handle_clipboard_event(&AmeEvent::Key {
            key: "c".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: primary,
        }));
        app.ime_composing = true;
        assert!(!app.handle_clipboard_event(&AmeEvent::Key {
            key: "c".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: primary,
        }));
        app.ime_composing = false;

        assert!(app.handle_clipboard_shortcut("c", primary));
        assert_eq!(
            app.clipboard
                .as_mut()
                .unwrap()
                .get_text()
                .unwrap()
                .as_deref(),
            Some("Ame UI")
        );
        app.clipboard = Some(Box::new(MemoryClipboard {
            text: None,
            fail_writes: true,
        }));
        assert!(app.handle_clipboard_shortcut("x", primary));
        assert_eq!(value.get(), "Ame UI", "failed copy must not delete text");
        assert!(app.app.events.contains(&AmeEvent::ClipboardFailed {
            operation: ClipboardOperation::Cut,
            message: "clipboard is read-only".to_owned(),
        }));
        app.clipboard = Some(Box::new(MemoryClipboard::default()));
        assert!(app.handle_clipboard_shortcut("x", primary));
        assert_eq!(value.get(), "");
        assert!(app.handle_clipboard_shortcut("v", primary));
        assert_eq!(value.get(), "Ame UI");
        assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
            built.tree.root.id,
            String::new(),
        )));
        assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
            built.tree.root.id,
            "Ame UI".to_owned(),
        )));
    }

    #[test]
    fn keyboard_checkbox_activation_updates_state_and_emits_named_actions() {
        let context = StateContext::default();
        let enabled = context.state(false);
        let callback = enabled.clone();
        let built = View::Checkbox(
            CheckboxView::new("Sync", false)
                .action_id("settings.sync.changed")
                .on_toggle(move |checked| callback.set(checked)),
        )
        .build()
        .expect("view builds");
        let id = built.tree.root.id;
        let mut app = AmeApplication::new(
            RecordingApp { events: Vec::new() },
            context.clone(),
            context.view_state_store(),
        );
        app.last_view_tree = Some(Arc::new(built.tree.clone()));
        app.actions = built.actions;
        let mut states = context.view_state_store();
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 360,
                    height: 160,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("checkbox view draws");
        assert!(app.widgets.move_focus(false));
        assert_eq!(app.widgets.focused_button_id(), Some(id));

        assert!(!app.activate_focused_control_for_key("Named(Space)", true, true, false));
        assert!(!app.activate_focused_control_for_key("Named(Space)", true, false, true));
        assert!(!app.activate_focused_control_for_key("Named(Enter)", false, false, false));
        assert!(!enabled.get());

        assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
        assert!(enabled.get());

        let callback = enabled.clone();
        let rebuilt = View::Checkbox(
            CheckboxView::new("Sync", enabled.get())
                .action_id("settings.sync.changed")
                .on_toggle(move |checked| callback.set(checked)),
        )
        .build()
        .expect("updated checkbox view builds");
        app.last_view_tree = Some(Arc::new(rebuilt.tree.clone()));
        app.actions = rebuilt.actions;
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &rebuilt.tree,
                crate::app::Viewport {
                    width: 360,
                    height: 160,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("updated checkbox view draws");
        assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
        assert!(!enabled.get());

        assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
            target: id,
            checked: true,
        }));
        assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
            target: id,
            checked: false,
        }));
        assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
            target: id,
            action_id: "settings.sync.changed".to_owned(),
            value: Some(event::ActionValue::Checked(true)),
        }));
        assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
            target: id,
            action_id: "settings.sync.changed".to_owned(),
            value: Some(event::ActionValue::Checked(false)),
        }));
    }

    #[test]
    fn enter_activates_a_focused_button_and_reports_its_named_action() {
        let context = StateContext::default();
        let saved = context.state(false);
        let callback = saved.clone();
        let built = View::Button(
            ButtonView::new("Save")
                .action_id("document.save")
                .on_press(move |_| callback.set(true)),
        )
        .build()
        .expect("button view builds");
        let id = built.tree.root.id;
        let mut app = AmeApplication::new(
            RecordingApp { events: Vec::new() },
            context.clone(),
            context.view_state_store(),
        );
        app.last_view_tree = Some(Arc::new(built.tree.clone()));
        app.actions = built.actions;
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 360,
                    height: 160,
                },
                &mut context.view_state_store(),
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("button view draws");
        assert!(app.widgets.move_focus(false));

        assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
        assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
        assert!(app.widgets.release_focused_button());
        assert!(saved.get());
        assert!(app.app.events.contains(&AmeEvent::ButtonClicked(id)));
        assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
            target: id,
            action_id: "document.save".to_owned(),
            value: None,
        }));
    }

    fn lay_out_single_canvas<A: App>(
        app: &mut AmeApplication<A>,
        canvas_id: &str,
    ) -> crate::app::CanvasBounds {
        let tree = View::Canvas(canvas_id.to_owned())
            .frame(Some(120), Some(80))
            .build()
            .expect("canvas tree builds")
            .tree;
        let mut scene = vello::Scene::new();
        app.widgets
            .draw_with_canvas(
                &mut scene,
                &tree,
                crate::app::Viewport {
                    width: 300,
                    height: 200,
                },
                &mut app.view_state,
                &crate::theme::Theme::default(),
                1.0,
                |_, _, _| {},
            )
            .expect("canvas lays out");
        app.widgets
            .canvas_bounds(canvas_id)
            .expect("canvas bounds recorded")
    }

    struct RecordingCanvasScrollApp {
        events: Vec<crate::app::CanvasScrollEvent>,
        consume: bool,
    }

    impl App for RecordingCanvasScrollApp {
        fn on_canvas_scroll(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasScrollEvent,
        ) -> bool {
            self.events.push(event);
            self.consume
        }
    }

    #[test]
    fn canvas_scroll_is_delivered_in_slot_local_logical_coordinates() {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            RecordingCanvasScrollApp {
                events: Vec::new(),
                consume: true,
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "scene");
        app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

        assert!(app.dispatch_canvas_scroll(&AmeEvent::Scroll {
            delta_x: 2.0,
            delta_y: -36.0,
        }));
        assert_eq!(
            app.app.events,
            [crate::app::CanvasScrollEvent {
                x: 17.0,
                y: 23.0,
                delta_x: 2.0,
                delta_y: -36.0,
                modifiers: KeyModifiers::default(),
            }]
        );
    }

    #[test]
    fn canvas_scroll_outside_any_slot_is_not_delivered() {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            RecordingCanvasScrollApp {
                events: Vec::new(),
                consume: true,
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        lay_out_single_canvas(&mut app, "scene");
        app.pointer_position = Some((0.0, 0.0));

        assert!(
            !app.dispatch_canvas_scroll(&AmeEvent::Scroll {
                delta_x: 0.0,
                delta_y: 10.0,
            }),
            "the wheel outside every canvas must keep scrolling widgets"
        );
        assert!(app.app.events.is_empty());
    }

    struct RecordingCanvasGestureApp {
        events: Vec<crate::app::CanvasGestureEvent>,
        consume: bool,
    }

    impl App for RecordingCanvasGestureApp {
        fn on_canvas_gesture(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasGestureEvent,
        ) -> bool {
            self.events.push(event);
            self.consume
        }
    }

    #[test]
    fn canvas_gesture_is_delivered_in_slot_local_logical_coordinates() {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            RecordingCanvasGestureApp {
                events: Vec::new(),
                consume: true,
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "scene");
        app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

        assert!(app.dispatch_canvas_gesture(&AmeEvent::Pan {
            delta_x: 12.0,
            delta_y: -7.0,
            phase: crate::event::TouchPhase::Moved,
        }));
        assert_eq!(
            app.app.events,
            [crate::app::CanvasGestureEvent {
                x: 17.0,
                y: 23.0,
                gesture: crate::app::CanvasGestureKind::Pan {
                    delta_x: 12.0,
                    delta_y: -7.0,
                    phase: crate::event::TouchPhase::Moved,
                },
                modifiers: KeyModifiers::default(),
            }]
        );
    }

    struct RecordingCanvasKeyboardApp {
        keys: Vec<crate::app::CanvasKeyEvent>,
        focus: Vec<bool>,
    }

    impl App for RecordingCanvasKeyboardApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            event.phase == crate::app::CanvasPointerPhase::Down
        }

        fn on_canvas_focus_changed(&mut self, _canvas_id: &str, focused: bool) {
            self.focus.push(focused);
        }

        fn on_canvas_key_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasKeyEvent,
        ) -> bool {
            self.keys.push(event);
            true
        }
    }

    #[test]
    fn canvas_pointer_focus_routes_keys_and_clears_when_clicking_outside() {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            RecordingCanvasKeyboardApp {
                keys: Vec::new(),
                focus: Vec::new(),
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "scene");
        let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));
        assert!(app.dispatch_canvas_key(&AmeEvent::Key {
            key: "a".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        }));
        assert_eq!(app.app.keys.len(), 1);
        assert_eq!(app.app.focus, [true]);
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));

        assert!(!app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: 301.0,
            y: 201.0,
        }));
        assert_eq!(
            app.app.focus,
            [true, false],
            "pressing outside every canvas must release canvas keyboard focus"
        );
        assert!(!app.dispatch_canvas_key(&AmeEvent::Key {
            key: "a".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        }));
    }

    #[test]
    fn canvas_pointer_events_carry_a_consecutive_click_count() {
        struct ClickCountApp {
            counts: Vec<u32>,
        }
        impl App for ClickCountApp {
            fn on_canvas_pointer_event(
                &mut self,
                _canvas_id: &str,
                event: crate::app::CanvasPointerEvent,
            ) -> bool {
                if event.phase == crate::app::CanvasPointerPhase::Down {
                    self.counts.push(event.click_count);
                }
                true
            }
        }
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            ClickCountApp { counts: Vec::new() },
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "scene");
        let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
        for expected in [1, 2, 3, 1] {
            assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            }));
            assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            }));
            assert_eq!(
                app.app.counts,
                vec![expected],
                "the {expected}. consecutive click must report click_count {expected}"
            );
            app.app.counts.clear();
        }

        // A nearby quick press continues the cadence; a distant press
        // restarts it at 1.
        app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        });
        app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        });
        assert_eq!(
            app.app.counts,
            vec![2],
            "a nearby quick press continues the cadence"
        );
        app.app.counts.clear();
        app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: f64::from(bounds.x) + 60.0,
            y: f64::from(bounds.y) + 60.0,
        });
        assert_eq!(
            app.app.counts,
            vec![1],
            "a distant press starts a new click"
        );
    }

    #[test]
    fn canvas_gestures_follow_the_last_touch_position_without_a_pointer() {
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            RecordingCanvasGestureApp {
                events: Vec::new(),
                consume: true,
            },
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "scene");
        // Touch-first platforms never report a mouse pointer position; the
        // last touch location is the gesture anchor instead.
        app.last_touch_position = Some((f64::from(bounds.x) + 9.0, f64::from(bounds.y) + 14.0));
        assert!(app.dispatch_canvas_gesture(&AmeEvent::Pinch {
            delta: 0.25,
            phase: crate::event::TouchPhase::Moved,
        }));
        assert_eq!(
            app.app.events,
            [crate::app::CanvasGestureEvent {
                x: 9.0,
                y: 14.0,
                gesture: crate::app::CanvasGestureKind::Pinch {
                    delta: 0.25,
                    phase: crate::event::TouchPhase::Moved,
                },
                modifiers: KeyModifiers::default(),
            }]
        );
    }

    #[test]
    fn unconsumed_native_gestures_reach_the_app() {
        struct GestureApp {
            events: Vec<AmeEvent>,
        }
        impl App for GestureApp {
            fn on_event(&mut self, event: &AmeEvent) {
                if matches!(event, AmeEvent::Pinch { .. }) {
                    self.events.push(event.clone());
                }
            }
        }
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            GestureApp { events: Vec::new() },
            state_context.clone(),
            state_context.view_state_store(),
        );
        app.deliver_unconsumed_gesture(&AmeEvent::Pinch {
            delta: -0.5,
            phase: crate::event::TouchPhase::Ended,
        });
        assert!(matches!(
            app.app.events.as_slice(),
            [AmeEvent::Pinch { delta: -0.5, .. }]
        ));
    }

    #[test]
    fn canvas_cursor_preference_wins_over_widget_cursors_while_hovering() {
        use winit::window::CursorIcon;
        struct TrimEdgeApp;
        impl App for TrimEdgeApp {
            fn canvas_cursor(
                &self,
                canvas_id: &str,
                local_x: f64,
                _local_y: f64,
            ) -> Option<CursorIcon> {
                match canvas_id {
                    // Position-dependent: only the left trim edge shows the
                    // resize cursor, matching on_canvas_pointer_event coords.
                    "timeline" if local_x < 24.0 => Some(CursorIcon::EwResize),
                    _ => None,
                }
            }
        }
        let state_context = StateContext::default();
        let mut app = AmeApplication::new(
            TrimEdgeApp,
            state_context.clone(),
            state_context.view_state_store(),
        );
        let bounds = lay_out_single_canvas(&mut app, "timeline");
        let slot_x = f64::from(bounds.x);

        assert_eq!(
            app.cursor_icon_for_pointer(slot_x + 10.0, f64::from(bounds.y) + 10.0),
            CursorIcon::EwResize,
            "the trim edge must show the host-declared cursor"
        );
        assert_ne!(
            app.cursor_icon_for_pointer(slot_x + 60.0, f64::from(bounds.y) + 10.0),
            CursorIcon::EwResize,
            "inside the canvas but off the trim edge the widget cursor applies"
        );
        assert_ne!(
            app.cursor_icon_for_pointer(0.0, 0.0),
            CursorIcon::EwResize,
            "outside the canvas the widget cursor applies"
        );
    }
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
    application.set_event_loop_proxy(proxy);
    event_loop.run_app(&mut application)
}
