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

/// Maps the raw iOS `CBManagerState` value to [`BleAdapterState`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ble_adapter_state_from_cb_raw(raw: isize) -> BleAdapterState {
    match raw {
        2 => BleAdapterState::Unsupported,
        3 => BleAdapterState::Unauthorized,
        4 => BleAdapterState::PoweredOff,
        5 => BleAdapterState::PoweredOn,
        _ => BleAdapterState::Unknown,
    }
}

/// Returns the Android runtime permission required for BLE scanning.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_ble_scan_permission(sdk_int: i32) -> &'static str {
    if sdk_int >= 31 {
        "android.permission.BLUETOOTH_SCAN"
    } else {
        "android.permission.ACCESS_FINE_LOCATION"
    }
}

/// Converts an adapter state into the error a scan attempt should report.
#[cfg(any(target_os = "ios", target_os = "android", test))]
#[must_use]
pub(crate) fn ble_scan_error_for_state(state: BleAdapterState) -> Option<BleError> {
    match state {
        BleAdapterState::PoweredOn => None,
        BleAdapterState::PoweredOff => Some(BleError::PoweredOff),
        BleAdapterState::Unauthorized => Some(BleError::PermissionDenied),
        BleAdapterState::Unsupported | BleAdapterState::Unknown => Some(BleError::Unsupported),
    }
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
    #[cfg(target_os = "ios")]
    {
        ios::adapter_state()
    }
    #[cfg(target_os = "android")]
    {
        android::adapter_state()
    }
    #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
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
        if let Some(host) = ble_host_backend() {
            return host.start_scan(service_uuids);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::start_scan(service_uuids);
        }
        #[cfg(target_os = "android")]
        {
            return android::start_scan(service_uuids);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = service_uuids;
            Err(BleError::Unsupported)
        }
    }

    fn stop_scan(&self) -> Result<(), BleError> {
        if let Some(host) = ble_host_backend() {
            return host.stop_scan();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::stop_scan();
        }
        #[cfg(target_os = "android")]
        {
            return android::stop_scan();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            Err(BleError::Unsupported)
        }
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
        if let Some(host) = ble_host_backend() {
            return host.poll_event();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::poll_event();
        }
        #[cfg(target_os = "android")]
        {
            return android::poll_event();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            None
        }
    }

    fn set_state_callback(&self, callback: Option<BleStateCallback>) {
        if let Some(host) = ble_host_backend() {
            host.set_state_callback(callback);
            return;
        }
        #[cfg(target_os = "ios")]
        {
            ios::set_state_callback(callback);
        }
        #[cfg(target_os = "android")]
        {
            android::set_state_callback(callback);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = callback;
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

#[cfg(target_os = "ios")]
mod ios {
    use super::{
        BleAdapterState, BleDevice, BleError, BleEvent, ble_adapter_state_from_cb_raw,
        ble_scan_error_for_state,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
    use objc2::{
        declare_class, extern_protocol, msg_send, mutability, ClassType, DeclaredClass,
        ProtocolType,
    };
    use objc2_foundation::NSString;
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::sync::Mutex;

    #[link(name = "CoreBluetooth", kind = "framework")]
    unsafe extern "C" {}

    unsafe extern "C" {
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_get_main_queue() -> *mut c_void;
    }

    static STATE: Mutex<BleAdapterState> = Mutex::new(BleAdapterState::Unknown);
    static EVENTS: Mutex<Option<VecDeque<BleEvent>>> = Mutex::new(None);
    static CALLBACK: Mutex<Option<super::BleStateCallback>> = Mutex::new(None);
    struct CentralState {
        central: usize,
        delegate: usize,
    }

    static CENTRAL: Mutex<Option<CentralState>> = Mutex::new(None);

    extern_protocol!(
        unsafe trait CentralDelegateProtocol: NSObjectProtocol {
            #[method(centralManagerDidUpdateState:)]
            fn central_manager_did_update_state(&self, central: &AnyObject);

            #[method(centralManager:didDiscoverPeripheral:advertisementData:RSSI:)]
            fn central_manager_did_discover_peripheral(
                &self,
                central: &AnyObject,
                peripheral: &AnyObject,
                advertisement_data: &AnyObject,
                rssi: &AnyObject,
            );
        }

        unsafe impl ProtocolType for dyn CentralDelegateProtocol {
            const NAME: &'static str = "CBCentralManagerDelegate";
        }
    );

    declare_class!(
        struct AmeCentralDelegate;

        unsafe impl ClassType for AmeCentralDelegate {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "AmeBleCentralDelegate";
        }

        impl DeclaredClass for AmeCentralDelegate {}

        unsafe impl CentralDelegateProtocol for AmeCentralDelegate {
            #[method(centralManagerDidUpdateState:)]
            fn central_manager_did_update_state(&self, central: &AnyObject) {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                let raw: isize = unsafe { msg_send![central, state] };
                update_state(raw);
            }

            #[method(centralManager:didDiscoverPeripheral:advertisementData:RSSI:)]
            fn central_manager_did_discover_peripheral(
                &self,
                _central: &AnyObject,
                peripheral: &AnyObject,
                _advertisement_data: &AnyObject,
                rssi: &AnyObject,
            ) {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                let uuid: *mut AnyObject = unsafe { msg_send![peripheral, identifier] };
                let uuid_string: *mut NSString = if uuid.is_null() {
                    std::ptr::null_mut()
                } else {
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    unsafe { msg_send![uuid, UUIDString] }
                };
                let id = if uuid_string.is_null() {
                    String::new()
                } else {
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    unsafe { (*uuid_string).to_string() }
                };
                let name: *mut NSString = unsafe { msg_send![peripheral, name] };
                let name = if name.is_null() {
                    None
                } else {
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    Some(unsafe { (*name).to_string() })
                };
                let rssi_value: isize = unsafe { msg_send![rssi, integerValue] };
                let device = BleDevice {
                    id,
                    name,
                    rssi_dbm: i16::try_from(rssi_value).ok(),
                };
                push_event(BleEvent::DeviceDiscovered(device));
            }
        }
    );

    unsafe impl NSObjectProtocol for AmeCentralDelegate {}

    fn push_event(event: BleEvent) {
        if let Ok(mut guard) = EVENTS.lock() {
            guard.get_or_insert_with(VecDeque::new).push_back(event);
        }
    }

    fn update_state(raw: isize) {
        let state = ble_adapter_state_from_cb_raw(raw);
        if let Ok(mut slot) = STATE.lock() {
            *slot = state;
        }
        push_event(BleEvent::AdapterStateChanged(state));
        let callback = CALLBACK.lock().ok().and_then(|slot| slot.clone());
        if let Some(callback) = callback {
            callback(state);
        }
    }

    struct CreateContext {
        result: usize,
        delegate: usize,
    }

    extern "C" fn create_central_on_main(context: *mut c_void) {
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe {
            let ctx = &mut *(context as *mut CreateContext);
            ctx.result = 0;
            ctx.delegate = 0;
            let Some(delegate_cls) = AnyClass::get("AmeBleCentralDelegate") else {
                return;
            };
            let delegate_raw: *mut AnyObject = msg_send![delegate_cls, new];
            let Some(delegate) = Retained::from_raw(delegate_raw) else {
                return;
            };
            let Some(central_cls) = AnyClass::get("CBCentralManager") else {
                return;
            };
            let allocated: *mut AnyObject = msg_send![central_cls, alloc];
            let central: *mut AnyObject = msg_send![
                allocated,
                initWithDelegate: &*delegate,
                queue: std::ptr::null_mut::<AnyObject>(),
                options: std::ptr::null_mut::<AnyObject>()
            ];
            let Some(central) = Retained::from_raw(central) else {
                return;
            };
            ctx.delegate = Retained::into_raw(delegate) as usize;
            ctx.result = Retained::into_raw(central) as usize;
        }
    }

    fn central_ptr() -> Option<*mut AnyObject> {
        if let Ok(slot) = CENTRAL.lock()
            && let Some(state) = slot.as_ref()
        {
            return Some(state.central as *mut AnyObject);
        }
        let _ = AmeCentralDelegate::class();
        let mut ctx = CreateContext {
            result: 0,
            delegate: 0,
        };
        if objc2_foundation::MainThreadMarker::new().is_some() {
            create_central_on_main((&mut ctx as *mut CreateContext).cast());
        } else {
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            unsafe {
                dispatch_sync_f(
                    dispatch_get_main_queue(),
                    (&mut ctx as *mut CreateContext).cast(),
                    create_central_on_main,
                );
            }
        }
        if ctx.result == 0 {
            return None;
        }
        // SAFETY: the Objective-C pointer is a +1 reference that Rust now owns.
        let new_central = unsafe { Retained::from_raw(ctx.result as *mut AnyObject) };
        let new_delegate = unsafe { Retained::from_raw(ctx.delegate as *mut AnyObject) };
        let mut slot = CENTRAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = slot.as_ref() {
            drop(new_central);
            drop(new_delegate);
            return Some(existing.central as *mut AnyObject);
        }
        let central = Retained::into_raw(new_central.expect("non-zero central pointer")) as usize;
        let delegate = Retained::into_raw(new_delegate.expect("non-zero delegate pointer")) as usize;
        *slot = Some(CentralState { central, delegate });
        Some(central as *mut AnyObject)
    }

    pub(super) fn adapter_state() -> BleAdapterState {
        if let Some(central) = central_ptr() {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let raw: isize = unsafe { msg_send![central, state] };
            let state = ble_adapter_state_from_cb_raw(raw);
            if let Ok(mut slot) = STATE.lock() {
                *slot = state;
            }
            return state;
        }
        BleAdapterState::Unsupported
    }

    pub(super) fn start_scan(service_uuids: &[String]) -> Result<(), BleError> {
        let state = adapter_state();
        if let Some(error) = ble_scan_error_for_state(state) {
            return Err(error);
        }
        let Some(central) = central_ptr() else {
            return Err(BleError::Unsupported);
        };
        let services = if service_uuids.is_empty() {
            None
        } else {
            match (
                AnyClass::get("NSMutableArray"),
                AnyClass::get("CBUUID"),
            ) {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                (Some(array_cls), Some(uuid_cls)) => unsafe {
                    let raw: *mut AnyObject = msg_send![array_cls, alloc];
                    let raw: *mut AnyObject = msg_send![raw, init];
                    Retained::from_raw(raw).map(|array| {
                        for uuid in service_uuids {
                            let text = NSString::from_str(uuid);
                            let cb_uuid: *mut AnyObject =
                                msg_send![uuid_cls, UUIDWithString: &*text];
                            if !cb_uuid.is_null() {
                                let _: () = msg_send![&*array, addObject: cb_uuid];
                            }
                        }
                        array
                    })
                },
                _ => None,
            }
        };
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe {
            let services_ptr: *mut AnyObject = services
                .as_ref()
                .map(|array| &**array as *const AnyObject as *mut AnyObject)
                .unwrap_or(std::ptr::null_mut());
            let _: () = msg_send![
                central,
                scanForPeripheralsWithServices: services_ptr,
                options: std::ptr::null_mut::<AnyObject>()
            ];
        }
        drop(services);
        Ok(())
    }

    pub(super) fn stop_scan() -> Result<(), BleError> {
        let Some(central) = central_ptr() else {
            return Err(BleError::Unsupported);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = msg_send![central, stopScan];
        }
        Ok(())
    }

    pub(super) fn poll_event() -> Option<BleEvent> {
        EVENTS.lock().ok().and_then(|mut guard| {
            guard
                .as_mut()
                .and_then(|events| events.pop_front())
        })
    }

    pub(super) fn set_state_callback(callback: Option<super::BleStateCallback>) {
        if let Ok(mut slot) = CALLBACK.lock() {
            *slot = callback.clone();
        }
        if let Some(callback) = callback {
            callback(adapter_state());
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{
        BleAdapterState, BleError, BleEvent, android_ble_scan_permission, ble_scan_error_for_state,
    };
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;
    use std::sync::Mutex;

    static CALLBACK: Mutex<Option<super::BleStateCallback>> = Mutex::new(None);

    struct JniError(String);

    impl std::fmt::Display for JniError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(&self.0)
        }
    }

    impl From<jni::errors::Error> for JniError {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    fn attach<R>(
        work: impl FnOnce(&mut Env<'_>, &JObject) -> Result<R, JniError>,
    ) -> Result<R, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_string())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_string());
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.to_string())
    }

    fn sdk_int(env: &mut Env<'_>) -> Result<i32, JniError> {
        Ok(env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?)
    }

    fn check_permission(
        env: &mut Env<'_>,
        activity: &JObject,
        permission: &str,
    ) -> Result<bool, JniError> {
        let permission = env.new_string(permission)?;
        let granted: i32 = env
            .call_method(
                activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(granted == 0)
    }

    pub(super) fn adapter_state() -> BleAdapterState {
        let result = attach(|env, activity| {
            let sdk = sdk_int(env)?;
            let scan_permission = android_ble_scan_permission(sdk);
            if !check_permission(env, activity, scan_permission)? {
                return Ok(BleAdapterState::Unauthorized);
            }
            if sdk >= 31
                && !check_permission(env, activity, "android.permission.BLUETOOTH_CONNECT")?
            {
                return Ok(BleAdapterState::Unauthorized);
            }
            let service = env.new_string("bluetooth")?;
            let manager = env
                .call_method(
                    activity,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&service)],
                )?
                .l()?;
            if manager.is_null() {
                return Ok(BleAdapterState::Unsupported);
            }
            let adapter = env
                .call_method(
                    &manager,
                    jni_str!("getAdapter"),
                    jni_sig!("()Landroid/bluetooth/BluetoothAdapter;"),
                    &[],
                )?
                .l()?;
            if adapter.is_null() {
                return Ok(BleAdapterState::Unsupported);
            }
            let enabled: bool = env
                .call_method(&adapter, jni_str!("isEnabled"), jni_sig!("()Z"), &[])?
                .z()?;
            Ok(if enabled {
                BleAdapterState::PoweredOn
            } else {
                BleAdapterState::PoweredOff
            })
        });
        match result {
            Ok(state) => state,
            Err(_) => BleAdapterState::Unknown,
        }
    }

    pub(super) fn start_scan(_service_uuids: &[String]) -> Result<(), BleError> {
        let state = adapter_state();
        if let Some(error) = ble_scan_error_for_state(state) {
            return Err(error);
        }
        Err(BleError::Backend(
            "Android BLE scanning requires a Kotlin ScanCallback bridge; register one with set_ble_host_backend"
                .to_string(),
        ))
    }

    pub(super) fn stop_scan() -> Result<(), BleError> {
        Ok(())
    }

    pub(super) fn poll_event() -> Option<BleEvent> {
        None
    }

    pub(super) fn set_state_callback(callback: Option<super::BleStateCallback>) {
        if let Ok(mut slot) = CALLBACK.lock() {
            *slot = callback.clone();
        }
        if let Some(callback) = callback {
            callback(adapter_state());
        }
    }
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
}
