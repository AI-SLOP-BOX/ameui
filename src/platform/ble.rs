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

/// Host backend contract for BLE adapter discovery and GATT operations.
pub trait BleBackend {
    /// Returns the current adapter state.
    fn adapter_state(&self) -> BleAdapterState;

    /// Starts scanning for BLE peripherals matching optional service UUIDs.
    fn start_scan(&self, service_uuids: &[String]) -> Result<(), BleError>;

    /// Stops an active BLE scan.
    fn stop_scan(&self) -> Result<(), BleError>;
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

    #[test]
    fn noop_ble_backend_reports_unsupported() {
        let backend = NoopBleBackend;
        assert_eq!(backend.adapter_state(), BleAdapterState::Unsupported);
        assert_eq!(backend.start_scan(&[]), Err(BleError::Unsupported));
        assert_eq!(backend.stop_scan(), Err(BleError::Unsupported));
    }
}
