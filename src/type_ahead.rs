//! Type-ahead selection for virtual lists and icon grids (REQ-526).
//!
//! Typing consecutive printable keys while a selection group has focus should
//! jump focus to the first row whose label starts with the accumulated prefix.
//! This module holds only the pure, deterministic slice: an in-memory prefix
//! buffer with a timeout and a first-match prefix lookup. It knows nothing
//! about key events, focus metadata, or timers, so it is headless-testable.
//!
//! Callers feed one `char` at a time with a caller-supplied [`Instant`]; the
//! buffer clears when two keystrokes are further apart than
//! [`TYPE_AHEAD_TIMEOUT`]. [`prefix_match`] walks items in declaration order
//! and returns the *first* label starting with the prefix (not a "best" or
//! last match), which is what a file manager's type-ahead is expected to do.
//!
//! Wiring status: `WidgetRenderer::type_ahead_selection_focus` feeds this
//! helper from selection keyboard dispatch. The row's stable key is used as
//! the label proxy because focus metadata carries no separate label; hosts
//! whose keys differ from displayed labels would need an explicit label map.

use crate::wasm_time::Instant;
use std::time::Duration;

/// Gap after which consecutive keystrokes start a fresh prefix.
pub(crate) const TYPE_AHEAD_TIMEOUT: Duration = Duration::from_millis(1000);

/// Accumulated prefix and the timestamp of the last accepted keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeAhead {
    buffer: String,
    last: Option<Instant>,
}

impl Default for TypeAhead {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeAhead {
    /// Creates an empty buffer.
    pub(crate) fn new() -> Self {
        Self {
            buffer: String::new(),
            last: None,
        }
    }

    /// The current prefix.
    pub(crate) fn prefix(&self) -> &str {
        &self.buffer
    }

    /// Clears the prefix and forgets the last keystroke.
    pub(crate) fn reset(&mut self) {
        self.buffer.clear();
        self.last = None;
    }

    /// Feeds one printable character and returns the resulting prefix.
    ///
    /// A gap of at least [`TYPE_AHEAD_TIMEOUT`] resets the buffer before the
    /// new character is appended. Control characters are ignored (they never
    /// join the prefix and never refresh the timeout).
    pub(crate) fn push(&mut self, ch: char, now: Instant) -> &str {
        if ch.is_control() {
            return &self.buffer;
        }
        let expired = self
            .last
            .and_then(|last| now.checked_duration_since(last))
            .is_some_and(|elapsed| elapsed >= TYPE_AHEAD_TIMEOUT);
        if expired {
            self.buffer.clear();
        }
        self.buffer.push(ch);
        self.last = Some(now);
        &self.buffer
    }
}

/// Returns the first item whose label case-insensitively starts with `prefix`.
///
/// Items are consumed in order, so the first matching item wins even when a
/// later item is a longer or more exact match. An empty prefix never matches:
/// typing nothing must not move focus.
pub(crate) fn prefix_match<I, K, L>(items: I, prefix: &str) -> Option<K>
where
    I: IntoIterator<Item = (K, L)>,
    L: AsRef<str>,
{
    if prefix.is_empty() {
        return None;
    }
    let needle: String = prefix.chars().flat_map(char::to_lowercase).collect();
    items.into_iter().find_map(|(key, label)| {
        let hay: String = label
            .as_ref()
            .chars()
            .flat_map(char::to_lowercase)
            .collect();
        hay.starts_with(&needle).then_some(key)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn consecutive_keys_accumulate_into_one_prefix() {
        let start = Instant::now();
        let mut input = TypeAhead::new();
        assert_eq!(input.push('r', start), "r");
        assert_eq!(input.push('e', start + Duration::from_millis(80)), "re");
        assert_eq!(input.push('n', start + Duration::from_millis(160)), "ren");
        assert_eq!(input.prefix(), "ren");
    }

    #[test]
    fn a_pause_starts_a_fresh_prefix() {
        let start = Instant::now();
        let mut input = TypeAhead::new();
        input.push('r', start);
        assert_eq!(input.push('e', start + Duration::from_millis(1500)), "e");
        input.reset();
        assert_eq!(input.prefix(), "");
    }

    #[test]
    fn control_characters_do_not_join_the_prefix() {
        let start = Instant::now();
        let mut input = TypeAhead::new();
        input.push('r', start);
        assert_eq!(input.push('\u{8}', start + Duration::from_millis(10)), "r");
    }

    #[test]
    fn prefix_match_picks_the_first_match_in_declaration_order() {
        let rows = [
            ("camera", "Camera"),
            ("renault", "Renault"),
            ("renders", "Renders"),
            ("rename", "Rename"),
        ];
        // "ren" also matches the later rows; the first one must win.
        assert_eq!(
            prefix_match(rows.iter().map(|(k, l)| (*k, *l)), "ren"),
            Some("renault")
        );
        assert_eq!(
            prefix_match(rows.iter().map(|(k, l)| (*k, *l)), "RE"),
            Some("renault")
        );
        assert_eq!(
            prefix_match(rows.iter().map(|(k, l)| (*k, *l)), "cam"),
            Some("camera")
        );
        assert_eq!(prefix_match(rows.iter().map(|(k, l)| (*k, *l)), ""), None);
        assert_eq!(
            prefix_match(rows.iter().map(|(k, l)| (*k, *l)), "zzz"),
            None
        );
    }
}
