//! Media volume and mute control contract (#2621).
//!
//! Backends map to `AVAudioSession.outputVolume` + `MPVolumeView` (iOS),
//! `AudioManager.STREAM_MUSIC` (Android), or a host audio mixer on desktop.

/// Errors reported by volume backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VolumeError {
    Unsupported,
    InvalidVolume(String),
    Backend(String),
}

impl std::fmt::Display for VolumeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("volume control is unsupported on this host"),
            Self::InvalidVolume(reason) => write!(f, "invalid volume: {reason}"),
            Self::Backend(reason) => write!(f, "volume backend error: {reason}"),
        }
    }
}

impl std::error::Error for VolumeError {}

/// Normalizes a requested volume into `0.0..=1.0`. Non-finite values are
/// rejected; finite values are clamped.
pub fn normalize_volume(value: f32) -> Result<f32, VolumeError> {
    if !value.is_finite() {
        return Err(VolumeError::InvalidVolume(
            "volume must be finite".to_string(),
        ));
    }
    Ok(value.clamp(0.0, 1.0))
}

/// Listener identifier returned by [`VolumeControllerBackend::add_listener`].
pub type VolumeListenerId = u64;

/// Callback invoked when the system media volume or mute state changes.
pub type VolumeListener = std::sync::Arc<dyn Fn(f32) + Send + Sync>;

/// Backend contract for media volume / mute state.
pub trait VolumeControllerBackend: Send + Sync {
    /// Returns the current volume in `0.0..=1.0`.
    fn get_volume(&self) -> Result<f32, VolumeError>;
    /// Sets the volume (finite values are clamped to `0.0..=1.0`).
    fn set_volume(&self, volume: f32) -> Result<(), VolumeError>;
    /// Returns whether audio is muted.
    fn is_muted(&self) -> Result<bool, VolumeError>;
    /// Sets the mute state.
    fn set_muted(&self, muted: bool) -> Result<(), VolumeError>;
    /// Subscribes to volume changes and returns a handle for removal. The
    /// default implementation returns [`VolumeError::Unsupported`].
    fn add_listener(&self, _listener: VolumeListener) -> Result<VolumeListenerId, VolumeError> {
        Err(VolumeError::Unsupported)
    }
    /// Removes a previously added listener.
    fn remove_listener(&self, _id: VolumeListenerId) -> Result<(), VolumeError> {
        Err(VolumeError::Unsupported)
    }
}

/// Default no-op volume backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopVolumeControllerBackend;

impl VolumeControllerBackend for NoopVolumeControllerBackend {
    fn get_volume(&self) -> Result<f32, VolumeError> {
        Err(VolumeError::Unsupported)
    }

    fn set_volume(&self, volume: f32) -> Result<(), VolumeError> {
        normalize_volume(volume)?;
        Err(VolumeError::Unsupported)
    }

    fn is_muted(&self) -> Result<bool, VolumeError> {
        Err(VolumeError::Unsupported)
    }

    fn set_muted(&self, _muted: bool) -> Result<(), VolumeError> {
        Err(VolumeError::Unsupported)
    }
}

/// Thread-safe in-memory reference backend used by tests and host shims.
#[derive(Debug, Default)]
pub struct MemoryVolumeControllerBackend {
    inner: std::sync::Mutex<MemoryVolumeInner>,
}

#[derive(Default)]
struct MemoryVolumeInner {
    volume: f32,
    muted: bool,
    next_listener_id: VolumeListenerId,
    listeners: Vec<(VolumeListenerId, VolumeListener)>,
}

impl std::fmt::Debug for MemoryVolumeInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryVolumeInner")
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("next_listener_id", &self.next_listener_id)
            .field("listeners", &self.listeners.len())
            .finish()
    }
}

impl MemoryVolumeControllerBackend {
    /// Creates a backend at `volume` (clamped) and unmuted.
    #[must_use]
    pub fn new(volume: f32) -> Self {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            inner: std::sync::Mutex::new(MemoryVolumeInner {
                volume,
                muted: false,
                next_listener_id: 1,
                listeners: Vec::new(),
            }),
        }
    }

    /// Simulates an external (hardware button) volume change and notifies
    /// listeners; clamped to `0.0..=1.0`.
    pub fn simulate_external_change(&self, volume: f32) -> Result<(), VolumeError> {
        let volume = normalize_volume(volume)?;
        let listeners = {
            let mut inner = self
                .inner
                .lock()
                .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))?;
            inner.volume = volume;
            inner.listeners.clone()
        };
        for (_, listener) in listeners {
            listener(volume);
        }
        Ok(())
    }
}

impl VolumeControllerBackend for MemoryVolumeControllerBackend {
    fn get_volume(&self) -> Result<f32, VolumeError> {
        self.inner
            .lock()
            .map(|i| i.volume)
            .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))
    }

    fn set_volume(&self, volume: f32) -> Result<(), VolumeError> {
        let volume = normalize_volume(volume)?;
        let listeners = {
            let mut inner = self
                .inner
                .lock()
                .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))?;
            inner.volume = volume;
            inner.listeners.clone()
        };
        for (_, listener) in listeners {
            listener(volume);
        }
        Ok(())
    }

    fn is_muted(&self) -> Result<bool, VolumeError> {
        self.inner
            .lock()
            .map(|i| i.muted)
            .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))
    }

    fn set_muted(&self, muted: bool) -> Result<(), VolumeError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))?;
        inner.muted = muted;
        Ok(())
    }

    fn add_listener(&self, listener: VolumeListener) -> Result<VolumeListenerId, VolumeError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))?;
        let id = inner.next_listener_id;
        inner.next_listener_id += 1;
        inner.listeners.push((id, listener));
        Ok(id)
    }

    fn remove_listener(&self, id: VolumeListenerId) -> Result<(), VolumeError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| VolumeError::Backend("volume lock poisoned".to_string()))?;
        inner.listeners.retain(|(existing, _)| *existing != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_rejects_non_finite() {
        assert_eq!(normalize_volume(0.5), Ok(0.5));
        assert_eq!(normalize_volume(-1.0), Ok(0.0));
        assert_eq!(normalize_volume(3.0), Ok(1.0));
        assert!(normalize_volume(f32::NAN).is_err());
        assert!(normalize_volume(f32::INFINITY).is_err());
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopVolumeControllerBackend;
        assert_eq!(backend.get_volume(), Err(VolumeError::Unsupported));
        assert_eq!(backend.set_volume(0.5), Err(VolumeError::Unsupported));
        assert!(backend.set_volume(f32::NAN).is_err());
        assert_eq!(backend.is_muted(), Err(VolumeError::Unsupported));
        assert_eq!(
            backend.add_listener(std::sync::Arc::new(|_| {})),
            Err(VolumeError::Unsupported)
        );
    }

    #[test]
    fn memory_backend_clamps_and_notifies_listeners() {
        let backend = MemoryVolumeControllerBackend::new(2.0);
        assert_eq!(backend.get_volume(), Ok(1.0));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        let id = backend
            .add_listener(std::sync::Arc::new(move |volume| {
                sink.lock().unwrap().push(volume);
            }))
            .unwrap();
        backend.set_volume(0.25).unwrap();
        backend.simulate_external_change(1.5).unwrap();
        backend.remove_listener(id).unwrap();
        backend.set_volume(0.1).unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![0.25, 1.0]);
        assert_eq!(backend.is_muted(), Ok(false));
        backend.set_muted(true).unwrap();
        assert_eq!(backend.is_muted(), Ok(true));
    }

    #[test]
    fn memory_backend_sanitizes_nan_and_allows_reentrant_listeners() {
        assert_eq!(MemoryVolumeControllerBackend::new(f32::NAN).get_volume(), Ok(0.0));
        assert_eq!(
            MemoryVolumeControllerBackend::new(f32::INFINITY).get_volume(),
            Ok(0.0)
        );

        let backend = std::sync::Arc::new(MemoryVolumeControllerBackend::new(0.5));
        let weak = std::sync::Arc::downgrade(&backend);
        let observed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = observed.clone();
        backend
            .add_listener(std::sync::Arc::new(move |volume| {
                let live = weak.upgrade().expect("backend alive during notification");
                sink.lock()
                    .unwrap()
                    .push((volume, live.get_volume().unwrap()));
            }))
            .unwrap();
        backend.set_volume(0.25).unwrap();
        backend.simulate_external_change(0.75).unwrap();
        assert_eq!(
            *observed.lock().unwrap(),
            vec![(0.25, 0.25), (0.75, 0.75)]
        );
    }
}
