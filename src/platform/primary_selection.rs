//! Linux X11 / Wayland PRIMARY selection buffer (middle-click paste) (#955).
//!
//! Keeps middle-click paste state independent of the standard Ctrl+C / Ctrl+V
//! clipboard. Hosts on Linux bridge this buffer to the X11 `PRIMARY` atom or
//! Wayland `zwp_primary_selection_v1`; non-Linux targets treat it as a no-op
//! when using the OS-gated helpers.

use std::sync::RwLock;

/// Returns whether PRIMARY selection is conventionally supported on `os`.
pub const fn primary_selection_supported_for_os(os: &str) -> bool {
    let bytes = os.as_bytes();
    bytes.len() == 5
        && bytes[0] == b'l'
        && bytes[1] == b'i'
        && bytes[2] == b'n'
        && bytes[3] == b'u'
        && bytes[4] == b'x'
}

/// Returns whether PRIMARY selection is conventionally supported on this target OS.
pub const fn primary_selection_supported() -> bool {
    primary_selection_supported_for_os(std::env::consts::OS)
}

static PRIMARY_SELECTION: RwLock<Option<String>> = RwLock::new(None);

/// Stores text in the PRIMARY selection buffer (independent of clipboard).
///
/// Empty strings clear the selection so stale text is never pasted.
pub fn write_primary_selection(text: &str) {
    if let Ok(mut guard) = PRIMARY_SELECTION.write() {
        if text.is_empty() {
            *guard = None;
        } else {
            *guard = Some(text.to_owned());
        }
    }
}

/// Reads the current PRIMARY selection buffer, if any.
pub fn read_primary_selection() -> Option<String> {
    PRIMARY_SELECTION
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the PRIMARY selection buffer is currently empty.
#[must_use]
pub fn primary_selection_is_empty() -> bool {
    PRIMARY_SELECTION
        .read()
        .ok()
        .is_none_or(|guard| guard.is_none())
}

/// Returns the UTF-8 byte length of the current PRIMARY selection, or `0` if empty.
#[must_use]
pub fn primary_selection_byte_len() -> usize {
    PRIMARY_SELECTION
        .read()
        .ok()
        .and_then(|guard| guard.as_ref().map(String::len))
        .unwrap_or(0)
}

/// Takes and clears the current PRIMARY selection buffer.
pub fn take_primary_selection() -> Option<String> {
    PRIMARY_SELECTION
        .write()
        .ok()
        .and_then(|mut guard| guard.take())
}

/// Clears the PRIMARY selection buffer.
pub fn clear_primary_selection() {
    if let Ok(mut guard) = PRIMARY_SELECTION.write() {
        *guard = None;
    }
}

/// Writes to the PRIMARY selection only when supported on the current OS.
pub fn set_primary_selection_if_supported(text: &str) -> bool {
    if !primary_selection_supported() {
        return false;
    }
    write_primary_selection(text);
    true
}

/// Reads from the PRIMARY selection only when supported on the current OS.
pub fn get_primary_selection_if_supported() -> Option<String> {
    if !primary_selection_supported() {
        return None;
    }
    read_primary_selection()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn os_support_matches_linux_only() {
        assert!(primary_selection_supported_for_os("linux"));
        assert!(!primary_selection_supported_for_os("macos"));
        assert!(!primary_selection_supported_for_os("windows"));
    }

    #[test]
    fn write_read_and_clear_primary_selection() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_primary_selection();
        assert!(primary_selection_is_empty());
        assert_eq!(primary_selection_byte_len(), 0);
        assert_eq!(read_primary_selection(), None);

        write_primary_selection("selected text");
        assert!(!primary_selection_is_empty());
        assert_eq!(primary_selection_byte_len(), 13);
        assert_eq!(read_primary_selection().as_deref(), Some("selected text"));

        write_primary_selection("");
        assert!(primary_selection_is_empty());
        assert_eq!(read_primary_selection(), None);

        write_primary_selection("again");
        assert_eq!(take_primary_selection().as_deref(), Some("again"));
        assert!(primary_selection_is_empty());
        assert_eq!(read_primary_selection(), None);
    }
}
