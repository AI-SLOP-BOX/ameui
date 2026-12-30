//! Bounded mobile background task lease contract (`beginBackgroundTask` / `WorkManager`) (#872).

/// Opaque handle representing an active OS background-execution lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundTaskHandle {
    pub id: u64,
    pub name: String,
}

/// Host backend contract for acquiring and releasing bounded background execution leases.
pub trait BackgroundTaskBackend: Send + Sync {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String>;
    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String>;
}

type HostBackgroundTaskBackend = std::sync::Arc<dyn BackgroundTaskBackend>;

static HOST_BACKGROUND_TASK_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostBackgroundTaskBackend>>,
> = std::sync::OnceLock::new();

fn host_background_task_slot() -> &'static std::sync::Mutex<Option<HostBackgroundTaskBackend>> {
    HOST_BACKGROUND_TASK_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host background task backend (for example an iOS
/// `UIApplication.beginBackgroundTask` or Android `WorkManager` shim).
/// Registering `None` clears the host backend, causing
/// [`NativeBackgroundTaskBackend`] to return an explicit error.
pub fn register_host_background_task_backend(
    backend: Option<std::sync::Arc<dyn BackgroundTaskBackend>>,
) {
    if let Ok(mut slot) = host_background_task_slot().lock() {
        *slot = backend;
    }
}

/// Native background task backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards lease begin and end calls.
/// - No adapter registered: returns an explicit error instead of issuing
///   synthetic leases.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBackgroundTaskBackend;

impl BackgroundTaskBackend for NativeBackgroundTaskBackend {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        let Ok(slot) = host_background_task_slot().lock() else {
            return Err("background task host backend unavailable".to_string());
        };
        match slot.as_ref() {
            Some(backend) => backend.begin_task(name),
            None => Err("background task host backend unavailable".to_string()),
        }
    }

    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
        let Ok(slot) = host_background_task_slot().lock() else {
            return Err("background task host backend unavailable".to_string());
        };
        match slot.as_ref() {
            Some(backend) => backend.end_task(handle),
            None => Err("background task host backend unavailable".to_string()),
        }
    }
}

/// Default no-op backend issuing synthetic local lease IDs.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBackgroundTaskBackend;

impl BackgroundTaskBackend for NoopBackgroundTaskBackend {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        Ok(BackgroundTaskHandle {
            id: 0,
            name: name.to_string(),
        })
    }

    fn end_task(&self, _handle: &BackgroundTaskHandle) -> Result<(), String> {
        Ok(())
    }
}

/// Starts a named background task lease via `backend`.
pub fn begin_background_task_with(
    name: &str,
    backend: &dyn BackgroundTaskBackend,
) -> Result<BackgroundTaskHandle, String> {
    if name.trim().is_empty() {
        return Err("background task name must not be empty".to_string());
    }
    backend.begin_task(name)
}

/// Ends a background task lease via `backend`.
pub fn end_background_task_with(
    handle: &BackgroundTaskHandle,
    backend: &dyn BackgroundTaskBackend,
) -> Result<(), String> {
    backend.end_task(handle)
}

/// Tracks active background task leases to prevent duplicate release calls.
#[derive(Clone, Debug, Default)]
pub struct BackgroundTaskRegistry {
    active: Vec<BackgroundTaskHandle>,
}

impl BackgroundTaskRegistry {
    /// Returns the number of currently active task leases.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Returns `true` when a lease with `id` is currently tracked as active.
    #[must_use]
    pub fn is_active(&self, id: u64) -> bool {
        self.active.iter().any(|h| h.id == id)
    }

    /// Starts a named background task lease and records it as active.
    pub fn begin(
        &mut self,
        name: &str,
        backend: &dyn BackgroundTaskBackend,
    ) -> Result<BackgroundTaskHandle, String> {
        let handle = begin_background_task_with(name, backend)?;
        self.active.push(handle.clone());
        Ok(handle)
    }

    /// Ends a tracked task lease. Returns `Ok(false)` if it was already ended or unknown.
    pub fn end(&mut self, id: u64, backend: &dyn BackgroundTaskBackend) -> Result<bool, String> {
        let Some(pos) = self.active.iter().position(|h| h.id == id) else {
            return Ok(false);
        };
        let handle = self.active.remove(pos);
        match end_background_task_with(&handle, backend) {
            Ok(()) => Ok(true),
            Err(err) => {
                self.active.insert(pos, handle);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct RecordingTasks(Mutex<Vec<u64>>);
    impl BackgroundTaskBackend for RecordingTasks {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            let mut ids = self.0.lock().unwrap();
            let id = (ids.len() as u64) + 1;
            ids.push(id);
            Ok(BackgroundTaskHandle {
                id,
                name: name.to_string(),
            })
        }
        fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
            self.0.lock().unwrap().retain(|id| *id != handle.id);
            Ok(())
        }
    }

    #[test]
    fn acquires_and_releases_task_lease() {
        let backend = RecordingTasks(Mutex::new(Vec::new()));
        assert!(begin_background_task_with(" ", &backend).is_err());
        let handle = begin_background_task_with("flush_uploads", &backend).unwrap();
        assert_eq!(backend.0.lock().unwrap().len(), 1);
        end_background_task_with(&handle, &backend).unwrap();
        assert!(backend.0.lock().unwrap().is_empty());
    }

    #[test]
    fn registry_tracks_active_leases_and_prevents_double_end() {
        let backend = RecordingTasks(Mutex::new(Vec::new()));
        let mut reg = BackgroundTaskRegistry::default();
        let h1 = reg.begin("sync", &backend).unwrap();
        assert_eq!(reg.active_count(), 1);
        assert!(reg.is_active(h1.id));

        assert_eq!(reg.end(h1.id, &backend), Ok(true));
        assert_eq!(reg.active_count(), 0);
        assert!(!reg.is_active(h1.id));
        assert_eq!(reg.end(h1.id, &backend), Ok(false));
    }
}
