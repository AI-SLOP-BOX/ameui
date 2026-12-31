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
pub trait StateRestorationBackend: Send + Sync {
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

/// Default application data subdirectory used for desktop state restoration.
pub const STATE_RESTORATION_DIR_NAME: &str = "ameui";
/// Default restoration state filename under the application data directory.
pub const STATE_RESTORATION_FILE_NAME: &str = "state_restoration.bin";

/// Resolves the restoration state file path from the environment override or
/// the application data directory.
pub fn default_state_restoration_path(
    env_override: Option<std::path::PathBuf>,
    data_dir: Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    if let Some(path) = env_override {
        return Some(path);
    }
    data_dir.map(|dir| {
        dir.join(STATE_RESTORATION_DIR_NAME)
            .join(STATE_RESTORATION_FILE_NAME)
    })
}

/// Resolves the default desktop restoration state path for this process.
#[must_use]
pub fn native_state_restoration_path() -> Option<std::path::PathBuf> {
    default_state_restoration_path(
        FileStateRestorationBackend::from_env().map(|backend| backend.path().to_path_buf()),
        super::os_dirs::app_data_dir(),
    )
}

type HostStateRestorationBackend = std::sync::Arc<dyn StateRestorationBackend>;

thread_local! {
    static HOST_STATE_RESTORATION_BACKEND: std::cell::RefCell<
        Option<HostStateRestorationBackend>,
    > = const { std::cell::RefCell::new(None) };
}

/// Registers the thread-local host restoration backend used by mobile
/// lifecycles (Android `onSaveInstanceState` / Bundle and iOS `UIScene`
/// restoration bridges). Registering `None` clears the host backend.
pub fn register_host_state_restoration_backend(
    backend: Option<std::sync::Arc<dyn StateRestorationBackend>>,
) {
    HOST_STATE_RESTORATION_BACKEND.with(|slot| {
        *slot.borrow_mut() = backend;
    });
}

fn host_state_restoration_backend() -> Option<HostStateRestorationBackend> {
    HOST_STATE_RESTORATION_BACKEND.with(|slot| slot.borrow().clone())
}

/// Native restoration backend; on desktop it persists atomically to the
/// application data directory (or [`STATE_RESTORATION_PATH_ENV`]). On Web it
/// uses `sessionStorage`. Mobile lifecycle bridges (Android `onSaveInstanceState`
/// / iOS `UIScene` state restoration coding) register state through
/// [`register_host_state_restoration_backend`].
#[derive(Clone, Debug, Default)]
pub struct NativeStateRestorationBackend;

#[cfg(target_arch = "wasm32")]
fn web_save_state(bytes: &[u8]) -> Result<(), String> {
    use base64::Engine as _;
    let window = web_sys::window().ok_or_else(|| "browser Window is unavailable".to_string())?;
    let storage = window
        .session_storage()
        .map_err(|_| "browser sessionStorage is unavailable".to_string())?
        .ok_or_else(|| "browser sessionStorage is unavailable".to_string())?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    storage
        .set_item("ameui.state_restoration", &encoded)
        .map_err(|_| "could not persist state to sessionStorage".to_string())
}

fn decode_web_restoration_state(encoded: &str) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let max_encoded = (MAX_STATE_RESTORATION_BYTES / 3 + 1) * 4;
    if encoded.len() > max_encoded {
        return Err("stored restoration state exceeds size limit".to_string());
    }
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| "stored restoration state is not valid base64".to_string())
}

#[cfg(target_arch = "wasm32")]
fn web_load_state() -> Result<Option<Vec<u8>>, String> {
    let Some(window) = web_sys::window() else {
        return Ok(None);
    };
    let storage = window
        .session_storage()
        .map_err(|_| "browser sessionStorage is unavailable".to_string())?
        .ok_or_else(|| "browser sessionStorage is unavailable".to_string())?;
    let stored = storage
        .get_item("ameui.state_restoration")
        .map_err(|_| "could not read state from sessionStorage".to_string())?;
    let Some(encoded) = stored else {
        return Ok(None);
    };
    decode_web_restoration_state(&encoded).map(Some)
}

impl StateRestorationBackend for NativeStateRestorationBackend {
    fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
        validate_restoration_payload(bytes)?;
        if let Some(backend) = host_state_restoration_backend() {
            return backend.save_state(bytes);
        }
        #[cfg(target_arch = "wasm32")]
        {
            web_save_state(bytes)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = native_state_restoration_path().ok_or_else(|| {
                "no restoration backend is configured (app data dir is unavailable)".to_string()
            })?;
            FileStateRestorationBackend::new(path).save_state(bytes)
        }
    }

    fn load_state(&self) -> Option<Vec<u8>> {
        self.load_state_checked().ok().flatten()
    }

    fn load_state_checked(&self) -> Result<Option<Vec<u8>>, String> {
        if let Some(backend) = host_state_restoration_backend() {
            return backend.load_state_checked();
        }
        #[cfg(target_arch = "wasm32")]
        {
            web_load_state()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = native_state_restoration_path() else {
                return Ok(None);
            };
            FileStateRestorationBackend::new(path).load_state_checked()
        }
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
    use std::sync::Mutex;

    struct MemoryState(Mutex<Option<Vec<u8>>>);
    impl StateRestorationBackend for MemoryState {
        fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(bytes.to_vec());
            Ok(())
        }
        fn load_state(&self) -> Option<Vec<u8>> {
            self.0.lock().unwrap().clone()
        }
    }

    #[test]
    fn enforces_limit_and_roundtrips_state() {
        let oversized = vec![0u8; MAX_STATE_RESTORATION_BYTES + 1];
        let backend = MemoryState(Mutex::new(None));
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
    fn host_bridge_backend_takes_precedence() {
        struct Stub(Mutex<Option<Vec<u8>>>);
        impl StateRestorationBackend for Stub {
            fn save_state(&self, bytes: &[u8]) -> Result<(), String> {
                *self.0.lock().unwrap() = Some(bytes.to_vec());
                Ok(())
            }
            fn load_state(&self) -> Option<Vec<u8>> {
                self.0.lock().unwrap().clone()
            }
        }
        register_host_state_restoration_backend(Some(std::sync::Arc::new(Stub(Mutex::new(None)))));
        save_restoration_state(b"tabs=3").unwrap();
        assert_eq!(
            load_restoration_state().as_deref(),
            Some(b"tabs=3".as_slice())
        );
        register_host_state_restoration_backend(None);
    }

    #[test]
    fn resolves_default_state_path_from_env_or_data_dir() {
        let env_path = std::path::PathBuf::from("/tmp/custom-state.bin");
        assert_eq!(
            default_state_restoration_path(Some(env_path.clone()), Some("/data".into())),
            Some(env_path)
        );
        assert_eq!(
            default_state_restoration_path(None, Some("/data".into())),
            Some(
                std::path::PathBuf::from("/data")
                    .join(STATE_RESTORATION_DIR_NAME)
                    .join(STATE_RESTORATION_FILE_NAME)
            )
        );
        assert_eq!(default_state_restoration_path(None, None), None);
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
