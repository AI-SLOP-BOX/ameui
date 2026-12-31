//! Opt-in Bluetooth Low Energy (BLE) abstraction hook.
//!
//! Models adapter state, scanning, connection, and GATT operations across
//! `CoreBluetooth`, Android BLE, and `BlueZ`.

use std::sync::{Arc, RwLock};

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

/// Peripheral discovered while scanning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BleDevice {
    pub id: String,
    pub name: Option<String>,
    pub rssi_dbm: Option<i16>,
}

/// Connection lifecycle state for a peripheral.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BleConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

/// Asynchronous BLE event emitted by a backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BleEvent {
    AdapterStateChanged(BleAdapterState),
    DeviceDiscovered(BleDevice),
    ConnectionStateChanged {
        device_id: String,
        state: BleConnectionState,
    },
}

/// Callback invoked when the BLE adapter state changes.
pub type BleStateCallback = Arc<dyn Fn(BleAdapterState) + Send + Sync>;

/// Host backend contract for BLE adapter discovery and GATT operations.
pub trait BleBackend {
    /// Returns the current adapter state.
    fn adapter_state(&self) -> BleAdapterState;

    /// Starts scanning for BLE peripherals matching optional service UUIDs.
    fn start_scan(&self, service_uuids: &[String]) -> Result<(), BleError>;

    /// Stops an active BLE scan.
    fn stop_scan(&self) -> Result<(), BleError>;

    /// Connects to a peripheral by identifier.
    fn connect(&self, _device_id: &str) -> Result<(), BleError> {
        Err(BleError::Unsupported)
    }

    /// Disconnects from a peripheral by identifier.
    fn disconnect(&self, _device_id: &str) -> Result<(), BleError> {
        Err(BleError::Unsupported)
    }

    /// Polls the next queued BLE event, if any.
    fn poll_event(&self) -> Option<BleEvent> {
        None
    }

    /// Registers or clears a callback for adapter state changes.
    fn set_state_callback(&self, _callback: Option<BleStateCallback>) {}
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

type HostBleBackend = Arc<dyn BleBackend + Send + Sync>;

static BLE_HOST_BACKEND: RwLock<Option<HostBleBackend>> = RwLock::new(None);

/// Registers a platform host BLE bridge (`CoreBluetooth`, Android BLE, BlueZ).
pub fn set_ble_host_backend(backend: HostBleBackend) {
    if let Ok(mut guard) = BLE_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host BLE bridge.
pub fn clear_ble_host_backend() {
    if let Ok(mut guard) = BLE_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host BLE bridge, if any.
#[must_use]
pub fn ble_host_backend() -> Option<HostBleBackend> {
    BLE_HOST_BACKEND.read().ok().and_then(|guard| guard.clone())
}

/// Returns `true` when the current target has a native BLE stack bridge.
#[must_use]
pub const fn ble_platform_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "android",
        target_os = "windows",
        target_os = "linux"
    ))
}

/// Probes the native adapter state without a host bridge where possible.
#[must_use]
pub fn platform_ble_adapter_state() -> BleAdapterState {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") else {
            return BleAdapterState::Unsupported;
        };
        let has_adapter = entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with("hci"));
        if !has_adapter {
            return BleAdapterState::Unsupported;
        }
        let mut blocked = false;
        if let Ok(rfkill) = std::fs::read_dir("/sys/class/rfkill") {
            for entry in rfkill.flatten() {
                let path = entry.path();
                let kind = std::fs::read_to_string(path.join("type")).unwrap_or_default();
                if kind.trim() != "bluetooth" {
                    continue;
                }
                let soft_blocked = std::fs::read_to_string(path.join("soft"))
                    .is_ok_and(|value| value.trim() == "1");
                let hard_blocked = std::fs::read_to_string(path.join("hard"))
                    .is_ok_and(|value| value.trim() == "1");
                if soft_blocked || hard_blocked {
                    blocked = true;
                }
            }
        }
        if blocked {
            BleAdapterState::PoweredOff
        } else {
            BleAdapterState::PoweredOn
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BleAdapterState::Unsupported
    }
}

/// Native BLE backend delegating to a registered host bridge.
///
/// On Linux the adapter state is also probed from `/sys/class/bluetooth` and
/// rfkill when no host bridge is registered; other targets return `Unsupported`
/// until the host registers its `CoreBluetooth`/Android/Windows bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBleBackend;

impl BleBackend for NativeBleBackend {
    fn adapter_state(&self) -> BleAdapterState {
        if let Some(host) = ble_host_backend() {
            return host.adapter_state();
        }
        platform_ble_adapter_state()
    }

    fn start_scan(&self, service_uuids: &[String]) -> Result<(), BleError> {
        let Some(host) = ble_host_backend() else {
            return Err(BleError::Unsupported);
        };
        host.start_scan(service_uuids)
    }

    fn stop_scan(&self) -> Result<(), BleError> {
        let Some(host) = ble_host_backend() else {
            return Err(BleError::Unsupported);
        };
        host.stop_scan()
    }

    fn connect(&self, device_id: &str) -> Result<(), BleError> {
        let Some(host) = ble_host_backend() else {
            return Err(BleError::Unsupported);
        };
        host.connect(device_id)
    }

    fn disconnect(&self, device_id: &str) -> Result<(), BleError> {
        let Some(host) = ble_host_backend() else {
            return Err(BleError::Unsupported);
        };
        host.disconnect(device_id)
    }

    fn poll_event(&self) -> Option<BleEvent> {
        ble_host_backend().and_then(|host| host.poll_event())
    }

    fn set_state_callback(&self, callback: Option<BleStateCallback>) {
        if let Some(host) = ble_host_backend() {
            host.set_state_callback(callback);
        }
    }
}

/// Starts a scan through the platform backend after checking adapter readiness.
pub fn start_native_ble_scan(service_uuids: &[String]) -> Result<(), BleError> {
    start_ble_scan_if_ready(&NativeBleBackend, service_uuids)
}

/// Connects to a peripheral through the platform backend.
pub fn connect_native_ble_device(device_id: &str) -> Result<(), BleError> {
    NativeBleBackend.connect(device_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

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

    struct MockBle {
        state: BleAdapterState,
        scan_started: Mutex<Vec<Vec<String>>>,
        scan_stopped: Mutex<usize>,
        connected: Mutex<Vec<String>>,
        events: Mutex<Vec<BleEvent>>,
        callback_state: Mutex<Option<BleAdapterState>>,
    }

    impl MockBle {
        fn new(state: BleAdapterState) -> Self {
            Self {
                state,
                scan_started: Mutex::new(Vec::new()),
                scan_stopped: Mutex::new(0),
                connected: Mutex::new(Vec::new()),
                events: Mutex::new(Vec::new()),
                callback_state: Mutex::new(None),
            }
        }
    }

    impl BleBackend for MockBle {
        fn adapter_state(&self) -> BleAdapterState {
            self.state
        }
        fn start_scan(&self, service_uuids: &[String]) -> Result<(), BleError> {
            self.scan_started
                .lock()
                .unwrap()
                .push(service_uuids.to_vec());
            Ok(())
        }
        fn stop_scan(&self) -> Result<(), BleError> {
            *self.scan_stopped.lock().unwrap() += 1;
            Ok(())
        }
        fn connect(&self, device_id: &str) -> Result<(), BleError> {
            self.connected.lock().unwrap().push(device_id.to_owned());
            self.events
                .lock()
                .unwrap()
                .push(BleEvent::ConnectionStateChanged {
                    device_id: device_id.to_owned(),
                    state: BleConnectionState::Connected,
                });
            Ok(())
        }
        fn poll_event(&self) -> Option<BleEvent> {
            let mut events = self.events.lock().unwrap();
            if events.is_empty() {
                None
            } else {
                Some(events.remove(0))
            }
        }
        fn set_state_callback(&self, callback: Option<BleStateCallback>) {
            if let Some(callback) = callback {
                callback(self.state);
            }
            *self.callback_state.lock().unwrap() = Some(self.state);
        }
    }

    #[test]
    fn noop_ble_backend_reports_unsupported() {
        let backend = NoopBleBackend;
        assert_eq!(backend.adapter_state(), BleAdapterState::Unsupported);
        assert!(backend.start_scan(&[]).unwrap_err().is_unsupported());
        assert_eq!(backend.stop_scan(), Err(BleError::Unsupported));
        assert_eq!(backend.connect("dev"), Err(BleError::Unsupported));
        assert_eq!(backend.disconnect("dev"), Err(BleError::Unsupported));
        assert_eq!(backend.poll_event(), None);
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
        assert!(
            start_ble_scan_if_ready(&StubBle(BleAdapterState::Unsupported), &[])
                .unwrap_err()
                .is_unsupported()
        );
    }

    #[test]
    fn unsupported_denied_and_powered_off_states_fail_deterministically() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_ble_host_backend();

        let denied = MockBle::new(BleAdapterState::Unauthorized);
        assert!(
            start_ble_scan_if_ready(&denied, &[])
                .unwrap_err()
                .is_permission_denied()
        );
        assert!(denied.scan_started.lock().unwrap().is_empty());

        let off = MockBle::new(BleAdapterState::PoweredOff);
        assert_eq!(
            start_ble_scan_if_ready(&off, &[]),
            Err(BleError::PoweredOff)
        );
        assert_eq!(*off.scan_stopped.lock().unwrap(), 0);

        let unsupported = MockBle::new(BleAdapterState::Unsupported);
        assert!(
            start_ble_scan_if_ready(&unsupported, &[])
                .unwrap_err()
                .is_unsupported()
        );
    }

    #[test]
    fn host_bridge_forwards_scan_connect_and_state_callback() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_ble_host_backend();

        let mock = Arc::new(MockBle::new(BleAdapterState::PoweredOn));
        set_ble_host_backend(Arc::clone(&mock) as HostBleBackend);

        let native = NativeBleBackend;
        assert_eq!(native.adapter_state(), BleAdapterState::PoweredOn);
        let services = vec!["0000180d-0000-1000-8000-00805f9b34fb".to_owned()];
        start_native_ble_scan(&services).unwrap();
        assert_eq!(mock.scan_started.lock().unwrap().len(), 1);
        assert_eq!(mock.scan_started.lock().unwrap()[0], services);

        native.stop_scan().unwrap();
        assert_eq!(*mock.scan_stopped.lock().unwrap(), 1);

        connect_native_ble_device("peripheral-1").unwrap();
        assert_eq!(mock.connected.lock().unwrap().as_slice(), &["peripheral-1"]);
        assert_eq!(
            native.poll_event(),
            Some(BleEvent::ConnectionStateChanged {
                device_id: "peripheral-1".to_owned(),
                state: BleConnectionState::Connected,
            })
        );

        let seen = Arc::new(Mutex::new(None));
        let seen_clone = Arc::clone(&seen);
        let callback: BleStateCallback = Arc::new(move |state| {
            *seen_clone.lock().unwrap() = Some(state);
        });
        native.set_state_callback(Some(callback));
        assert_eq!(*seen.lock().unwrap(), Some(BleAdapterState::PoweredOn));

        clear_ble_host_backend();
        assert_eq!(native.adapter_state(), platform_ble_adapter_state());
        assert_eq!(native.connect("peripheral-2"), Err(BleError::Unsupported));
    }

    #[test]
    fn host_bridge_preserves_error_mapping() {
        let _guard = HOST_LOCK.lock().unwrap();

        struct FailingBle;
        impl BleBackend for FailingBle {
            fn adapter_state(&self) -> BleAdapterState {
                BleAdapterState::PoweredOn
            }
            fn start_scan(&self, _service_uuids: &[String]) -> Result<(), BleError> {
                Err(BleError::Backend("gatt busy".to_owned()))
            }
            fn stop_scan(&self) -> Result<(), BleError> {
                Ok(())
            }
        }

        set_ble_host_backend(Arc::new(FailingBle) as HostBleBackend);
        assert_eq!(
            start_native_ble_scan(&[]),
            Err(BleError::Backend("gatt busy".to_owned()))
        );
        clear_ble_host_backend();
    }
}
