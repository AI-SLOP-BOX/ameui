//! Typed platform window handles and child-view embedding lifecycle (#107).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Typed platform parent-window handle so hosts do not need direct
/// `raw-window-handle` plumbing or `#[cfg(target_os = ...)]` boilerplate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformWindowHandle {
    X11Window(u64),
    WaylandSurface(usize),
    MacOSNSView(usize),
    WindowsHwnd(isize),
    Unsupported,
}

impl PlatformWindowHandle {
    /// Extracts the typed platform handle from a winit `Window`.
    pub fn from_winit_window(window: &Window) -> Self {
        let Ok(handle) = window.window_handle() else {
            return Self::Unsupported;
        };
        match handle.as_raw() {
            #[allow(clippy::useless_conversion)]
            RawWindowHandle::Xlib(h) => Self::X11Window(u64::from(h.window)),
            RawWindowHandle::Xcb(h) => Self::X11Window(u64::from(h.window.get())),
            RawWindowHandle::Wayland(h) => Self::WaylandSurface(h.surface.as_ptr() as usize),
            RawWindowHandle::AppKit(h) => Self::MacOSNSView(h.ns_view.as_ptr() as usize),
            RawWindowHandle::Win32(h) => Self::WindowsHwnd(h.hwnd.get()),
            _ => Self::Unsupported,
        }
    }

    /// Returns the numeric handle value (e.g. X11 Window XID, `NSView*` as
    /// usize, or `HWND` as u64), or `0` when unsupported.
    pub fn as_u64(self) -> u64 {
        match self {
            Self::X11Window(id) => id,
            Self::WaylandSurface(ptr) | Self::MacOSNSView(ptr) => ptr as u64,
            Self::WindowsHwnd(hwnd) => hwnd as u64,
            Self::Unsupported => 0,
        }
    }
}

/// Logical/physical bounds for an embedded native child view (e.g. VST3/ARA editor).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChildViewBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Bookkeeping record for a native child view embedded under a host window.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedChildView {
    pub id: u64,
    pub parent_key: String,
    pub parent_handle: PlatformWindowHandle,
    pub child_handle: PlatformWindowHandle,
    pub bounds: ChildViewBounds,
}

struct ChildViewRegistry {
    next_id: u64,
    views: HashMap<u64, EmbeddedChildView>,
}

fn child_views() -> &'static Mutex<ChildViewRegistry> {
    static REGISTRY: OnceLock<Mutex<ChildViewRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        Mutex::new(ChildViewRegistry {
            next_id: 1,
            views: HashMap::new(),
        })
    })
}

impl super::WindowManager {
    /// Returns the typed platform handle of the primary (`"main"`) window.
    pub fn primary_platform_handle() -> Option<PlatformWindowHandle> {
        Self::platform_handle(super::PRIMARY_WINDOW_KEY)
    }

    /// Returns the typed platform handle for a registered window key.
    pub fn platform_handle(key: &str) -> Option<PlatformWindowHandle> {
        Self::native_window(key).map(|w| PlatformWindowHandle::from_winit_window(&w))
    }

    /// Registers an embedded native child view under `parent_key`, returning its
    /// stable `EmbeddedChildView` descriptor (including the resolved parent handle).
    pub fn embed_child_view(
        parent_key: &str,
        child_handle: PlatformWindowHandle,
        bounds: ChildViewBounds,
    ) -> Option<EmbeddedChildView> {
        let parent_handle = Self::platform_handle(parent_key)?;
        let mut reg = child_views()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let id = reg.next_id;
        reg.next_id = reg.next_id.saturating_add(1);
        let entry = EmbeddedChildView {
            id,
            parent_key: parent_key.to_owned(),
            parent_handle,
            child_handle,
            bounds,
        };
        reg.views.insert(id, entry.clone());
        Some(entry)
    }

    /// Updates the bounds of a registered embedded child view.
    pub fn resize_child_view(id: u64, bounds: ChildViewBounds) -> bool {
        let mut reg = child_views()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(entry) = reg.views.get_mut(&id) {
            entry.bounds = bounds;
            true
        } else {
            false
        }
    }

    /// Destroys/unregisters an embedded child view by id.
    pub fn destroy_child_view(id: u64) -> Option<EmbeddedChildView> {
        child_views()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .views
            .remove(&id)
    }

    /// Lists all embedded child views attached to `parent_key`.
    pub fn child_views_for_window(parent_key: &str) -> Vec<EmbeddedChildView> {
        child_views()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .views
            .values()
            .filter(|v| v.parent_key == parent_key)
            .cloned()
            .collect()
    }

    /// Destroys all embedded child views belonging to `parent_key` (called on window close).
    pub fn destroy_child_views_for_window(parent_key: &str) -> Vec<EmbeddedChildView> {
        let mut reg = child_views()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let ids: Vec<u64> = reg
            .views
            .iter()
            .filter(|(_, v)| v.parent_key == parent_key)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(|id| reg.views.remove(&id))
            .collect()
    }
}
