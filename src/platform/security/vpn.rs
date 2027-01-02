//! VPN tunnel contract for NetworkExtension and Android `VpnService` (#2646).
//!
//! NetworkExtension / `VpnService` require entitlements and out-of-process
//! extensions, so the concrete integration ships as the official `ameui-vpn`
//! plugin crate; this module defines the thin host-neutral boundary.

use std::sync::{Arc, RwLock};

/// VPN tunnel lifecycle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VpnConnectionState {
    #[default]
    Unsupported,
    Disconnected,
    Connecting,
    Connected,
    Disconnecting,
    Reasserting,
}

impl VpnConnectionState {
    /// Returns `true` when a tunnel is currently connected.
    #[must_use]
    pub const fn is_connected(self) -> bool {
        matches!(self, Self::Connected)
    }

    /// Returns `true` when a connection attempt is in progress.
    #[must_use]
    pub const fn is_transitioning(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Disconnecting | Self::Reasserting
        )
    }
}

/// VPN protocol family declared in the tunnel configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VpnProtocol {
    #[default]
    Ikev2,
    Ipsec,
    WireGuard,
    Custom,
}

/// Declarative VPN configuration installed through the backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnConfiguration {
    pub id: String,
    pub name: String,
    pub server: String,
    pub protocol: VpnProtocol,
    /// Opaque JSON payload with provider-specific options.
    pub options_json: String,
}

impl VpnConfiguration {
    /// Returns `true` when the configuration has the minimum required fields.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.name.trim().is_empty() && !self.server.trim().is_empty()
    }
}

/// An error reported asynchronously by a VPN tunnel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnErrorEvent {
    pub tunnel_id: String,
    pub message: String,
}

/// Errors reported by a VPN backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VpnError {
    /// VPN tunnels are unsupported on the current host.
    Unsupported,
    /// Required VPN permission/entitlement was denied.
    PermissionDenied,
    /// The referenced tunnel configuration was not found.
    NotFound,
    /// The configuration was invalid.
    InvalidConfiguration(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl VpnError {
    /// Returns `true` when VPN tunnels are unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when VPN permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for NetworkExtension / Android `VpnService`.
pub trait VpnBackend {
    /// Returns the current tunnel connection state.
    fn state(&self) -> VpnConnectionState;

    /// Returns `true` when the app holds VPN permission / entitlement.
    fn has_permission(&self) -> bool;

    /// Installs or replaces a tunnel configuration; returns its identifier.
    fn install_configuration(&self, config: &VpnConfiguration) -> Result<String, VpnError>;

    /// Removes a previously installed tunnel configuration.
    fn remove_configuration(&self, tunnel_id: &str) -> Result<(), VpnError>;

    /// Connects the tunnel identified by `tunnel_id`.
    fn connect(&self, tunnel_id: &str) -> Result<(), VpnError>;

    /// Disconnects the tunnel identified by `tunnel_id`.
    fn disconnect(&self, tunnel_id: &str) -> Result<(), VpnError>;

    /// Pops the next asynchronous error notification, if any.
    fn poll_error(&self) -> Option<VpnErrorEvent>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopVpnBackend;

impl VpnBackend for NoopVpnBackend {
    fn state(&self) -> VpnConnectionState {
        VpnConnectionState::Unsupported
    }

    fn has_permission(&self) -> bool {
        false
    }

    fn install_configuration(&self, _config: &VpnConfiguration) -> Result<String, VpnError> {
        Err(VpnError::Unsupported)
    }

    fn remove_configuration(&self, _tunnel_id: &str) -> Result<(), VpnError> {
        Err(VpnError::Unsupported)
    }

    fn connect(&self, _tunnel_id: &str) -> Result<(), VpnError> {
        Err(VpnError::Unsupported)
    }

    fn disconnect(&self, _tunnel_id: &str) -> Result<(), VpnError> {
        Err(VpnError::Unsupported)
    }

    fn poll_error(&self) -> Option<VpnErrorEvent> {
        None
    }
}

type HostVpnBackend = Arc<dyn VpnBackend + Send + Sync>;

static VPN_HOST_BACKEND: RwLock<Option<HostVpnBackend>> = RwLock::new(None);

/// Registers the platform VPN bridge (`NetworkExtension` / `VpnService`).
pub fn set_vpn_host_backend(backend: HostVpnBackend) {
    if let Ok(mut guard) = VPN_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered VPN bridge.
pub fn clear_vpn_host_backend() {
    if let Ok(mut guard) = VPN_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered VPN bridge, if any.
#[must_use]
pub fn vpn_host_backend() -> Option<HostVpnBackend> {
    VPN_HOST_BACKEND.read().ok().and_then(|guard| guard.clone())
}

fn validate_configuration(config: &VpnConfiguration) -> Result<(), VpnError> {
    if !config.is_valid() {
        return Err(VpnError::InvalidConfiguration(
            "vpn configuration requires id, name, and server".into(),
        ));
    }
    if config.options_json.trim().is_empty() {
        return Ok(());
    }
    serde_json::from_str::<serde_json::Value>(&config.options_json)
        .map(|_| ())
        .map_err(|error| VpnError::InvalidConfiguration(format!("invalid options_json: {error}")))
}

/// Native VPN backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeVpnBackend;

impl VpnBackend for NativeVpnBackend {
    fn state(&self) -> VpnConnectionState {
        vpn_host_backend().map_or(VpnConnectionState::Unsupported, |host| host.state())
    }

    fn has_permission(&self) -> bool {
        vpn_host_backend().is_some_and(|host| host.has_permission())
    }

    fn install_configuration(&self, config: &VpnConfiguration) -> Result<String, VpnError> {
        validate_configuration(config)?;
        vpn_host_backend().map_or(Err(VpnError::Unsupported), |host| {
            host.install_configuration(config)
        })
    }

    fn remove_configuration(&self, tunnel_id: &str) -> Result<(), VpnError> {
        if tunnel_id.trim().is_empty() {
            return Err(VpnError::InvalidConfiguration(
                "tunnel_id must not be empty".into(),
            ));
        }
        vpn_host_backend().map_or(Err(VpnError::Unsupported), |host| {
            host.remove_configuration(tunnel_id)
        })
    }

    fn connect(&self, tunnel_id: &str) -> Result<(), VpnError> {
        if tunnel_id.trim().is_empty() {
            return Err(VpnError::InvalidConfiguration(
                "tunnel_id must not be empty".into(),
            ));
        }
        vpn_host_backend().map_or(Err(VpnError::Unsupported), |host| host.connect(tunnel_id))
    }

    fn disconnect(&self, tunnel_id: &str) -> Result<(), VpnError> {
        if tunnel_id.trim().is_empty() {
            return Err(VpnError::InvalidConfiguration(
                "tunnel_id must not be empty".into(),
            ));
        }
        vpn_host_backend().map_or(Err(VpnError::Unsupported), |host| {
            host.disconnect(tunnel_id)
        })
    }

    fn poll_error(&self) -> Option<VpnErrorEvent> {
        vpn_host_backend().and_then(|host| host.poll_error())
    }
}

/// Installs a tunnel configuration through the native VPN backend.
pub fn install_native_vpn_configuration(config: &VpnConfiguration) -> Result<String, VpnError> {
    NativeVpnBackend.install_configuration(config)
}

/// Connects a tunnel through the native VPN backend.
pub fn connect_native_vpn(tunnel_id: &str) -> Result<(), VpnError> {
    NativeVpnBackend.connect(tunnel_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    static HOST_LOCK: RwLock<()> = RwLock::new(());

    struct MockVpn {
        connected: RwLock<Vec<String>>,
        errors: RwLock<Vec<VpnErrorEvent>>,
    }

    impl VpnBackend for MockVpn {
        fn state(&self) -> VpnConnectionState {
            VpnConnectionState::Disconnected
        }

        fn has_permission(&self) -> bool {
            true
        }

        fn install_configuration(&self, config: &VpnConfiguration) -> Result<String, VpnError> {
            Ok(config.id.clone())
        }

        fn remove_configuration(&self, _tunnel_id: &str) -> Result<(), VpnError> {
            Ok(())
        }

        fn connect(&self, tunnel_id: &str) -> Result<(), VpnError> {
            self.connected.write().unwrap().push(tunnel_id.into());
            Ok(())
        }

        fn disconnect(&self, _tunnel_id: &str) -> Result<(), VpnError> {
            Ok(())
        }

        fn poll_error(&self) -> Option<VpnErrorEvent> {
            let mut errors = self.errors.write().unwrap();
            if errors.is_empty() {
                None
            } else {
                Some(errors.remove(0))
            }
        }
    }

    fn config(id: &str) -> VpnConfiguration {
        VpnConfiguration {
            id: id.into(),
            name: "Work VPN".into(),
            server: "vpn.example.com".into(),
            protocol: VpnProtocol::Ikev2,
            options_json: r#"{"mtu":1400}"#.into(),
        }
    }

    #[test]
    fn noop_vpn_backend_reports_unsupported() {
        let backend = NoopVpnBackend;
        assert_eq!(backend.state(), VpnConnectionState::Unsupported);
        assert!(!backend.has_permission());
        assert!(!backend.state().is_connected());
        assert!(!VpnConnectionState::Connecting.is_connected());
        assert!(VpnConnectionState::Connecting.is_transitioning());
        assert!(
            backend
                .install_configuration(&config("t"))
                .unwrap_err()
                .is_unsupported()
        );
        assert!(backend.connect("t").unwrap_err().is_unsupported());
        assert!(backend.disconnect("t").unwrap_err().is_unsupported());
        assert!(
            backend
                .remove_configuration("t")
                .unwrap_err()
                .is_unsupported()
        );
        assert_eq!(backend.poll_error(), None);
        assert!(VpnError::PermissionDenied.is_permission_denied());
    }

    #[test]
    fn validates_vpn_configuration() {
        assert!(config("t-1").is_valid());
        let mut bad = config("t-1");
        bad.server = " ".into();
        assert!(matches!(
            NativeVpnBackend.install_configuration(&bad),
            Err(VpnError::InvalidConfiguration(_))
        ));
        let mut bad_json = config("t-1");
        bad_json.options_json = "{not-json".into();
        assert!(matches!(
            NativeVpnBackend.install_configuration(&bad_json),
            Err(VpnError::InvalidConfiguration(_))
        ));
        assert!(matches!(
            NativeVpnBackend.connect(" "),
            Err(VpnError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn host_bridge_forwards_lifecycle_and_errors() {
        let _guard = HOST_LOCK.write().unwrap();
        let mock = Arc::new(MockVpn {
            connected: RwLock::new(Vec::new()),
            errors: RwLock::new(vec![VpnErrorEvent {
                tunnel_id: "t-1".into(),
                message: "rekey failed".into(),
            }]),
        });
        set_vpn_host_backend(Arc::clone(&mock) as HostVpnBackend);

        let native = NativeVpnBackend;
        assert_eq!(native.state(), VpnConnectionState::Disconnected);
        assert!(native.has_permission());
        assert_eq!(
            install_native_vpn_configuration(&config("t-1")).unwrap(),
            "t-1"
        );
        connect_native_vpn("t-1").unwrap();
        assert_eq!(mock.connected.read().unwrap().as_slice(), &["t-1"]);
        assert_eq!(native.poll_error().unwrap().message, "rekey failed");
        assert_eq!(native.poll_error(), None);
        native.remove_configuration("t-1").unwrap();
        native.disconnect("t-1").unwrap();

        clear_vpn_host_backend();
        assert_eq!(native.state(), VpnConnectionState::Unsupported);
        assert!(!native.has_permission());
    }
}
