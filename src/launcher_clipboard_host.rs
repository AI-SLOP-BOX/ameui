//! Real OS-clipboard host seam for the launcher clipboard history.
//!
//! [`launcher_clipboard`] is deliberately OS-free: it defines the
//! [`ClipboardBackend`] trait, the [`ClipboardHistory`] model and the pure
//! [`capture_into`] write path. This module supplies the missing native half —
//! an [`OsClipboardBackend`] backed by `arboard` — plus two convenience entry
//! points, [`capture_now`] (construct the OS backend, take one snapshot) and
//! [`capture_from`] (inject any backend, for tests and alternate hosts).
//!
//! # HONEST SCOPE / RESIDUAL
//! * **Snapshot-on-demand only.** There is no hotkey registration, clipboard
//!   watcher or polling daemon here. A host must call [`capture_now`] itself
//!   (e.g. from its own paste shortcut or window-focus handler) to grow the
//!   history; nothing in this crate observes clipboard changes autonomously.
//! * **Headless Linux X11** often has no clipboard owner / no running selection
//!   manager, so `get_text()` can fail even when `new()` succeeded. That is
//!   reported as no snapshot (`None` from [`ClipboardBackend::current`]).
//! * **Wayland** needs the compositor to support the `wl-data-control` protocol
//!   (`arboard`'s `wayland-data-control` feature only enables the client side);
//!   without it `OsClipboardBackend::new()` returns `Err` and the host should
//!   fall back to a mock/no-op backend.
//! * **wasm32** has no OS clipboard: `OsClipboardBackend::new()` returns `Err`
//!   and the trait methods are inert stubs. The compilation is gated so no
//!   `arboard` symbol is referenced on that target.
//! * No panics on any path: the `RefCell` is accessed with `try_borrow_mut`,
//!   and all `arboard` failures collapse into `None`/`Err(String)`.

use crate::launcher_clipboard::{
    capture_into, CaptureResult, ClipboardBackend, ClipboardHistory,
};

// ---------------------------------------------------------------------------
// Native (macOS / Windows / Linux) implementation.
// ---------------------------------------------------------------------------

/// A [`ClipboardBackend`] that reads and writes the real operating-system
/// clipboard through `arboard`.
///
/// Construct once and reuse: each `arboard::Clipboard::new()` opens a fresh
/// platform clipboard connection. Construction is fallible so the host can
/// degrade to a mock backend on headless / unsupported setups.
#[cfg(not(target_arch = "wasm32"))]
pub struct OsClipboardBackend {
    // arboard's get_text/set_text take &mut self; the trait takes &self, so
    // interior mutability is required. try_borrow_mut keeps this panic-free.
    inner: std::cell::RefCell<arboard::Clipboard>,
}

#[cfg(not(target_arch = "wasm32"))]
impl OsClipboardBackend {
    /// Open the OS clipboard, returning a human-readable error when the
    /// platform has no clipboard service available to this process.
    pub fn new() -> Result<Self, String> {
        arboard::Clipboard::new()
            .map(|clipboard| Self { inner: std::cell::RefCell::new(clipboard) })
            .map_err(|error| format!("OS clipboard unavailable: {error}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ClipboardBackend for OsClipboardBackend {
    fn current(&self) -> Option<String> {
        let mut clipboard = self.inner.try_borrow_mut().ok()?;
        match clipboard.get_text() {
            Ok(text) => Some(text),
            // Empty clipboard, or contents that are not plain text.
            Err(arboard::Error::ContentNotAvailable) => None,
            // Any other platform failure (lost owner, headless X11, ...) is
            // treated as "no snapshot" rather than surfacing as a panic.
            Err(_) => None,
        }
    }

    fn set(&self, text: &str) -> Result<(), String> {
        let mut clipboard = self.inner.try_borrow_mut()
            .map_err(|_| "OS clipboard is busy (already in use)".to_owned())?;
        clipboard.set_text(text.to_owned())
            .map_err(|error| format!("OS clipboard write failed: {error}"))
    }
}

// ---------------------------------------------------------------------------
// wasm32 stub: arboard is not available; every operation is a no-op / error.
// ---------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
pub struct OsClipboardBackend;

#[cfg(target_arch = "wasm32")]
impl OsClipboardBackend {
    pub fn new() -> Result<Self, String> {
        Err("OS clipboard is unsupported on wasm32".to_owned())
    }
}

#[cfg(target_arch = "wasm32")]
impl ClipboardBackend for OsClipboardBackend {
    fn current(&self) -> Option<String> { None }
    fn set(&self, _text: &str) -> Result<(), String> {
        Err("OS clipboard is unsupported on wasm32".to_owned())
    }
}

// ---------------------------------------------------------------------------
// Convenience capture entry points (target-independent).
// ---------------------------------------------------------------------------

/// Take one snapshot from the real OS clipboard into `history`.
///
/// If the clipboard cannot be opened (headless Linux, Wayland without
/// data-control, wasm, ...) this is a no-op returning [`CaptureResult::Empty`],
/// leaving `history` untouched. `now_ms` is supplied by the caller.
pub fn capture_now(history: &mut ClipboardHistory, now_ms: u64) -> CaptureResult {
    match OsClipboardBackend::new() {
        Ok(backend) => capture_into(history, &backend, now_ms),
        Err(_) => CaptureResult::Empty,
    }
}

/// Take one snapshot from an injected [`ClipboardBackend`] into `history`.
///
/// This is the pure, testable seam: it delegates to the model's
/// [`capture_into`] and never touches the OS clipboard itself, so hosts and
/// tests can pin capture behaviour with a mock backend.
pub fn capture_from(
    backend: &dyn ClipboardBackend,
    history: &mut ClipboardHistory,
    now_ms: u64,
) -> CaptureResult {
    capture_into(history, backend, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Local test double proving the [`ClipboardBackend`] contract without
    /// touching the OS clipboard. Deliberately independent of the model's own
    /// `MockClipboardBackend`.
    #[derive(Debug, Default)]
    struct LocalMockBackend {
        current: RefCell<Option<String>>,
        writes: RefCell<Vec<String>>,
    }
    impl LocalMockBackend {
        fn with_current(text: Option<&str>) -> Self {
            Self {
                current: RefCell::new(text.map(str::to_owned)),
                ..Self::default()
            }
        }
    }
    impl ClipboardBackend for LocalMockBackend {
        fn current(&self) -> Option<String> { self.current.borrow().clone() }
        fn set(&self, text: &str) -> Result<(), String> {
            self.writes.borrow_mut().push(text.to_owned());
            *self.current.borrow_mut() = Some(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn local_mock_honors_backend_contract() {
        let backend = LocalMockBackend::default();
        assert_eq!(backend.current(), None);
        assert!(backend.set("first").is_ok());
        assert_eq!(backend.current(), Some("first".to_owned()));
        assert!(backend.set("second").is_ok());
        assert_eq!(backend.current(), Some("second".to_owned()));
        assert_eq!(*backend.writes.borrow(), ["first", "second"]);
    }

    #[test]
    fn os_backend_new_never_panics() {
        // Success or Err both acceptable; the only pin is that constructing
        // the backend cannot panic in the test environment (including wasm).
        let _ = OsClipboardBackend::new();
    }

    #[test]
    fn capture_from_empty_backend_leaves_history_unchanged() {
        let backend = LocalMockBackend::with_current(None);
        let mut history = ClipboardHistory::new();
        assert_eq!(capture_from(&backend, &mut history, 10), CaptureResult::Empty);
        assert!(history.is_empty());
        // An explicitly empty string is also a no-op.
        let blank = LocalMockBackend::with_current(Some(""));
        assert_eq!(capture_from(&blank, &mut history, 11), CaptureResult::Empty);
        assert!(history.is_empty());
    }

    #[test]
    fn capture_from_stores_text_and_reports_redaction() {
        let backend = LocalMockBackend::with_current(Some("plain note"));
        let mut history = ClipboardHistory::new();
        assert_eq!(
            capture_from(&backend, &mut history, 42),
            CaptureResult::Stored { id: 1, redacted: false }
        );
        assert_eq!(history.recents()[0].text, "plain note");
        assert_eq!(history.recents()[0].copied_at_ms, 42);

        let secret = LocalMockBackend::with_current(Some("password=hunter2"));
        assert_eq!(
            capture_from(&secret, &mut history, 43),
            CaptureResult::Stored { id: 2, redacted: true }
        );
        assert!(history.recents()[0].is_redacted());
        assert!(history.recents()[0].text.is_empty());
    }

    #[test]
    fn capture_from_dedupes_on_repaste() {
        let backend = LocalMockBackend::with_current(Some("repeat"));
        let mut history = ClipboardHistory::new();
        let first = capture_from(&backend, &mut history, 1);
        let second = capture_from(&backend, &mut history, 2);
        assert_eq!(first, CaptureResult::Stored { id: 1, redacted: false });
        assert_eq!(second, CaptureResult::Stored { id: 1, redacted: false });
        assert_eq!(history.len(), 1);
        assert_eq!(history.recents()[0].copied_at_ms, 2);
    }
}
