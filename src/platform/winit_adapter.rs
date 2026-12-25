//! `winit` window adapter wiring platform contracts to `winit::window::Window`.
//!
//! Connects:
//! - [`UserAttentionBackend`] (#928) -> `Window::request_user_attention`
//! - [`CursorHittestBackend`] (#914) -> `Window::set_cursor_hittest`
//! - `cursor_visibility` (#941) -> `Window::set_cursor_visible`

use winit::window::{UserAttentionType, Window};

use super::cursor_hittest::{CursorHittestBackend, CursorHittestError};
use super::cursor_visibility::{
    notify_cursor_pointer_activity, notify_cursor_typing_activity, set_cursor_visible,
};
use super::user_attention::{UserAttentionBackend, UserAttentionError, UserAttentionLevel};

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
}
