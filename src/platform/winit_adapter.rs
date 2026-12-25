//! `winit` window adapter wiring platform contracts to `winit::window::Window`.
//!
//! Connects:
//! - [`UserAttentionBackend`] (#928) -> `Window::request_user_attention`
//! - [`CursorHittestBackend`] (#914) -> `Window::set_cursor_hittest`
//! - `cursor_visibility` (#941) -> `Window::set_cursor_visible`
//! - `window_buttons` (#939) -> `Window::set_enabled_buttons`
//! - `resize_increments` (#938) -> `Window::set_resize_increments`
//! - `aspect_ratio` (#947) -> `Window::request_inner_size`

use winit::dpi::{LogicalSize, PhysicalSize};
use winit::window::{UserAttentionType, Window, WindowButtons as WinitWindowButtons};

use super::aspect_ratio::AspectRatioLock;
use super::cursor_hittest::{CursorHittestBackend, CursorHittestError};
use super::cursor_visibility::{
    notify_cursor_pointer_activity, notify_cursor_typing_activity, set_cursor_visible,
};
use super::resize_increments::{ResizeIncrements, set_resize_increments};
use super::user_attention::{UserAttentionBackend, UserAttentionError, UserAttentionLevel};
use super::window_buttons::{WindowButtons, set_window_buttons};

/// Adapter wrapping a borrowed `winit::window::Window`.
pub struct WinitWindowAdapter<'a> {
    window: &'a Window,
}

impl<'a> WinitWindowAdapter<'a> {
    /// Wraps an existing `winit::window::Window` reference.
    #[must_use]
    pub const fn new(window: &'a Window) -> Self {
        Self { window }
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
pub fn to_winit_resize_increments(increments: Option<ResizeIncrements>) -> Option<LogicalSize<f32>> {
    increments.map(|inc| LogicalSize::new(inc.width, inc.height))
}

impl UserAttentionBackend for WinitWindowAdapter<'_> {
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError> {
        self.window
            .request_user_attention(to_winit_attention_type(level));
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
}
