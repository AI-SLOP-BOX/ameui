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

/// Native push backend: registration uses the APNs / FCM adapter signaled by
/// the native host (`swift/Mobile/AmePushNotifications.swift` /
/// `kotlin/android/AmePushNotifications.kt`). Desktop targets honestly report
/// `Unsupported`.
///
/// Host app requirements:
/// - iOS: enable the Push Notifications capability and `aps-environment`
///   entitlement.
/// - Android: add `google-services.json`, `POST_NOTIFICATIONS` permission on
///   API 33+, and a notification channel.
#[derive(Debug, Default)]
pub struct NativePushBackend;

impl PushNotificationBackend for NativePushBackend {
    fn register_token(&self) -> Result<String, PushError> {
        if let Some(token) = reported_push_token() {
            return Ok(token);
        }
        if let Some(error) = reported_push_error() {
            return Err(PushError::RegistrationFailed(error));
        }
        if native_request_permission() == PushPermission::Denied {
            return Err(PushError::PermissionDenied);
        }
        Err(PushError::Unsupported)
    }

    fn request_permission(&self) -> PushPermission {
        let permission = native_request_permission();
        report_push_permission(permission);
        permission
    }

    fn permission(&self) -> PushPermission {
        reported_push_permission()
    }
}

static PUSH_PERMISSION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PUSH_TOKEN: RwLock<Option<String>> = RwLock::new(None);
static PUSH_ERROR: RwLock<Option<String>> = RwLock::new(None);
static PUSH_PAYLOADS: RwLock<Vec<NotificationPayload>> = RwLock::new(Vec::new());

fn permission_to_u8(permission: PushPermission) -> u8 {
    match permission {
        PushPermission::NotDetermined => 0,
        PushPermission::Granted => 1,
        PushPermission::Denied => 2,
        PushPermission::Unsupported => 3,
    }
}

fn permission_from_u8(raw: u8) -> PushPermission {
    match raw {
        1 => PushPermission::Granted,
        2 => PushPermission::Denied,
        3 => PushPermission::Unsupported,
        _ => PushPermission::NotDetermined,
    }
}

/// Records the push permission state reported by the OS adapter.
pub fn report_push_permission(permission: PushPermission) {
    PUSH_PERMISSION.store(
        permission_to_u8(permission),
        std::sync::atomic::Ordering::Release,
    );
}

/// Returns the most recently reported push permission state.
#[must_use]
pub fn reported_push_permission() -> PushPermission {
    permission_from_u8(PUSH_PERMISSION.load(std::sync::atomic::Ordering::Acquire))
}

/// Records the APNs / FCM device token reported by the OS adapter.
pub fn report_push_token(token: &str) {
    if let Ok(mut guard) = PUSH_TOKEN.write() {
        *guard = Some(token.to_string());
    }
    if let Ok(mut guard) = PUSH_ERROR.write() {
        *guard = None;
    }
}

/// Returns the most recently reported device token.
#[must_use]
pub fn reported_push_token() -> Option<String> {
    PUSH_TOKEN.read().ok().and_then(|guard| guard.clone())
}

/// Clears native push state (used by tests and host teardown).
pub fn reset_native_push_state() {
    report_push_permission(PushPermission::NotDetermined);
    if let Ok(mut guard) = PUSH_TOKEN.write() {
        *guard = None;
    }
    if let Ok(mut guard) = PUSH_ERROR.write() {
        *guard = None;
    }
    if let Ok(mut guard) = PUSH_PAYLOADS.write() {
        guard.clear();
    }
}

/// Records a token registration failure reported by the OS adapter.
pub fn report_push_registration_failed(reason: &str) {
    if let Ok(mut guard) = PUSH_ERROR.write() {
        *guard = Some(reason.to_string());
    }
    if let Ok(mut guard) = PUSH_TOKEN.write() {
        *guard = None;
    }
}

#[must_use]
pub fn reported_push_error() -> Option<String> {
    PUSH_ERROR.read().ok().and_then(|guard| guard.clone())
}

/// Queues a notification tap payload delivered by the native adapter.
pub fn push_notification_payload(payload: NotificationPayload) {
    if let Ok(mut guard) = PUSH_PAYLOADS.write() {
        if guard.len() >= 64 {
            guard.remove(0);
        }
        guard.push(payload);
    }
}

/// Drains all queued cold/warm notification tap payloads.
#[must_use]
pub fn drain_notification_payloads() -> Vec<NotificationPayload> {
    PUSH_PAYLOADS
        .write()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn ame_ios_push_request_permission() -> i32;
}

#[cfg(target_os = "android")]
fn android_push_bridge(method: &str) -> Option<i32> {
    use jni::{Env, jni_sig, jni_str};
    let app = crate::platform::android::android_app()?;
    let Some(vm) = crate::platform::android::java_vm(app) else {
        return None;
    };
    let method = jni::strings::JNIString::from(method);
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<i32, jni::errors::Error> {
        let class = env.find_class(jni_str!("ui/ame/AmePushNotifications"))?;
        env.call_static_method(&class, &method, jni_sig!("()I"), &[])?
            .i()
    })
    .ok()
}

fn native_request_permission() -> PushPermission {
    #[cfg(target_os = "ios")]
    {
        // SAFETY: implemented by the Swift UNUserNotificationCenter adapter.
        let raw = unsafe { ame_ios_push_request_permission() };
        return match raw {
            1 => PushPermission::Granted,
            2 => PushPermission::Denied,
            3 => PushPermission::Unsupported,
            _ => PushPermission::NotDetermined,
        };
    }
    #[cfg(target_os = "android")]
    {
        let raw = android_push_bridge("requestPermission").unwrap_or(0);
        return match raw {
            1 => PushPermission::Granted,
            2 => PushPermission::Denied,
            3 => PushPermission::Unsupported,
            _ => PushPermission::NotDetermined,
        };
    }
    #[allow(unreachable_code)]
    PushPermission::Unsupported
}

/// C-ABI bridge: reports the OS push permission result (0 = undetermined,
/// 1 = granted, 2 = denied, 3 = unsupported).
#[unsafe(no_mangle)]
pub extern "C" fn ame_push_report_permission(raw: i32) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        report_push_permission(permission_from_u8(raw.clamp(0, 3) as u8));
    }));
}

/// C-ABI bridge: reports the hex-encoded APNs / FCM device token.
#[unsafe(no_mangle)]
pub extern "C" fn ame_push_report_token(token: *const std::os::raw::c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if token.is_null() {
            return;
        }
        // SAFETY: `token` is non-null and, per the C-ABI caller contract, points to a NUL-terminated string valid for this call; invalid UTF-8 is rejected by `to_str`.
        if let Ok(token) = unsafe { std::ffi::CStr::from_ptr(token) }.to_str() {
            report_push_token(token);
        }
    }));
}

/// C-ABI bridge: reports a device token registration failure.
#[unsafe(no_mangle)]
pub extern "C" fn ame_push_report_registration_failed(reason: *const std::os::raw::c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let reason = if reason.is_null() {
            "remote notification registration failed"
        } else {
            // SAFETY: `reason` was checked non-null and points to a NUL-terminated C string owned by the caller for this call.
            unsafe { std::ffi::CStr::from_ptr(reason) }
                .to_str()
                .unwrap_or("remote notification registration failed")
        };
        report_push_registration_failed(reason);
    }));
}

/// C-ABI bridge: routes a notification tap into [`NotificationPayload`].
/// `launch_kind` is 0 for cold start and 1 for warm foreground/background.
#[unsafe(no_mangle)]
pub extern "C" fn ame_push_deliver_payload(
    id: *const std::os::raw::c_char,
    route: *const std::os::raw::c_char,
    launch_kind: i32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let read = |ptr: *const std::os::raw::c_char| -> Option<String> {
            if ptr.is_null() {
                return None;
            }
            // SAFETY: `ptr` is checked non-null by the caller and points to a NUL-terminated C string valid for this call; invalid UTF-8 maps to `None`.
            unsafe { std::ffi::CStr::from_ptr(ptr) }
                .to_str()
                .ok()
                .map(str::to_owned)
        };
        let Some(id) = read(id) else {
            return;
        };
        push_notification_payload(NotificationPayload {
            id,
            route: read(route),
            launch_kind: if launch_kind == 0 {
                NotificationLaunchKind::Cold
            } else {
                NotificationLaunchKind::Warm
            },
        });
    }));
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
            PushPermission::Granted => {}
            PushPermission::Unsupported => {
                self.token = None;
                return Err(PushError::Unsupported);
            }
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
        // A cached Unsupported permission must keep skipping token registration.
        assert_eq!(unsupported_prompt.register(), Err(PushError::Unsupported));
        assert_eq!(unsupported_prompt.token(), None);

        let mut already_unsupported = PushNotificationManager::with_backend(Arc::new(MockPush {
            permission: PushPermission::Unsupported,
            token: Ok("should-not-register".into()),
        }));
        assert_eq!(already_unsupported.register(), Err(PushError::Unsupported));
        assert_eq!(already_unsupported.token(), None);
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

#[cfg(test)]
mod native_push_tests {
    use super::*;

    #[test]
    fn native_reports_token_permission_and_payloads() {
        reset_native_push_state();
        report_push_permission(PushPermission::Granted);
        assert_eq!(reported_push_permission(), PushPermission::Granted);
        report_push_token("abcd");
        assert_eq!(reported_push_token().as_deref(), Some("abcd"));
        let backend = NativePushBackend;
        assert_eq!(backend.register_token().as_deref(), Ok("abcd"));
        report_push_registration_failed("no network");
        assert_eq!(reported_push_token(), None);
        assert_eq!(
            backend.register_token(),
            Err(PushError::RegistrationFailed("no network".into()))
        );

        push_notification_payload(NotificationPayload {
            id: "n1".into(),
            route: Some("/inbox".into()),
            launch_kind: NotificationLaunchKind::Cold,
        });
        let drained = drain_notification_payloads();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].route.as_deref(), Some("/inbox"));
        assert!(drain_notification_payloads().is_empty());
        reset_native_push_state();
    }
}
