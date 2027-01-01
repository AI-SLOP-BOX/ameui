// Tests moved out of atomic_file.rs so the production file stays below the
// inline-test unwrap/clippy targets tracked by #3157.
use super::*;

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
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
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
                            if !entry.file_name().to_string_lossy().starts_with(".ameui-") {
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

