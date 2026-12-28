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

impl KeyboardLayoutInfo {
    /// Returns `true` if a non-empty layout identifier is currently known.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.identifier
            .as_deref()
            .is_some_and(|id| !id.is_empty())
    }

    /// Returns `true` when `self.revision` is newer than `seen_revision`.
    #[must_use]
    pub const fn has_changed_since(&self, seen_revision: u64) -> bool {
        self.revision > seen_revision
    }

    /// Returns a compact display segment (e.g. `"com.apple.keylayout.US"` -> `"US"`).
    #[must_use]
    pub fn short_name(&self) -> Option<&str> {
        let id = self.identifier.as_deref().filter(|id| !id.is_empty())?;
        id.rsplit('.')
            .next()
            .filter(|part| !part.is_empty())
            .or(Some(id))
    }

    /// Returns `true` when `candidate` matches the active identifier (ASCII case-insensitive).
    #[must_use]
    pub fn matches_identifier(&self, candidate: &str) -> bool {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.identifier
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(trimmed))
    }
}

/// Normalizes a raw host layout identifier by trimming whitespace and NUL bytes.
#[must_use]
pub fn normalize_layout_identifier(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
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
    let normalized = identifier.and_then(normalize_layout_identifier);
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
    fn empty_identifier_is_not_known() {
        let empty = KeyboardLayoutInfo {
            identifier: Some(String::new()),
            revision: 0,
        };
        assert!(!empty.is_known());
        assert_eq!(empty.short_name(), None);
    }

    #[test]
    fn keyboard_layout_normalizes_and_bumps_revision_on_change() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_keyboard_layout();
        let initial = current_keyboard_layout();
        assert_eq!(initial.identifier, None);
        assert_eq!(initial.revision, 0);
        assert!(!initial.is_known());
        assert!(!initial.has_changed_since(0));
        assert!(set_current_keyboard_layout(Some("   ")).is_none());
        assert!(set_current_keyboard_layout(Some("\0  \0")).is_none());

        let first = set_current_keyboard_layout(Some(" ja-JIS\0 ")).expect("should change");
        assert_eq!(first.identifier.as_deref(), Some("ja-JIS"));
        assert_eq!(first.revision, 1);
        assert!(first.is_known());
        assert!(first.has_changed_since(0));
        assert!(!first.has_changed_since(1));
        assert!(first.matches_identifier("JA-jis"));
        assert!(!first.matches_identifier("  "));

        assert!(set_current_keyboard_layout(Some("ja-JIS")).is_none());

        let second =
            set_current_keyboard_layout(Some("com.apple.keylayout.US")).expect("should change");
        assert_eq!(second.identifier.as_deref(), Some("com.apple.keylayout.US"));
        assert_eq!(second.short_name(), Some("US"));
        assert_eq!(second.revision, 2);

        clear_current_keyboard_layout();
    }
}
