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

#[test]
fn mobile_ble_helpers_map_platform_values() {
    use crate::platform::ble::{
        android_ble_scan_permission, ble_adapter_state_from_cb_raw, ble_scan_error_for_state,
    };
    assert_eq!(
        ble_adapter_state_from_cb_raw(5),
        BleAdapterState::PoweredOn
    );
    assert_eq!(
        ble_adapter_state_from_cb_raw(2),
        BleAdapterState::Unsupported
    );
    assert_eq!(
        ble_adapter_state_from_cb_raw(3),
        BleAdapterState::Unauthorized
    );
    assert_eq!(ble_adapter_state_from_cb_raw(0), BleAdapterState::Unknown);
    assert_eq!(android_ble_scan_permission(31), "android.permission.BLUETOOTH_SCAN");
    assert_eq!(
        android_ble_scan_permission(30),
        "android.permission.ACCESS_FINE_LOCATION"
    );
    assert_eq!(
        ble_scan_error_for_state(BleAdapterState::PoweredOff),
        Some(BleError::PoweredOff)
    );
    assert_eq!(
        ble_scan_error_for_state(BleAdapterState::Unauthorized),
        Some(BleError::PermissionDenied)
    );
    assert_eq!(ble_scan_error_for_state(BleAdapterState::PoweredOn), None);
}
