//! `winit` window adapter wiring platform contracts to `winit::window::Window`.
//!
//! Connects:
//! - [`UserAttentionBackend`] (#928) -> `Window::request_user_attention`
//! - [`CursorHittestBackend`] (#914) -> `Window::set_cursor_hittest`
//! - `cursor_visibility` (#941) -> `Window::set_cursor_visible`
//! - `window_buttons` (#939) -> `Window::set_enabled_buttons`
//! - `resize_increments` (#938) -> `Window::set_resize_increments`
//! - `aspect_ratio` (#947) -> `Window::request_inner_size`
//! - `refresh_rate` (#932) -> `MonitorHandle::refresh_rate_millihertz`
//! - `window_placement` (#945) -> `outer_position` / `inner_size` / `is_maximized` / `set_*`
//! - `display_events` (#948) -> `Window::available_monitors` + `diff_displays`
//! - `titlebar_action` (#936) -> `set_maximized` / `is_maximized` / `set_minimized`
//! - [`WindowShadowBackend`] (#926) -> `WindowExtMacOS::set_has_shadow` / `WindowExtWindows::set_undecorated_shadow`
//! - `skip_taskbar` (#942) -> `WindowExtWindows::set_skip_taskbar`
//! - `window_opacity` (#917) -> `Window::set_transparent` / `WindowAttributes::with_transparent`
//! - `document_proxy` (#944) -> `Window::set_title` with dirty indicator
//! - `window_tabbing` (#951) -> `WindowAttributesExtMacOS::with_tabbing_identifier`
//! - [`ContentProtectionBackend`] (#871) -> `Window::set_content_protected`
//! - [`WindowBackdropBackend`] (#884) -> `Window::set_blur`

use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::monitor::MonitorHandle;
use winit::window::{
    UserAttentionType, Window, WindowAttributes, WindowButtons as WinitWindowButtons,
};

use super::aspect_ratio::AspectRatioLock;
use super::content_protection::ContentProtectionBackend;
use super::cursor_hittest::{CursorHittestBackend, CursorHittestError};
use super::cursor_visibility::{
    is_cursor_visible, notify_cursor_pointer_activity, notify_cursor_typing_activity,
    set_cursor_visible,
};
use super::display_events::{DisplayChangeEvent, DisplaySnapshot, diff_displays};
use super::document_proxy::set_document_edited;
use super::refresh_rate::{MonitorRefreshInfo, set_refresh_rate_millihertz};
use super::resize_increments::{ResizeIncrements, resize_increments, set_resize_increments};
use super::skip_taskbar::set_skip_taskbar;
use super::titlebar_action::{TitlebarDoubleClickAction, titlebar_double_click_action};
use super::user_attention::{UserAttentionBackend, UserAttentionError, UserAttentionLevel};
use super::window_backdrop::{WindowBackdrop, WindowBackdropBackend};
use super::window_buttons::{WindowButtons, enabled_window_buttons, set_window_buttons};
use super::window_opacity::WindowOpacityConfig;
use super::window_placement::{MonitorWorkArea, WindowPlacement};
use super::window_shadow::{WindowShadowBackend, WindowShadowError};
use super::window_tabbing::WindowTabbingConfig;

/// Adapter wrapping a borrowed `winit::window::Window`.
pub struct WinitWindowAdapter<'a> {
    window: &'a Window,
}

impl<'a> WinitWindowAdapter<'a> {
    /// Wraps an existing `winit::window::Window` reference and applies the
    /// currently tracked global window state so later windows are not skipped.
    #[must_use]
    pub fn new(window: &'a Window) -> Self {
        let adapter = Self { window };
        adapter.apply_tracked_state();
        adapter
    }

    fn apply_tracked_state(&self) {
        self.window.set_cursor_visible(is_cursor_visible());
        self.window
            .set_enabled_buttons(to_winit_buttons(enabled_window_buttons()));
        self.window
            .set_resize_increments(to_winit_resize_increments(resize_increments()));
        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::WindowExtWindows;
            self.window
                .set_skip_taskbar(super::skip_taskbar::skip_taskbar());
        }
    }

    /// Applies an optional visibility transition to `window`.
    pub fn apply_cursor_visibility(&self, next_visible: Option<bool>) {
        if let Some(visible) = next_visible {
            self.window.set_cursor_visible(visible);
        }
    }

    /// Updates global cursor visibility state and applies any transition to `window`.
    pub fn set_cursor_visible(&self, visible: bool) {
        self.apply_cursor_visibility(set_cursor_visible(visible));
    }

    /// Notifies typing activity and hides the cursor on `window` when enabled.
    pub fn on_typing_activity(&self) {
        self.apply_cursor_visibility(notify_cursor_typing_activity());
    }

    /// Notifies pointer movement and restores the cursor on `window` if hidden.
    pub fn on_pointer_activity(&self) {
        self.apply_cursor_visibility(notify_cursor_pointer_activity());
    }

    /// Updates global window-button flags and applies any change to `window`.
    pub fn set_enabled_buttons(&self, buttons: WindowButtons) {
        if let Some(next) = set_window_buttons(buttons) {
            self.window.set_enabled_buttons(to_winit_buttons(next));
        }
    }

    /// Updates global resize increments and applies any change to `window`.
    pub fn set_resize_increments(&self, increments: Option<ResizeIncrements>) {
        if let Some(next) = set_resize_increments(increments) {
            self.window
                .set_resize_increments(to_winit_resize_increments(next));
        }
    }

    /// Constrains the window's inner size to match `lock` (width-primary).
    pub fn apply_aspect_ratio_lock(&self, lock: AspectRatioLock) -> Option<(u32, u32)> {
        if lock.ratio().is_none() {
            return None;
        }
        let current = self.window.inner_size();
        let (target_w, target_h) = lock.constrain_width_primary(current.width, current.height);
        if (target_w, target_h) == (current.width, current.height) {
            return None;
        }
        let _ = self
            .window
            .request_inner_size(PhysicalSize::new(target_w, target_h));
        Some((target_w, target_h))
    }

    /// Reads the active monitor's refresh rate (mHz) — falling back to the
    /// primary monitor when `current_monitor()` is unavailable — and updates
    /// global pacing state (#932).
    pub fn sync_refresh_rate(&self) -> Option<Option<u32>> {
        let mhz = self
            .window
            .current_monitor()
            .or_else(|| self.window.primary_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz());
        set_refresh_rate_millihertz(mhz)
    }

    /// Returns the active monitor's refresh-rate snapshot, falling back to the
    /// primary monitor when `current_monitor()` is unavailable (#932).
    #[must_use]
    pub fn active_monitor_refresh_info(&self) -> Option<MonitorRefreshInfo> {
        let monitor = self
            .window
            .current_monitor()
            .or_else(|| self.window.primary_monitor())?;
        Some(monitor_refresh_info_from_monitor(&monitor))
    }

    /// Returns refresh-rate snapshots for all monitors visible to `window` (#932).
    #[must_use]
    pub fn monitor_refresh_info_list(&self) -> Vec<MonitorRefreshInfo> {
        self.window
            .available_monitors()
            .map(|monitor| monitor_refresh_info_from_monitor(&monitor))
            .collect()
    }

    /// Captures the current window geometry and monitor identifier.
    pub fn capture_window_placement(&self) -> Option<WindowPlacement> {
        let pos = self.window.outer_position().ok()?;
        let size = self.window.inner_size();
        let monitor_id = self.window.current_monitor().and_then(|m| m.name());
        Some(WindowPlacement {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: self.window.is_maximized(),
            monitor_id,
        })
    }

    /// Clamps `placement` to `work_area` and applies position, size, and maximize state.
    pub fn apply_window_placement(
        &self,
        placement: &WindowPlacement,
        work_area: MonitorWorkArea,
    ) -> WindowPlacement {
        let clamped = placement.clamp_to_work_area(work_area);
        self.window
            .set_outer_position(PhysicalPosition::new(clamped.x, clamped.y));
        let _ = self
            .window
            .request_inner_size(PhysicalSize::new(clamped.width, clamped.height));
        self.window.set_maximized(clamped.maximized);
        clamped
    }

    /// Captures snapshots for all monitors currently visible to `window`.
    pub fn display_snapshots(&self) -> Vec<DisplaySnapshot> {
        self.window
            .available_monitors()
            .enumerate()
            .map(|(index, monitor)| display_snapshot_from_monitor(index, &monitor))
            .collect()
    }

    /// Captures the current display topology and returns change events against `previous`.
    pub fn diff_display_topology(
        &self,
        previous: &[DisplaySnapshot],
    ) -> (Vec<DisplaySnapshot>, Vec<DisplayChangeEvent>) {
        let current = self.display_snapshots();
        let events = diff_displays(previous, &current);
        (current, events)
    }

    /// Executes the active OS titlebar double-click action on `window`.
    pub fn apply_titlebar_double_click(&self) {
        self.apply_titlebar_action(titlebar_double_click_action());
    }

    /// Executes an explicit [`TitlebarDoubleClickAction`] on `window`.
    pub fn apply_titlebar_action(&self, action: TitlebarDoubleClickAction) {
        match action {
            TitlebarDoubleClickAction::MaximizeOrZoom => {
                self.window.set_maximized(!self.window.is_maximized());
            }
            TitlebarDoubleClickAction::Minimize => {
                self.window.set_minimized(true);
            }
            TitlebarDoubleClickAction::None => {}
        }
    }

    /// Updates global `skip_taskbar` state and applies it to `window` on Windows.
    pub fn set_skip_taskbar(&self, skip: bool) {
        if let Some(next) = set_skip_taskbar(skip) {
            #[cfg(target_os = "windows")]
            {
                use winit::platform::windows::WindowExtWindows;
                self.window.set_skip_taskbar(next);
            }
            #[cfg(not(target_os = "windows"))]
            let _ = next;
        }
    }

    /// Applies runtime transparency (`transparent`) to `window`.
    pub fn set_transparent(&self, transparent: bool) {
        self.window.set_transparent(transparent);
    }

    /// Updates document dirty state and mirrors it into the window title.
    pub fn set_document_edited_with_title(&self, edited: bool, base_title: &str) {
        set_document_edited(edited);
        self.window
            .set_title(&format_dirty_window_title(base_title, edited));
    }
}

/// Applies [`WindowOpacityConfig`] transparency flag onto `WindowAttributes`.
#[must_use]
pub fn apply_opacity_attributes(
    attrs: WindowAttributes,
    config: WindowOpacityConfig,
) -> WindowAttributes {
    attrs.with_transparent(config.transparent)
}

/// Applies [`WindowTabbingConfig`] tabbing identifier onto `WindowAttributes` (macOS).
#[must_use]
pub fn apply_tabbing_attributes(
    attrs: WindowAttributes,
    config: &WindowTabbingConfig,
) -> WindowAttributes {
    #[cfg(target_os = "macos")]
    if let Some(id) = config.tabbing_identifier.as_deref() {
        use winit::platform::macos::WindowAttributesExtMacOS;
        return attrs.with_tabbing_identifier(id);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = config;
    attrs
}

/// Formats a window title with a leading dirty-dot marker when `edited` is true.
#[must_use]
pub fn format_dirty_window_title(base_title: &str, edited: bool) -> String {
    if edited {
        format!("• {base_title}")
    } else {
        base_title.to_owned()
    }
}

/// Converts a `winit` monitor handle into a [`MonitorRefreshInfo`] snapshot (#932).
#[must_use]
pub fn monitor_refresh_info_from_monitor(monitor: &MonitorHandle) -> MonitorRefreshInfo {
    MonitorRefreshInfo::new(monitor.name(), monitor.refresh_rate_millihertz())
}

/// Converts a `winit` monitor handle into a platform [`DisplaySnapshot`].
#[must_use]
pub fn display_snapshot_from_monitor(index: usize, monitor: &MonitorHandle) -> DisplaySnapshot {
    let origin = monitor.position();
    let size = monitor.size();
    let scale = monitor.scale_factor();
    let id = monitor
        .name()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("monitor-{index}"));
    let logical_w = if scale > 0.0 && scale.is_finite() {
        (size.width as f64 / scale).round() as u32
    } else {
        size.width
    };
    let logical_h = if scale > 0.0 && scale.is_finite() {
        (size.height as f64 / scale).round() as u32
    } else {
        size.height
    };
    let logical_x = if scale > 0.0 && scale.is_finite() {
        (f64::from(origin.x) / scale).round() as i32
    } else {
        origin.x
    };
    let logical_y = if scale > 0.0 && scale.is_finite() {
        (f64::from(origin.y) / scale).round() as i32
    } else {
        origin.y
    };
    DisplaySnapshot {
        id,
        origin_x: logical_x,
        origin_y: logical_y,
        width: logical_w,
        height: logical_h,
        scale_factor: scale as f32,
    }
}

/// Converts a platform [`UserAttentionLevel`] into a `winit` attention request.
#[must_use]
pub const fn to_winit_attention_type(level: UserAttentionLevel) -> Option<UserAttentionType> {
    match level {
        UserAttentionLevel::None => None,
        UserAttentionLevel::Informational => Some(UserAttentionType::Informational),
        UserAttentionLevel::Critical => Some(UserAttentionType::Critical),
    }
}

/// Converts platform [`WindowButtons`] bitflags into `winit::window::WindowButtons`.
#[must_use]
pub fn to_winit_buttons(buttons: WindowButtons) -> WinitWindowButtons {
    let mut out = WinitWindowButtons::empty();
    if buttons.contains(WindowButtons::CLOSE) {
        out |= WinitWindowButtons::CLOSE;
    }
    if buttons.contains(WindowButtons::MINIMIZE) {
        out |= WinitWindowButtons::MINIMIZE;
    }
    if buttons.contains(WindowButtons::MAXIMIZE) {
        out |= WinitWindowButtons::MAXIMIZE;
    }
    out
}

/// Converts optional platform [`ResizeIncrements`] into a `winit` logical size.
#[must_use]
pub fn to_winit_resize_increments(
    increments: Option<ResizeIncrements>,
) -> Option<LogicalSize<f32>> {
    increments.map(|inc| LogicalSize::new(inc.width, inc.height))
}

impl UserAttentionBackend for WinitWindowAdapter<'_> {
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError> {
        self.window
            .request_user_attention(to_winit_attention_type(level));
        Ok(())
    }
}

impl WindowBackdropBackend for WinitWindowAdapter<'_> {
    fn apply_backdrop(&self, backdrop: WindowBackdrop) -> Result<(), String> {
        let allow_blur =
            backdrop.is_translucent() && !crate::platform::prefers_reduced_transparency();
        self.window.set_blur(allow_blur);
        Ok(())
    }
}

impl ContentProtectionBackend for WinitWindowAdapter<'_> {
    fn set_content_protected(&self, protected: bool) -> Result<(), String> {
        self.window.set_content_protected(protected);
        Ok(())
    }
}

impl CursorHittestBackend for WinitWindowAdapter<'_> {
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
        self.window
            .set_cursor_hittest(!ignore)
            .map_err(|err| CursorHittestError::Backend(err.to_string()))
    }
}

impl WindowShadowBackend for WinitWindowAdapter<'_> {
    fn set_has_shadow(&self, has_shadow: bool) -> Result<(), WindowShadowError> {
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowExtMacOS;
            self.window.set_has_shadow(has_shadow);
            return Ok(());
        }
        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::WindowExtWindows;
            self.window.set_undecorated_shadow(has_shadow);
            return Ok(());
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = has_shadow;
            Err(WindowShadowError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_user_attention_levels_to_winit_types() {
        assert_eq!(to_winit_attention_type(UserAttentionLevel::None), None);
        assert_eq!(
            to_winit_attention_type(UserAttentionLevel::Informational),
            Some(UserAttentionType::Informational)
        );
        assert_eq!(
            to_winit_attention_type(UserAttentionLevel::Critical),
            Some(UserAttentionType::Critical)
        );
    }

    #[test]
    fn maps_window_buttons_and_resize_increments() {
        let dialog = WindowButtons::CLOSE.union(WindowButtons::MINIMIZE);
        let mapped = to_winit_buttons(dialog);
        assert!(mapped.contains(WinitWindowButtons::CLOSE));
        assert!(mapped.contains(WinitWindowButtons::MINIMIZE));
        assert!(!mapped.contains(WinitWindowButtons::MAXIMIZE));

        let inc = ResizeIncrements::new(9.0, 18.0);
        assert_eq!(
            to_winit_resize_increments(inc),
            Some(LogicalSize::new(9.0, 18.0))
        );
        assert_eq!(to_winit_resize_increments(None), None);
    }

    #[test]
    fn formats_dirty_document_window_title() {
        assert_eq!(format_dirty_window_title("notes.ame", false), "notes.ame");
        assert_eq!(format_dirty_window_title("notes.ame", true), "• notes.ame");
    }
}
