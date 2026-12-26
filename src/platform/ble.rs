//! Opt-in Bluetooth Low Energy (BLE) abstraction hook.
//!
//! Models adapter state, scanning, connection, and GATT operations across
//! `CoreBluetooth`, Android BLE, and `BlueZ`.

/// Current state of the host BLE adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BleAdapterState {
    #[default]
    Unknown,
    PoweredOff,
    PoweredOn,
    Unauthorized,
    Unsupported,
}

impl BleAdapterState {
    /// Returns `true` when the BLE adapter is powered on and authorized for scanning.
    #[must_use]
    pub const fn is_ready(self) -> bool {
        matches!(self, Self::PoweredOn)
    }
}

/// Errors reported by a BLE backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BleError {
    /// BLE is unsupported on the current host.
    Unsupported,
    /// Required Bluetooth permission was denied.
    PermissionDenied,
    /// Adapter is powered off or unavailable.
    PoweredOff,
    /// Host backend returned an error description.
    Backend(String),
}

impl BleError {
    /// Returns `true` when BLE is unsupported on the current host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when required Bluetooth permissions were denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for BLE adapter discovery and GATT operations.
pub trait BleBackend {
    /// Returns the current adapter state.
    fn adapter_state(&self) -> BleAdapterState;

    /// Starts scanning for BLE peripherals matching optional service UUIDs.
    fn start_scan(&self, service_uuids: &[String]) -> Result<(), BleError>;

    /// Stops an active BLE scan.
    fn stop_scan(&self) -> Result<(), BleError>;
}

/// Starts a BLE scan only after verifying the adapter state is ready.
pub fn start_ble_scan_if_ready(
    backend: &dyn BleBackend,
    service_uuids: &[String],
) -> Result<(), BleError> {
    match backend.adapter_state() {
        BleAdapterState::PoweredOn => backend.start_scan(service_uuids),
        BleAdapterState::PoweredOff => Err(BleError::PoweredOff),
        BleAdapterState::Unauthorized => Err(BleError::PermissionDenied),
        BleAdapterState::Unsupported | BleAdapterState::Unknown => Err(BleError::Unsupported),
    }
}

/// Default no-op BLE backend reporting `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBleBackend;

impl BleBackend for NoopBleBackend {
    fn adapter_state(&self) -> BleAdapterState {
        BleAdapterState::Unsupported
    }

    fn start_scan(&self, _service_uuids: &[String]) -> Result<(), BleError> {
        Err(BleError::Unsupported)
    }

    fn stop_scan(&self) -> Result<(), BleError> {
        Err(BleError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubBle(BleAdapterState);

    impl BleBackend for StubBle {
        fn adapter_state(&self) -> BleAdapterState {
            self.0
        }
        fn start_scan(&self, _service_uuids: &[String]) -> Result<(), BleError> {
            Ok(())
        }
        fn stop_scan(&self) -> Result<(), BleError> {
            Ok(())
        }
    }

    #[test]
    fn noop_ble_backend_reports_unsupported() {
        let backend = NoopBleBackend;
        assert_eq!(backend.adapter_state(), BleAdapterState::Unsupported);
        assert!(backend.start_scan(&[]).unwrap_err().is_unsupported());
        assert_eq!(backend.stop_scan(), Err(BleError::Unsupported));
    }

    #[test]
    fn gates_scan_on_adapter_state() {
        assert!(BleAdapterState::PoweredOn.is_ready());
        assert!(!BleAdapterState::PoweredOff.is_ready());
        assert_eq!(
            start_ble_scan_if_ready(&StubBle(BleAdapterState::PoweredOff), &[]),
            Err(BleError::PoweredOff)
        );
        assert!(
            start_ble_scan_if_ready(&StubBle(BleAdapterState::Unauthorized), &[])
                .unwrap_err()
                .is_permission_denied()
        );
        assert_eq!(
            start_ble_scan_if_ready(&StubBle(BleAdapterState::PoweredOn), &[]),
            Ok(())
        );
    }
}
