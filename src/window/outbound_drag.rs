//! REQ-504: outbound native file drag (`Draggable` file-path output).
//!
//! This module is the platform-agnostic, pure core of handing assets, export
//! files and thumbnails from the app to another application (Finder, Explorer,
//! Wayland `wl_data_source` / X11 `XDND`). It builds a [`FileDragPlan`] from a
//! file path, renders the `text/uri-list` payload used by native DND, and
//! forwards that payload to a host-supplied [`FileDragBackend`].
//!
//! No native OS calls happen here: a real host implements the backend trait by
//! bridging to `NSDraggingItem`, `IDropSource`/`IDataObject`, `wl_data_source`
//! or `XDND`, while tests use [`MockFileDragBackend`] which only records calls.

use std::{fmt, ops::BitOr, sync::Mutex};

/// Error reported by a native file-drag backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragError(String);

impl DragError {
    #[allow(dead_code)] // shared message constructor for host errors
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for DragError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for DragError {}

/// Native drag operations a source permits. A real drag source advertises this
/// set to the OS; the pure core only carries it in the plan/payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragOperations(u8);

impl DragOperations {
    pub const NONE: Self = Self(0);
    /// Copy the file into the drop target — the default for file drags.
    pub const COPY: Self = Self(1);
    /// Move the file into the drop target.
    pub const MOVE: Self = Self(2);
    /// Create a link (alias/symlink) at the drop target.
    pub const LINK: Self = Self(4);
    /// macOS/Finder-style default: copy only.
    pub const DEFAULT: Self = Self::COPY;

    /// True when `other` is a subset of these operations.
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Raw bit mask, for hosts that map to `NSDragOperation` / `XDND` atoms.
    pub fn bits(self) -> u8 {
        self.0
    }
}

impl BitOr for DragOperations {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl Default for DragOperations {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Percent-encode a path into a `file:` URI. Backslashes are normalized to
/// `/` (Windows paths), the path is anchored with a leading `/` so the result
/// has an empty authority (`file:///...`), and every byte outside the URI
/// unreserved set plus `/` and `:` is escaped. Already-formed `file:` URIs are
/// passed through unchanged.
fn path_to_file_uri(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if path.starts_with("file://") && !path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return path.to_owned();
    }
    let bytes = path.as_bytes();
    let is_windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let is_unc = path.starts_with(r"\\");
    let slash_path = if is_windows_drive || is_unc {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    let anchored = if is_unc {
        slash_path.trim_start_matches('/').to_owned()
    } else if slash_path.starts_with('/') {
        slash_path
    } else {
        format!("/{slash_path}")
    };
    let mut uri = String::with_capacity(anchored.len() + 7);
    uri.push_str("file://");
    for byte in anchored.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => {
                uri.push('%');
                uri.push(HEX[(byte >> 4) as usize] as char);
                uri.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    uri
}

/// A pure, platform-agnostic description of an outbound file drag.
///
/// `paths` keeps the original host paths (the payload the app supplied);
/// `uri_list` is the `text/uri-list` rendering consumed by Linux DND and
/// convertible to other platforms by the host backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDragPlan {
    pub paths: Vec<String>,
    pub uri_list: String,
    pub operations: DragOperations,
}

impl FileDragPlan {
    /// Build a plan for a single file path (the `DragSource` payload case).
    #[allow(dead_code)] // host-facing error constructor
    pub fn new(path: impl Into<String>) -> Self {
        Self::from_paths([path.into()])
    }

    /// Build a plan for one or more paths. An empty path list yields an empty
    /// URI list; callers should not start a drag for it.
    pub fn from_paths(paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let paths: Vec<String> = paths.into_iter().map(Into::into).collect();
        let uri_list = paths
            .iter()
            .map(|path| path_to_file_uri(path))
            .map(|uri| format!("{uri}\r\n"))
            .collect();
        Self {
            paths,
            uri_list,
            operations: DragOperations::DEFAULT,
        }
    }

    /// The first path, i.e. the file the user actually grabbed.
    pub fn primary_path(&self) -> Option<&str> {
        self.paths.first().map(String::as_str)
    }

    /// Override the advertised operations (copy/move/link).
    pub fn with_operations(mut self, operations: DragOperations) -> Self {
        self.operations = operations;
        self
    }

    /// Render the backend-facing payload. Pure: no backend is involved.
    pub fn payload(&self) -> FileDragPayload {
        FileDragPayload {
            paths: self.paths.clone(),
            uri_list: self.uri_list.clone(),
            operations: self.operations,
        }
    }
}

/// The payload handed to a native file-drag session at drag start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDragPayload {
    /// Original host file paths, in the order the user selected them.
    pub paths: Vec<String>,
    /// `text/uri-list` bytes (`file:` URIs, CRLF-terminated).
    pub uri_list: String,
    /// Operations the source permits.
    pub operations: DragOperations,
}

impl FileDragPayload {
    pub fn primary_path(&self) -> Option<&str> {
        self.paths.first().map(String::as_str)
    }
}

/// Host-facing backend for a native file-drag session. Implement this in the
/// platform layer to begin an OS drag; the pure core only forwards a payload.
pub trait FileDragBackend: Send + Sync {
    /// Begin one native drag session carrying `payload`. A drag start results
    /// in exactly one call. Returns an error if the OS refused the drag.
    fn begin(&self, payload: &FileDragPayload) -> Result<(), DragError>;
}

/// Test/mock backend that records every `begin` and performs no OS work.
#[derive(Debug, Default)]
pub struct MockFileDragBackend {
    begins: Mutex<Vec<FileDragPayload>>,
}

impl MockFileDragBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of `begin` calls received (a valid drag start is exactly one).
    pub fn begin_count(&self) -> usize {
        self.begins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// All recorded payloads, in call order.
    pub fn begins(&self) -> Vec<FileDragPayload> {
        self.begins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The most recent payload, if any.
    pub fn last_begin(&self) -> Option<FileDragPayload> {
        self.begins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last()
            .cloned()
    }
}

impl FileDragBackend for MockFileDragBackend {
    fn begin(&self, payload: &FileDragPayload) -> Result<(), DragError> {
        self.begins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(payload.clone());
        Ok(())
    }
}

/// Forward a drag start to the backend: build the payload from `plan` and
/// begin one native session. This is the single point that calls the backend.
pub fn start_native_file_drag<B: FileDragBackend + ?Sized>(
    backend: &B,
    plan: &FileDragPlan,
) -> Result<(), DragError> {
    backend.begin(&plan.payload())
}

/// Convenience for wiring a host's existing drag-start hook: a `DragSource`
/// payload string is interpreted as the file path to export, then forwarded.
pub fn start_from_drag_payload<B: FileDragBackend + ?Sized>(
    backend: &B,
    source_payload: &str,
) -> Result<(), DragError> {
    start_native_file_drag(backend, &FileDragPlan::new(source_payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_contains_file_path_and_uri_list() {
        let plan = FileDragPlan::new("render.png");
        assert_eq!(plan.primary_path(), Some("render.png"));
        assert_eq!(plan.paths, vec!["render.png".to_owned()]);
        assert_eq!(plan.uri_list, "file:///render.png\r\n");
        assert_eq!(plan.operations, DragOperations::COPY);
    }

    #[test]
    fn file_uri_normalizes_windows_paths_and_escapes_special_bytes() {
        assert_eq!(
            path_to_file_uri("/Users/dev/a.png"),
            "file:///Users/dev/a.png"
        );
        assert_eq!(
            path_to_file_uri("C:\\exports\\my render.png"),
            "file:///C:/exports/my%20render.png"
        );
        assert_eq!(path_to_file_uri("/a/b#1?.png"), "file:///a/b%231%3F.png");
        assert_eq!(
            path_to_file_uri("file:///already/uri.png"),
            "file:///already/uri.png"
        );
        assert_eq!(
            path_to_file_uri(r"\\server\share\file.png"),
            "file://server/share/file.png"
        );
    }

    #[test]
    fn file_uri_passthrough_rejects_control_and_malformed_file_prefixes() {
        assert_eq!(
            path_to_file_uri("file:///ok.png\r\nfile:///evil.png"),
            "file:///file:///ok.png%0D%0Afile:///evil.png"
        );
        let uri = path_to_file_uri("file:///a b.png");
        assert!(!uri.contains(' '), "{uri}");
        assert!(!uri.contains("\r") && !uri.contains("\n"), "{uri}");
        assert_eq!(path_to_file_uri("file:notes.txt"), "file:///file:notes.txt");
        let plan = FileDragPlan::from_paths(["file:///x.png\r\nfile:///y.png"]);
        assert_eq!(plan.uri_list.matches("\r\n").count(), 1);
        assert!(plan.uri_list.ends_with("\r\n"));
    }

    #[test]
    fn multiple_paths_produce_crlf_terminated_uri_list() {
        let plan = FileDragPlan::from_paths(["/tmp/a.png", "/tmp/b.png"]);
        assert_eq!(plan.uri_list, "file:///tmp/a.png\r\nfile:///tmp/b.png\r\n");
        assert_eq!(plan.payload().paths.len(), 2);
    }

    // PIN 1: building a plan and its payload is pure — the backend sees
    // nothing until the drag-start forward is explicitly invoked.
    #[test]
    fn pin_building_plan_and_payload_makes_no_backend_calls() {
        let backend = MockFileDragBackend::new();
        let plan = FileDragPlan::new("render.png");
        let payload = plan.payload();
        assert_eq!(payload.primary_path(), Some("render.png"));
        assert_eq!(
            backend.begin_count(),
            0,
            "pure builder must not touch the backend"
        );
    }

    // PIN 2 (completion condition): a drag start forwards the file path to a
    // mock native session with exactly one begin carrying that payload.
    #[test]
    fn pin_drag_start_forwards_exactly_one_begin_with_file_path_payload() {
        let backend = MockFileDragBackend::new();
        let plan = FileDragPlan::new("render.png");
        start_native_file_drag(&backend, &plan).expect("mock backend accepts the drag");

        assert_eq!(
            backend.begin_count(),
            1,
            "a drag start begins exactly one session"
        );
        let begins = backend.begins();
        assert_eq!(begins.len(), 1);
        assert_eq!(begins[0], plan.payload());
        assert_eq!(begins[0].primary_path(), Some("render.png"));
        assert_eq!(begins[0].uri_list, "file:///render.png\r\n");
        assert_eq!(backend.last_begin(), Some(plan.payload()));
    }

    // PIN 3: the wiring helper takes a DragSource payload string and produces
    // the same single-begin behavior, so hosts can call it from their existing
    // drag-start hook without any OS dependency in the core.
    #[test]
    fn pin_source_payload_hook_forwards_file_path_once() {
        let backend = MockFileDragBackend::new();
        start_from_drag_payload(&backend, "export/final.png").unwrap();
        assert_eq!(backend.begin_count(), 1);
        assert_eq!(
            backend.last_begin().unwrap().primary_path(),
            Some("export/final.png")
        );
    }

    // PIN 4: no native OS call path is required — a failing backend surfaces
    // the error and records the attempt once, so hosts can react explicitly.
    #[test]
    fn pin_backend_error_is_propagated() {
        struct FailingBackend(Mutex<usize>);
        impl FileDragBackend for FailingBackend {
            fn begin(&self, _payload: &FileDragPayload) -> Result<(), DragError> {
                *self.0.lock().unwrap() += 1;
                Err(DragError::new("OS refused drag"))
            }
        }
        let backend = FailingBackend(Mutex::new(0));
        let error = start_from_drag_payload(&backend, "render.png").unwrap_err();
        assert_eq!(error, DragError::new("OS refused drag"));
        assert_eq!(*backend.0.lock().unwrap(), 1);
    }
}
