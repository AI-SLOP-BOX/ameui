//! Mouse cursor visibility and hide-while-typing policy (#941).
//!
//! Fullscreen video players, kiosks, and distraction-free editors can hide
//! the cursor during playback or typing and restore it automatically on
//! pointer motion.

use std::sync::RwLock;

/// Current cursor visibility policy and state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorVisibilityState {
    pub visible: bool,
    pub hide_while_typing: bool,
}

impl Default for CursorVisibilityState {
    fn default() -> Self {
        Self {
            visible: true,
            hide_while_typing: false,
        }
    }
}

static CURSOR_VISIBILITY: RwLock<CursorVisibilityState> = RwLock::new(CursorVisibilityState {
    visible: true,
    hide_while_typing: false,
});

/// Returns the current cursor visibility state snapshot.
pub fn cursor_visibility_state() -> CursorVisibilityState {
    CURSOR_VISIBILITY
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Returns whether the cursor is currently requested to be visible.
pub fn is_cursor_visible() -> bool {
    cursor_visibility_state().visible
}

/// Sets explicit cursor visibility, returning `Some(visible)` on change.
pub fn set_cursor_visible(visible: bool) -> Option<bool> {
    let mut guard = CURSOR_VISIBILITY.write().ok()?;
    if guard.visible == visible {
        return None;
    }
    guard.visible = visible;
    Some(visible)
}

/// Enables or disables automatic cursor hiding while typing.
pub fn set_hide_cursor_while_typing(enabled: bool) {
    if let Ok(mut guard) = CURSOR_VISIBILITY.write() {
        guard.hide_while_typing = enabled;
    }
}

/// Notifies the tracker of text input, hiding the cursor when `hide_while_typing`
/// is enabled. Returns `Some(false)` if visibility changed.
pub fn notify_cursor_typing_activity() -> Option<bool> {
    let mut guard = CURSOR_VISIBILITY.write().ok()?;
    if guard.hide_while_typing && guard.visible {
        guard.visible = false;
        Some(false)
    } else {
        None
    }
}

/// Notifies the tracker of pointer movement, restoring visibility if hidden.
pub fn notify_cursor_pointer_activity() -> Option<bool> {
    set_cursor_visible(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn hides_on_typing_and_restores_on_pointer_motion() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_hide_cursor_while_typing(false);
        let _ = set_cursor_visible(true);
        assert!(is_cursor_visible());
        assert_eq!(notify_cursor_typing_activity(), None);

        set_hide_cursor_while_typing(true);
        assert_eq!(notify_cursor_typing_activity(), Some(false));
        assert!(!is_cursor_visible());
        assert_eq!(notify_cursor_typing_activity(), None);

        assert_eq!(notify_cursor_pointer_activity(), Some(true));
        assert!(is_cursor_visible());
        set_hide_cursor_while_typing(false);
    }
}
