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

/// Validates and saves `bytes` using the default platform backend.
pub fn save_restoration_state(bytes: &[u8]) -> Result<(), String> {
    save_restoration_state_with(bytes, &NoopStateRestorationBackend)
}

/// Loads saved restoration state using the default platform backend.
#[must_use]
pub fn load_restoration_state() -> Option<Vec<u8>> {
    NoopStateRestorationBackend.load_state()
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
        assert!(save_restoration_state(b"tab=2").is_err());
        assert_eq!(load_restoration_state(), None);

        save_restoration_state_with(b"tab=2", &backend).unwrap();
        assert_eq!(backend.load_state().as_deref(), Some(b"tab=2".as_slice()));
    }
}
