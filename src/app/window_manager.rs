use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, RwLock},
};
use winit::{dpi::PhysicalPosition, window::Window};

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
pub fn center_position(
    window_w: u32,
    window_h: u32,
    monitor_w: u32,
    monitor_h: u32,
) -> (i32, i32) {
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
            window.set_outer_position(PhysicalPosition::new(*x, *y));
            true
        }
        WindowCommand::Center { .. } => {
            let Some(monitor) = window.current_monitor().or_else(|| window.primary_monitor()) else {
                return false;
            };
            let origin = monitor.position();
            let area = monitor.size();
            let outer = window.outer_size();
            let (x, y) = center_position_in(
                origin.x, origin.y, area.width, area.height, outer.width, outer.height,
            );
            window.set_outer_position(PhysicalPosition::new(x, y));
            true
        }
        WindowCommand::SetFullscreen { fullscreen, .. } => {
            window.set_fullscreen(
                fullscreen.then_some(winit::window::Fullscreen::Borderless(None)),
            );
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
        WindowCommand::SetProgress { .. } => true,
        WindowCommand::SetAlwaysOnTop { always_on_top, .. } => {
            window.set_window_level(if *always_on_top {
                winit::window::WindowLevel::AlwaysOnTop
            } else {
                winit::window::WindowLevel::Normal
            });
            true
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
        WindowCommand::SetAlwaysOnTop { key, always_on_top } => (
            key.clone(),
            format!("SetAlwaysOnTop {key} -> {always_on_top}"),
        ),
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
    OpenModalChild { parent: String, key: String },
    OpenAtPhysical { key: String, x: i32, y: i32 },
    /// Move an already-open window to an explicit physical desktop position.
    /// Unlike `OpenAtPhysical`, this never opens or focuses a window.
    MoveToPhysical { key: String, x: i32, y: i32 },
    /// Recenter an already-open window on the monitor it is currently on.
    /// The event-loop side queries the real outer size and monitor work area,
    /// so client-side decoration insets and scale factors are handled there.
    Center { key: String },
    /// Toggle borderless fullscreen on an open window.
    SetFullscreen { key: String, fullscreen: bool },
    /// Maximize or restore an open window.
    SetMaximized { key: String, maximized: bool },
    /// Minimize or restore an open window.
    SetMinimized { key: String, minimized: bool },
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
    /// Toggle runtime always-on-top window level (`REQ-665`).
    SetAlwaysOnTop { key: String, always_on_top: bool },
    Close(String),
    SendMessage { key: String, message: String },
    InvalidateCanvas(String),
    RefreshNativeMenus,
}

// `new` and the registry publishers are driven by the managed multi-window
// runtime; single-window hosts construct WindowManager through that group.
#[allow(dead_code)]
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
        let clamped = fraction.filter(|f| f.is_finite()).map(|f| f.clamp(0.0, 1.0));
        (self.send)(WindowCommand::SetProgress {
            key,
            fraction: clamped,
            state,
        })
    }

    /// Toggle always-on-top window level for the primary window (`REQ-665`).
    pub fn set_always_on_top(&self, always_on_top: bool) -> bool {
        self.set_window_always_on_top(PRIMARY_WINDOW_KEY, always_on_top)
    }

    /// Toggle always-on-top window level for a named window (`REQ-665`).
    pub fn set_window_always_on_top(
        &self,
        key: impl Into<String>,
        always_on_top: bool,
    ) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SetAlwaysOnTop { key, always_on_top })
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
mod window_manager_tests {
    use super::{
        PRIMARY_WINDOW_KEY, WindowCommand, WindowManager, center_position, center_position_in,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn manager_queues_window_open_close_and_message_requests() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let target = Arc::clone(&commands);
        let manager = WindowManager::new(move |command| {
            target.lock().unwrap().push(command);
            true
        });

        assert!(!manager.open("  "));
        assert!(!manager.close(""));
        assert!(!manager.open_at_physical(" ", 10, 20));
        assert!(manager.open("inspector"));
        assert!(!manager.open_modal_child("main", "main"));
        assert!(manager.open_modal_child("main", "confirm"));
        assert!(manager.open_at_physical("floating", 640, 240));
        assert!(manager.close("inspector"));
        assert!(!manager.send_to_window("", "refresh"));
        assert!(manager.send_to_window("inspector", "dock.layout.updated"));
        let commands = commands.lock().unwrap();
        assert!(matches!(&commands[0], WindowCommand::Open(key) if key == "inspector"));
        assert!(
            matches!(&commands[1], WindowCommand::OpenModalChild { parent, key }
            if parent == "main" && key == "confirm")
        );
        assert!(
            matches!(&commands[2], WindowCommand::OpenAtPhysical { key, x: 640, y: 240 }
            if key == "floating")
        );
        assert!(matches!(&commands[3], WindowCommand::Close(key) if key == "inspector"));
        assert!(
            matches!(&commands[4], WindowCommand::SendMessage { key, message }
            if key == "inspector" && message == "dock.layout.updated")
        );
    }

    #[test]
    fn manager_emits_explicit_move_and_center_commands() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let target = Arc::clone(&commands);
        let manager = WindowManager::new(move |command| {
            target.lock().unwrap().push(command);
            true
        });

        assert!(!manager.move_to_physical(" ", 1, 2));
        assert!(!manager.center(""));
        assert!(manager.move_to_physical("floating", 120, 80));
        assert!(manager.center(PRIMARY_WINDOW_KEY));
        let commands = commands.lock().unwrap();
        assert_eq!(commands.len(), 2);
        assert!(
            matches!(&commands[0], WindowCommand::MoveToPhysical { key, x: 120, y: 80 }
            if key == "floating")
        );
        assert!(matches!(&commands[1], WindowCommand::Center { key } if key == PRIMARY_WINDOW_KEY));
    }

    #[test]
    fn center_position_centers_and_clamps_without_a_gui() {
        assert_eq!(center_position(400, 300, 1000, 800), (300, 250));
        // Odd spare space floors rather than overflowing the far edge.
        assert_eq!(center_position(401, 301, 1000, 801), (299, 250));
        // Oversized windows collapse to the origin instead of going negative.
        assert_eq!(center_position(1200, 900, 800, 600), (0, 0));
        assert_eq!(center_position(0, 0, 0, 0), (0, 0));
        assert_eq!(center_position(0, 0, 100, 100), (50, 50));
    }

    #[test]
    fn center_position_in_honors_multi_monitor_origins() {
        assert_eq!(center_position_in(100, 50, 900, 700, 300, 200), (400, 300));
        // A monitor to the left of the primary one has a negative origin.
        assert_eq!(
            center_position_in(-1920, 0, 1920, 1080, 960, 540),
            (-1440, 270)
        );
        // Clamping still applies relative to that monitor's origin.
        assert_eq!(
            center_position_in(-1920, -200, 1920, 1080, 2400, 1200),
            (-1920, -200)
        );
    }

    #[test]
    fn manager_publishes_a_sorted_snapshot_of_open_window_keys() {
        let manager = WindowManager::new(|_| true);
        manager.publish_open_keys([
            "inspector".to_owned(),
            "main".to_owned(),
            "inspector".to_owned(),
        ]);
        assert_eq!(manager.open_window_keys(), ["inspector", "main"]);
        assert!(manager.is_open("main"));
        assert!(!manager.is_open("missing"));
        manager.publish_focused_key(Some("main".to_owned()));
        assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

        manager.publish_open_keys(["main".to_owned()]);
        assert!(!manager.is_open("inspector"));
        assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

        manager.publish_open_keys(["inspector".to_owned()]);
        assert!(manager.is_open("inspector"));
        assert_eq!(
            manager.focused_window_key(),
            None,
            "closing the focused window must not leave a stale focus key"
        );
        manager.publish_focused_key(Some("missing".to_owned()));
        assert_eq!(manager.focused_window_key(), None);

        manager.publish_open_keys([]);
        assert_eq!(manager.focused_window_key(), None);
    }

    #[test]
    fn manager_emits_fullscreen_maximize_and_minimize_commands() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let target = Arc::clone(&commands);
        let manager = WindowManager::new(move |command| {
            target.lock().unwrap().push(command);
            true
        });

        assert!(!manager.set_fullscreen(" ", true));
        assert!(!manager.set_maximized("", true));
        assert!(!manager.set_minimized("  ", true));
        assert!(manager.set_fullscreen(PRIMARY_WINDOW_KEY, true));
        assert!(manager.set_maximized(PRIMARY_WINDOW_KEY, true));
        assert!(manager.set_minimized(PRIMARY_WINDOW_KEY, false));

        let commands = commands.lock().unwrap();
        assert_eq!(commands.len(), 3);
        assert!(matches!(
            &commands[0],
            WindowCommand::SetFullscreen { key, fullscreen: true } if key == PRIMARY_WINDOW_KEY
        ));
        assert!(matches!(
            &commands[1],
            WindowCommand::SetMaximized { key, maximized: true } if key == PRIMARY_WINDOW_KEY
        ));
        assert!(matches!(
            &commands[2],
            WindowCommand::SetMinimized { key, minimized: false } if key == PRIMARY_WINDOW_KEY
        ));
    }

    #[test]
    fn manager_emits_icon_and_progress_commands_with_clamped_fraction() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let target = Arc::clone(&commands);
        let manager = WindowManager::new(move |command| {
            target.lock().unwrap().push(command);
            true
        });

        let icon = crate::app::WindowIcon::new(vec![255, 0, 0, 255], 1, 1).expect("1x1 icon");
        assert!(manager.set_icon(PRIMARY_WINDOW_KEY, Some(icon.clone())));
        assert!(manager.set_progress(
            PRIMARY_WINDOW_KEY,
            Some(1.5),
            super::TaskbarProgressState::Normal
        ));
        assert!(manager.set_progress(
            PRIMARY_WINDOW_KEY,
            None,
            super::TaskbarProgressState::None
        ));

        let commands = commands.lock().unwrap();
        assert_eq!(commands.len(), 3);
        assert!(matches!(
            &commands[0],
            WindowCommand::SetIcon { key, icon: Some(i) } if key == PRIMARY_WINDOW_KEY && i == &icon
        ));
        assert!(matches!(
            &commands[1],
            WindowCommand::SetProgress { key, fraction: Some(f), state: super::TaskbarProgressState::Normal }
                if key == PRIMARY_WINDOW_KEY && (*f - 1.0).abs() < 1e-9
        ));
        assert!(matches!(
            &commands[2],
            WindowCommand::SetProgress { key, fraction: None, state: super::TaskbarProgressState::None }
                if key == PRIMARY_WINDOW_KEY
        ));
    }

    #[test]
    fn set_always_on_top_emits_window_command() {
        let commands = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&commands);
        let manager = WindowManager::new(move |cmd| {
            sink.lock().unwrap().push(cmd);
            true
        });
        assert!(manager.set_always_on_top(true));
        assert!(manager.set_window_always_on_top("pip", false));
        let recorded = commands.lock().unwrap();
        assert!(matches!(
            &recorded[0],
            WindowCommand::SetAlwaysOnTop { key, always_on_top: true } if key == PRIMARY_WINDOW_KEY
        ));
        assert!(matches!(
            &recorded[1],
            WindowCommand::SetAlwaysOnTop { key, always_on_top: false } if key == "pip"
        ));
    }
}

#[path = "window_manager_platform.rs"]
mod platform_handles;
pub use platform_handles::{ChildViewBounds, EmbeddedChildView, PlatformWindowHandle};
