#[cfg(target_os = "ios")]
pub(crate) mod ios_backend {
    use super::super::{
        GeoPosition, GeolocationError, LocationAccuracy, PermissionStatus,
        ios_location_accuracy_value,
    };
    use objc2::rc::Retained;
    use objc2_core_location::{CLAuthorizationStatus, CLLocationManager};
    use objc2_foundation::MainThreadMarker;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_get_main_queue() -> *mut c_void;
    }

    static MANAGER: Mutex<Option<usize>> = Mutex::new(None);

    fn run_on_main<T>(work: impl FnOnce() -> T + 'static) -> Option<T> {
        struct Job<T> {
            work: Option<Box<dyn FnOnce() -> T>>,
            result: Option<T>,
        }
        extern "C" fn run<T>(context: *mut c_void) {
            // SAFETY: `context` points to the stack-allocated `Job<T>` for the
            // duration of the synchronous dispatch.
            let job = unsafe { &mut *(context as *mut Job<T>) };
            if let Some(work) = job.work.take() {
                job.result = Some(work());
            }
        }
        let mut job = Job {
            work: Some(Box::new(work)),
            result: None,
        };
        // SAFETY: `dispatch_sync_f` (or the direct call on the main thread)
        // completes before this stack frame returns, so `job` outlives it.
        unsafe {
            if MainThreadMarker::new().is_some() {
                run::<T>((&mut job as *mut Job<T>).cast());
            } else {
                dispatch_sync_f(
                    dispatch_get_main_queue(),
                    (&mut job as *mut Job<T>).cast(),
                    run::<T>,
                );
            }
        }
        job.result
    }

    fn with_manager<T>(work: impl FnOnce(&CLLocationManager) -> T + 'static) -> Option<T> {
        run_on_main(move || {
            // SAFETY: the raw pointer is an owned `Retained<CLLocationManager>`
            // stored for the process lifetime and only accessed on the main
            // thread by this helper.
            let mut slot = MANAGER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let ptr = match *slot {
                Some(ptr) => ptr as *mut CLLocationManager,
                None => {
                    // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                    let manager = unsafe { CLLocationManager::new() };
                    let ptr = Retained::into_raw(manager);
                    *slot = Some(ptr as usize);
                    ptr
                }
            };
            if ptr.is_null() {
                return None;
            }
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            Some(work(unsafe { &*ptr }))
        })
        .flatten()
    }

    fn authorization_status() -> PermissionStatus {
        // SAFETY: reading the class-level authorization status is a pure
        // process query that does not require an instance.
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

    fn ensure_permission() -> Result<(), GeolocationError> {
        if authorization_status().is_granted() {
            Ok(())
        } else {
            Err(GeolocationError::PermissionDenied)
        }
    }

    fn read_position(manager: &CLLocationManager) -> Option<GeoPosition> {
        // SAFETY: `CLLocationManager.location` returns an autoreleased
        // CLLocation that is valid for the current autorelease scope.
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

    pub(crate) fn current_position(
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        ensure_permission()?;
        let accuracy_value = ios_location_accuracy_value(accuracy);
        let immediate = with_manager(move |manager| {
            // SAFETY: all manager mutations happen on the main thread.
            unsafe {
                manager.setDesiredAccuracy(accuracy_value);
                manager.startUpdatingLocation();
            }
            read_position(manager)
        })
        .flatten();
        if let Some(position) = immediate {
            let _ = with_manager(|manager| {
                // SAFETY: main-thread manager mutation.
                unsafe { manager.stopUpdatingLocation() };
            });
            return Ok(position);
        }
        if MainThreadMarker::new().is_some() {
            let _ = with_manager(|manager| {
                // SAFETY: main-thread manager mutation.
                unsafe { manager.stopUpdatingLocation() };
            });
            return Err(GeolocationError::Unavailable);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut found = None;
        while Instant::now() < deadline {
            if let Some(position) = with_manager(read_position).flatten() {
                found = Some(position);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = with_manager(|manager| {
            // SAFETY: main-thread manager mutation.
            unsafe { manager.stopUpdatingLocation() };
        });
        found.ok_or(GeolocationError::Unavailable)
    }

    pub(crate) fn start_watching(accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
        ensure_permission()?;
        let accuracy_value = ios_location_accuracy_value(accuracy);
        with_manager(move |manager| {
            // SAFETY: main-thread manager mutation.
            unsafe {
                manager.setDesiredAccuracy(accuracy_value);
                manager.startUpdatingLocation();
            }
        })
        .ok_or(GeolocationError::Unavailable)
    }

    pub(crate) fn stop_watching() -> Result<(), GeolocationError> {
        with_manager(|manager| {
            // SAFETY: main-thread manager mutation.
            unsafe { manager.stopUpdatingLocation() };
        });
        Ok(())
    }

    pub(crate) fn poll_position() -> Option<GeoPosition> {
        with_manager(read_position).flatten()
    }

    pub(crate) fn permission_status() -> PermissionStatus {
        authorization_status()
    }

    extern "C" fn request_on_main(_: *mut c_void) {
        with_manager(|manager| {
            // SAFETY: main-thread manager mutation.
            unsafe { manager.requestWhenInUseAuthorization() };
        });
    }

    pub(crate) fn request_permission() -> PermissionStatus {
        let status = authorization_status();
        if status == PermissionStatus::NotDetermined {
            // SAFETY: `dispatch_async_f` schedules the static callback on the
            // main queue; it passes no context pointer.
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
