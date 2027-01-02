//! OS-native SSO sign-in contract for Apple Sign In and Google Sign-In (#2624).
//!
//! Backends live in host shims (`ASAuthorizationAppleIDProvider` + Google
//! Sign-In SDK on iOS/macOS, Credential Manager on Android) registered via
//! [`register_host_sso_auth_backend`]. Without a shim the
//! [`NativeSsoAuthBackend`] and [`NoopSsoAuthBackend`] report
//! [`SsoAuthError::Unsupported`].
//!
//! Token material is never included in `Debug`/`Display` output.

use std::sync::{Arc, Mutex, OnceLock};

/// Supported SSO providers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SsoProvider {
    Apple,
    Google,
    /// Application-defined provider identifier routed through the host shim.
    Custom(String),
}

impl SsoProvider {
    /// Returns `true` when the provider identifier is usable.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Apple | Self::Google => true,
            Self::Custom(id) => {
                !id.trim().is_empty()
                    && id.len() <= 64
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            }
        }
    }
}

/// Sign-in request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SsoAuthRequest {
    pub provider: SsoProvider,
    /// Opaque state/nonce echoed back in the result; 8..=128 safe chars.
    pub nonce: String,
    pub scopes: Vec<String>,
}

/// Successful sign-in result. Tokens are redacted from debug formatting.
#[derive(Clone, PartialEq, Eq)]
pub struct SsoAuthResult {
    pub provider: SsoProvider,
    pub id_token: String,
    pub authorization_code: Option<String>,
    pub nonce: String,
}

impl SsoAuthResult {
    /// Returns `true` when a non-empty ID token is present.
    #[must_use]
    pub fn has_id_token(&self) -> bool {
        !self.id_token.trim().is_empty()
    }
}

impl std::fmt::Debug for SsoAuthResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SsoAuthResult")
            .field("provider", &self.provider)
            .field("id_token", &"<redacted>")
            .field(
                "authorization_code",
                &self.authorization_code.as_ref().map(|_| "<redacted>"),
            )
            .field("nonce", &self.nonce)
            .finish()
    }
}

/// Errors returned by SSO backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SsoAuthError {
    Unsupported,
    Cancelled,
    InvalidRequest(String),
    PermissionDenied,
    Backend(String),
}

impl std::fmt::Display for SsoAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("SSO sign-in is unsupported on this host"),
            Self::Cancelled => f.write_str("SSO sign-in was cancelled by the user"),
            Self::InvalidRequest(reason) => write!(f, "invalid SSO request: {reason}"),
            Self::PermissionDenied => f.write_str("SSO permission was denied"),
            Self::Backend(reason) => write!(f, "SSO backend error: {reason}"),
        }
    }
}

impl std::error::Error for SsoAuthError {}

/// Validates an SSO request before dispatching it to a host backend.
pub fn validate_sso_request(request: &SsoAuthRequest) -> Result<(), SsoAuthError> {
    if !request.provider.is_valid() {
        return Err(SsoAuthError::InvalidRequest(
            "provider identifier is invalid".to_string(),
        ));
    }
    if !(8..=128).contains(&request.nonce.len())
        || !request
            .nonce
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(SsoAuthError::InvalidRequest(
            "nonce must be 8..=128 URL-safe characters".to_string(),
        ));
    }
    if request
        .scopes
        .iter()
        .any(|scope| scope.trim().is_empty() || scope.chars().any(char::is_whitespace))
    {
        return Err(SsoAuthError::InvalidRequest(
            "scopes must be non-empty tokens without whitespace".to_string(),
        ));
    }
    Ok(())
}

/// Backend contract for OS-native SSO.
pub trait SsoAuthBackend: Send + Sync {
    /// Shows the provider sign-in UI and returns the resulting tokens.
    fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError>;
    /// Refreshes the most recent credential, re-validating the nonce.
    fn refresh(&self, nonce: &str) -> Result<SsoAuthResult, SsoAuthError>;
    /// Signs the user out of the provider.
    fn sign_out(&self) -> Result<(), SsoAuthError>;
}

type HostSsoBackend = Arc<dyn SsoAuthBackend>;

static HOST_SSO_BACKEND: OnceLock<Mutex<Option<HostSsoBackend>>> = OnceLock::new();

fn host_sso_slot() -> &'static Mutex<Option<HostSsoBackend>> {
    HOST_SSO_BACKEND.get_or_init(|| Mutex::new(None))
}

fn host_sso_backend() -> Result<Option<HostSsoBackend>, SsoAuthError> {
    let slot = host_sso_slot()
        .lock()
        .map_err(|_| SsoAuthError::Backend("SSO slot poisoned".to_string()))?;
    Ok(slot.clone())
}

/// Registers the process-wide host SSO backend. `None` clears it.
pub fn register_host_sso_auth_backend(backend: Option<Arc<dyn SsoAuthBackend>>) {
    if let Ok(mut slot) = host_sso_slot().lock() {
        *slot = backend;
    }
}

/// Default no-op SSO backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSsoAuthBackend;

impl SsoAuthBackend for NoopSsoAuthBackend {
    fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError> {
        validate_sso_request(request)?;
        Err(SsoAuthError::Unsupported)
    }

    fn refresh(&self, _nonce: &str) -> Result<SsoAuthResult, SsoAuthError> {
        Err(SsoAuthError::Unsupported)
    }

    fn sign_out(&self) -> Result<(), SsoAuthError> {
        Err(SsoAuthError::Unsupported)
    }
}

/// Backend that forwards to the registered host shim.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSsoAuthBackend;

impl SsoAuthBackend for NativeSsoAuthBackend {
    fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError> {
        validate_sso_request(request)?;
        host_sso_backend()?
            .ok_or(SsoAuthError::Unsupported)?
            .sign_in(request)
    }

    fn refresh(&self, nonce: &str) -> Result<SsoAuthResult, SsoAuthError> {
        host_sso_backend()?
            .ok_or(SsoAuthError::Unsupported)?
            .refresh(nonce)
    }

    fn sign_out(&self) -> Result<(), SsoAuthError> {
        host_sso_backend()?
            .ok_or(SsoAuthError::Unsupported)?
            .sign_out()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct FakeSso {
        signed_out: AtomicBool,
    }

    impl SsoAuthBackend for FakeSso {
        fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError> {
            if request.provider == SsoProvider::Custom("cancelled".to_string()) {
                return Err(SsoAuthError::Cancelled);
            }
            Ok(SsoAuthResult {
                provider: request.provider.clone(),
                id_token: "secret-id-token".to_string(),
                authorization_code: Some("secret-code".to_string()),
                nonce: request.nonce.clone(),
            })
        }

        fn refresh(&self, nonce: &str) -> Result<SsoAuthResult, SsoAuthError> {
            Ok(SsoAuthResult {
                provider: SsoProvider::Apple,
                id_token: "refreshed".to_string(),
                authorization_code: None,
                nonce: nonce.to_string(),
            })
        }

        fn sign_out(&self) -> Result<(), SsoAuthError> {
            self.signed_out.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    fn request(provider: SsoProvider) -> SsoAuthRequest {
        SsoAuthRequest {
            provider,
            nonce: "nonce-123456".to_string(),
            scopes: vec!["email".to_string()],
        }
    }

    #[test]
    fn validates_requests() {
        assert!(validate_sso_request(&request(SsoProvider::Apple)).is_ok());
        let mut bad = request(SsoProvider::Google);
        bad.nonce = "short".to_string();
        assert!(validate_sso_request(&bad).is_err());
        let mut bad = request(SsoProvider::Google);
        bad.nonce = "has space!!!!!!".to_string();
        assert!(validate_sso_request(&bad).is_err());
        assert!(validate_sso_request(&request(SsoProvider::Custom(String::new()))).is_err());
        assert!(validate_sso_request(&request(SsoProvider::Custom("id".into()))).is_ok());
        let mut bad = request(SsoProvider::Apple);
        bad.scopes = vec!["bad scope".to_string()];
        assert!(validate_sso_request(&bad).is_err());
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopSsoAuthBackend;
        assert_eq!(
            backend.sign_in(&request(SsoProvider::Apple)),
            Err(SsoAuthError::Unsupported)
        );
        assert_eq!(backend.refresh("x"), Err(SsoAuthError::Unsupported));
        assert_eq!(backend.sign_out(), Err(SsoAuthError::Unsupported));
    }

    #[test]
    fn host_registration_forwards_and_redacts_tokens() {
        let host = Arc::new(FakeSso::default());
        register_host_sso_auth_backend(Some(host.clone()));
        let native = NativeSsoAuthBackend;
        let result = native.sign_in(&request(SsoProvider::Google)).unwrap();
        assert!(result.has_id_token());
        let debug = format!("{result:?}");
        assert!(!debug.contains("secret-id-token"));
        assert!(!debug.contains("secret-code"));
        assert!(debug.contains("<redacted>"));
        assert_eq!(
            native.sign_in(&request(SsoProvider::Custom("cancelled".into()))),
            Err(SsoAuthError::Cancelled)
        );
        assert_eq!(native.refresh("n").unwrap().id_token, "refreshed");
        native.sign_out().unwrap();
        assert!(host.signed_out.load(Ordering::SeqCst));
        register_host_sso_auth_backend(None);
        assert_eq!(
            native.sign_in(&request(SsoProvider::Apple)),
            Err(SsoAuthError::Unsupported)
        );
    }

    #[test]
    fn host_backend_can_re_register_during_callbacks_without_deadlock() {
        struct Reentrant;
        impl SsoAuthBackend for Reentrant {
            fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError> {
                register_host_sso_auth_backend(Some(Arc::new(Reentrant)));
                Ok(SsoAuthResult {
                    provider: request.provider.clone(),
                    id_token: "token".to_string(),
                    authorization_code: None,
                    nonce: request.nonce.clone(),
                })
            }
            fn refresh(&self, nonce: &str) -> Result<SsoAuthResult, SsoAuthError> {
                register_host_sso_auth_backend(Some(Arc::new(Reentrant)));
                Ok(SsoAuthResult {
                    provider: SsoProvider::Apple,
                    id_token: "refreshed".to_string(),
                    authorization_code: None,
                    nonce: nonce.to_string(),
                })
            }
            fn sign_out(&self) -> Result<(), SsoAuthError> {
                register_host_sso_auth_backend(Some(Arc::new(Reentrant)));
                Ok(())
            }
        }
        register_host_sso_auth_backend(Some(Arc::new(Reentrant)));
        let native = NativeSsoAuthBackend;
        assert!(native.sign_in(&request(SsoProvider::Apple)).is_ok());
        assert!(native.refresh("nonce-123456").is_ok());
        assert!(native.sign_out().is_ok());
        register_host_sso_auth_backend(None);
    }
}
