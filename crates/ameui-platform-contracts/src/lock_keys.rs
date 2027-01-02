//! Keyboard lock-key state reporting (`CapsLock` / `NumLock` / `ScrollLock`) (#950).
//!
//! Password inputs can query [`lock_key_state`] to show a Caps Lock warning,
//! and spreadsheet/CAD views can inspect NumLock and ScrollLock without
//! waiting for a keypress event.

use std::sync::RwLock;

/// Snapshot of the host keyboard's toggle/lock keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LockKeyState {
    /// Whether Caps Lock is currently active.
    pub caps_lock: bool,
    /// Whether Num Lock is currently active.
    pub num_lock: bool,
    /// Whether Scroll Lock is currently active.
    pub scroll_lock: bool,
}

impl LockKeyState {
    /// All lock keys inactive.
    pub const fn none() -> Self {
        Self {
            caps_lock: false,
            num_lock: false,
            scroll_lock: false,
        }
    }

    /// Returns `true` when any lock key is active.
    pub const fn any(self) -> bool {
        self.caps_lock || self.num_lock || self.scroll_lock
    }
}

static LOCK_KEY_STATE: RwLock<LockKeyState> = RwLock::new(LockKeyState::none());

/// Returns the most recently reported lock-key state.
pub fn lock_key_state() -> LockKeyState {
    LOCK_KEY_STATE
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Returns `true` when Caps Lock is currently active.
pub fn caps_lock_active() -> bool {
    lock_key_state().caps_lock
}

/// Updates the host-reported lock-key state.
///
/// Returns `Some(new_state)` if any flag changed, or `None` if unchanged.
pub fn set_lock_key_state(state: LockKeyState) -> Option<LockKeyState> {
    let mut guard = LOCK_KEY_STATE.write().ok()?;
    if *guard == state {
        return None;
    }
    *guard = state;
    Some(state)
}

/// Clears all lock-key flags back to inactive.
pub fn clear_lock_key_state() {
    if let Ok(mut guard) = LOCK_KEY_STATE.write() {
        *guard = LockKeyState::none();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn lock_key_state_updates_and_reports_changes() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_lock_key_state();
        assert!(!lock_key_state().any());
        assert!(!caps_lock_active());
        assert!(set_lock_key_state(LockKeyState::none()).is_none());

        let caps_only = LockKeyState {
            caps_lock: true,
            num_lock: false,
            scroll_lock: false,
        };
        assert_eq!(set_lock_key_state(caps_only), Some(caps_only));
        assert!(caps_lock_active());
        assert!(lock_key_state().any());
        assert!(set_lock_key_state(caps_only).is_none());

        let num_and_scroll = LockKeyState {
            caps_lock: false,
            num_lock: true,
            scroll_lock: true,
        };
        assert_eq!(set_lock_key_state(num_and_scroll), Some(num_and_scroll));
        assert!(!caps_lock_active());
        assert!(lock_key_state().num_lock);
        assert!(lock_key_state().scroll_lock);

        clear_lock_key_state();
    }
}
