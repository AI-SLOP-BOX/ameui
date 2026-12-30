use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, RwLock},
};
use crate::platform::{MonitorWorkArea, clamp_physical_position};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    window::Window,
};

/// Key Ame registers for the single native window of an ordinary `run` /
/// `run_with` application. Multi-window hosts can register their own keys with
/// [`WindowManager::register_native_window`].
pub const PRIMARY_WINDOW_KEY: &str = "main";

type NativeWindowRegistry = HashMap<String, Arc<Window>>;

fn native_windows() -> &'static Mutex<NativeWindowRegistry> {
    static REGISTRY: OnceLock<Mutex<NativeWindowRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

static GLOBAL: OnceLock<WindowManager> = OnceLock::new();

/// Computes the physical position that centers a `window_w x window_h` window
/// inside a monitor of `monitor_w x monitor_h`, with the monitor origin at
/// `(0, 0)`. All values are physical pixels.
///
/// The result is clamped so the top-left never becomes negative; when the
/// window is larger than the monitor it collapses to `(0, 0)`. This is the
/// pure half of [`center_position_in`], kept public so hosts and tests can
/// verify the math without touching a GUI.
pub fn center_position(window_w: u32, window_h: u32, monitor_w: u32, monitor_h: u32) -> (i32, i32) {
    center_position_in(0, 0, monitor_w, monitor_h, window_w, window_h)
}

/// Full multi-monitor variant of [`center_position`]. The work area may start
/// at a negative origin (a monitor to the left of the primary one); centering
/// is relative to that origin, and the window is kept inside the work area
/// whenever it fits.
pub fn center_position_in(
    origin_x: i32,
    origin_y: i32,
    monitor_w: u32,
    monitor_h: u32,
    window_w: u32,
    window_h: u32,
) -> (i32, i32) {
    fn axis(origin: i32, area: u32, window: u32) -> i32 {
        let origin = i64::from(origin);
        let centered = origin + (i64::from(area) - i64::from(window)) / 2;
        // Never move before the work-area origin; when the window fits, also
        // never extend past the far edge.
        centered.max(origin) as i32
    }
    (
        axis(origin_x, monitor_w, window_w),
        axis(origin_y, monitor_h, window_h),
    )
}

fn window_work_areas(window: &Window) -> Vec<MonitorWorkArea> {
    let mut areas: Vec<MonitorWorkArea> = window
        .available_monitors()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            MonitorWorkArea {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect();
    if areas.is_empty()
        && let Some(monitor) = window.current_monitor().or_else(|| window.primary_monitor())
    {
        let position = monitor.position();
        let size = monitor.size();
        areas.push(MonitorWorkArea {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        });
    }
    areas
}

/// Clamps an explicit physical position for `window` so the window's outer
/// bounds stay within the nearest connected monitor work area.
pub(crate) fn clamp_position_for_window(window: &Window, x: i32, y: i32) -> (i32, i32) {
    let outer = window.outer_size();
    let areas = window_work_areas(window);
    clamp_physical_position(x, y, outer.width, outer.height, &areas)
}

/// Selects the monitor nearest the requested physical origin; a point inside a
/// monitor has zero distance, and off-screen requests clamp to the closest one.
fn select_monitor_for_bounds(
    monitors: &[(i32, i32, u32, u32, f64)],
    x: i32,
    y: i32,
) -> Option<(i32, i32, u32, u32)> {
    monitors
        .iter()
        .min_by_key(|&&(mx, my, mw, mh, _)| {
            let x64 = i64::from(x);
            let y64 = i64::from(y);
            let dx = if x64 < i64::from(mx) {
                i64::from(mx) - x64
            } else if x64 >= i64::from(mx) + i64::from(mw) {
                x64 - (i64::from(mx) + i64::from(mw) - 1)
            } else {
                0
            };
            let dy = if y64 < i64::from(my) {
                i64::from(my) - y64
            } else if y64 >= i64::from(my) + i64::from(mh) {
                y64 - (i64::from(my) + i64::from(mh) - 1)
            } else {
                0
            };
            dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
        })
        .map(|&(mx, my, mw, mh, _)| (mx, my, mw, mh))
}

/// Clamps a requested physical origin and logical size into the selected
/// monitor's area, converting the size with `scale`. Returns
/// `(x, y, logical_width, logical_height)`.
#[allow(clippy::too_many_arguments)]
fn clamp_bounds_to_monitors(
    x: i32,
    y: i32,
    width: f64,
    height: f64,
    monitors: &[(i32, i32, u32, u32, f64)],
    scale: f64,
    min_w: f64,
    min_h: f64,
) -> Option<(i32, i32, f64, f64)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (mx, my, mw, mh) = select_monitor_for_bounds(monitors, x, y)?;
    let clamped = crate::app::WindowGeometry {
        width,
        height,
        x: Some(x),
        y: Some(y),
        maximized: false,
    }
    .clamp_to_monitor_with_scale(mx, my, mw, mh, scale, min_w, min_h);
    Some((
        clamped.x?,
        clamped.y?,
        clamped.width,
        clamped.height,
    ))
}

/// Applies a window-position command to a concrete winit window. This is the
/// event-loop side of the managed window-command API: `set_outer_position`
/// takes physical pixels, exactly what the commands carry.
///
/// Returns `false` when a `Center` command cannot query the current monitor.
/// Other command kinds are handled by the host's window runtime and are not
/// window-position changes, so they return `false` here.
pub fn apply_to_window(command: &WindowCommand, window: &Window) -> bool {
    match command {
        WindowCommand::MoveToPhysical { x, y, .. } => {
            let (x, y) = clamp_position_for_window(window, *x, *y);
            window.set_outer_position(PhysicalPosition::new(x, y));
            true
        }
        WindowCommand::SetBounds {
            x,
            y,
            width,
            height,
            ..
        } => {
            let scale = crate::core::window::valid_scale_factor(window.scale_factor());
            let mut monitors: Vec<(i32, i32, u32, u32, f64)> = window
                .available_monitors()
                .map(|monitor| {
                    let p = monitor.position();
                    let s = monitor.size();
                    (
                        p.x,
                        p.y,
                        s.width,
                        s.height,
                        crate::core::window::valid_scale_factor(monitor.scale_factor()),
                    )
                })
                .collect();
            if monitors.is_empty()
                && let Some(monitor) = window
                    .current_monitor()
                    .or_else(|| window.primary_monitor())
            {
                let p = monitor.position();
                let s = monitor.size();
                monitors.push((
                    p.x,
                    p.y,
                    s.width,
                    s.height,
                    crate::core::window::valid_scale_factor(monitor.scale_factor()),
                ));
            }
            let Some((cx, cy, cw, ch)) = clamp_bounds_to_monitors(
                *x, *y, *width, *height, &monitors, scale, 1.0, 1.0,
            )
            else {
                return false;
            };
            window.set_outer_position(PhysicalPosition::new(cx, cy));
            let _ = window.request_inner_size(LogicalSize::new(cw, ch));
            true
        }
        WindowCommand::Center { .. } => {
            let Some(monitor) = window
                .current_monitor()
                .or_else(|| window.primary_monitor())
            else {
                return false;
            };
            let origin = monitor.position();
            let area = monitor.size();
            let outer = window.outer_size();
            let (x, y) = center_position_in(
                origin.x,
                origin.y,
                area.width,
                area.height,
                outer.width,
                outer.height,
            );
            window.set_outer_position(PhysicalPosition::new(x, y));
            true
        }
        WindowCommand::SetFullscreen { fullscreen, .. } => {
            window
                .set_fullscreen(fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
            true
        }
        WindowCommand::SetMaximized { maximized, .. } => {
            window.set_maximized(*maximized);
            true
        }
        WindowCommand::SetMinimized { minimized, .. } => {
            window.set_minimized(*minimized);
            true
        }
        WindowCommand::SetIcon { icon, .. } => {
            let winit_icon = icon.as_ref().and_then(|i| i.to_winit_icon().ok());
            window.set_window_icon(winit_icon);
            true
        }
        WindowCommand::SetProgress { .. }
        | WindowCommand::SetBadgeLabel { .. }
        | WindowCommand::SetRepresentedFile { .. } => false,
        WindowCommand::SetAlwaysOnTop { always_on_top, .. } => {
            window.set_window_level(if *always_on_top {
                winit::window::WindowLevel::AlwaysOnTop
            } else {
                winit::window::WindowLevel::Normal
            });
            true
        }
        WindowCommand::SetCursorHittest { hittest, .. } => {
            use crate::platform::cursor_hittest::CursorHittestBackend;
            crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                .set_ignore_cursor_events(!*hittest)
                .is_ok()
        }
        WindowCommand::SetCursorVisible { visible, .. } => {
            window.set_cursor_visible(*visible);
            true
        }
        WindowCommand::SetResizeIncrements { increments, .. } => {
            window
                .set_resize_increments(increments.map(|(w, h)| winit::dpi::LogicalSize::new(w, h)));
            true
        }
        WindowCommand::SetEnabledButtons { buttons, .. } => {
            window.set_enabled_buttons(*buttons);
            true
        }
        WindowCommand::SetSkipTaskbar { skip, .. } => {
            let _ = crate::platform::set_skip_taskbar(*skip);
            #[cfg(target_os = "windows")]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_skip_taskbar(*skip);
                true
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = skip;
                false
            }
        }
        _ => false,
    }
}

/// Applies a command to the window registered under its key. Exposed so a
/// host's own multi-window event loop can route commands through the same
/// implementation Ame uses for its primary window.
pub fn apply_registered_command(command: WindowCommand) -> bool {
    let (key, label) = match &command {
        WindowCommand::MoveToPhysical { key, x, y } => {
            (key.clone(), format!("MoveToPhysical {key} -> ({x}, {y})"))
        }
        WindowCommand::SetBounds {
            key,
            x,
            y,
            width,
            height,
        } => (
            key.clone(),
            format!("SetBounds {key} -> ({x}, {y}, {width}x{height})"),
        ),
        WindowCommand::Center { key } => (key.clone(), format!("Center {key}")),
        WindowCommand::SetFullscreen { key, fullscreen } => {
            (key.clone(), format!("SetFullscreen {key} -> {fullscreen}"))
        }
        WindowCommand::SetMaximized { key, maximized } => {
            (key.clone(), format!("SetMaximized {key} -> {maximized}"))
        }
        WindowCommand::SetMinimized { key, minimized } => {
            (key.clone(), format!("SetMinimized {key} -> {minimized}"))
        }
        WindowCommand::SetIcon { key, .. } => (key.clone(), format!("SetIcon {key}")),
        WindowCommand::SetProgress {
            key,
            fraction,
            state,
        } => (
            key.clone(),
            format!("SetProgress {key} -> {fraction:?} ({state:?})"),
        ),
        WindowCommand::SetBadgeLabel { key, label } => {
            (key.clone(), format!("SetBadgeLabel {key} -> {label:?}"))
        }
        WindowCommand::SetRepresentedFile { key, path } => {
            (key.clone(), format!("SetRepresentedFile {key} -> {path:?}"))
        }
        WindowCommand::SetAlwaysOnTop { key, always_on_top } => (
            key.clone(),
            format!("SetAlwaysOnTop {key} -> {always_on_top}"),
        ),
        WindowCommand::SetCursorHittest { key, hittest } => {
            (key.clone(), format!("SetCursorHittest {key} -> {hittest}"))
        }
        WindowCommand::SetCursorVisible { key, visible } => {
            (key.clone(), format!("SetCursorVisible {key} -> {visible}"))
        }
        WindowCommand::SetResizeIncrements { key, increments } => (
            key.clone(),
            format!("SetResizeIncrements {key} -> {increments:?}"),
        ),
        WindowCommand::SetEnabledButtons { key, buttons } => (
            key.clone(),
            format!("SetEnabledButtons {key} -> {buttons:?}"),
        ),
        WindowCommand::SetSkipTaskbar { key, skip } => {
            (key.clone(), format!("SetSkipTaskbar {key} -> {skip}"))
        }
        _ => return false,
    };
    let window = native_windows()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .get(&key)
        .cloned();
    let applied = window.is_some_and(|window| apply_to_window(&command, &window));
    if std::env::var_os("AME_DEBUG_KEYS").is_some() {
        eprintln!("AME_WINDOW_COMMAND: {label} applied={applied}");
    }
    applied
}

/// Thread-safe requests for communicating with windows in a managed window
/// group. Requests are handled on Ame's native event loop.
#[derive(Clone)]
pub struct WindowManager {
    send: Arc<dyn Fn(WindowCommand) -> bool + Send + Sync>,
    registry: Arc<RwLock<WindowRegistrySnapshot>>,
}

impl std::fmt::Debug for WindowManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowManager")
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct WindowRegistrySnapshot {
    open_keys: Vec<String>,
    focused_key: Option<String>,
}

/// Taskbar / dock progress indicator state for [`WindowCommand::SetProgress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarProgressState {
    None,
    Normal,
    Indeterminate,
    Paused,
    Error,
}

#[derive(Clone)]
pub enum WindowCommand {
    Open(String),
    OpenModalChild {
        parent: String,
        key: String,
    },
    OpenAtPhysical {
        key: String,
        x: i32,
        y: i32,
    },
    /// Move an already-open window to an explicit physical desktop position.
    /// Unlike `OpenAtPhysical`, this never opens or focuses a window.
    MoveToPhysical {
        key: String,
        x: i32,
        y: i32,
    },
    /// Resize and move an already-open window in one request. `x`/`y` are
    /// physical desktop pixels; `width`/`height` are logical pixels converted
    /// with the window's scale factor and clamped to the selected monitor.
    SetBounds {
        key: String,
        x: i32,
        y: i32,
        width: f64,
        height: f64,
    },
    /// Recenter an already-open window on the monitor it is currently on.
    /// The event-loop side queries the real outer size and monitor work area,
    /// so client-side decoration insets and scale factors are handled there.
    Center {
        key: String,
    },
    /// Toggle borderless fullscreen on an open window.
    SetFullscreen {
        key: String,
        fullscreen: bool,
    },
    /// Maximize or restore an open window.
    SetMaximized {
        key: String,
        maximized: bool,
    },
    /// Minimize or restore an open window.
    SetMinimized {
        key: String,
        minimized: bool,
    },
    /// Update or clear the window/dock icon on an open window.
    SetIcon {
        key: String,
        icon: Option<crate::app::WindowIcon>,
    },
    /// Update or clear taskbar/dock progress for an open window.
    SetProgress {
        key: String,
        fraction: Option<f64>,
        state: TaskbarProgressState,
    },
    /// Update or clear the dock/taskbar badge label (for example `"3"` or `None`).
    SetBadgeLabel {
        key: String,
        label: Option<String>,
    },
    /// Associate or clear the document file path for a window's titlebar proxy
    /// icon and document path menu (macOS `NSWindow.representedURL`).
    SetRepresentedFile {
        key: String,
        path: Option<std::path::PathBuf>,
    },
    /// Toggle runtime always-on-top window level (`REQ-665`).
    SetAlwaysOnTop {
        key: String,
        always_on_top: bool,
    },
    /// Toggle whether pointer events hit the window (`false` = click-through).
    SetCursorHittest {
        key: String,
        hittest: bool,
    },
    /// Toggle mouse cursor visibility over the window (#941).
    SetCursorVisible {
        key: String,
        visible: bool,
    },
    /// Snap window resizing to logical cell increments, or clear with `None` (#938).
    SetResizeIncrements {
        key: String,
        increments: Option<(f32, f32)>,
    },
    /// Toggle enabled window caption buttons (`CLOSE`, `MINIMIZE`, `MAXIMIZE`) (#939).
    SetEnabledButtons {
        key: String,
        buttons: winit::window::WindowButtons,
    },
    /// Hide or show a window's taskbar / window-switcher entry (#942).
    SetSkipTaskbar {
        key: String,
        skip: bool,
    },
    Close(String),
    SendMessage {
        key: String,
        message: String,
    },
    InvalidateCanvas(String),
    RefreshNativeMenus,
    /// Wake the primary window from tray standby and restore its GPU resources.
    ShowPrimary,
    /// Hide the primary window into tray standby and release its GPU resources.
    HideToTray,
}

// `new` and the registry publishers are driven by the managed multi-window
// runtime; single-window hosts construct WindowManager through that group.
impl WindowManager {
    pub(crate) fn new(send: impl Fn(WindowCommand) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
            registry: Arc::default(),
        }
    }

    /// Process-wide manager for apps that do not install their own managed
    /// window group (for example modal-style `run_with` apps). Queued
    /// position commands are applied to windows registered with
    /// [`Self::register_native_window`].
    pub fn global() -> &'static Self {
        GLOBAL.get_or_init(|| Self::new(apply_registered_command))
    }

    /// Register a native window under a stable application-defined key.
    /// Ame calls this for its primary window with [`PRIMARY_WINDOW_KEY`] right
    /// after creating it; multi-window hosts register their own windows here.
    pub fn register_native_window(key: impl Into<String>, window: Arc<Window>) {
        let key = key.into();
        if key.trim().is_empty() {
            return;
        }
        native_windows()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(key, window);
    }

    /// Forget a registered native window (for example after closing it).
    pub fn unregister_native_window(key: &str) {
        native_windows()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(key);
        Self::destroy_child_views_for_window(key);
    }

    /// Invalidates a canvas slot's cached scene and requests a redraw (#111).
    pub fn invalidate_canvas(&self, canvas_id: impl Into<String>) -> bool {
        (self.send)(WindowCommand::InvalidateCanvas(canvas_id.into()))
    }

    /// Requests re-syncing `App::native_menus()` with the OS menu bar (#108).
    pub fn refresh_native_menus(&self) -> bool {
        (self.send)(WindowCommand::RefreshNativeMenus)
    }

    /// Show and focus the primary window, restoring GPU resources if it was in
    /// tray standby.
    pub fn show_primary(&self) -> bool {
        (self.send)(WindowCommand::ShowPrimary)
    }

    /// Hide the primary window into tray standby and release its GPU surface
    /// and retained render caches.
    pub fn hide_to_tray(&self) -> bool {
        (self.send)(WindowCommand::HideToTray)
    }

    /// Read the live geometry of a managed window, in the same representation
    /// as the persisted [`crate::app::WindowGeometry`]: logical inner size,
    /// physical outer position, and maximize state. Returns `None` when the
    /// window is not registered, minimized, or reports an invalid geometry.
    pub fn window_geometry(&self, key: &str) -> Option<crate::app::WindowGeometry> {
        let window = Self::native_window(key)?;
        let scale = crate::core::window::valid_scale_factor(window.scale_factor());
        let inner = window.inner_size().to_logical::<f64>(scale);
        let pos = window.outer_position().ok().map(|p| (p.x, p.y));
        crate::core::window::sanitize_persisted_geometry(
            inner.width,
            inner.height,
            pos,
            window.is_maximized(),
            window.is_minimized().unwrap_or(false),
        )
    }

    /// Look up a registered native window. Kept public so hosts can route
    /// commands through [`apply_to_window`] themselves when needed.
    pub fn native_window(key: &str) -> Option<Arc<Window>> {
        native_windows()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(key)
            .cloned()
    }

    /// Open a window with this stable application-defined key. If it is
    /// already open, Ame focuses the existing window instead of duplicating it.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn open(&self, key: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::Open(key))
    }

    /// Open a managed child window that makes its parent window modal inside
    /// Ame's event loop. Input and close requests directed at the parent are
    /// held until the child closes; this does not request a platform-native
    /// sheet animation or a native window-manager modality flag.
    pub fn open_modal_child(&self, parent: impl Into<String>, key: impl Into<String>) -> bool {
        let parent = parent.into();
        let key = key.into();
        if parent.trim().is_empty() || key.trim().is_empty() || parent == key {
            return false;
        }
        (self.send)(WindowCommand::OpenModalChild { parent, key })
    }

    /// Open a newly created window at an explicit desktop position in physical
    /// pixels. If the key is already open, Ame focuses it and keeps its current
    /// position. Returns false when the key is empty or the request cannot be
    /// queued.
    pub fn open_at_physical(&self, key: impl Into<String>, x: i32, y: i32) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::OpenAtPhysical { key, x, y })
    }

    /// Move an already-open window to an explicit position in physical pixels.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn move_to_physical(&self, key: impl Into<String>, x: i32, y: i32) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::MoveToPhysical { key, x, y })
    }

    /// Resize and move an already-open window. `x`/`y` are physical desktop
    /// pixels; `width`/`height` are logical pixels converted with the window's
    /// scale factor and clamped to the selected monitor's area. Returns false
    /// when the key is empty, the size is invalid, or the request cannot be
    /// queued.
    pub fn set_window_bounds(
        &self,
        key: impl Into<String>,
        x: i32,
        y: i32,
        width: f64,
        height: f64,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return false;
        }
        (self.send)(WindowCommand::SetBounds {
            key,
            x,
            y,
            width,
            height,
        })
    }

    /// Recenter an already-open window on the monitor it is currently on. The
    /// event-loop side reads the live outer size and monitor work area, so
    /// this works after the user has moved the window. Returns false when the
    /// key is empty or the request cannot be applied.
    pub fn center(&self, key: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::Center { key })
    }

    /// Toggle borderless fullscreen on an open window.
    pub fn set_fullscreen(&self, key: impl Into<String>, fullscreen: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetFullscreen { key, fullscreen })
    }

    /// Maximize or restore an open window.
    pub fn set_maximized(&self, key: impl Into<String>, maximized: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetMaximized { key, maximized })
    }

    /// Minimize or restore an open window.
    pub fn set_minimized(&self, key: impl Into<String>, minimized: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetMinimized { key, minimized })
    }

    /// Update or clear the window/dock icon on an open window.
    pub fn set_icon(&self, key: impl Into<String>, icon: Option<crate::app::WindowIcon>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetIcon { key, icon })
    }

    /// Update or clear taskbar/dock progress for an open window.
    pub fn set_progress(
        &self,
        key: impl Into<String>,
        fraction: Option<f64>,
        state: TaskbarProgressState,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        let clamped = fraction
            .filter(|f| f.is_finite())
            .map(|f| f.clamp(0.0, 1.0));
        (self.send)(WindowCommand::SetProgress {
            key,
            fraction: clamped,
            state,
        })
    }

    /// Update or clear the dock/taskbar badge label for an open window.
    /// Empty or whitespace-only labels are normalized to `None` (cleared).
    pub fn set_badge_label(&self, key: impl Into<String>, label: Option<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        let normalized = label
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        (self.send)(WindowCommand::SetBadgeLabel {
            key,
            label: normalized,
        })
    }

    /// Associate or clear the document file path for a window's titlebar proxy
    /// icon and document path menu. Empty paths are normalized to `None`.
    pub fn set_represented_file(
        &self,
        key: impl Into<String>,
        path: Option<std::path::PathBuf>,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        let normalized = path.filter(|p| !p.as_os_str().is_empty());
        (self.send)(WindowCommand::SetRepresentedFile {
            key,
            path: normalized,
        })
    }

    /// Toggle always-on-top window level for the primary window (`REQ-665`).
    pub fn set_always_on_top(&self, always_on_top: bool) -> bool {
        self.set_window_always_on_top(PRIMARY_WINDOW_KEY, always_on_top)
    }

    /// Toggle always-on-top window level for a named window (`REQ-665`).
    pub fn set_window_always_on_top(&self, key: impl Into<String>, always_on_top: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetAlwaysOnTop { key, always_on_top })
    }

    /// Toggle whether pointer events hit a named window (`false` enables
    /// click-through for transparent HUDs and onboarding overlays).
    pub fn set_cursor_hittest(&self, key: impl Into<String>, hittest: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetCursorHittest { key, hittest })
    }

    /// Show or hide the mouse cursor over the primary window (#941).
    pub fn set_cursor_visible(&self, visible: bool) -> bool {
        self.set_window_cursor_visible(PRIMARY_WINDOW_KEY, visible)
    }

    /// Show or hide the mouse cursor over a named window (#941).
    pub fn set_window_cursor_visible(&self, key: impl Into<String>, visible: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetCursorVisible { key, visible })
    }

    /// Set or clear logical resize increments for the primary window (#938).
    /// Non-finite or non-positive increments are normalized to `None`.
    pub fn set_resize_increments(&self, increments: Option<(f32, f32)>) -> bool {
        self.set_window_resize_increments(PRIMARY_WINDOW_KEY, increments)
    }

    /// Set or clear logical resize increments for a named window (#938).
    /// Non-finite or non-positive increments are normalized to `None`.
    pub fn set_window_resize_increments(
        &self,
        key: impl Into<String>,
        increments: Option<(f32, f32)>,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        let normalized =
            increments.filter(|&(w, h)| w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0);
        (self.send)(WindowCommand::SetResizeIncrements {
            key,
            increments: normalized,
        })
    }

    /// Set enabled caption buttons (`CLOSE`, `MINIMIZE`, `MAXIMIZE`) on the
    /// primary window (#939).
    pub fn set_enabled_buttons(&self, buttons: winit::window::WindowButtons) -> bool {
        self.set_window_enabled_buttons(PRIMARY_WINDOW_KEY, buttons)
    }

    /// Set enabled caption buttons (`CLOSE`, `MINIMIZE`, `MAXIMIZE`) on a
    /// named window (#939).
    pub fn set_window_enabled_buttons(
        &self,
        key: impl Into<String>,
        buttons: winit::window::WindowButtons,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetEnabledButtons { key, buttons })
    }

    /// Hide or show the primary window's taskbar / window-switcher entry (#942).
    pub fn set_skip_taskbar(&self, skip: bool) -> bool {
        self.set_window_skip_taskbar(PRIMARY_WINDOW_KEY, skip)
    }

    /// Hide or show a named window's taskbar / window-switcher entry (#942).
    pub fn set_window_skip_taskbar(&self, key: impl Into<String>, skip: bool) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetSkipTaskbar { key, skip })
    }

    /// Request a window close. The target app's `on_close_requested` policy is
    /// respected, just as it is for a native close button.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn close(&self, key: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::Close(key))
    }

    /// Send an app-defined message to a managed window's `App::on_event` on
    /// the native event-loop thread. The receiver gets `AmeEvent::AppMessage`;
    /// the message is dropped if the target window has closed before delivery.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn send_to_window(&self, key: impl Into<String>, message: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SendMessage {
            key,
            message: message.into(),
        })
    }

    /// Return a sorted snapshot of keys for windows currently registered with
    /// the event loop. Updates arrive after queued open/close requests are
    /// processed; this query never blocks on the UI thread.
    pub fn open_window_keys(&self) -> Vec<String> {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .open_keys
            .clone()
    }

    /// Check whether a window key is present in the latest event-loop snapshot.
    pub fn is_open(&self, key: &str) -> bool {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .open_keys
            .binary_search_by(|open_key| open_key.as_str().cmp(key))
            .is_ok()
    }

    /// Return the key of the managed window most recently reported focused by
    /// the native event loop, if one is currently focused.
    pub fn focused_window_key(&self) -> Option<String> {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .focused_key
            .clone()
    }

    pub(crate) fn publish_open_keys(&self, keys: impl IntoIterator<Item = String>) {
        let mut keys = keys.into_iter().collect::<Vec<_>>();
        keys.sort();
        keys.dedup();
        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        if registry
            .focused_key
            .as_ref()
            .is_some_and(|focused| keys.binary_search(focused).is_err())
        {
            registry.focused_key = None;
        }
        registry.open_keys = keys;
    }

    pub(crate) fn publish_focused_key(&self, key: Option<String>) {
        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        registry.focused_key = key.filter(|key| registry.open_keys.binary_search(key).is_ok());
    }
}

#[cfg(test)]
#[path = "window_manager_tests.rs"]
mod tests;

#[path = "window_manager_platform.rs"]
mod platform_handles;
pub use platform_handles::{ChildViewBounds, EmbeddedChildView, PlatformWindowHandle};
