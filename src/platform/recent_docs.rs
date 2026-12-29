//! OS recent-documents integration contract.
//!
//! Covers Windows Jump List Recent (`SHAddToRecentDocs`), macOS Open Recent
//! (`NSDocumentController`), and Linux `recently-used.xbel`.

use std::path::Path;

/// Errors reported by a recent-documents store backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentDocsError {
    /// The platform does not provide a system recent-documents store.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl RecentDocsError {
    /// Returns `true` when recent documents are unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for registering and clearing recent documents.
pub trait RecentDocsBackend {
    /// Adds `path` to the OS recent-documents list.
    fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError>;

    /// Clears the OS recent-documents list for this application.
    fn clear_recent_documents(&self) -> Result<(), RecentDocsError>;

    /// Lists the most recently opened documents, newest first.
    fn list_recent_documents(&self) -> Result<Vec<std::path::PathBuf>, RecentDocsError> {
        Ok(Vec::new())
    }
}

/// Normalizes a document path for recent-document stores.
///
/// Rejects empty/control-character paths, resolves relative paths against the
/// current directory, and collapses `.`/`..` lexically without touching disk.
pub fn normalize_recent_path(path: &Path) -> Result<std::path::PathBuf, RecentDocsError> {
    if path.as_os_str().is_empty() {
        return Err(RecentDocsError::Backend(
            "recent document path must not be empty".to_string(),
        ));
    }
    if path.to_string_lossy().chars().any(char::is_control) {
        return Err(RecentDocsError::Backend(
            "recent document path must not contain control characters".to_string(),
        ));
    }
    let mut normalized = if path.is_absolute() {
        std::path::PathBuf::new()
    } else {
        std::env::current_dir().map_err(|e| {
            RecentDocsError::Backend(format!("cannot resolve current directory: {e}"))
        })?
    };
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

fn unescape_xml_attribute(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn percent_encode_path(path: &Path) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let raw = path.to_string_lossy().replace('\\', "/");
    let anchored = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    let mut out = String::from("file://");
    for byte in anchored.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn percent_decode_uri(uri: &str) -> String {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Path to a `file://` URI suitable for `recently-used.xbel`.
#[must_use]
pub fn recent_path_to_uri(path: &Path) -> String {
    percent_encode_path(path)
}

/// Parses a `file://` URI back into a filesystem path.
#[must_use]
pub fn recent_uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = percent_decode_uri(rest);
    if decoded.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(decoded))
    }
}

/// File-backed XBEL recent-documents store (`recently-used.xbel`).
#[derive(Clone, Debug)]
pub struct XbelRecentStore {
    path: std::path::PathBuf,
}

impl XbelRecentStore {
    /// Creates a store backed by the file at `path`.
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the store's file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_hrefs(&self) -> Result<Vec<String>, RecentDocsError> {
        let Ok(xml) = std::fs::read_to_string(&self.path) else {
            return Ok(Vec::new());
        };
        let mut hrefs = Vec::new();
        let mut rest = xml.as_str();
        while let Some(start) = rest.find("href=\"") {
            rest = &rest[start + 6..];
            if let Some(end) = rest.find('"') {
                hrefs.push(unescape_xml_attribute(&rest[..end]));
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        Ok(hrefs)
    }

    fn write_hrefs(&self, hrefs: &[String]) -> Result<(), RecentDocsError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                RecentDocsError::Backend(format!("cannot create recent-docs dir: {e}"))
            })?;
        }
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <xbel version=\"1.0\" xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
        );
        for href in hrefs {
            let escaped = href
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            xml.push_str(&format!("  <bookmark href=\"{escaped}\" />\n"));
        }
        xml.push_str("</xbel>\n");
        std::fs::write(&self.path, xml)
            .map_err(|e| RecentDocsError::Backend(format!("cannot write recent-docs store: {e}")))
    }
}

impl RecentDocsBackend for XbelRecentStore {
    fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError> {
        let normalized = normalize_recent_path(path)?;
        let uri = percent_encode_path(&normalized);
        let mut hrefs = self.read_hrefs()?;
        hrefs.retain(|href| href != &uri);
        hrefs.insert(0, uri);
        hrefs.truncate(100);
        self.write_hrefs(&hrefs)
    }

    fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
        self.write_hrefs(&[])
    }

    fn list_recent_documents(&self) -> Result<Vec<std::path::PathBuf>, RecentDocsError> {
        Ok(self
            .read_hrefs()?
            .iter()
            .filter_map(|href| recent_uri_to_path(href))
            .collect())
    }
}

/// Builds the Windows PowerShell script that creates a Recent shortcut.
#[must_use]
pub fn windows_recent_docs_add_script(path: &Path) -> String {
    let escaped = path.to_string_lossy().replace('\'', "''");
    format!(
        "$p = '{escaped}'; \
         $dir = Join-Path $env:APPDATA 'Microsoft\\Windows\\Recent'; \
         $name = [IO.Path]::GetFileNameWithoutExtension($p) + '.lnk'; \
         $shell = New-Object -ComObject WScript.Shell; \
         $lnk = $shell.CreateShortcut((Join-Path $dir $name)); \
         $lnk.TargetPath = $p; \
         $lnk.Save()"
    )
}

/// Builds the Windows PowerShell script that lists Recent shortcuts.
#[must_use]
pub fn windows_recent_docs_list_script() -> &'static str {
    "$dir = Join-Path $env:APPDATA 'Microsoft\\Windows\\Recent'; \
     $shell = New-Object -ComObject WScript.Shell; \
     Get-ChildItem $dir -Filter *.lnk | ForEach-Object { \
       try { $shell.CreateShortcut($_.FullName).TargetPath } catch {} \
     }"
}

/// Builds the Windows PowerShell script that clears Recent shortcuts.
#[must_use]
pub fn windows_recent_docs_clear_script() -> &'static str {
    "$dir = Join-Path $env:APPDATA 'Microsoft\\Windows\\Recent'; \
     Get-ChildItem $dir -Filter *.lnk -ErrorAction SilentlyContinue | Remove-Item -Force"
}

/// Returns `true` when a native recent-documents store is available for `os`.
#[must_use]
pub fn recent_docs_supported_for_os(os: &str) -> bool {
    matches!(os, "macos" | "windows" | "linux")
}

/// Native OS recent-documents backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeRecentDocsBackend;

impl NativeRecentDocsBackend {
    fn linux_store() -> Result<XbelRecentStore, RecentDocsError> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .map(|home| home.join(".local/share"))
            });
        let base = base.ok_or_else(|| {
            RecentDocsError::Backend("HOME/XDG_DATA_HOME is not set".to_string())
        })?;
        Ok(XbelRecentStore::new(base.join("recently-used.xbel")))
    }
}

impl RecentDocsBackend for NativeRecentDocsBackend {
    fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError> {
        let normalized = normalize_recent_path(path)?;
        #[cfg(target_os = "linux")]
        {
            Self::linux_store()?.add_recent_document(&normalized)
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSDocumentController;
            use objc2_foundation::{MainThreadMarker, NSURL, NSString};
            let mtm = MainThreadMarker::new().ok_or_else(|| {
                RecentDocsError::Backend(
                    "recent documents must be updated on the main thread".to_string(),
                )
            })?;
            let url = unsafe {
                NSURL::fileURLWithPath(&NSString::from_str(&normalized.to_string_lossy()))
            };
            unsafe {
                NSDocumentController::sharedDocumentController(mtm)
                    .noteNewRecentDocumentURL(&url);
            }
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let script = windows_recent_docs_add_script(&normalized);
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .status()
                .map_err(|e| RecentDocsError::Backend(format!("powershell failed: {e}")))?;
            if status.success() {
                Ok(())
            } else {
                Err(RecentDocsError::Backend(
                    "failed to add Windows recent document".to_string(),
                ))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = normalized;
            Err(RecentDocsError::Unsupported)
        }
    }

    fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
        #[cfg(target_os = "linux")]
        {
            Self::linux_store()?.clear_recent_documents()
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSDocumentController;
            use objc2_foundation::MainThreadMarker;
            let mtm = MainThreadMarker::new().ok_or_else(|| {
                RecentDocsError::Backend(
                    "recent documents must be cleared on the main thread".to_string(),
                )
            })?;
            unsafe {
                NSDocumentController::sharedDocumentController(mtm).clearRecentDocuments(None);
            }
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let status = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    windows_recent_docs_clear_script(),
                ])
                .status()
                .map_err(|e| RecentDocsError::Backend(format!("powershell failed: {e}")))?;
            if status.success() {
                Ok(())
            } else {
                Err(RecentDocsError::Backend(
                    "failed to clear Windows recent documents".to_string(),
                ))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err(RecentDocsError::Unsupported)
        }
    }

    fn list_recent_documents(&self) -> Result<Vec<std::path::PathBuf>, RecentDocsError> {
        #[cfg(target_os = "linux")]
        {
            Self::linux_store()?.list_recent_documents()
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSDocumentController;
            use objc2_foundation::MainThreadMarker;
            let mtm = MainThreadMarker::new().ok_or_else(|| {
                RecentDocsError::Backend(
                    "recent documents must be read on the main thread".to_string(),
                )
            })?;
            let urls = unsafe { NSDocumentController::sharedDocumentController(mtm).recentDocumentURLs() };
            Ok(urls
                .iter()
                .filter_map(|url| unsafe { url.path() })
                .map(|path| std::path::PathBuf::from(path.to_string()))
                .collect())
        }
        #[cfg(target_os = "windows")]
        {
            let output = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    windows_recent_docs_list_script(),
                ])
                .output()
                .map_err(|e| RecentDocsError::Backend(format!("powershell failed: {e}")))?;
            if !output.status.success() {
                return Err(RecentDocsError::Backend(
                    "failed to list Windows recent documents".to_string(),
                ));
            }
            Ok(String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(std::path::PathBuf::from)
                .collect())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Ok(Vec::new())
        }
    }
}

/// Lists recent documents via `backend`.
pub fn list_recent_documents(
    backend: &dyn RecentDocsBackend,
) -> Result<Vec<std::path::PathBuf>, RecentDocsError> {
    backend.list_recent_documents()
}

/// Default no-op backend for platforms without a system recent-docs store.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopRecentDocsBackend;

impl RecentDocsBackend for NoopRecentDocsBackend {
    fn add_recent_document(&self, _path: &Path) -> Result<(), RecentDocsError> {
        Ok(())
    }

    fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
        Ok(())
    }
}

/// Registers `path` with the OS recent-documents list via `backend`.
pub fn add_recent_document(
    backend: &dyn RecentDocsBackend,
    path: &Path,
) -> Result<(), RecentDocsError> {
    backend.add_recent_document(path)
}

/// Rejects empty paths before registering `path` with `backend`.
pub fn add_recent_document_validated(
    backend: &dyn RecentDocsBackend,
    path: &Path,
) -> Result<(), RecentDocsError> {
    let normalized = normalize_recent_path(path)?;
    add_recent_document(backend, &normalized)
}

/// Registers `path` with the default native recent-documents backend.
pub fn add_recent_document_native(path: &Path) -> Result<(), RecentDocsError> {
    let normalized = normalize_recent_path(path)?;
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        NativeRecentDocsBackend.add_recent_document(&normalized)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = normalized;
        Err(RecentDocsError::Unsupported)
    }
}

/// Clears recent documents with the default native backend.
pub fn clear_recent_documents_native() -> Result<(), RecentDocsError> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        NativeRecentDocsBackend.clear_recent_documents()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Err(RecentDocsError::Unsupported)
    }
}

/// Lists recent documents with the default native backend.
pub fn list_recent_documents_native() -> Result<Vec<std::path::PathBuf>, RecentDocsError> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        NativeRecentDocsBackend.list_recent_documents()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Ok(Vec::new())
    }
}

/// Clears the OS recent-documents list via `backend`.
pub fn clear_recent_documents(backend: &dyn RecentDocsBackend) -> Result<(), RecentDocsError> {
    backend.clear_recent_documents()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::PathBuf;

    #[derive(Default)]
    struct RecordingRecentDocs(RefCell<Vec<PathBuf>>);

    impl RecentDocsBackend for RecordingRecentDocs {
        fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError> {
            self.0.borrow_mut().push(path.to_path_buf());
            Ok(())
        }

        fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
            self.0.borrow_mut().clear();
            Ok(())
        }
    }

    #[test]
    fn records_and_clears_recent_documents() {
        let noop = NoopRecentDocsBackend;
        assert_eq!(add_recent_document(&noop, Path::new("a.txt")), Ok(()));
        assert_eq!(clear_recent_documents(&noop), Ok(()));
        assert!(RecentDocsError::Unsupported.is_unsupported());

        let rec = RecordingRecentDocs::default();
        assert!(add_recent_document_validated(&rec, Path::new("")).is_err());
        add_recent_document_validated(&rec, Path::new("doc.md")).unwrap();
        assert_eq!(rec.0.borrow().len(), 1);
        clear_recent_documents(&rec).unwrap();
        assert!(rec.0.borrow().is_empty());
    }

    #[test]
    fn normalizes_paths_and_converts_file_uris() {
        assert!(normalize_recent_path(Path::new("")).is_err());
        assert!(normalize_recent_path(Path::new("a\nb")).is_err());
        assert_eq!(
            normalize_recent_path(Path::new("/tmp/a/../b/./c.txt")).unwrap(),
            PathBuf::from("/tmp/b/c.txt")
        );
        let relative = normalize_recent_path(Path::new("sub/../doc.md")).unwrap();
        assert!(relative.is_absolute());
        assert!(relative.ends_with("doc.md"));

        let uri = recent_path_to_uri(Path::new("/tmp/My Report.pdf"));
        assert_eq!(uri, "file:///tmp/My%20Report.pdf");
        assert_eq!(
            recent_uri_to_path(&uri),
            Some(PathBuf::from("/tmp/My Report.pdf"))
        );
        assert_eq!(recent_uri_to_path("https://example.com"), None);
        assert!(recent_docs_supported_for_os("linux"));
        assert!(recent_docs_supported_for_os("windows"));
        assert!(recent_docs_supported_for_os("macos"));
        assert!(!recent_docs_supported_for_os("ios"));

        let add = windows_recent_docs_add_script(Path::new("C:\\a'b.txt"));
        assert!(add.contains("C:\\a''b.txt"));
        assert!(windows_recent_docs_list_script().contains("Recent"));
        assert!(windows_recent_docs_clear_script().contains("Remove-Item"));
    }

    #[test]
    fn xbel_store_adds_deduplicates_lists_and_clears() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-recent-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let store = XbelRecentStore::new(dir.join("recently-used.xbel"));
        store
            .add_recent_document(Path::new("/tmp/first file.txt"))
            .unwrap();
        store.add_recent_document(Path::new("/tmp/second.txt")).unwrap();
        store
            .add_recent_document(Path::new("/tmp/rock & roll <3>.txt"))
            .unwrap();
        store
            .add_recent_document(Path::new("/tmp/first file.txt"))
            .unwrap();
        let listed = store.list_recent_documents().unwrap();
        assert_eq!(
            listed,
            vec![
                PathBuf::from("/tmp/first file.txt"),
                PathBuf::from("/tmp/rock & roll <3>.txt"),
                PathBuf::from("/tmp/second.txt"),
            ]
        );
        let xml = std::fs::read_to_string(store.path()).unwrap();
        assert!(xml.contains("file:///tmp/first%20file.txt"));
        store.clear_recent_documents().unwrap();
        assert!(store.list_recent_documents().unwrap().is_empty());

        // External XBEL files XML-escape ampersands in href attributes.
        std::fs::write(
            store.path(),
            "<xbel><bookmark href=\"file:///tmp/rock%20&amp;%20roll.txt\" /></xbel>",
        )
        .unwrap();
        assert_eq!(
            store.list_recent_documents().unwrap(),
            vec![PathBuf::from("/tmp/rock & roll.txt")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
