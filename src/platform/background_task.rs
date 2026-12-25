//! Bounded mobile background task lease contract (`beginBackgroundTask` / `WorkManager`) (#872).

/// Opaque handle representing an active OS background-execution lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundTaskHandle {
    pub id: u64,
    pub name: String,
}

/// Host backend contract for acquiring and releasing bounded background execution leases.
pub trait BackgroundTaskBackend {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String>;
    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String>;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingTasks(RefCell<Vec<u64>>);
    impl BackgroundTaskBackend for RecordingTasks {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            let id = (self.0.borrow().len() as u64) + 1;
            self.0.borrow_mut().push(id);
            Ok(BackgroundTaskHandle {
                id,
                name: name.to_string(),
            })
        }
        fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
            self.0.borrow_mut().retain(|id| *id != handle.id);
            Ok(())
        }
    }

    #[test]
    fn acquires_and_releases_task_lease() {
        let backend = RecordingTasks(RefCell::new(Vec::new()));
        assert!(begin_background_task_with(" ", &backend).is_err());
        let handle = begin_background_task_with("flush_uploads", &backend).unwrap();
        assert_eq!(backend.0.borrow().len(), 1);
        end_background_task_with(&handle, &backend).unwrap();
        assert!(backend.0.borrow().is_empty());
    }
}
