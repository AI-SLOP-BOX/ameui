use super::*;
use base64::Engine as _;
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
fn windows_powershell_calls_hide_console_window() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/platform/desktop/recent_docs.rs"
    ));
    let production = source.split("#[cfg(test)]").next().unwrap_or(source);
    let calls = production.matches("powershell_command(").count();
    assert!(calls >= 3);
    assert_eq!(
        production.matches(r#"Command::new("powershell")"#).count(),
        0,
        "Windows PowerShell calls must go through cli_runner::powershell_command"
    );
    assert_eq!(
        production.matches(".creation_flags(").count(),
        0,
        "CREATE_NO_WINDOW is applied centrally by cli_runner"
    );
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
    assert!(add.contains("[Convert]::FromBase64String("));
    assert!(!add.contains("a'b.txt"));
    let encoded = add
        .split("FromBase64String('")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .expect("base64 literal");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("decode base64");
    assert_eq!(String::from_utf8(decoded).unwrap(), "C:\\a'b.txt");
    assert!(windows_recent_docs_list_script().contains("Recent"));
    assert!(windows_recent_docs_clear_script().contains("Remove-Item"));
}

#[test]
fn validates_file_uri_hosts_nuls_traversal_and_encoding() {
    assert_eq!(
        recent_uri_to_path("file://localhost/tmp/My%20Report.pdf"),
        Some(PathBuf::from("/tmp/My Report.pdf"))
    );
    assert_eq!(
        recent_uri_to_path("file:///tmp/My%20Report.pdf"),
        Some(PathBuf::from("/tmp/My Report.pdf"))
    );
    assert_eq!(recent_uri_to_path("file://evil.example/tmp/a.txt"), None);
    assert_eq!(recent_uri_to_path("file://evil.example"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/%00bad"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/%0Abad"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/../etc/passwd"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/%2e%2e/etc/passwd"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/..%2Fetc/passwd"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/..\\etc"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/%FF"), None);
    assert_eq!(recent_uri_to_path("file:///tmp/%2"), None);
    assert_eq!(recent_uri_to_path("https://example.com/tmp/a"), None);
}

#[test]
fn powershell_script_neutralizes_unicode_quotes_and_controls() {
    let hostile = "C:\\tmp\\a\u{2019}b\u{2018}c\nd\u{000d}e\u{0000}f\u{201b}g";
    let script = windows_recent_docs_add_script(Path::new(hostile));
    assert!(!script.contains('\u{2019}'));
    assert!(!script.contains('\u{2018}'));
    assert!(!script.contains('\n'));
    assert!(!script.contains('\r'));
    assert!(!script.contains('\u{0000}'));
    let encoded = script
        .split("FromBase64String('")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .expect("base64 literal");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("decode base64");
    assert_eq!(String::from_utf8(decoded).unwrap(), hostile);
}

#[test]
fn xbel_store_fails_safe_on_unreadable_oversized_and_invalid_stores() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-recent-failsafe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();

    let dir_store = XbelRecentStore::new(dir.join("as-directory"));
    std::fs::create_dir(dir_store.path()).unwrap();
    assert!(dir_store.list_recent_documents().is_err());
    assert!(
        dir_store
            .add_recent_document(Path::new("/tmp/a.txt"))
            .is_err()
    );

    let invalid = XbelRecentStore::new(dir.join("invalid.xbel"));
    std::fs::write(invalid.path(), [0xff, 0xfe, 0xfd]).unwrap();
    assert!(invalid.list_recent_documents().is_err());
    assert!(
        invalid
            .add_recent_document(Path::new("/tmp/a.txt"))
            .is_err()
    );
    assert_eq!(
        std::fs::read(invalid.path()).unwrap(),
        vec![0xff, 0xfe, 0xfd]
    );

    let huge = XbelRecentStore::new(dir.join("huge.xbel"));
    let mut payload = b"<xbel><bookmark href=\"".to_vec();
    payload.extend(std::iter::repeat_n(
        b'a',
        (MAX_RECENT_STORE_BYTES as usize) + 16,
    ));
    payload.extend_from_slice(b"\" /></xbel>");
    std::fs::write(huge.path(), &payload).unwrap();
    assert!(huge.list_recent_documents().is_err());
    assert!(huge.add_recent_document(Path::new("/tmp/a.txt")).is_err());
    assert_eq!(std::fs::read(huge.path()).unwrap(), payload);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn xbel_store_writes_atomically_without_leftover_temp_files() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-recent-atomic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let store = XbelRecentStore::new(dir.join("recently-used.xbel"));
    store.add_recent_document(Path::new("/tmp/a.txt")).unwrap();
    store.add_recent_document(Path::new("/tmp/b.txt")).unwrap();
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("recently-used.xbel")]);
    let xml = std::fs::read_to_string(store.path()).unwrap();
    assert!(xml.starts_with("<?xml"));
    assert!(xml.ends_with("</xbel>\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn xbel_store_rejects_symlink_destination_without_touching_target() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-recent-symlink-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("target.xbel");
    std::fs::write(&target, b"keep-me").unwrap();
    let link = dir.join("recently-used.xbel");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let store = XbelRecentStore::new(&link);
    assert!(store.clear_recent_documents().is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"keep-me");
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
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
    store
        .add_recent_document(Path::new("/tmp/second.txt"))
        .unwrap();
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
