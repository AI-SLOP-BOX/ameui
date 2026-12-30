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

/// Native biometric backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards capability and authentication calls.
/// - No adapter registered: reports unavailable without prompting.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBiometricBackend;

impl BiometricBackend for NativeBiometricBackend {
    fn capability(&self) -> BiometricCapability {
        host_biometric_backend().map_or(BiometricCapability::Unavailable, |backend| {
            backend.capability()
        })
    }

    fn authenticate(&self, reason: &str) -> BiometricOutcome {
        host_biometric_backend().map_or(BiometricOutcome::Unavailable, |backend| {
            backend.authenticate(reason)
        })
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
