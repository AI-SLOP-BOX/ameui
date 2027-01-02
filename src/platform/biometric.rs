//! Optional biometric authentication contract (`LAContext` / `BiometricPrompt`) (#857).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiometricCapability {
    Available,
    NotEnrolled,
    Unavailable,
}

impl BiometricCapability {
    /// Returns `true` when biometric authentication can be invoked immediately.
    #[must_use]
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiometricOutcome {
    Success,
    Cancelled,
    Unavailable,
    Failed,
}

impl BiometricOutcome {
    /// Returns `true` when authentication succeeded.
    #[must_use]
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Success)
    }

    /// Returns `true` when the user dismissed or cancelled the prompt.
    #[must_use]
    pub const fn is_cancelled(self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

pub trait BiometricBackend: Send + Sync {
    fn capability(&self) -> BiometricCapability;
    fn authenticate(&self, reason: &str) -> BiometricOutcome;
}

type HostBiometricBackend = std::sync::Arc<dyn BiometricBackend>;

static HOST_BIOMETRIC_BACKEND: std::sync::OnceLock<std::sync::Mutex<Option<HostBiometricBackend>>> =
    std::sync::OnceLock::new();

fn host_biometric_slot() -> &'static std::sync::Mutex<Option<HostBiometricBackend>> {
    HOST_BIOMETRIC_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_biometric_backend() -> Option<HostBiometricBackend> {
    let slot = host_biometric_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host biometric backend (for example an Android
/// `BiometricPrompt` or iOS `LAContext` shim). Registering `None` clears the
/// host backend, causing [`NativeBiometricBackend`] to report
/// [`BiometricCapability::Unavailable`] / [`BiometricOutcome::Unavailable`].
pub fn register_host_biometric_backend(backend: Option<std::sync::Arc<dyn BiometricBackend>>) {
    if let Ok(mut slot) = host_biometric_slot().lock() {
        *slot = backend;
    }
}

/// Maps an iOS `LAContext` evaluation result/error code to a capability.
#[allow(dead_code)]
fn ios_biometric_capability_from_eval(ok: bool, error_code: i64) -> BiometricCapability {
    if ok {
        BiometricCapability::Available
    } else if error_code == -7 {
        // LAErrorBiometryNotEnrolled
        BiometricCapability::NotEnrolled
    } else {
        BiometricCapability::Unavailable
    }
}

/// Maps an iOS `LAContext` reply/error code to an outcome.
#[allow(dead_code)]
fn ios_biometric_outcome(success: bool, error_code: i64) -> BiometricOutcome {
    if success {
        return BiometricOutcome::Success;
    }
    match error_code {
        // LAErrorUserCancel (-2), LAErrorSystemCancel (-4)
        -2 | -4 => BiometricOutcome::Cancelled,
        // PasscodeNotSet, BiometryNotAvailable, BiometryNotEnrolled,
        // BiometryLockout, AppCancel, InvalidContext
        -5 | -6 | -7 | -8 | -9 | -10 => BiometricOutcome::Unavailable,
        _ => BiometricOutcome::Failed,
    }
}

/// Maps Android `BiometricManager.canAuthenticate` status to a capability.
#[allow(dead_code)]
fn android_biometric_capability_from_status(status: i32) -> BiometricCapability {
    match status {
        // BIOMETRIC_SUCCESS
        0 => BiometricCapability::Available,
        // BIOMETRIC_ERROR_NONE_ENROLLED
        11 => BiometricCapability::NotEnrolled,
        _ => BiometricCapability::Unavailable,
    }
}

#[cfg(target_os = "ios")]
fn ios_biometric_capability() -> BiometricCapability {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSInteger;
    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}
    let Some(cls) = AnyClass::get(c"LAContext") else {
        return BiometricCapability::Unavailable;
    };
    // SAFETY: LAContext canEvaluatePolicy is safe to call from any thread.
    unsafe {
        let Some(ctx) = Retained::<AnyObject>::from_raw(msg_send![cls, new]) else {
            return BiometricCapability::Unavailable;
        };
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let ok: Bool = msg_send![&*ctx, canEvaluatePolicy: 1isize, error: &mut error];
        let code: NSInteger = if error.is_null() {
            0
        } else {
            msg_send![error, code]
        };
        ios_biometric_capability_from_eval(ok.as_bool(), code as i64)
    }
}

#[cfg(target_os = "ios")]
fn ios_biometric_authenticate(reason: &str) -> BiometricOutcome {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{MainThreadMarker, NSInteger, NSString};
    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}
    if reason.trim().is_empty() {
        return BiometricOutcome::Failed;
    }
    if MainThreadMarker::new().is_some() {
        // Blocking the main thread while waiting for the system dialog would
        // deadlock UI prompt delivery.
        return BiometricOutcome::Failed;
    }
    let Some(cls) = AnyClass::get(c"LAContext") else {
        return BiometricOutcome::Unavailable;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let reply = block2::RcBlock::new(move |success: Bool, error: *mut AnyObject| {
        let code: NSInteger = if error.is_null() {
            0
        } else {
            // SAFETY: NSError.code is a thread-safe getter.
            unsafe { msg_send![error, code] }
        };
        let _ = tx.send(ios_biometric_outcome(success.as_bool(), code as i64));
    });
    // SAFETY: LAContext evaluatePolicy invokes the reply block on a system queue.
    let Some(ctx) = (unsafe { Retained::<AnyObject>::from_raw(msg_send![cls, new]) }) else {
        return BiometricOutcome::Unavailable;
    };
    let invoked = unsafe {
        let ns_reason = NSString::from_str(reason);
        let invoked: Bool = msg_send![
            &*ctx,
            evaluatePolicy: 1isize,
            localizedReason: &*ns_reason,
            reply: &*reply
        ];
        invoked.as_bool()
    };
    if !invoked {
        return ios_biometric_outcome(false, 0);
    }
    match rx.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(outcome) => outcome,
        Err(_) => BiometricOutcome::Failed,
    }
}

#[cfg(target_os = "android")]
fn android_biometric_capability() -> BiometricCapability {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let Some(app) = crate::platform::android::android_app() else {
        return BiometricCapability::Unavailable;
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return BiometricCapability::Unavailable;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<BiometricCapability, JniErr> {
        let result = (|| -> Result<BiometricCapability, JniErr> {
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let sdk_int = env
                .get_static_field(
                    jni_str!("android/os/Build$VERSION"),
                    jni_str!("SDK_INT"),
                    jni_sig!("I"),
                )?
                .i()?;
            if sdk_int < 29 {
                return Ok(BiometricCapability::Unavailable);
            }
            let manager = env
                .call_static_method(
                    jni_str!("android/hardware/biometrics/BiometricManager"),
                    jni_str!("from"),
                    jni_sig!(
                        "(Landroid/content/Context;)Landroid/hardware/biometrics/BiometricManager;"
                    ),
                    &[JValue::Object(&*activity)],
                )?
                .l()?;
            if manager.is_null() {
                return Ok(BiometricCapability::Unavailable);
            }
            let status = if sdk_int >= 30 {
                // BIOMETRIC_STRONG (15) | BIOMETRIC_WEAK (255) == 255.
                env.call_method(
                    &manager,
                    jni_str!("canAuthenticate"),
                    jni_sig!("(I)I"),
                    &[JValue::Int(255)],
                )?
                .i()?
            } else {
                // API 29 only exposes the zero-argument overload.
                env.call_method(&manager, jni_str!("canAuthenticate"), jni_sig!("()I"), &[])?
                    .i()?
            };
            Ok(android_biometric_capability_from_status(status))
        })();
        if result.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        result
    })
    .unwrap_or(BiometricCapability::Unavailable)
}

/// Native biometric backend.
///
/// A host-registered adapter always takes precedence (for example an iOS
/// `LAContext`/AndroidX `BiometricPrompt` shim). Without one, iOS queries
/// `LAContext` and Android queries `BiometricManager` for capability; Android
/// prompting still requires a host adapter because `BiometricPrompt` requires
/// a Java `AuthenticationCallback`. Unsupported platforms report
/// [`BiometricCapability::Unavailable`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBiometricBackend;

impl BiometricBackend for NativeBiometricBackend {
    fn capability(&self) -> BiometricCapability {
        if let Some(backend) = host_biometric_backend() {
            return backend.capability();
        }
        #[cfg(target_os = "ios")]
        {
            ios_biometric_capability()
        }
        #[cfg(target_os = "android")]
        {
            android_biometric_capability()
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            BiometricCapability::Unavailable
        }
    }

    fn authenticate(&self, reason: &str) -> BiometricOutcome {
        if let Some(backend) = host_biometric_backend() {
            return backend.authenticate(reason);
        }
        if reason.trim().is_empty() {
            return BiometricOutcome::Failed;
        }
        #[cfg(target_os = "ios")]
        {
            ios_biometric_authenticate(reason)
        }
        #[cfg(not(target_os = "ios"))]
        {
            BiometricOutcome::Unavailable
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBiometricBackend;

impl BiometricBackend for NoopBiometricBackend {
    fn capability(&self) -> BiometricCapability {
        BiometricCapability::Unavailable
    }
    fn authenticate(&self, _reason: &str) -> BiometricOutcome {
        BiometricOutcome::Unavailable
    }
}

pub fn authenticate_biometric_with(
    reason: &str,
    backend: &dyn BiometricBackend,
) -> BiometricOutcome {
    if reason.trim().is_empty() {
        return BiometricOutcome::Failed;
    }
    backend.authenticate(reason)
}

/// Checks `backend.capability()` before prompting and returns `Unavailable` if not ready.
pub fn authenticate_if_available(reason: &str, backend: &dyn BiometricBackend) -> BiometricOutcome {
    if !backend.capability().is_available() {
        return BiometricOutcome::Unavailable;
    }
    authenticate_biometric_with(reason, backend)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubBio {
        capability: BiometricCapability,
        outcome: BiometricOutcome,
    }

    impl BiometricBackend for StubBio {
        fn capability(&self) -> BiometricCapability {
            self.capability
        }
        fn authenticate(&self, _reason: &str) -> BiometricOutcome {
            self.outcome
        }
    }

    #[test]
    fn validates_reason_and_returns_outcome() {
        let b = StubBio {
            capability: BiometricCapability::Available,
            outcome: BiometricOutcome::Success,
        };
        assert!(b.capability().is_available());
        assert_eq!(
            authenticate_biometric_with(" ", &b),
            BiometricOutcome::Failed
        );
        let outcome = authenticate_biometric_with("Unlock vault", &b);
        assert!(outcome.is_success());
        assert!(!outcome.is_cancelled());
        assert_eq!(
            authenticate_biometric_with("Unlock", &NoopBiometricBackend),
            BiometricOutcome::Unavailable
        );
    }

    #[test]
    fn skips_prompt_when_biometric_unavailable_or_not_enrolled() {
        let not_enrolled = StubBio {
            capability: BiometricCapability::NotEnrolled,
            outcome: BiometricOutcome::Success,
        };
        assert!(!not_enrolled.capability().is_available());
        assert_eq!(
            authenticate_if_available("Unlock", &not_enrolled),
            BiometricOutcome::Unavailable
        );
        assert!(BiometricOutcome::Cancelled.is_cancelled());
    }

    #[test]
    fn maps_ios_and_android_native_biometric_results() {
        assert_eq!(
            ios_biometric_capability_from_eval(true, 0),
            BiometricCapability::Available
        );
        assert_eq!(
            ios_biometric_capability_from_eval(false, -7),
            BiometricCapability::NotEnrolled
        );
        assert_eq!(
            ios_biometric_capability_from_eval(false, -6),
            BiometricCapability::Unavailable
        );
        assert_eq!(ios_biometric_outcome(true, 0), BiometricOutcome::Success);
        assert_eq!(
            ios_biometric_outcome(false, -2),
            BiometricOutcome::Cancelled
        );
        assert_eq!(
            ios_biometric_outcome(false, -4),
            BiometricOutcome::Cancelled
        );
        assert_eq!(
            ios_biometric_outcome(false, -8),
            BiometricOutcome::Unavailable
        );
        assert_eq!(ios_biometric_outcome(false, -1), BiometricOutcome::Failed);
        assert_eq!(
            android_biometric_capability_from_status(0),
            BiometricCapability::Available
        );
        assert_eq!(
            android_biometric_capability_from_status(11),
            BiometricCapability::NotEnrolled
        );
        assert_eq!(
            android_biometric_capability_from_status(12),
            BiometricCapability::Unavailable
        );
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ClearingBio;

    impl BiometricBackend for ClearingBio {
        fn capability(&self) -> BiometricCapability {
            BiometricCapability::Available
        }

        fn authenticate(&self, _reason: &str) -> BiometricOutcome {
            register_host_biometric_backend(None);
            BiometricOutcome::Success
        }
    }

    #[test]
    fn host_adapter_can_re_register_during_authentication_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        register_host_biometric_backend(Some(std::sync::Arc::new(ClearingBio)));
        let native = NativeBiometricBackend;
        assert_eq!(native.capability(), BiometricCapability::Available);
        assert_eq!(native.authenticate("Unlock"), BiometricOutcome::Success);
        assert_eq!(native.capability(), BiometricCapability::Unavailable);
        register_host_biometric_backend(None);
    }
}
