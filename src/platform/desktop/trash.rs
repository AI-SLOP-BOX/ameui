//! OS Trash / Recycle Bin contract (`recycleURLs` / `SHFileOperationW` / XDG Trash) (#893).

use std::path::{Component, Path};

const MAX_ERROR_CHARS: usize = 256;

/// Host backend contract for moving files or directories to the OS Trash / Recycle Bin.
pub trait TrashBackend {
    /// Moves `path` to the OS Trash instead of permanently deleting it.
    ///
    /// Errors should be sanitized and must not embed raw user paths.
    fn move_to_trash(&self, path: &Path) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTrashBackend;

impl TrashBackend for NoopTrashBackend {
    fn move_to_trash(&self, _path: &Path) -> Result<(), String> {
        Err("move_to_trash is not connected on this platform".to_string())
    }
}

fn contains_forbidden_path_chars(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if path
            .as_os_str()
            .as_bytes()
            .iter()
            .any(|&b| b == 0 || b < 0x20 || b == 0x7f)
        {
            return true;
        }
    }
    #[cfg(not(unix))]
    {
        if path
            .to_string_lossy()
            .chars()
            .any(|c| c == '\0' || c.is_control())
        {
            return true;
        }
    }
    false
}

/// Validates that `path` is a safe, non-root, lexical file target.
///
/// Rejects empty paths, root/current-directory targets, `..` traversal,
/// NUL or control characters, leading dashes, and symlink targets. A path that
/// does not exist yet is accepted so the backend can report its own error.
pub fn validate_trash_path(path: &Path) -> Result<&Path, String> {
    if path.as_os_str().is_empty() {
        return Err("path must not be empty".to_string());
    }
    if contains_forbidden_path_chars(path) {
        return Err("path must not contain NUL or control characters".to_string());
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("path must not contain `..` components".to_string());
    }
    if path.file_name().is_none() {
        return Err("path must not target the root or a directory entry".to_string());
    }
    if path.to_string_lossy().starts_with('-') {
        return Err("path must not start with `-`".to_string());
    }
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("path must not be a symbolic link".to_string());
    }
    Ok(path)
}

/// Moves `path` to the OS Trash via `backend`.
pub fn move_to_trash_with(path: &Path, backend: &dyn TrashBackend) -> Result<(), String> {
    backend.move_to_trash(validate_trash_path(path)?)
}

/// A single failed path within a trash batch, with its position in the
/// deduplicated input and a sanitized backend error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashFailure {
    pub index: usize,
    pub error: String,
}

/// Result of attempting every path in a trash batch.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TrashBatchReport {
    pub moved: usize,
    pub failures: Vec<TrashFailure>,
}

fn dedup_paths<'a>(paths: &[&'a Path]) -> Vec<&'a Path> {
    let mut unique: Vec<&'a Path> = Vec::with_capacity(paths.len());
    for path in paths {
        if !unique.iter().any(|seen| *seen == *path) {
            unique.push(path);
        }
    }
    unique
}

fn sanitize_error_text(message: &str) -> String {
    let mut out = String::new();
    for ch in message.chars() {
        if out.chars().count() >= MAX_ERROR_CHARS {
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out.trim().to_string()
}

fn sanitize_backend_error(message: &str, path: &Path) -> String {
    let path_text = path.to_string_lossy();
    let scrubbed = if path_text.is_empty() {
        message.to_string()
    } else {
        message.replace(path_text.as_ref(), "<redacted>")
    };
    sanitize_error_text(&scrubbed)
}

/// Validates every unique path, then attempts to trash each one, reporting
/// per-path failures instead of stopping at the first backend error.
///
/// Deduplication preserves input order. If any path is invalid, no paths are
/// sent to `backend`.
pub fn move_to_trash_all_with_report(
    paths: &[&Path],
    backend: &dyn TrashBackend,
) -> Result<TrashBatchReport, String> {
    let unique = dedup_paths(paths);
    for path in &unique {
        validate_trash_path(path)?;
    }
    let mut report = TrashBatchReport::default();
    for (index, path) in unique.iter().enumerate() {
        match backend.move_to_trash(path) {
            Ok(()) => report.moved += 1,
            Err(error) => report.failures.push(TrashFailure {
                index,
                error: sanitize_backend_error(&error, path),
            }),
        }
    }
    Ok(report)
}

/// Validates every path and moves them all to the OS Trash via `backend`.
///
/// Returns the number of unique paths moved on success. If any path is
/// invalid, no paths are sent to `backend`. If a backend fails for one path,
/// the remaining paths are still attempted and the error reports the partial
/// outcome without exposing raw paths.
pub fn move_to_trash_all_with(
    paths: &[&Path],
    backend: &dyn TrashBackend,
) -> Result<usize, String> {
    let unique_count = dedup_paths(paths).len();
    let report = move_to_trash_all_with_report(paths, backend)?;
    if report.failures.is_empty() {
        return Ok(report.moved);
    }
    let details = report
        .failures
        .iter()
        .map(|failure| format!("path #{}: {}", failure.index, failure.error))
        .collect::<Vec<_>>()
        .join("; ");
    Err(format!(
        "moved {} of {} path(s); {} failed: {details}",
        report.moved,
        unique_count,
        report.failures.len()
    ))
}

/// Native OS Trash backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTrashBackend;

impl TrashBackend for NativeTrashBackend {
    fn move_to_trash(&self, path: &Path) -> Result<(), String> {
        native_move_to_trash(path)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub(super) fn trash_root_from_env() -> Option<PathBuf> {
        if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(data_home).join("Trash"));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join(".local/share/Trash"))
    }

    fn percent_encode_path(path: &Path) -> String {
        use std::os::unix::ffi::OsStrExt;
        let mut out = String::new();
        for &byte in path.as_os_str().as_bytes() {
            let keep =
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~');
            if keep {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    fn deletion_date_now() -> String {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let days = (seconds / 86_400) as i64;
        let time_of_day = seconds % 86_400;
        let (year, month, day) = civil_from_days(days);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
            time_of_day / 3600,
            (time_of_day % 3600) / 60,
            time_of_day % 60
        )
    }

    fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
        let z = days_since_epoch + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    fn claim_trash_destination(
        files_dir: &Path,
        info_dir: &Path,
        candidate: &str,
        info: &str,
    ) -> Result<Option<PathBuf>, String> {
        use std::io::Write as _;
        let info_path = info_dir.join(format!("{candidate}.trashinfo"));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
            Err(_) => return Err("cannot create trash info entry".to_string()),
        };
        let destination = files_dir.join(candidate);
        if std::fs::symlink_metadata(&destination).is_ok() {
            let _ = std::fs::remove_file(&info_path);
            return Ok(None);
        }
        if file.write_all(info.as_bytes()).is_err() {
            let _ = std::fs::remove_file(&info_path);
            return Err("cannot write trash info entry".to_string());
        }
        Ok(Some(destination))
    }

    fn allocate_trash_destination(
        files_dir: &Path,
        info_dir: &Path,
        name: &std::ffi::OsStr,
        info: &str,
    ) -> Result<PathBuf, String> {
        let base = name.to_string_lossy();
        if let Some(destination) = claim_trash_destination(files_dir, info_dir, &base, info)? {
            return Ok(destination);
        }
        for suffix in 2..10_000u32 {
            let candidate = format!("{base}.{suffix}");
            if let Some(destination) =
                claim_trash_destination(files_dir, info_dir, &candidate, info)?
            {
                return Ok(destination);
            }
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for attempt in 0..1000u32 {
            let candidate = format!("{base}.{}.{nanos}.{attempt}", std::process::id());
            if let Some(destination) =
                claim_trash_destination(files_dir, info_dir, &candidate, info)?
            {
                return Ok(destination);
            }
        }
        Err("cannot allocate trash destination".to_string())
    }

    pub(super) fn move_to_trash_in(trash_root: &Path, path: &Path) -> Result<(), String> {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|_| "cannot move path to trash: path is unavailable".to_string())?;
        if metadata.file_type().is_symlink() {
            return Err("path must not be a symbolic link".to_string());
        }
        let files_dir = trash_root.join("files");
        let info_dir = trash_root.join("info");
        std::fs::create_dir_all(&files_dir)
            .map_err(|_| "cannot create trash files directory".to_string())?;
        std::fs::create_dir_all(&info_dir)
            .map_err(|_| "cannot create trash info directory".to_string())?;

        let Some(file_name) = path.file_name() else {
            return Err("path must target a file or directory".to_string());
        };
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|_| "cannot resolve current directory".to_string())?
                .join(path)
        };
        let info = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encode_path(&absolute),
            deletion_date_now()
        );
        let destination = allocate_trash_destination(&files_dir, &info_dir, file_name, &info)?;
        if let Err(error) = std::fs::rename(path, &destination) {
            if error.raw_os_error() != Some(EXDEV) {
                remove_trash_info(&info_dir, &destination);
                return Err(format!("cannot move path to trash: {error}"));
            }
            // Cross-device rename: copy the tree into the trash and remove the
            // original only after the copy succeeds.
            match copy_across_devices(path, &destination) {
                Ok(()) => {
                    if let Err(remove_error) = remove_source(path) {
                        remove_trash_info(&info_dir, &destination);
                        let _ = remove_destination(&destination);
                        return Err(format!(
                            "cannot remove original path after copying to trash: {remove_error}"
                        ));
                    }
                }
                Err(copy_error) => {
                    remove_trash_info(&info_dir, &destination);
                    let _ = remove_destination(&destination);
                    return Err(format!(
                        "cannot move path to trash across filesystems: {copy_error}"
                    ));
                }
            }
        }
        Ok(())
    }

    const EXDEV: i32 = 18;

    fn remove_trash_info(info_dir: &Path, destination: &Path) {
        if let Some(dest_name) = destination.file_name() {
            let info_path = info_dir.join(format!("{}.trashinfo", dest_name.to_string_lossy()));
            let _ = std::fs::remove_file(&info_path);
        }
    }

    fn remove_destination(destination: &Path) -> std::io::Result<()> {
        match std::fs::symlink_metadata(destination) {
            Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(destination),
            Ok(_) => std::fs::remove_file(destination),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn remove_source(source: &Path) -> std::io::Result<()> {
        match std::fs::symlink_metadata(source) {
            Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(source),
            Ok(_) => std::fs::remove_file(source),
            Err(error) => Err(error),
        }
    }

    pub(super) fn copy_across_devices(source: &Path, destination: &Path) -> std::io::Result<()> {
        let metadata = std::fs::symlink_metadata(source)?;
        if metadata.is_dir() {
            std::fs::create_dir_all(destination)?;
            for entry in std::fs::read_dir(source)? {
                let entry = entry?;
                let target = destination.join(entry.file_name());
                let file_type = entry.file_type()?;
                if file_type.is_dir() {
                    copy_across_devices(&entry.path(), &target)?;
                } else if file_type.is_symlink() {
                    #[cfg(unix)]
                    {
                        let link = std::fs::read_link(entry.path())?;
                        std::os::unix::fs::symlink(link, &target)?;
                    }
                } else {
                    std::fs::copy(entry.path(), &target)?;
                }
            }
        } else {
            std::fs::copy(source, destination)?;
        }
        Ok(())
    }

    pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
        let root = trash_root_from_env()
            .ok_or_else(|| "trash directory is unavailable (HOME is not set)".to_string())?;
        move_to_trash_in(&root, path)
    }
}

#[cfg(target_os = "macos")]
fn native_move_to_trash(path: &Path) -> Result<(), String> {
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSFileManager, NSString, NSURL};
    use std::ptr;

    let path_text = NSString::from_str(&path.to_string_lossy());
    // SAFETY: `path_text` is a live NSString and `fileURLWithPath` returns an autoreleased NSURL.
    let url = unsafe { NSURL::fileURLWithPath(&path_text) };
    // SAFETY: `defaultManager` returns the shared NSFileManager singleton on any thread.
    let manager = unsafe { NSFileManager::defaultManager() };
    let mut error: *mut NSError = ptr::null_mut();
    // `error:` returns an autoreleased NSError; never take ownership of it.
    // SAFETY: `manager` and `url` are live Objective-C objects and the selector signature matches the msg_send arguments.
    let ok: Bool = unsafe {
        objc2::msg_send![
            &*manager,
            trashItemAtURL: &*url,
            resultingItemURL: ptr::null_mut::<*mut objc2::runtime::AnyObject>(),
            error: &mut error
        ]
    };
    if ok.as_bool() {
        Ok(())
    } else {
        Err("cannot move path to trash".to_string())
    }
}

#[cfg(target_os = "windows")]
fn native_move_to_trash(path: &Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct ShFileOpStructW {
        hwnd: *mut c_void,
        w_func: u32,
        p_from: *const u16,
        p_to: *const u16,
        f_flags: u16,
        f_any_operations_aborted: i32,
        h_name_mappings: *mut c_void,
        lpsz_progress_title: *const u16,
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHFileOperationW(operation: *mut ShFileOpStructW) -> i32;
    }
    const FO_DELETE: u32 = 0x0003;
    const FOF_SILENT: u16 = 0x0004;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const FOF_ALLOWUNDO: u16 = 0x0040;
    const FOF_NOERRORUI: u16 = 0x0400;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);
    let mut operation = ShFileOpStructW {
        hwnd: std::ptr::null_mut(),
        w_func: FO_DELETE,
        p_from: wide.as_ptr(),
        p_to: std::ptr::null(),
        f_flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI,
        f_any_operations_aborted: 0,
        h_name_mappings: std::ptr::null_mut(),
        lpsz_progress_title: std::ptr::null(),
    };
    // SAFETY: `wide` is double-NUL terminated and outlives the call.
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result == 0 && operation.f_any_operations_aborted == 0 {
        Ok(())
    } else if operation.f_any_operations_aborted != 0 {
        Err("trash operation was aborted".to_string())
    } else {
        Err("cannot move path to trash".to_string())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn native_move_to_trash(_path: &Path) -> Result<(), String> {
    Err("move_to_trash is not connected on this platform".to_string())
}

#[cfg(target_os = "linux")]
fn native_move_to_trash(path: &Path) -> Result<(), String> {
    linux::move_to_trash(path)
}

/// Moves `path` to the OS Trash using the default platform backend.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    move_to_trash_with(path, &NativeTrashBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingTrashBackend(RefCell<Vec<String>>);

    impl TrashBackend for RecordingTrashBackend {
        fn move_to_trash(&self, path: &Path) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push(path.to_string_lossy().into_owned());
            Ok(())
        }
    }

    struct PartialFailureBackend(RefCell<Vec<String>>);

    impl TrashBackend for PartialFailureBackend {
        fn move_to_trash(&self, path: &Path) -> Result<(), String> {
            let rendered = path.to_string_lossy().into_owned();
            self.0.borrow_mut().push(rendered.clone());
            if rendered.contains("fail") {
                Err(format!("cannot trash {rendered}\n"))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn rejects_empty_and_forwards_valid_path() {
        assert!(move_to_trash(Path::new("")).is_err());

        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        move_to_trash_with(Path::new("/tmp/doc.txt"), &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["/tmp/doc.txt".to_string()]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_trash_moves_file_and_writes_trashinfo() {
        let base = std::env::temp_dir().join(format!("ameui-trash-linux-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let trash_root = base.join("Trash");
        let source_dir = base.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        let file = source_dir.join("a b.txt");
        std::fs::write(&file, b"hello").unwrap();

        crate::platform::trash::linux::move_to_trash_in(&trash_root, &file).unwrap();
        assert!(!file.exists());
        assert_eq!(
            std::fs::read(trash_root.join("files").join("a b.txt")).unwrap(),
            b"hello"
        );
        let info =
            std::fs::read_to_string(trash_root.join("info").join("a b.txt.trashinfo")).unwrap();
        assert!(info.contains("[Trash Info]"));
        assert!(info.contains("Path="));
        assert!(info.contains("a%20b.txt"));
        assert!(info.contains("DeletionDate="));

        let second = source_dir.join("a b.txt");
        std::fs::write(&second, b"second").unwrap();
        crate::platform::trash::linux::move_to_trash_in(&trash_root, &second).unwrap();
        assert!(trash_root.join("files").join("a b.txt.2").exists());

        let missing = source_dir.join("missing.txt");
        let err =
            crate::platform::trash::linux::move_to_trash_in(&trash_root, &missing).unwrap_err();
        assert!(!err.contains("missing.txt"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_trash_preserves_rename_error_context() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("ameui-trash-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let trash_root = base.join("Trash");
        let source_dir = base.join("src");
        std::fs::create_dir_all(trash_root.join("files")).unwrap();
        std::fs::create_dir_all(trash_root.join("info")).unwrap();
        std::fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("doc.txt");
        std::fs::write(&source, b"payload").unwrap();
        let files_dir = trash_root.join("files");
        std::fs::set_permissions(&files_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let err =
            crate::platform::trash::linux::move_to_trash_in(&trash_root, &source).unwrap_err();
        let _ = std::fs::set_permissions(&files_dir, std::fs::Permissions::from_mode(0o755));
        assert!(err.starts_with("cannot move path to trash: "), "{err}");
        assert!(source.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_trash_cross_device_copy_preserves_tree() {
        let base = std::env::temp_dir().join(format!("ameui-trash-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let source = base.join("src_tree");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::write(source.join("top.txt"), b"top").unwrap();
        std::fs::write(source.join("nested").join("inner.txt"), b"inner").unwrap();
        let destination = base.join("dest_tree");
        crate::platform::trash::linux::copy_across_devices(&source, &destination).unwrap();
        assert_eq!(std::fs::read(destination.join("top.txt")).unwrap(), b"top");
        assert_eq!(
            std::fs::read(destination.join("nested").join("inner.txt")).unwrap(),
            b"inner"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_trash_never_overwrites_existing_trashinfo_or_files() {
        let base =
            std::env::temp_dir().join(format!("ameui-trash-collision-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let trash_root = base.join("Trash");
        let source_dir = base.join("src");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(trash_root.join("info")).unwrap();
        std::fs::create_dir_all(trash_root.join("files")).unwrap();
        std::fs::write(
            trash_root.join("info").join("doc.txt.trashinfo"),
            b"existing-info",
        )
        .unwrap();
        std::fs::write(trash_root.join("files").join("doc.txt"), b"existing-file").unwrap();

        let source = source_dir.join("doc.txt");
        std::fs::write(&source, b"new").unwrap();
        crate::platform::trash::linux::move_to_trash_in(&trash_root, &source).unwrap();

        assert_eq!(
            std::fs::read(trash_root.join("info").join("doc.txt.trashinfo")).unwrap(),
            b"existing-info"
        );
        assert_eq!(
            std::fs::read(trash_root.join("files").join("doc.txt")).unwrap(),
            b"existing-file"
        );
        assert_eq!(
            std::fs::read(trash_root.join("files").join("doc.txt.2")).unwrap(),
            b"new"
        );
        assert!(trash_root.join("info").join("doc.txt.2.trashinfo").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_root_dotdot_nul_control_and_dash_paths() {
        assert!(validate_trash_path(Path::new("/")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/../etc/passwd")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/bad\0name")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/bad\nname")).is_err());
        assert!(validate_trash_path(Path::new("-rf")).is_err());
        assert!(validate_trash_path(Path::new("--help")).is_err());
        assert!(validate_trash_path(Path::new(".")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/doc.txt")).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_targets() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!("ameui-trash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let target = base.join("real.txt");
        std::fs::write(&target, b"x").unwrap();
        let link = base.join("link.txt");
        symlink(&target, &link).unwrap();

        assert!(validate_trash_path(&link).is_err());
        assert!(validate_trash_path(&target).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn batch_trash_validates_before_invoking_backend() {
        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        assert!(
            move_to_trash_all_with(&[Path::new("/tmp/a.txt"), Path::new("")], &backend).is_err()
        );
        assert!(backend.0.borrow().is_empty());

        let count = move_to_trash_all_with(
            &[Path::new("/tmp/a.txt"), Path::new("/tmp/b.txt")],
            &backend,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()]
        );
    }

    #[test]
    fn batch_trash_dedupes_and_reports_partial_failures_without_paths() {
        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        let count = move_to_trash_all_with(
            &[
                Path::new("/tmp/a.txt"),
                Path::new("/tmp/a.txt"),
                Path::new("/tmp/b.txt"),
            ],
            &backend,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()]
        );

        let partial = PartialFailureBackend(RefCell::new(Vec::new()));
        let report = move_to_trash_all_with_report(
            &[Path::new("/tmp/ok.txt"), Path::new("/tmp/fail.txt")],
            &partial,
        )
        .unwrap();
        assert_eq!(report.moved, 1);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(partial.0.borrow().len(), 2);
        assert!(!report.failures[0].error.contains("/tmp/fail.txt"));
        assert!(!report.failures[0].error.contains('\n'));

        let err = move_to_trash_all_with(
            &[Path::new("/tmp/ok.txt"), Path::new("/tmp/fail.txt")],
            &partial,
        )
        .unwrap_err();
        assert!(err.contains("moved 1 of 2"));
        assert!(!err.contains("/tmp/fail.txt"));
    }
}
