//! Mobile OS state restoration contract (`onSaveInstanceState` / iOS state restoration) (#880).

/// Conservative serialized payload limit (256 KiB) to stay safely under Android Binder limits.
pub const MAX_STATE_RESTORATION_BYTES: usize = 256 * 1024;

/// Validates that a serialized restoration payload fits within `MAX_STATE_RESTORATION_BYTES`.
pub fn validate_restoration_payload(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_STATE_RESTORATION_BYTES {
        return Err(format!(
            "state restoration payload exceeds {} bytes (got {})",
            MAX_STATE_RESTORATION_BYTES,
            bytes.len()
        ));
    }
    Ok(())
}

/// Host backend contract for persisting and restoring compact UI state across process death.
pub trait StateRestorationBackend {
    fn save_state(&self, bytes: &[u8]) -> Result<(), String>;
    fn load_state(&self) -> Option<Vec<u8>>;

    /// Loads state while preserving I/O failures that [`Self::load_state`]
    /// cannot represent. Backends with no failure mode report their `Option`.
    fn load_state_checked(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.load_state())
    }
}

/// Default no-op backend used on platforms without process-death state restoration.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopStateRestorationBackend;

impl StateRestorationBackend for NoopStateRestorationBackend {
    fn save_state(&self, _bytes: &[u8]) -> Result<(), String> {
        Err("state_restoration is not connected on this platform".to_string())
    }
    fn load_state(&self) -> Option<Vec<u8>> {
        None
    }
}

/// Validates and saves `bytes` via `backend`.
pub fn save_restoration_state_with(
    bytes: &[u8],
    backend: &dyn StateRestorationBackend,
) -> Result<(), String> {
    validate_restoration_payload(bytes)?;
    backend.save_state(bytes)
}

/// Loads and validates restoration state via `backend`, surfacing restore errors.
pub fn load_restoration_state_checked_with(
    backend: &dyn StateRestorationBackend,
) -> Result<Option<Vec<u8>>, String> {
    let Some(bytes) = backend.load_state_checked()? else {
        return Ok(None);
    };
    validate_restoration_payload(&bytes)?;
    Ok(Some(bytes))
}

/// Environment variable pointing at the desktop restoration state file.
pub const STATE_RESTORATION_PATH_ENV: &str = "AMEUI_STATE_RESTORATION_PATH";

/// File-backed restoration backend for desktop lifecycle hooks.
///
/// Writes atomically via a sibling temporary file so a crash during save does
/// not truncate the previous state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStateRestorationBackend {
    path: std::path::PathBuf,
}

impl FileStateRestorationBackend {
    /// Creates a backend persisting to `path`.
    #[must_use]
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Creates a backend from [`STATE_RESTORATION_PATH_ENV`], if set.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        std::env::var_os(STATE_RESTORATION_PATH_ENV).map(Self::new)
    }

    /// Returns the backing file path.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl StateRestorationBackend for FileStateRestorationBackend {
    fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
        validate_restoration_payload(bytes)?;
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create state directory: {error}"))?;
        }
        crate::atomic_file::write_file_atomic(&self.path, bytes)
            .map_err(|error| format!("cannot write restoration state: {error}"))
    }

    fn load_state(&self) -> Option<Vec<u8>> {
        self.load_state_checked().ok().flatten()
    }

    fn load_state_checked(&self) -> Result<Option<Vec<u8>>, String> {
        use std::io::Read;
        let file = match std::fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(format!("cannot read restoration state: {error}"));
            }
        };
        let mut bytes = Vec::new();
        file.take((MAX_STATE_RESTORATION_BYTES as u64).saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| format!("cannot read restoration state: {error}"))?;
        Ok(Some(bytes))
    }
}

/// Native restoration backend; on desktop it uses the file configured via
/// [`STATE_RESTORATION_PATH_ENV`]. Mobile lifecycle bridges (Android
/// `onSaveInstanceState` / iOS state restoration coding) register state through
/// the same backend contract.
#[derive(Clone, Debug, Default)]
pub struct NativeStateRestorationBackend;

impl StateRestorationBackend for NativeStateRestorationBackend {
    fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
        match FileStateRestorationBackend::from_env() {
            Some(backend) => backend.save_state(bytes),
            None => Err(format!(
                "no restoration backend is configured (set {STATE_RESTORATION_PATH_ENV})"
            )),
        }
    }

    fn load_state(&self) -> Option<Vec<u8>> {
        FileStateRestorationBackend::from_env()?.load_state()
    }
}

/// Validates and saves `bytes` using the default platform backend.
pub fn save_restoration_state(bytes: &[u8]) -> Result<(), String> {
    save_restoration_state_with(bytes, &NativeStateRestorationBackend)
}

/// Loads saved restoration state using the default platform backend.
#[must_use]
pub fn load_restoration_state() -> Option<Vec<u8>> {
    load_restoration_state_checked_with(&NativeStateRestorationBackend)
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MemoryState(RefCell<Option<Vec<u8>>>);
    impl StateRestorationBackend for MemoryState {
        fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
            *self.0.borrow_mut() = Some(bytes.to_vec());
            Ok(())
        }
        fn load_state(&self) -> Option<Vec<u8>> {
            self.0.borrow().clone()
        }
    }

    #[test]
    fn enforces_limit_and_roundtrips_state() {
        let oversized = vec![0u8; MAX_STATE_RESTORATION_BYTES + 1];
        let backend = MemoryState(RefCell::new(None));
        assert!(save_restoration_state_with(&oversized, &backend).is_err());
        assert!(save_restoration_state_with(b"tab=2", &NoopStateRestorationBackend).is_err());
        assert_eq!(
            load_restoration_state_checked_with(&NoopStateRestorationBackend),
            Ok(None)
        );
        assert_eq!(NoopStateRestorationBackend.load_state(), None);

        save_restoration_state_with(b"tab=2", &backend).unwrap();
        assert_eq!(backend.load_state().as_deref(), Some(b"tab=2".as_slice()));
        assert_eq!(
            load_restoration_state_checked_with(&backend)
                .unwrap()
                .as_deref(),
            Some(b"tab=2".as_slice())
        );
    }

    #[test]
    fn file_backend_roundtrips_and_surfaces_invalid_payload() {
        let dir =
            std::env::temp_dir().join(format!("ameui-state-restoration-{}", std::process::id()));
        let path = dir.join("state.bin");
        let _ = std::fs::remove_file(&path);
        let backend = FileStateRestorationBackend::new(&path);
        assert_eq!(load_restoration_state_checked_with(&backend), Ok(None));

        save_restoration_state_with(b"screen=settings", &backend).unwrap();
        assert_eq!(
            load_restoration_state_checked_with(&backend)
                .unwrap()
                .as_deref(),
            Some(b"screen=settings".as_slice())
        );
        assert_eq!(backend.path(), path.as_path());
        assert!(
            save_restoration_state_with(&vec![1u8; MAX_STATE_RESTORATION_BYTES + 1], &backend)
                .is_err()
        );

        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("state.bin")]);

        // A corrupted oversized file on disk is rejected rather than restored.
        std::fs::write(&path, vec![0u8; MAX_STATE_RESTORATION_BYTES + 1]).unwrap();
        assert!(load_restoration_state_checked_with(&backend).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_backend_reports_unreadable_state_instead_of_treating_it_as_absent() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-state-restoration-unreadable-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.bin");
        std::fs::create_dir_all(&path).unwrap();

        let backend = FileStateRestorationBackend::new(&path);
        assert!(backend.load_state_checked().is_err());
        assert!(load_restoration_state_checked_with(&backend).is_err());
        assert_eq!(backend.load_state(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_backend_bounds_load_allocation() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-state-restoration-bounded-{}",
            std::process::id()
        ));
        let path = dir.join("state.bin");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, vec![0u8; MAX_STATE_RESTORATION_BYTES * 2]).unwrap();

        let backend = FileStateRestorationBackend::new(&path);
        let loaded = backend.load_state().unwrap();
        assert_eq!(loaded.len(), MAX_STATE_RESTORATION_BYTES + 1);
        assert!(load_restoration_state_checked_with(&backend).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
