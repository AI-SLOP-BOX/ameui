//! Remote push registration and cold/warm notification routing (#1433).

use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLaunchKind {
    Cold,
    Warm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPayload {
    pub id: String,
    pub route: Option<String>,
    pub launch_kind: NotificationLaunchKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushError {
    Unsupported,
    PermissionDenied,
    RegistrationFailed(String),
}

/// Push notification permission state reported by a backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushPermission {
    NotDetermined,
    Granted,
    Denied,
    /// The host does not expose a push permission prompt.
    Unsupported,
}

pub trait PushNotificationBackend: Send + Sync {
    fn register_token(&self) -> Result<String, PushError>;

    /// Requests push notification permission from the OS.
    fn request_permission(&self) -> PushPermission {
        PushPermission::Unsupported
    }

    /// Reads the current push permission without prompting.
    fn permission(&self) -> PushPermission {
        PushPermission::Unsupported
    }
}

#[derive(Debug, Default)]
pub struct NoopPushBackend;

impl PushNotificationBackend for NoopPushBackend {
    fn register_token(&self) -> Result<String, PushError> {
        Err(PushError::Unsupported)
    }
}

/// Native push backend: registration requires a mobile host bridge
/// (`APNs` / `FCM`); desktop targets honestly report `Unsupported`.
#[derive(Debug, Default)]
pub struct NativePushBackend;

impl PushNotificationBackend for NativePushBackend {
    fn register_token(&self) -> Result<String, PushError> {
        Err(PushError::Unsupported)
    }
}

static PUSH_BACKEND: RwLock<Option<Arc<dyn PushNotificationBackend>>> = RwLock::new(None);

/// Registers a host push backend (for example an APNs/FCM bridge).
pub fn set_push_notification_backend(backend: Arc<dyn PushNotificationBackend>) {
    if let Ok(mut guard) = PUSH_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any host-registered push backend.
pub fn clear_push_notification_backend() {
    if let Ok(mut guard) = PUSH_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host backend or the native (unsupported on desktop) one.
#[must_use]
pub fn default_push_notification_backend() -> Arc<dyn PushNotificationBackend> {
    if let Some(backend) = PUSH_BACKEND.read().ok().and_then(|guard| guard.clone()) {
        return backend;
    }
    Arc::new(NativePushBackend)
}

/// Tracks push permission and token registration state transitions.
pub struct PushNotificationManager {
    backend: Arc<dyn PushNotificationBackend>,
    permission: PushPermission,
    token: Option<String>,
}

impl PushNotificationManager {
    /// Creates a manager using the default push backend.
    #[must_use]
    pub fn new() -> Self {
        Self::with_backend(default_push_notification_backend())
    }

    /// Creates a manager backed by `backend`.
    #[must_use]
    pub fn with_backend(backend: Arc<dyn PushNotificationBackend>) -> Self {
        let permission = backend.permission();
        Self {
            backend,
            permission,
            token: None,
        }
    }

    /// Current push permission state.
    #[must_use]
    pub fn permission(&self) -> PushPermission {
        self.permission
    }

    /// Registered device token, if any.
    #[must_use]
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// Requests permission and stores the resulting state.
    pub fn request_permission(&mut self) -> PushPermission {
        let permission = self.backend.request_permission();
        self.apply_permission_result(permission)
    }

    /// Applies an asynchronous permission callback from the OS.
    pub fn apply_permission_result(&mut self, permission: PushPermission) -> PushPermission {
        self.permission = permission;
        if permission != PushPermission::Granted {
            self.token = None;
        }
        permission
    }

    /// Requests permission when needed and registers the device token.
    pub fn register(&mut self) -> Result<String, PushError> {
        match self.permission {
            PushPermission::Granted | PushPermission::Unsupported => {}
            PushPermission::Denied => return Err(PushError::PermissionDenied),
            PushPermission::NotDetermined => match self.request_permission() {
                PushPermission::Denied => {
                    self.token = None;
                    return Err(PushError::PermissionDenied);
                }
                PushPermission::Unsupported => {
                    self.token = None;
                    return Err(PushError::Unsupported);
                }
                PushPermission::Granted | PushPermission::NotDetermined => {}
            },
        }
        match self.backend.register_token() {
            Ok(token) => {
                self.token = Some(token.clone());
                Ok(token)
            }
            Err(error) => {
                if matches!(error, PushError::PermissionDenied) {
                    self.permission = PushPermission::Denied;
                }
                self.token = None;
                Err(error)
            }
        }
    }
}

impl Default for PushNotificationManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockPush {
        permission: PushPermission,
        token: Result<String, PushError>,
    }

    impl PushNotificationBackend for MockPush {
        fn register_token(&self) -> Result<String, PushError> {
            self.token.clone()
        }

        fn request_permission(&self) -> PushPermission {
            self.permission
        }

        fn permission(&self) -> PushPermission {
            self.permission
        }
    }

    #[test]
    fn noop_push_backend_and_payload_routing() {
        let backend = NoopPushBackend;
        assert_eq!(backend.register_token(), Err(PushError::Unsupported));
        let cold = NotificationPayload {
            id: "n1".into(),
            route: Some("/inbox/42".into()),
            launch_kind: NotificationLaunchKind::Cold,
        };
        assert_eq!(cold.launch_kind, NotificationLaunchKind::Cold);
        assert_eq!(cold.route.as_deref(), Some("/inbox/42"));
    }

    #[test]
    fn permission_denial_blocks_registration() {
        let mut manager = PushNotificationManager::with_backend(Arc::new(MockPush {
            permission: PushPermission::Denied,
            token: Ok("tok".into()),
        }));
        assert_eq!(manager.register(), Err(PushError::PermissionDenied));
        assert_eq!(manager.token(), None);
    }

    #[test]
    fn granted_permission_registers_token() {
        let mut manager = PushNotificationManager::with_backend(Arc::new(MockPush {
            permission: PushPermission::NotDetermined,
            token: Ok("device-token".into()),
        }));
        assert_eq!(manager.permission(), PushPermission::NotDetermined);
        assert_eq!(manager.register().as_deref(), Ok("device-token"));
        assert_eq!(manager.permission(), PushPermission::NotDetermined);
        assert_eq!(manager.token(), Some("device-token"));
    }

    #[test]
    fn registration_failure_and_unsupported_are_reported() {
        let mut failing = PushNotificationManager::with_backend(Arc::new(MockPush {
            permission: PushPermission::Granted,
            token: Err(PushError::RegistrationFailed("network down".into())),
        }));
        assert_eq!(
            failing.register(),
            Err(PushError::RegistrationFailed("network down".into()))
        );
        assert_eq!(failing.token(), None);

        let mut unsupported = PushNotificationManager::with_backend(Arc::new(NoopPushBackend));
        assert_eq!(unsupported.register(), Err(PushError::Unsupported));

        // A backend that reports Unsupported when asked for permission must not
        // fall through to token registration.
        struct PromptUnsupported;
        impl PushNotificationBackend for PromptUnsupported {
            fn register_token(&self) -> Result<String, PushError> {
                Ok("should-not-register".into())
            }

            fn permission(&self) -> PushPermission {
                PushPermission::NotDetermined
            }
        }
        let mut unsupported_prompt =
            PushNotificationManager::with_backend(Arc::new(PromptUnsupported));
        assert_eq!(unsupported_prompt.register(), Err(PushError::Unsupported));
        assert_eq!(unsupported_prompt.token(), None);
        assert_eq!(unsupported_prompt.permission(), PushPermission::Unsupported);
    }

    #[test]
    fn failed_registration_clears_previously_registered_token() {
        struct FlakyPush {
            calls: std::sync::atomic::AtomicUsize,
        }
        impl PushNotificationBackend for FlakyPush {
            fn register_token(&self) -> Result<String, PushError> {
                let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if call == 0 {
                    Ok("fresh-token".into())
                } else {
                    Err(PushError::PermissionDenied)
                }
            }
            fn permission(&self) -> PushPermission {
                PushPermission::Granted
            }
        }
        let mut manager = PushNotificationManager::with_backend(Arc::new(FlakyPush {
            calls: std::sync::atomic::AtomicUsize::new(0),
        }));
        assert_eq!(manager.register().as_deref(), Ok("fresh-token"));
        assert_eq!(manager.token(), Some("fresh-token"));
        assert_eq!(manager.register(), Err(PushError::PermissionDenied));
        assert_eq!(manager.token(), None);
        assert_eq!(manager.permission(), PushPermission::Denied);
    }

    #[test]
    fn host_bridge_backend_takes_precedence() {
        let bridge = Arc::new(MockPush {
            permission: PushPermission::Granted,
            token: Ok("bridge-token".into()),
        });
        set_push_notification_backend(bridge);
        assert_eq!(
            default_push_notification_backend()
                .register_token()
                .as_deref(),
            Ok("bridge-token")
        );
        clear_push_notification_backend();
        assert_eq!(
            default_push_notification_backend().register_token(),
            Err(PushError::Unsupported)
        );
    }
}
