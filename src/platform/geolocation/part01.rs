#[cfg(target_os = "ios")]
pub(crate) mod ios {
    use super::super::{
        GeoPosition, GeolocationError, LocationAccuracy, PermissionStatus,
        ios_location_accuracy_value,
    };
    use objc2_core_location::{CLAuthorizationStatus, CLLocationManager};
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_get_main_queue() -> *mut c_void;
    }

    static MANAGER: Mutex<Option<usize>> = Mutex::new(None);

    fn authorization_status() -> PermissionStatus {
        let status = unsafe { CLLocationManager::authorizationStatus_class() };
        map_status(status)
    }

    fn map_status(status: CLAuthorizationStatus) -> PermissionStatus {
        match status.0 {
            0 => PermissionStatus::NotDetermined,
            1 => PermissionStatus::PermanentlyDenied,
            2 => PermissionStatus::Denied,
            3 | 4 => PermissionStatus::Granted,
            _ => PermissionStatus::NotDetermined,
        }
    }

    fn manager_ptr() -> Option<*mut CLLocationManager> {
        if let Ok(mut slot) = MANAGER.lock() {
            if let Some(ptr) = *slot {
                return Some(ptr as *mut CLLocationManager);
            }
            let manager = unsafe { CLLocationManager::new() };
            let ptr = objc2::rc::Retained::into_raw(manager);
            *slot = Some(ptr as usize);
            return Some(ptr);
        }
        None
    }

    fn ensure_permission() -> Result<(), GeolocationError> {
        if authorization_status().is_granted() {
            Ok(())
        } else {
            Err(GeolocationError::PermissionDenied)
        }
    }

    fn read_position(manager: &CLLocationManager) -> Option<GeoPosition> {
        let location = unsafe { manager.location() }?;
        let coordinate = unsafe { location.coordinate() };
        let accuracy = unsafe { location.horizontalAccuracy() };
        let position = GeoPosition {
            latitude_deg: coordinate.latitude,
            longitude_deg: coordinate.longitude,
            accuracy_m: if accuracy.is_finite() && accuracy >= 0.0 {
                Some(accuracy as f32)
            } else {
                None
            },
        };
        position.is_valid().then_some(position)
    }

    pub(super) fn current_position(
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        ensure_permission()?;
        let Some(ptr) = manager_ptr() else {
            return Err(GeolocationError::Unavailable);
        };
        let manager = unsafe { &*ptr };
        unsafe {
            manager.setDesiredAccuracy(ios_location_accuracy_value(accuracy));
            manager.startUpdatingLocation();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut found = None;
        while Instant::now() < deadline {
            if let Some(position) = read_position(manager) {
                found = Some(position);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        unsafe {
            manager.stopUpdatingLocation();
        }
        found.ok_or(GeolocationError::Unavailable)
    }

    pub(super) fn start_watching(accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
        ensure_permission()?;
        let Some(ptr) = manager_ptr() else {
            return Err(GeolocationError::Unavailable);
        };
        let manager = unsafe { &*ptr };
        unsafe {
            manager.setDesiredAccuracy(ios_location_accuracy_value(accuracy));
            manager.startUpdatingLocation();
        }
        Ok(())
    }

    pub(super) fn stop_watching() -> Result<(), GeolocationError> {
        if let Some(ptr) = manager_ptr() {
            unsafe {
                (&*ptr).stopUpdatingLocation();
            }
        }
        Ok(())
    }

    pub(super) fn poll_position() -> Option<GeoPosition> {
        let ptr = manager_ptr()?;
        read_position(unsafe { &*ptr })
    }

    pub(super) fn permission_status() -> PermissionStatus {
        authorization_status()
    }

    extern "C" fn request_on_main(_: *mut c_void) {
        if let Some(ptr) = manager_ptr() {
            unsafe {
                (&*ptr).requestWhenInUseAuthorization();
            }
        }
    }

    pub(super) fn request_permission() -> PermissionStatus {
        let status = authorization_status();
        if status == PermissionStatus::NotDetermined {
            unsafe {
                dispatch_async_f(
                    dispatch_get_main_queue(),
                    std::ptr::null_mut(),
                    request_on_main,
                );
            }
        }
        status
    }
}
