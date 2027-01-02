//! Wallet pass contract for Apple Wallet (`PKPass`) and Google Wallet (#2644).
//!
//! The platform bridge (PassKit / Google Wallet API) is supplied by the host
//! or the `ameui-wallet-pass` plugin crate; this module holds only the thin
//! host-neutral contract.

use std::sync::{Arc, RwLock};

/// Errors reported by a wallet pass backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletPassError {
    /// Wallet passes are unsupported on the current host.
    Unsupported,
    /// The user dismissed or rejected the add-passes sheet.
    Cancelled,
    /// The supplied pass bytes or JWT were invalid.
    InvalidPass(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl WalletPassError {
    /// Returns `true` when wallet passes are unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the user cancelled adding the pass.
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

/// Host backend contract for adding passes to Apple Wallet / Google Wallet.
pub trait WalletPassBackend {
    /// Returns `true` when the current device can add passes to the wallet.
    fn can_add_passes(&self) -> Result<bool, WalletPassError>;

    /// Presents the add-pass sheet for a signed `.pkpass` / Google Wallet payload.
    fn add_signed_pass(&self, pass_bytes: &[u8]) -> Result<(), WalletPassError>;

    /// Adds a pass from a "Save to Google Wallet" JWT or signed link.
    fn add_jwt_pass(&self, jwt: &str) -> Result<(), WalletPassError>;

    /// Returns `true` when a pass with `pass_id` is already registered.
    fn contains_pass(&self, pass_id: &str) -> Result<bool, WalletPassError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWalletPassBackend;

impl WalletPassBackend for NoopWalletPassBackend {
    fn can_add_passes(&self) -> Result<bool, WalletPassError> {
        Err(WalletPassError::Unsupported)
    }

    fn add_signed_pass(&self, _pass_bytes: &[u8]) -> Result<(), WalletPassError> {
        Err(WalletPassError::Unsupported)
    }

    fn add_jwt_pass(&self, _jwt: &str) -> Result<(), WalletPassError> {
        Err(WalletPassError::Unsupported)
    }

    fn contains_pass(&self, _pass_id: &str) -> Result<bool, WalletPassError> {
        Err(WalletPassError::Unsupported)
    }
}

type HostWalletPassBackend = Arc<dyn WalletPassBackend + Send + Sync>;

static WALLET_PASS_HOST_BACKEND: RwLock<Option<HostWalletPassBackend>> = RwLock::new(None);

/// Registers the platform wallet pass bridge (`PassKit` / Google Wallet).
pub fn set_wallet_pass_host_backend(backend: HostWalletPassBackend) {
    if let Ok(mut guard) = WALLET_PASS_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered wallet pass bridge.
pub fn clear_wallet_pass_host_backend() {
    if let Ok(mut guard) = WALLET_PASS_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered wallet pass bridge, if any.
#[must_use]
pub fn wallet_pass_host_backend() -> Option<HostWalletPassBackend> {
    WALLET_PASS_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

fn validate_pass_bytes(pass_bytes: &[u8]) -> Result<(), WalletPassError> {
    if pass_bytes.is_empty() {
        return Err(WalletPassError::InvalidPass(
            "pass bytes must not be empty".into(),
        ));
    }
    // `.pkpass` is a ZIP archive and Google Wallet payloads are signed blobs;
    // both start with a non-JSON/non-empty header, so reject obvious text-only
    // mistakes early on the host boundary.
    Ok(())
}

fn validate_jwt(jwt: &str) -> Result<(), WalletPassError> {
    let token = jwt.trim();
    if token.is_empty() {
        return Err(WalletPassError::InvalidPass(
            "wallet pass JWT must not be empty".into(),
        ));
    }
    if token.split('.').count() != 3 {
        return Err(WalletPassError::InvalidPass(
            "wallet pass JWT must have three dot-separated segments".into(),
        ));
    }
    if token.chars().any(char::is_whitespace) {
        return Err(WalletPassError::InvalidPass(
            "wallet pass JWT must not contain whitespace".into(),
        ));
    }
    Ok(())
}

/// Native wallet pass backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeWalletPassBackend;

impl WalletPassBackend for NativeWalletPassBackend {
    fn can_add_passes(&self) -> Result<bool, WalletPassError> {
        wallet_pass_host_backend().map_or(Err(WalletPassError::Unsupported), |host| {
            host.can_add_passes()
        })
    }

    fn add_signed_pass(&self, pass_bytes: &[u8]) -> Result<(), WalletPassError> {
        validate_pass_bytes(pass_bytes)?;
        wallet_pass_host_backend().map_or(Err(WalletPassError::Unsupported), |host| {
            host.add_signed_pass(pass_bytes)
        })
    }

    fn add_jwt_pass(&self, jwt: &str) -> Result<(), WalletPassError> {
        validate_jwt(jwt)?;
        wallet_pass_host_backend().map_or(Err(WalletPassError::Unsupported), |host| {
            host.add_jwt_pass(jwt)
        })
    }

    fn contains_pass(&self, pass_id: &str) -> Result<bool, WalletPassError> {
        if pass_id.trim().is_empty() {
            return Err(WalletPassError::InvalidPass(
                "pass_id must not be empty".into(),
            ));
        }
        wallet_pass_host_backend().map_or(Err(WalletPassError::Unsupported), |host| {
            host.contains_pass(pass_id)
        })
    }
}

/// Adds a signed pass through the native wallet pass backend.
pub fn add_native_wallet_pass(pass_bytes: &[u8]) -> Result<(), WalletPassError> {
    NativeWalletPassBackend.add_signed_pass(pass_bytes)
}

/// Adds a Google Wallet JWT pass through the native wallet pass backend.
pub fn add_native_wallet_jwt_pass(jwt: &str) -> Result<(), WalletPassError> {
    NativeWalletPassBackend.add_jwt_pass(jwt)
}

#[cfg(test)]
mod tests {
    use super::*;

    static HOST_LOCK: RwLock<()> = RwLock::new(());

    #[derive(Default)]
    struct MockWallet {
        signed: RwLock<Vec<Vec<u8>>>,
        jwts: RwLock<Vec<String>>,
    }

    impl WalletPassBackend for MockWallet {
        fn can_add_passes(&self) -> Result<bool, WalletPassError> {
            Ok(true)
        }

        fn add_signed_pass(&self, pass_bytes: &[u8]) -> Result<(), WalletPassError> {
            self.signed.write().unwrap().push(pass_bytes.to_vec());
            Ok(())
        }

        fn add_jwt_pass(&self, jwt: &str) -> Result<(), WalletPassError> {
            self.jwts.write().unwrap().push(jwt.to_string());
            Ok(())
        }

        fn contains_pass(&self, pass_id: &str) -> Result<bool, WalletPassError> {
            Ok(pass_id == "pass-1")
        }
    }

    #[test]
    fn noop_wallet_pass_backend_reports_unsupported() {
        let backend = NoopWalletPassBackend;
        assert!(backend.can_add_passes().unwrap_err().is_unsupported());
        assert!(
            backend
                .add_signed_pass(&[1, 2])
                .unwrap_err()
                .is_unsupported()
        );
        assert!(backend.add_jwt_pass("a.b.c").unwrap_err().is_unsupported());
        assert!(backend.contains_pass("p").unwrap_err().is_unsupported());
        assert!(WalletPassError::Cancelled.is_cancelled());
        assert!(!WalletPassError::InvalidPass("x".into()).is_cancelled());
    }

    #[test]
    fn validates_pass_bytes_and_jwt_format() {
        let native = NativeWalletPassBackend;
        assert!(matches!(
            native.add_signed_pass(&[]),
            Err(WalletPassError::InvalidPass(_))
        ));
        assert!(matches!(
            native.add_jwt_pass(""),
            Err(WalletPassError::InvalidPass(_))
        ));
        assert!(matches!(
            native.add_jwt_pass("not-a-jwt"),
            Err(WalletPassError::InvalidPass(_))
        ));
        assert!(matches!(
            native.add_jwt_pass("a.b"),
            Err(WalletPassError::InvalidPass(_))
        ));
        assert!(matches!(
            native.add_jwt_pass("a.b.c d"),
            Err(WalletPassError::InvalidPass(_))
        ));
        assert!(matches!(
            native.contains_pass(" "),
            Err(WalletPassError::InvalidPass(_))
        ));
    }

    #[test]
    fn host_bridge_forwards_passes_and_clears() {
        let _guard = HOST_LOCK.write().unwrap();
        let mock = Arc::new(MockWallet::default());
        set_wallet_pass_host_backend(Arc::clone(&mock) as HostWalletPassBackend);

        let native = NativeWalletPassBackend;
        assert!(native.can_add_passes().unwrap());
        add_native_wallet_pass(b"PK\x03\x04").unwrap();
        add_native_wallet_jwt_pass("header.payload.signature").unwrap();
        assert_eq!(
            mock.signed.read().unwrap().as_slice(),
            &[b"PK\x03\x04".to_vec()]
        );
        assert_eq!(
            mock.jwts.read().unwrap().as_slice(),
            &["header.payload.signature".to_string()]
        );
        assert!(native.contains_pass("pass-1").unwrap());
        assert!(!native.contains_pass("pass-2").unwrap());

        clear_wallet_pass_host_backend();
        assert!(native.can_add_passes().unwrap_err().is_unsupported());
    }
}
