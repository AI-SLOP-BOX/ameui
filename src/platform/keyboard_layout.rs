//! Active OS keyboard layout query and change revision (#949).
//!
//! Shortcut cheat-sheets, games, and code editors can inspect the active
//! keyboard layout identifier (e.g. `en-US`, `fr-AZERTY`, `ja-JIS`, `dvorak`)
//! and detect live layout switches via the monotonically increasing `revision`.

use std::sync::RwLock;

/// Snapshot of the active OS keyboard layout.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyboardLayoutInfo {
    /// Host-reported layout identifier (e.g. `"com.apple.keylayout.US"` or `"us"`).
    pub identifier: Option<String>,
    /// Monotonically increasing revision bumped whenever `identifier` changes.
    pub revision: u64,
}

static KEYBOARD_LAYOUT: RwLock<KeyboardLayoutInfo> = RwLock::new(KeyboardLayoutInfo {
    identifier: None,
    revision: 0,
});

/// Returns the current keyboard layout snapshot.
pub fn current_keyboard_layout() -> KeyboardLayoutInfo {
    KEYBOARD_LAYOUT
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Updates the host-reported keyboard layout identifier.
///
/// Empty/whitespace-only identifiers normalize to `None`. Returns
/// `Some(new_info)` when the identifier changed, or `None` if unchanged.
pub fn set_current_keyboard_layout(identifier: Option<&str>) -> Option<KeyboardLayoutInfo> {
    let normalized = identifier
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let mut guard = KEYBOARD_LAYOUT.write().ok()?;
    if guard.identifier == normalized {
        return None;
    }
    guard.identifier = normalized;
    guard.revision = guard.revision.saturating_add(1);
    Some(guard.clone())
}

/// Resets the stored keyboard layout back to `None` (`revision = 0`).
pub fn clear_current_keyboard_layout() {
    if let Ok(mut guard) = KEYBOARD_LAYOUT.write() {
        *guard = KeyboardLayoutInfo::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn keyboard_layout_normalizes_and_bumps_revision_on_change() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_keyboard_layout();
        assert_eq!(current_keyboard_layout().identifier, None);
        assert_eq!(current_keyboard_layout().revision, 0);
        assert!(set_current_keyboard_layout(Some("   ")).is_none());

        let first = set_current_keyboard_layout(Some(" ja-JIS ")).expect("should change");
        assert_eq!(first.identifier.as_deref(), Some("ja-JIS"));
        assert_eq!(first.revision, 1);

        assert!(set_current_keyboard_layout(Some("ja-JIS")).is_none());

        let second = set_current_keyboard_layout(Some("en-US")).expect("should change");
        assert_eq!(second.identifier.as_deref(), Some("en-US"));
        assert_eq!(second.revision, 2);

        clear_current_keyboard_layout();
    }
}
