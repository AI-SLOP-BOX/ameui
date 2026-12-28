//! Small platform-specific pieces shared by the library and its example host.

use std::path::Path;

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

/// Writes `bytes` to `path` via a same-directory temporary file, `sync_all`,
/// atomic rename/replace, and parent directory sync. Existing regular-file
/// permissions are preserved when readable. Symlinks, directories, FIFOs,
/// sockets, and other non-regular files are rejected without replacing or
/// truncating the destination.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let existing_permissions = match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "atomic file write requires a regular file destination",
                ));
            }
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ame");
    let pid = std::process::id();

    let (temp_path, mut temp_file) = loop {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.tmp-{pid}-{seq}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };

    let write_result = (|| -> std::io::Result<()> {
        if let Some(permissions) = existing_permissions {
            let _ = std::fs::set_permissions(&temp_path, permissions);
        }
        temp_file.write_all(bytes)?;
        temp_file.sync_all()?;
        drop(temp_file);
        replace_file(&temp_path, path)?;
        sync_directory(parent)?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    write_result
}

/// Reads a regular file up to `max_bytes`, rejecting symlinks, directories, FIFOs, sockets,
/// and oversized payloads before allocating an unbounded buffer.
pub(crate) fn read_file_bounded(path: &Path, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;

    let metadata = std::fs::symlink_metadata(path)?;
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
    let file = std::fs::File::open(path)?;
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
    fn write_file_atomic_and_read_file_bounded_reject_fifo() {
        use std::os::unix::fs::FileTypeExt;

        let dir =
            std::env::temp_dir().join(format!("ameui_atomic_fifo_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pipe = dir.join("pipe");
        let status = std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .expect("mkfifo executes");
        assert!(status.success());

        let write_err = write_file_atomic(&pipe, b"data").unwrap_err();
        assert_eq!(write_err.kind(), std::io::ErrorKind::Unsupported);
        assert!(
            std::fs::symlink_metadata(&pipe)
                .unwrap()
                .file_type()
                .is_fifo()
        );

        let read_err = read_file_bounded(&pipe, 1024).unwrap_err();
        assert_eq!(read_err.kind(), std::io::ErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_file_atomic_and_read_file_bounded_reject_unix_socket() {
        use std::os::unix::fs::FileTypeExt;
        use std::os::unix::net::UnixListener;

        let dir =
            std::env::temp_dir().join(format!("ameui_atomic_socket_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let socket_path = dir.join("sock");
        let _listener = UnixListener::bind(&socket_path).expect("unix socket binds");

        let write_err = write_file_atomic(&socket_path, b"data").unwrap_err();
        assert_eq!(write_err.kind(), std::io::ErrorKind::Unsupported);
        assert!(
            std::fs::symlink_metadata(&socket_path)
                .unwrap()
                .file_type()
                .is_socket()
        );

        let read_err = read_file_bounded(&socket_path, 1024).unwrap_err();
        assert_eq!(read_err.kind(), std::io::ErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
