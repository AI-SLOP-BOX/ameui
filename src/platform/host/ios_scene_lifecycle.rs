//! iOS `UIScene` lifecycle readiness and dialog bridge parity contract (#851).

/// Lifecycle state reported by an iOS `UIScene` / `UIWindowScene` delegate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePhase {
    WillConnect,
    DidBecomeActive,
    WillResignActive,
    DidEnterBackground,
    WillEnterForeground,
    DidDisconnect,
}

impl ScenePhase {
    /// Returns whether the scene is currently active and interactive.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::DidBecomeActive)
    }

    /// Returns whether the scene is in the foreground (active or transitioning).
    #[must_use]
    pub const fn is_foreground(self) -> bool {
        matches!(
            self,
            Self::WillConnect
                | Self::DidBecomeActive
                | Self::WillResignActive
                | Self::WillEnterForeground
        )
    }

    /// Returns whether the scene has been disconnected from the app session.
    #[must_use]
    pub const fn is_disconnected(self) -> bool {
        matches!(self, Self::DidDisconnect)
    }

    /// Returns whether rendering should pause or throttle.
    #[must_use]
    pub const fn should_suspend_rendering(self) -> bool {
        matches!(self, Self::DidEnterBackground | Self::DidDisconnect)
    }

    /// Canonical lowercase identifier for diagnostics and logging.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WillConnect => "will_connect",
            Self::DidBecomeActive => "did_become_active",
            Self::WillResignActive => "will_resign_active",
            Self::DidEnterBackground => "did_enter_background",
            Self::WillEnterForeground => "will_enter_foreground",
            Self::DidDisconnect => "did_disconnect",
        }
    }
}

/// Host backend contract for receiving iOS `UIScene` lifecycle notifications.
pub trait SceneLifecycleBackend: Send + Sync {
    fn current_phase(&self) -> ScenePhase;
}

type HostSceneLifecycleBackend = std::sync::Arc<dyn SceneLifecycleBackend>;

static HOST_SCENE_LIFECYCLE_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostSceneLifecycleBackend>>,
> = std::sync::OnceLock::new();

fn host_scene_lifecycle_slot() -> &'static std::sync::Mutex<Option<HostSceneLifecycleBackend>> {
    HOST_SCENE_LIFECYCLE_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_scene_lifecycle_backend() -> Option<HostSceneLifecycleBackend> {
    let slot = host_scene_lifecycle_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host `UIScene` lifecycle backend. The Swift
/// scene delegate updates the reported phase from
/// `sceneDidBecomeActive` / `sceneWillResignActive` / `sceneDidEnterBackground`
/// / `sceneWillEnterForeground`. Registering `None` clears the host backend,
/// causing [`NativeSceneLifecycleBackend`] to report
/// [`ScenePhase::DidBecomeActive`].
pub fn register_host_scene_lifecycle_backend(
    backend: Option<std::sync::Arc<dyn SceneLifecycleBackend>>,
) {
    if let Ok(mut slot) = host_scene_lifecycle_slot().lock() {
        *slot = backend;
    }
}

/// Native scene lifecycle backend that forwards to the registered host adapter.
///
/// - Host adapter registered: reports the phase pushed by the `UIScene` delegate.
/// - No adapter registered: reports [`ScenePhase::DidBecomeActive`], matching
///   [`NoopSceneLifecycleBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSceneLifecycleBackend;

impl SceneLifecycleBackend for NativeSceneLifecycleBackend {
    fn current_phase(&self) -> ScenePhase {
        host_scene_lifecycle_backend()
            .map_or(ScenePhase::DidBecomeActive, |backend| backend.current_phase())
    }
}

/// Default backend used before an iOS `UIScene` bridge is attached.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSceneLifecycleBackend;

impl SceneLifecycleBackend for NoopSceneLifecycleBackend {
    fn current_phase(&self) -> ScenePhase {
        ScenePhase::DidBecomeActive
    }
}

/// Queries the current scene phase via `backend`.
#[must_use]
pub fn current_scene_phase_with(backend: &dyn SceneLifecycleBackend) -> ScenePhase {
    backend.current_phase()
}

/// Queries the current scene phase from the default backend.
#[must_use]
pub fn current_scene_phase() -> ScenePhase {
    current_scene_phase_with(&NativeSceneLifecycleBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct FixedScene(ScenePhase);
    impl SceneLifecycleBackend for FixedScene {
        fn current_phase(&self) -> ScenePhase {
            self.0
        }
    }

    #[test]
    fn maps_scene_phases_to_activity_and_suspend_flags() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(current_scene_phase().is_active());
        assert!(current_scene_phase().is_foreground());
        assert!(!current_scene_phase().should_suspend_rendering());
        assert_eq!(current_scene_phase().as_str(), "did_become_active");

        let bg = FixedScene(ScenePhase::DidEnterBackground);
        let bg_phase = current_scene_phase_with(&bg);
        assert!(!bg_phase.is_active());
        assert!(!bg_phase.is_foreground());
        assert!(bg_phase.should_suspend_rendering());
        assert!(ScenePhase::DidDisconnect.is_disconnected());
        assert!(ScenePhase::WillResignActive.is_foreground());
    }

    #[test]
    fn host_lifecycle_can_re_register_during_phase_query_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        struct Reentrant;
        impl SceneLifecycleBackend for Reentrant {
            fn current_phase(&self) -> ScenePhase {
                register_host_scene_lifecycle_backend(None);
                ScenePhase::WillResignActive
            }
        }
        register_host_scene_lifecycle_backend(Some(std::sync::Arc::new(Reentrant)));
        assert_eq!(
            NativeSceneLifecycleBackend.current_phase(),
            ScenePhase::WillResignActive
        );
        register_host_scene_lifecycle_backend(None);
        assert_eq!(
            NativeSceneLifecycleBackend.current_phase(),
            ScenePhase::DidBecomeActive
        );
    }
}
