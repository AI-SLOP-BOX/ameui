//! Incoming shared text, links and files queue (#1437).
//!
//! OS ingestion:
//! - Android: `Intent.ACTION_SEND` / `Intent.ACTION_SEND_MULTIPLE` handled by
//!   `kotlin/android/AmeShareIntent.kt`, which resolves `content://` streams to
//!   app-private temp files and calls [`push_incoming_share`].
//! - iOS: Share Extension App Group handoff handled by
//!   `swift/Mobile/AmeShareExtension.swift`.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

/// Maximum copied size of an incoming shared file (16 MiB).
pub const MAX_SHARED_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Maximum queued incoming share items.
pub const MAX_INCOMING_SHARES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharedItem {
    Text(String),
    Link(String),
    File { path: String, mime_type: String },
}

/// Bounded FIFO queue for items shared into the app from other OS apps (#1437).
#[derive(Debug)]
pub struct IncomingShareQueue {
    cap: usize,
    items: VecDeque<SharedItem>,
}

static GLOBAL_SHARE_QUEUE: OnceLock<Mutex<IncomingShareQueue>> = OnceLock::new();

fn global_share_queue() -> &'static Mutex<IncomingShareQueue> {
    GLOBAL_SHARE_QUEUE.get_or_init(|| Mutex::new(IncomingShareQueue::new(MAX_INCOMING_SHARES)))
}

/// Pushes an item shared into the app from another OS app into the global queue.
pub fn push_incoming_share(item: SharedItem) {
    if let Ok(mut queue) = global_share_queue().lock() {
        queue.push(item);
    }
}

/// Drains all pending incoming share items from the global queue.
#[must_use]
pub fn drain_incoming_shares() -> Vec<SharedItem> {
    global_share_queue()
        .lock()
        .map(|mut queue| queue.drain_all())
        .unwrap_or_default()
}

/// Returns the number of queued incoming share items.
#[must_use]
pub fn pending_incoming_share_count() -> usize {
    global_share_queue()
        .lock()
        .map(|queue| queue.len())
        .unwrap_or(0)
}

/// Classifies shared plain text into a [`SharedItem::Link`] when it is a single
/// `http(s)` URL, otherwise [`SharedItem::Text`]. Empty text is ignored.
#[must_use]
pub fn classify_shared_text(text: &str) -> Option<SharedItem> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_link = !trimmed.chars().any(char::is_whitespace)
        && (lower.starts_with("http://") || lower.starts_with("https://"));
    if is_link {
        Some(SharedItem::Link(trimmed.to_string()))
    } else {
        Some(SharedItem::Text(trimmed.to_string()))
    }
}

/// Validates that a shared file path is absolute, contains no parent
/// traversal, and stays within the app-private temp directory when given.
pub fn validate_shared_file_path(path: &str, allowed_root: Option<&str>) -> Result<(), String> {
    if path.is_empty() {
        return Err("shared file path must not be empty".to_string());
    }
    if path.contains('\0') {
        return Err("shared file path must not contain NUL".to_string());
    }
    if !path.starts_with('/') {
        return Err("shared file path must be absolute".to_string());
    }
    if path.split('/').any(|segment| segment == "..") {
        return Err("shared file path must not contain parent traversal".to_string());
    }
    if let Some(root) = allowed_root {
        let prefix = if root.ends_with('/') {
            root.to_string()
        } else {
            format!("{root}/")
        };
        if !path.starts_with(&prefix) {
            return Err("shared file path escapes the allowed directory".to_string());
        }
    }
    Ok(())
}

/// Validates a shared file path and builds the corresponding [`SharedItem::File`].
pub fn shared_file_item(
    path: &str,
    mime_type: &str,
    allowed_root: Option<&str>,
) -> Result<SharedItem, String> {
    validate_shared_file_path(path, allowed_root)?;
    let mime = if mime_type.trim().is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime_type.trim().to_string()
    };
    Ok(SharedItem::File {
        path: path.to_string(),
        mime_type: mime,
    })
}

impl IncomingShareQueue {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, item: SharedItem) {
        if self.items.len() >= self.cap {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }

    pub fn drain_all(&mut self) -> Vec<SharedItem> {
        self.items.drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_share_queue_evicts_oldest_and_drains() {
        let mut q = IncomingShareQueue::new(2);
        q.push(SharedItem::Text("old".into()));
        q.push(SharedItem::Link("https://example.com".into()));
        q.push(SharedItem::File {
            path: "/tmp/a.png".into(),
            mime_type: "image/png".into(),
        });
        assert_eq!(q.len(), 2);
        let drained = q.drain_all();
        assert!(q.is_empty());
        assert!(matches!(&drained[0], SharedItem::Link(u) if u == "https://example.com"));
        assert!(
            matches!(&drained[1], SharedItem::File { mime_type, .. } if mime_type == "image/png")
        );
    }
}

/// C-ABI bridge: pushes shared text or a link from a native share intent.
#[unsafe(no_mangle)]
pub extern "C" fn ame_share_push_text(text: *const std::os::raw::c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if text.is_null() {
            return;
        }
        // SAFETY: `text` is non-null and, per the C-ABI caller contract, points to a NUL-terminated string valid for this call; invalid UTF-8 is rejected by `to_str`.
        if let Ok(text) = unsafe { std::ffi::CStr::from_ptr(text) }.to_str()
            && let Some(item) = classify_shared_text(text)
        {
            push_incoming_share(item);
        }
    }));
}

/// C-ABI bridge: pushes a shared file copied into app-private storage.
#[unsafe(no_mangle)]
pub extern "C" fn ame_share_push_file(
    path: *const std::os::raw::c_char,
    mime_type: *const std::os::raw::c_char,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if path.is_null() {
            return;
        }
        // SAFETY: `path` is non-null and, per the C-ABI caller contract, points to a NUL-terminated string valid for this call; invalid UTF-8 is rejected by `to_str`.
        let Ok(path) = unsafe { std::ffi::CStr::from_ptr(path) }.to_str() else {
            return;
        };
        let mime = if mime_type.is_null() {
            ""
        } else {
            // SAFETY: `mime_type` was checked non-null and points to a NUL-terminated C string owned by the caller for this call.
            unsafe { std::ffi::CStr::from_ptr(mime_type) }
                .to_str()
                .unwrap_or("")
        };
        if let Ok(item) = shared_file_item(path, mime, None) {
            push_incoming_share(item);
        }
    }));
}

#[cfg(test)]
mod global_ingestion_tests {
    use super::*;

    #[test]
    fn global_queue_pushes_and_drains_shared_items() {
        while !drain_incoming_shares().is_empty() {}
        push_incoming_share(SharedItem::Text("hello".into()));
        push_incoming_share(SharedItem::Link("https://example.com".into()));
        assert_eq!(pending_incoming_share_count(), 2);
        let drained = drain_incoming_shares();
        assert_eq!(drained.len(), 2);
        assert!(drain_incoming_shares().is_empty());
    }

    #[test]
    fn classifies_shared_text_and_validates_file_paths() {
        assert_eq!(classify_shared_text("  "), None);
        assert_eq!(
            classify_shared_text(" https://example.com/a "),
            Some(SharedItem::Link("https://example.com/a".into()))
        );
        assert_eq!(
            classify_shared_text("hello world"),
            Some(SharedItem::Text("hello world".into()))
        );
        assert!(validate_shared_file_path("relative.png", None).is_err());
        assert!(validate_shared_file_path("/data/../secret", None).is_err());
        assert!(validate_shared_file_path("/tmp/a.png", Some("/tmp/a.png")).is_err());
        assert!(validate_shared_file_path("/tmp/sub/a.png", Some("/tmp")).is_ok());
        assert_eq!(
            shared_file_item("/tmp/a.png", "", Some("/tmp")).unwrap(),
            SharedItem::File {
                path: "/tmp/a.png".into(),
                mime_type: "application/octet-stream".into(),
            }
        );
    }
}
