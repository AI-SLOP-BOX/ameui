//! Optional biometric authentication contract (`LAContext` / `BiometricPrompt`) (#857).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiometricCapability {
    Available,
    NotEnrolled,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiometricOutcome {
    Success,
    Cancelled,
    Unavailable,
    Failed,
}

pub trait BiometricBackend {
    fn capability(&self) -> BiometricCapability;
    fn authenticate(&self, reason: &str) -> BiometricOutcome;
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

pub fn authenticate_biometric_with(reason: &str, backend: &dyn BiometricBackend) -> BiometricOutcome {
    if reason.trim().is_empty() {
        return BiometricOutcome::Failed;
    }
    backend.authenticate(reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct StubBio(BiometricOutcome);
    impl BiometricBackend for StubBio {
        fn capability(&self) -> BiometricCapability {
            BiometricCapability::Available
        }
        fn authenticate(&self, _reason: &str) -> BiometricOutcome {
            self.0
        }
    }
    #[test]
    fn validates_reason_and_returns_outcome() {
        let b = StubBio(BiometricOutcome::Success);
        assert_eq!(authenticate_biometric_with(" ", &b), BiometricOutcome::Failed);
        assert_eq!(
            authenticate_biometric_with("Unlock vault", &b),
            BiometricOutcome::Success
        );
        assert_eq!(
            authenticate_biometric_with("Unlock", &NoopBiometricBackend),
            BiometricOutcome::Unavailable
        );
    }
}
