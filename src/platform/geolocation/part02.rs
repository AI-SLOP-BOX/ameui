#[cfg(target_os = "android")]
pub(crate) mod android_backend {
    use super::super::{
        GeoPosition, GeolocationError, LocationAccuracy, PermissionStatus, android_accuracy_m,
        android_location_provider,
    };
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    static WATCHING: AtomicBool = AtomicBool::new(false);
    static WATCH_ACCURACY: Mutex<Option<LocationAccuracy>> = Mutex::new(None);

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

    fn check_permission(env: &mut Env<'_>, activity: &JObject) -> Result<bool, JniError> {
        for name in [
            "android.permission.ACCESS_FINE_LOCATION",
            "android.permission.ACCESS_COARSE_LOCATION",
        ] {
            let permission = env.new_string(name)?;
            let granted: i32 = env
                .call_method(
                    activity,
                    jni_str!("checkSelfPermission"),
                    jni_sig!("(Ljava/lang/String;)I"),
                    &[JValue::Object(&permission)],
                )?
                .i()?;
            if granted == 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn read_position_for(
        env: &mut Env<'_>,
        activity: &JObject,
        provider: &str,
    ) -> Result<Option<GeoPosition>, JniError> {
        let service = env.new_string("location")?;
        let manager = env
            .call_method(
                activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&service)],
            )?
            .l()?;
        if manager.is_null() {
            return Err(JniError("LocationManager is unavailable".to_string()));
        }
        let provider_name = env.new_string(provider)?;
        let location = env
            .call_method(
                &manager,
                jni_str!("getLastKnownLocation"),
                jni_sig!("(Ljava/lang/String;)Landroid/location/Location;"),
                &[JValue::Object(&provider_name)],
            )?
            .l()?;
        if location.is_null() {
            return Ok(None);
        }
        let latitude: f64 = env
            .call_method(&location, jni_str!("getLatitude"), jni_sig!("()D"), &[])?
            .d()?;
        let longitude: f64 = env
            .call_method(&location, jni_str!("getLongitude"), jni_sig!("()D"), &[])?
            .d()?;
        let has_accuracy: bool = env
            .call_method(&location, jni_str!("hasAccuracy"), jni_sig!("()Z"), &[])?
            .z()?;
        let accuracy = if has_accuracy {
            let value: f32 = env
                .call_method(&location, jni_str!("getAccuracy"), jni_sig!("()F"), &[])?
                .f()?;
            android_accuracy_m(true, value)
        } else {
            None
        };
        let position = GeoPosition {
            latitude_deg: latitude,
            longitude_deg: longitude,
            accuracy_m: accuracy,
        };
        Ok(position.is_valid().then_some(position))
    }

    pub(crate) fn api_current_position(
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        let primary = android_location_provider(accuracy);
        let fallback = if primary == "gps" { "network" } else { "gps" };
        match attach(|env, activity| {
            if !check_permission(env, activity)? {
                return Ok(Err(GeolocationError::PermissionDenied));
            }
            if let Some(position) = read_position_for(env, activity, primary)? {
                return Ok(Ok(position));
            }
            if let Some(position) = read_position_for(env, activity, fallback)? {
                return Ok(Ok(position));
            }
            Ok(Err(GeolocationError::Unavailable))
        }) {
            Ok(result) => result,
            Err(message) => Err(GeolocationError::Backend(message)),
        }
    }

    pub(crate) fn current_position(
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        api_current_position(accuracy)
    }

    pub(crate) fn start_watching(accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
        let permitted = attach(|env, activity| check_permission(env, activity));
        match permitted {
            Ok(true) => {
                if let Ok(mut slot) = WATCH_ACCURACY.lock() {
                    *slot = Some(accuracy);
                }
                WATCHING.store(true, Ordering::SeqCst);
                Ok(())
            }
            Ok(false) => Err(GeolocationError::PermissionDenied),
            Err(message) => Err(GeolocationError::Backend(message)),
        }
    }

    pub(crate) fn stop_watching() -> Result<(), GeolocationError> {
        WATCHING.store(false, Ordering::SeqCst);
        if let Ok(mut slot) = WATCH_ACCURACY.lock() {
            *slot = None;
        }
        Ok(())
    }

    /// Reads the most recent cached location from the provider matching the
    /// accuracy requested in [`start_watching`]. Android's `LocationManager`
    /// update stream is not registered, so this returns `None` until the OS
    /// has a cached fix for that provider.
    pub(crate) fn poll_position() -> Option<GeoPosition> {
        if !WATCHING.load(Ordering::SeqCst) {
            return None;
        }
        let accuracy = WATCH_ACCURACY
            .lock()
            .ok()
            .and_then(|slot| *slot)
            .unwrap_or(LocationAccuracy::Balanced);
        api_current_position(accuracy).ok()
    }

    pub(crate) fn permission_status() -> PermissionStatus {
        match attach(|env, activity| check_permission(env, activity)) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => PermissionStatus::NotDetermined,
        }
    }

    pub(crate) fn request_permission() -> PermissionStatus {
        let result = attach(|env, activity| {
            if check_permission(env, activity)? {
                return Ok(PermissionStatus::Granted);
            }
            let permission = env.new_string("android.permission.ACCESS_FINE_LOCATION")?;
            let args = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
            args.set_element(env, 0, &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(&args), JValue::Int(0x4301)],
            )?;
            Ok(PermissionStatus::NotDetermined)
        });
        match result {
            Ok(status) => status,
            Err(_) => PermissionStatus::Denied,
        }
    }
}
