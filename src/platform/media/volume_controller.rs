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

/// Native media-volume backend.
///
/// - Android: reads/writes `AudioManager.STREAM_MUSIC` via JNI.
/// - Other targets: reports [`VolumeError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeVolumeControllerBackend;

impl VolumeControllerBackend for NativeVolumeControllerBackend {
    fn get_volume(&self) -> Result<f32, VolumeError> {
        #[cfg(target_os = "android")]
        {
            android_get_volume()
        }
        #[cfg(not(target_os = "android"))]
        {
            Err(VolumeError::Unsupported)
        }
    }

    fn set_volume(&self, volume: f32) -> Result<(), VolumeError> {
        let volume = normalize_volume(volume)?;
        #[cfg(target_os = "android")]
        {
            android_set_volume(volume)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = volume;
            Err(VolumeError::Unsupported)
        }
    }

    fn is_muted(&self) -> Result<bool, VolumeError> {
        #[cfg(target_os = "android")]
        {
            android_get_volume().map(|volume| volume == 0.0)
        }
        #[cfg(not(target_os = "android"))]
        {
            Err(VolumeError::Unsupported)
        }
    }

    fn set_muted(&self, muted: bool) -> Result<(), VolumeError> {
        #[cfg(target_os = "android")]
        {
            android_set_muted(muted)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = muted;
            Err(VolumeError::Unsupported)
        }
    }
}

/// Default native volume controller for the current platform.
pub fn native_volume_controller() -> NativeVolumeControllerBackend {
    NativeVolumeControllerBackend
}

#[cfg(target_os = "android")]
const ANDROID_STREAM_MUSIC: i32 = 3;

#[cfg(target_os = "android")]
fn android_with_audio_manager<T>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> Result<T, String>,
) -> Result<T, VolumeError> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    let app = crate::platform::android::android_app()
        .ok_or_else(|| VolumeError::Backend("AndroidApp is not registered".to_string()))?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return Err(VolumeError::Backend(
            "Android JVM or activity pointer is null".to_string(),
        ));
    };
    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }
    vm.attach_current_thread(|env: &mut jni::Env<'_>| -> Result<T, JniErr> {
        let outcome = (|| -> Result<T, JniErr> {
            let activity = crate::platform::android::activity_ref(env, act_ptr);
            let service = env.new_string("audio")?;
            let manager = env
                .call_method(
                    &*activity,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&service)],
                )?
                .l()?;
            if manager.is_null() {
                return Err(JniErr("Android AudioManager is unavailable".to_string()));
            }
            f(env, &manager).map_err(JniErr)
        })();
        if outcome.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        outcome
    })
    .map_err(|error| VolumeError::Backend(error.0))
}

#[cfg(target_os = "android")]
fn android_get_volume() -> Result<f32, VolumeError> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    android_with_audio_manager(|env, manager| {
        let volume = env
            .call_method(
                manager,
                jni_str!("getStreamVolume"),
                jni_sig!("(I)I"),
                &[JValue::Int(ANDROID_STREAM_MUSIC)],
            )
            .map_err(|error| error.to_string())?
            .i()
            .map_err(|error| error.to_string())?;
        let max = env
            .call_method(
                manager,
                jni_str!("getStreamMaxVolume"),
                jni_sig!("(I)I"),
                &[JValue::Int(ANDROID_STREAM_MUSIC)],
            )
            .map_err(|error| error.to_string())?
            .i()
            .map_err(|error| error.to_string())?;
        if max <= 0 {
            return Err("Android stream max volume is not positive".to_string());
        }
        Ok((volume as f32 / max as f32).clamp(0.0, 1.0))
    })
}

#[cfg(target_os = "android")]
fn android_set_stream_volume(volume: f32) -> Result<(), VolumeError> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    let volume = normalize_volume(volume)?;
    android_with_audio_manager(|env, manager| {
        let max = env
            .call_method(
                manager,
                jni_str!("getStreamMaxVolume"),
                jni_sig!("(I)I"),
                &[JValue::Int(ANDROID_STREAM_MUSIC)],
            )
            .map_err(|error| error.to_string())?
            .i()
            .map_err(|error| error.to_string())?;
        if max <= 0 {
            return Err("Android stream max volume is not positive".to_string());
        }
        let target = ((volume * max as f32).round() as i32).clamp(0, max);
        env.call_method(
            manager,
            jni_str!("setStreamVolume"),
            jni_sig!("(III)V"),
            &[
                JValue::Int(ANDROID_STREAM_MUSIC),
                JValue::Int(target),
                JValue::Int(0),
            ],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
fn android_set_volume(volume: f32) -> Result<(), VolumeError> {
    android_set_stream_volume(volume)
}

#[cfg(target_os = "android")]
fn android_set_muted(muted: bool) -> Result<(), VolumeError> {
    if muted {
        return android_set_stream_volume(0.0);
    }
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};

    android_with_audio_manager(|env, manager| {
        let current = env
            .call_method(
                manager,
                jni_str!("getStreamVolume"),
                jni_sig!("(I)I"),
                &[JValue::Int(ANDROID_STREAM_MUSIC)],
            )
            .map_err(|error| error.to_string())?
            .i()
            .map_err(|error| error.to_string())?;
        if current == 0 {
            env.call_method(
                manager,
                jni_str!("setStreamVolume"),
                jni_sig!("(III)V"),
                &[
                    JValue::Int(ANDROID_STREAM_MUSIC),
                    JValue::Int(1),
                    JValue::Int(0),
                ],
            )
            .map_err(|error| error.to_string())?;
        }
        Ok(())
    })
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
    fn native_backend_validates_and_reports_platform_support() {
        let backend = NativeVolumeControllerBackend;
        assert!(backend.set_volume(f32::NAN).is_err());
        if !cfg!(target_os = "android") {
            assert_eq!(backend.get_volume(), Err(VolumeError::Unsupported));
            assert_eq!(backend.set_volume(0.5), Err(VolumeError::Unsupported));
            assert_eq!(backend.is_muted(), Err(VolumeError::Unsupported));
            assert_eq!(backend.set_muted(true), Err(VolumeError::Unsupported));
        }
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
        assert_eq!(
            MemoryVolumeControllerBackend::new(f32::NAN).get_volume(),
            Ok(0.0)
        );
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
        assert_eq!(*observed.lock().unwrap(), vec![(0.25, 0.25), (0.75, 0.75)]);
    }
}
