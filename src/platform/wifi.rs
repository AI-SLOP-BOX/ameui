//! Wi-Fi scan and IoT direct-connect contract (`wifi_scan` / `wifi_iot`) (#2637).
//!
//! Covers Android `WifiManager` / `WifiNetworkSpecifier` (Android 10+) and iOS
//! `NEHotspotConfigurationManager`. iOS does not allow public Wi-Fi scanning,
//! so backends report [`WifiError::Unsupported`] for scan while temporary
//! hotspot configuration remains available.

use std::sync::Arc;

/// Security type of a Wi-Fi network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WifiSecurity {
    #[default]
    Open,
    Wep,
    Wpa2,
    Wpa3,
    Enterprise,
}

impl WifiSecurity {
    /// Returns `true` when a passphrase is required to join.
    #[must_use]
    pub const fn requires_password(self) -> bool {
        !matches!(self, Self::Open)
    }

    /// Canonical lowercase identifier for host bridges.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Wep => "wep",
            Self::Wpa2 => "wpa2",
            Self::Wpa3 => "wpa3",
            Self::Enterprise => "enterprise",
        }
    }
}

/// A Wi-Fi access point discovered by a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub bssid: Option<String>,
    pub rssi_dbm: Option<i16>,
    pub security: WifiSecurity,
    pub frequency_mhz: Option<u32>,
}

impl WifiNetwork {
    /// Returns `true` when the network has a non-empty SSID.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.ssid.trim().is_empty()
    }
}

/// Errors reported by a Wi-Fi backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WifiError {
    /// Wi-Fi control (or scanning) is unavailable on this platform.
    Unsupported,
    /// Wi-Fi or location permission was denied.
    PermissionDenied,
    /// Wi-Fi is disabled.
    Disabled,
    /// Invalid connection parameters.
    InvalidConfig(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl WifiError {
    /// Returns `true` when Wi-Fi control is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when Wi-Fi permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for Wi-Fi scanning and temporary IoT connections.
pub trait WifiControlBackend: Send + Sync {
    /// Returns whether nearby network scanning is supported on this platform.
    fn scan_supported(&self) -> bool {
        true
    }

    /// Scans for nearby access points.
    fn scan(&self) -> Result<Vec<WifiNetwork>, WifiError>;

    /// Temporarily connects to `ssid` (for IoT provisioning) with `security`
    /// and optional `password`.
    fn connect_temporary(
        &self,
        ssid: &str,
        security: WifiSecurity,
        password: Option<&str>,
    ) -> Result<(), WifiError>;

    /// Disconnects from the temporary network.
    fn disconnect(&self) -> Result<(), WifiError>;
}

type HostWifiControlBackend = Arc<dyn WifiControlBackend>;

static HOST_WIFI_CONTROL_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostWifiControlBackend>>,
> = std::sync::OnceLock::new();

fn host_wifi_control_slot() -> &'static std::sync::Mutex<Option<HostWifiControlBackend>> {
    HOST_WIFI_CONTROL_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_wifi_control_backend() -> Option<HostWifiControlBackend> {
    let slot = host_wifi_control_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host Wi-Fi backend.
pub fn register_host_wifi_control_backend(backend: Option<Arc<dyn WifiControlBackend>>) {
    if let Ok(mut slot) = host_wifi_control_slot().lock() {
        *slot = backend;
    }
}

/// Native Wi-Fi backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeWifiControlBackend;

impl WifiControlBackend for NativeWifiControlBackend {
    fn scan_supported(&self) -> bool {
        host_wifi_control_backend().is_some_and(|b| b.scan_supported())
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, WifiError> {
        host_wifi_control_backend().map_or(Err(WifiError::Unsupported), |b| b.scan())
    }

    fn connect_temporary(
        &self,
        ssid: &str,
        security: WifiSecurity,
        password: Option<&str>,
    ) -> Result<(), WifiError> {
        if ssid.trim().is_empty() {
            return Err(WifiError::InvalidConfig(
                "ssid must not be empty".to_string(),
            ));
        }
        if security.requires_password() && password.map_or(true, |p| p.is_empty()) {
            return Err(WifiError::InvalidConfig(
                "password is required for secured networks".to_string(),
            ));
        }
        host_wifi_control_backend().map_or(Err(WifiError::Unsupported), |b| {
            b.connect_temporary(ssid, security, password)
        })
    }

    fn disconnect(&self) -> Result<(), WifiError> {
        host_wifi_control_backend().map_or(Err(WifiError::Unsupported), |b| b.disconnect())
    }
}

/// Default no-op Wi-Fi backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWifiControlBackend;

impl WifiControlBackend for NoopWifiControlBackend {
    fn scan_supported(&self) -> bool {
        false
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, WifiError> {
        Err(WifiError::Unsupported)
    }

    fn connect_temporary(
        &self,
        _ssid: &str,
        _security: WifiSecurity,
        _password: Option<&str>,
    ) -> Result<(), WifiError> {
        Err(WifiError::Unsupported)
    }

    fn disconnect(&self) -> Result<(), WifiError> {
        Err(WifiError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_helpers_and_network_validity() {
        assert!(!WifiSecurity::Open.requires_password());
        assert!(WifiSecurity::Wpa2.requires_password());
        assert_eq!(WifiSecurity::Wpa3.as_str(), "wpa3");
        assert!(
            WifiNetwork {
                ssid: "IoT-AP".to_string(),
                bssid: None,
                rssi_dbm: Some(-42),
                security: WifiSecurity::Wpa2,
                frequency_mhz: Some(2437),
            }
            .is_valid()
        );
        assert!(
            !WifiNetwork {
                ssid: " ".to_string(),
                bssid: None,
                rssi_dbm: None,
                security: WifiSecurity::Open,
                frequency_mhz: None,
            }
            .is_valid()
        );
    }

    #[test]
    fn noop_wifi_is_unsupported() {
        let noop = NoopWifiControlBackend;
        assert!(!noop.scan_supported());
        assert!(noop.scan().unwrap_err().is_unsupported());
        assert!(
            noop.connect_temporary("ap", WifiSecurity::Open, None)
                .unwrap_err()
                .is_unsupported()
        );
        assert!(noop.disconnect().is_err());
    }

    #[test]
    fn native_validates_connect_params_before_host() {
        struct Fake;
        impl WifiControlBackend for Fake {
            fn scan(&self) -> Result<Vec<WifiNetwork>, WifiError> {
                Ok(vec![])
            }
            fn connect_temporary(
                &self,
                _ssid: &str,
                _security: WifiSecurity,
                _password: Option<&str>,
            ) -> Result<(), WifiError> {
                Ok(())
            }
            fn disconnect(&self) -> Result<(), WifiError> {
                Ok(())
            }
        }
        register_host_wifi_control_backend(Some(Arc::new(Fake)));
        let native = NativeWifiControlBackend;
        assert!(native.scan_supported());
        assert!(matches!(
            native.connect_temporary("", WifiSecurity::Open, None),
            Err(WifiError::InvalidConfig(_))
        ));
        assert!(matches!(
            native.connect_temporary("ap", WifiSecurity::Wpa2, None),
            Err(WifiError::InvalidConfig(_))
        ));
        native
            .connect_temporary("ap", WifiSecurity::Wpa2, Some("secret"))
            .unwrap();
        register_host_wifi_control_backend(None);
        assert!(!native.scan_supported());
        assert!(native.scan().is_err());
    }
}
