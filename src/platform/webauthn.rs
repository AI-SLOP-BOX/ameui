//! Platform WebAuthn / passkey authentication hook.
//!
//! Models macOS/iOS `ASAuthorizationController`, Android Credential Manager,
//! and Windows WebAuthn API registration and assertion challenges.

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
pub trait WebAuthnBackend {
    /// Registers a new passkey credential for the given challenge.
    fn register(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError>;

    /// Requests an assertion from an existing passkey credential.
    fn authenticate(&self, request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError>;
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
}
