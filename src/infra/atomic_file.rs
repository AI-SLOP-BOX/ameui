//! Small platform-specific pieces shared by the library and its example host.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
use std::path::{Path, PathBuf};

#[cfg(not(windows))]
pub(crate) fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(temporary, destination)
}

#[cfg(windows)]
pub(crate) fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let target = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    // SAFETY: both path buffers are NUL-terminated UTF-16 and remain alive for
    // the call; MoveFileExW does not retain either pointer after returning.
    let replaced = unsafe {
        MoveFileExW(
            source.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
pub(crate) fn sync_directory(directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    // Windows replacement uses MOVEFILE_WRITE_THROUGH. Other platforms do not
    // currently expose a portable directory-sync operation through std.
    Ok(())
}

const MAX_FILE_NAME_BYTES: usize = 255;
const MAX_TEMP_ATTEMPTS: usize = 128;

pub(crate) struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn validate_path(path: &Path) -> std::io::Result<()> {
    let raw = path.as_os_str().as_encoded_bytes();
    if raw.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "atomic file path must not be empty",
        ));
    }
    if raw.contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "atomic file path must not contain NUL",
        ));
    }
    let Some(file_name) = path.file_name() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "atomic file path must include a file name",
        ));
    };
    if file_name.as_encoded_bytes().len() > MAX_FILE_NAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "atomic file name exceeds 255 bytes",
        ));
    }
    Ok(())
}

fn random_temp_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("cannot generate random temporary name: {error}"),
        )
    })?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

pub(crate) fn create_private_temp_file(
    parent: &Path,
    prefix: &str,
    suffix: &str,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let mut open_options = std::fs::OpenOptions::new();
    open_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open_options.mode(0o600);
    }
    let mut collision = None;
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let candidate = parent.join(format!("{prefix}{}{suffix}", random_temp_token()?));
        match open_options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                collision = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(collision.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create a unique temporary file",
        )
    }))
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().create(path)
}

pub(crate) fn create_private_temp_dir(parent: &Path, prefix: &str) -> std::io::Result<PathBuf> {
    let mut collision = None;
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let candidate = parent.join(format!("{prefix}{}", random_temp_token()?));
        match create_private_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                collision = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(collision.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create a unique temporary directory",
        )
    }))
}

fn regular_file_or_missing(path: &Path) -> std::io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "atomic file write requires a regular file destination",
                ));
            }
            Ok(Some(metadata))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes `bytes` to `path` via a same-directory temporary file, `sync_all`,
/// atomic rename/replace, and parent directory sync. New files are created
/// with mode `0600` on Unix. Existing regular-file permissions are preserved
/// when readable. Symlinks and directories are rejected without truncating
/// the destination.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    validate_path(path)?;
    let existing_metadata = regular_file_or_missing(path)?;
    let existing_permissions = existing_metadata.map(|metadata| metadata.permissions());

    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };

    let (temp_path, mut temp_file) = create_private_temp_file(parent, ".ameui-", ".tmp")?;
    let mut guard = TempFileGuard::new(temp_path.clone());

    (|| -> std::io::Result<()> {
        temp_file.write_all(bytes)?;
        temp_file.sync_all()?;
        if !temp_file.metadata()?.file_type().is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "atomic file write temporary path is not a regular file",
            ));
        }
        // Apply the destination's permissions only after the payload is on
        // disk, so a permissive destination mode never exposes a partially
        // written temporary file (or allows another local user to modify it).
        if let Some(permissions) = existing_permissions {
            temp_file.set_permissions(permissions)?;
            temp_file.sync_all()?;
        }
        // Re-check the destination right before replacement to narrow the
        // window between the initial type check and the atomic rename.
        let _ = regular_file_or_missing(path)?;
        drop(temp_file);
        replace_file(&temp_path, path)?;
        guard.disarm();
        sync_directory(parent)?;
        Ok(())
    })()
}

/// Reads a regular file up to `max_bytes`, rejecting symlinks, directories,
/// and oversized payloads before allocating an unbounded buffer.
pub fn read_file_bounded(path: &Path, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;

    validate_path(path)?;
    let path_metadata = std::fs::symlink_metadata(path)?;
    if !path_metadata.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "bounded file read requires a regular file source",
        ));
    }
    if path_metadata.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds bounded read limit",
        ));
    }

    let file = open_read_no_follow(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "bounded file read requires a regular file source",
        ));
    }
    if metadata.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds bounded read limit",
        ));
    }
    let mut buf = Vec::with_capacity(metadata.len() as usize);
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds bounded read limit",
        ));
    }
    Ok(buf)
}

#[cfg(unix)]
fn open_read_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(o_nofollow())
        .open(path)
}

#[cfg(unix)]
fn o_nofollow() -> i32 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        0o400000
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        0x0100
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    {
        0
    }
}

#[cfg(not(unix))]
fn open_read_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_file_atomic_creates_and_replaces_without_temp_files() {
        let dir =
            std::env::temp_dir().join(format!("ameui_atomic_write_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("doc.txt");

        write_file_atomic(&target, b"first").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");

        write_file_atomic(&target, b"second-version").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second-version");

        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_file_atomic_rejects_directory_without_leaving_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_dir_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = write_file_atomic(&dir, b"data").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_file_atomic_rejects_symlink_and_preserves_target() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_symlink_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.txt");
        let link = dir.join("link.txt");
        std::fs::write(&real, b"keep-me").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let err = write_file_atomic(&link, b"overwrite").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
        assert_eq!(std::fs::read(&real).unwrap(), b"keep-me");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_file_bounded_enforces_size_limit() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_read_bounded_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("state.json");
        write_file_atomic(&target, b"0123456789").unwrap();

        assert_eq!(read_file_bounded(&target, 10).unwrap(), b"0123456789");
        let err = read_file_bounded(&target, 9).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_file_atomic_uses_private_creation_mode_and_preserves_mode() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_mode_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let created = dir.join("created.txt");
        write_file_atomic(&created, b"fresh").unwrap();
        let mode = std::fs::metadata(&created).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let preserved = dir.join("preserved.txt");
        std::fs::write(&preserved, b"old").unwrap();
        std::fs::set_permissions(&preserved, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_file_atomic(&preserved, b"updated").unwrap();
        let mode = std::fs::metadata(&preserved).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        assert_eq!(std::fs::read(&preserved).unwrap(), b"updated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_file_atomic_does_not_expose_temp_with_destination_permissions() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_permission_window_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("shared.txt");
        std::fs::write(&target, b"old").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();

        let payload = vec![0xABu8; 64 * 1024 * 1024];
        let payload_len = payload.len() as u64;
        let stop = Arc::new(AtomicBool::new(false));
        let exposed = Arc::new(AtomicBool::new(false));
        let monitor = {
            let stop = Arc::clone(&stop);
            let exposed = Arc::clone(&exposed);
            let dir = dir.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for entry in entries.flatten() {
                            if !entry
                                .file_name()
                                .to_string_lossy()
                                .starts_with(".ameui-")
                            {
                                continue;
                            }
                            if let Ok(metadata) = entry.metadata()
                                && metadata.permissions().mode() & 0o077 != 0
                                && metadata.len() < payload_len
                            {
                                exposed.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    std::thread::yield_now();
                    std::thread::sleep(Duration::from_micros(200));
                }
            })
        };

        write_file_atomic(&target, &payload).unwrap();
        stop.store(true, Ordering::Relaxed);
        monitor.join().unwrap();

        assert!(
            !exposed.load(Ordering::Relaxed),
            "temporary file was made group/world-accessible before the write finished"
        );
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn private_temp_helpers_use_restrictive_modes_and_random_names() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_private_temp_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let (file_a, mut handle) = create_private_temp_file(&dir, "ameui-test-", ".tmp").unwrap();
        handle.write_all(b"payload").unwrap();
        let (file_b, _handle_b) = create_private_temp_file(&dir, "ameui-test-", ".tmp").unwrap();
        assert_ne!(file_a, file_b);
        assert_eq!(std::fs::read(&file_a).unwrap(), b"payload");
        assert_eq!(
            std::fs::metadata(&file_a).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let sub_a = create_private_temp_dir(&dir, "ameui-test-dir-").unwrap();
        let sub_b = create_private_temp_dir(&dir, "ameui-test-dir-").unwrap();
        assert_ne!(sub_a, sub_b);
        assert_eq!(
            std::fs::metadata(&sub_a).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let mut disarmed = TempFileGuard::new(file_a.clone());
        disarmed.disarm();
        drop(disarmed);
        assert!(file_a.exists());
        drop(TempFileGuard::new(file_a.clone()));
        assert!(!file_a.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_file_atomic_rejects_nul_and_overlong_names() {
        let empty = Path::new("");
        assert_eq!(
            write_file_atomic(empty, b"x").unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert_eq!(
            write_file_atomic(Path::new("bad\0name.txt"), b"x")
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );

        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_name_length_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let overlong = dir.join("a".repeat(MAX_FILE_NAME_BYTES + 1));
        assert_eq!(
            write_file_atomic(&overlong, b"x").unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        let maximum = dir.join("a".repeat(MAX_FILE_NAME_BYTES));
        write_file_atomic(&maximum, b"bounded").unwrap();
        assert_eq!(std::fs::read(&maximum).unwrap(), b"bounded");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_file_guard_cleans_up_on_drop() {
        let dir =
            std::env::temp_dir().join(format!("ameui_atomic_guard_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pending.tmp");
        std::fs::write(&path, b"partial").unwrap();
        {
            let _guard = TempFileGuard::new(path.clone());
        }
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn read_file_bounded_rejects_symlinks_and_reports_size_from_open_file() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_read_symlink_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.txt");
        std::fs::write(&real, b"payload").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            read_file_bounded(&link, 64).unwrap_err().kind(),
            std::io::ErrorKind::Unsupported
        );
        assert_eq!(
            read_file_bounded(Path::new("bad\0name.txt"), 64)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Writes `bytes` to a sibling temporary file and atomically replaces `destination`.
#[allow(dead_code)]
pub fn atomic_write(destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_file_atomic(destination, bytes)
}

#[cfg(test)]
mod atomic_write_parallel_tests {
    use super::*;

    #[test]
    fn parallel_atomic_writes_with_same_stem_do_not_clobber_each_other() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_parallel_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("state.json");
        let txt = dir.join("state.txt");

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    atomic_write(&json, b"json-body").unwrap();
                    atomic_write(&txt, b"txt-body").unwrap();
                });
            }
        });

        assert_eq!(std::fs::read(&json).unwrap(), b"json-body");
        assert_eq!(std::fs::read(&txt).unwrap(), b"txt-body");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
