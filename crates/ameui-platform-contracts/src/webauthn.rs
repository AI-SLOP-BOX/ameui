//! Platform WebAuthn / passkey authentication hook.
//!
//! Models macOS/iOS `ASAuthorizationController`, Android Credential Manager,
//! and Windows WebAuthn API registration and assertion challenges.
//!
//! Reference mobile adapters live in `swift/Adapters/AmePasskeys.swift`
//! (`ASAuthorizationPlatformPublicKeyCredentialProvider`, iOS 16+) and
//! `kotlin/mobile/ame/AmePasskeys.kt` (Android Credential Manager). Required
//! setup: Associated Domains `webcredentials:<rp_id>` on iOS and Digital Asset
//! Links (`assetlinks.json`) on Android. [`NativeWebAuthnBackend`] rejects an
//! invalid [`PasskeyChallenge`] before dispatching to any OS API.

/// Request parameters for creating or asserting a passkey credential.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyChallenge {
    pub rp_id: String,
    pub challenge: Vec<u8>,
}

impl PasskeyChallenge {
    /// Returns `true` when `rp_id` is non-blank and `challenge` bytes are non-empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.rp_id.trim().is_empty() && !self.challenge.is_empty()
    }
}

/// Response returned after a successful passkey operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyResponse {
    pub credential_id: Vec<u8>,
    pub payload: Vec<u8>,
}

/// Errors reported by a WebAuthn / passkey backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasskeyError {
    /// Passkeys are unavailable on the current platform.
    Unsupported,
    /// The user cancelled the authentication prompt.
    Cancelled,
    /// Host backend returned an error description.
    Backend(String),
}

impl PasskeyError {
    /// Returns `true` when passkeys are unavailable on this platform.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the user cancelled the prompt.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

/// Host backend contract for passkey registration and assertion.
pub trait WebAuthnBackend: Send + Sync {
    /// Registers a new passkey credential for the given challenge.
    fn register(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError>;

    /// Requests an assertion from an existing passkey credential.
    fn authenticate(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError>;
}

type HostWebAuthnBackend = std::sync::Arc<dyn WebAuthnBackend>;

static HOST_WEBAUTHN_BACKEND: std::sync::OnceLock<std::sync::Mutex<Option<HostWebAuthnBackend>>> =
    std::sync::OnceLock::new();

fn host_webauthn_slot() -> &'static std::sync::Mutex<Option<HostWebAuthnBackend>> {
    HOST_WEBAUTHN_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host WebAuthn backend (for example a macOS/iOS
/// `ASAuthorizationController`, Android Credential Manager, or Windows WebAuthn
/// shim). Registering `None` clears the host backend, causing
/// [`NativeWebAuthnBackend`] to return [`PasskeyError::Unsupported`].
pub fn register_host_webauthn_backend(backend: Option<std::sync::Arc<dyn WebAuthnBackend>>) {
    if let Ok(mut slot) = host_webauthn_slot().lock() {
        *slot = backend;
    }
}

/// Native WebAuthn backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards passkey registration and assertion.
/// - No adapter registered: returns explicit [`PasskeyError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeWebAuthnBackend;

impl WebAuthnBackend for NativeWebAuthnBackend {
    fn register(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
        if !request.is_valid() {
            return Err(PasskeyError::Backend(
                "invalid passkey challenge".to_owned(),
            ));
        }
        let Ok(slot) = host_webauthn_slot().lock() else {
            return Err(PasskeyError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.register(request),
            None => Err(PasskeyError::Unsupported),
        }
    }

    fn authenticate(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
        if !request.is_valid() {
            return Err(PasskeyError::Backend(
                "invalid passkey challenge".to_owned(),
            ));
        }
        let Ok(slot) = host_webauthn_slot().lock() else {
            return Err(PasskeyError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.authenticate(request),
            None => Err(PasskeyError::Unsupported),
        }
    }
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWebAuthnBackend;

impl WebAuthnBackend for NoopWebAuthnBackend {
    fn register(&self, _request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
        Err(PasskeyError::Unsupported)
    }

    fn authenticate(&self, _request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
        Err(PasskeyError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_webauthn_backend_returns_unsupported() {
        let backend = NoopWebAuthnBackend;
        let challenge = PasskeyChallenge {
            rp_id: "example.com".to_owned(),
            challenge: vec![1, 2, 3, 4],
        };
        assert_eq!(backend.register(&challenge), Err(PasskeyError::Unsupported));
        assert_eq!(
            backend.authenticate(&challenge),
            Err(PasskeyError::Unsupported)
        );
    }

    #[test]
    fn validates_challenge_and_classifies_errors() {
        assert!(
            PasskeyChallenge {
                rp_id: "example.com".to_owned(),
                challenge: vec![1, 2, 3],
            }
            .is_valid()
        );
        assert!(
            !PasskeyChallenge {
                rp_id: "  ".to_owned(),
                challenge: vec![1],
            }
            .is_valid()
        );
        assert!(
            !PasskeyChallenge {
                rp_id: "example.com".to_owned(),
                challenge: Vec::new(),
            }
            .is_valid()
        );

        assert!(PasskeyError::Unsupported.is_unsupported());
        assert!(!PasskeyError::Unsupported.is_cancelled());
        assert!(PasskeyError::Cancelled.is_cancelled());
        assert!(!PasskeyError::Backend("err".to_owned()).is_unsupported());
    }

    struct RecordingBackend {
        calls: std::sync::Mutex<usize>,
    }

    impl WebAuthnBackend for RecordingBackend {
        fn register(&self, _request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
            *self.calls.lock().unwrap() += 1;
            Ok(PasskeyResponse {
                credential_id: vec![1],
                payload: vec![2],
            })
        }
        fn authenticate(
            &self,
            _request: &PasskeyChallenge,
        ) -> Result<PasskeyResponse, PasskeyError> {
            *self.calls.lock().unwrap() += 1;
            Ok(PasskeyResponse {
                credential_id: vec![1],
                payload: vec![2],
            })
        }
    }

    #[test]
    fn native_backend_rejects_invalid_challenge_before_dispatch() {
        let recording = std::sync::Arc::new(RecordingBackend {
            calls: std::sync::Mutex::new(0),
        });
        register_host_webauthn_backend(Some(recording.clone() as HostWebAuthnBackend));
        let native = NativeWebAuthnBackend;
        let invalid = PasskeyChallenge {
            rp_id: "  ".to_owned(),
            challenge: Vec::new(),
        };
        assert!(matches!(
            native.register(&invalid),
            Err(PasskeyError::Backend(_))
        ));
        assert!(matches!(
            native.authenticate(&invalid),
            Err(PasskeyError::Backend(_))
        ));
        assert_eq!(*recording.calls.lock().unwrap(), 0);

        let valid = PasskeyChallenge {
            rp_id: "example.com".to_owned(),
            challenge: vec![9, 9],
        };
        assert!(native.register(&valid).is_ok());
        assert!(native.authenticate(&valid).is_ok());
        assert_eq!(*recording.calls.lock().unwrap(), 2);
        register_host_webauthn_backend(None);
    }
}
