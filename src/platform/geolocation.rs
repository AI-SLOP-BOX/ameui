//! Permission-aware geolocation API contract.
//!
//! Covers iOS/macOS `CLLocationManager`, Android `FusedLocation` /
//! `LocationManager`, Linux `GeoClue2`, and Windows `Geolocator`.

use std::sync::{Arc, RwLock};

use super::PermissionStatus;

/// Desired location accuracy hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LocationAccuracy {
    Low,
    #[default]
    Balanced,
    High,
}

impl LocationAccuracy {
    /// Canonical lowercase identifier for diagnostics and host bridges.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Balanced => "balanced",
            Self::High => "high",
        }
    }
}

/// Geographic coordinate fix reported by the platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoPosition {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub accuracy_m: Option<f32>,
}

impl GeoPosition {
    /// Returns `true` when coordinates are finite and within valid WGS84 bounds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let lat_ok = self.latitude_deg.is_finite() && (-90.0..=90.0).contains(&self.latitude_deg);
        let lon_ok =
            self.longitude_deg.is_finite() && (-180.0..=180.0).contains(&self.longitude_deg);
        let acc_ok = self
            .accuracy_m
            .is_none_or(|acc| acc.is_finite() && acc >= 0.0);
        lat_ok && lon_ok && acc_ok
    }

    /// Computes approximate great-circle distance in meters using the haversine formula.
    #[must_use]
    pub fn distance_meters_to(&self, other: &Self) -> Option<f64> {
        if !self.is_valid() || !other.is_valid() {
            return None;
        }
        const EARTH_RADIUS_M: f64 = 6_371_000.0;
        let lat1 = self.latitude_deg.to_radians();
        let lat2 = other.latitude_deg.to_radians();
        let dlat = (other.latitude_deg - self.latitude_deg).to_radians();
        let dlon = (other.longitude_deg - self.longitude_deg).to_radians();
        let a = (dlat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon * 0.5).sin().powi(2);
        let c = 2.0 * a.sqrt().atan2((1.0 - a).max(0.0).sqrt());
        Some(EARTH_RADIUS_M * c)
    }
}

/// Errors reported by a geolocation backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeolocationError {
    /// Geolocation is unavailable on the current platform.
    Unsupported,
    /// Location permission was denied by the user or OS policy.
    PermissionDenied,
    /// Location services are disabled or temporarily unavailable.
    Unavailable,
    /// A request exceeded its timeout budget.
    Timeout,
    /// Host backend returned an error description.
    Backend(String),
}

impl GeolocationError {
    /// Returns `true` when geolocation is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when location permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for one-shot and continuous location queries.
pub trait GeolocationBackend {
    /// Requests a single location fix at the requested `accuracy`.
    fn current_position(&self, accuracy: LocationAccuracy)
    -> Result<GeoPosition, GeolocationError>;

    /// Starts watching location updates.
    ///
    /// On Android the requested `accuracy` selects the `LocationManager`
    /// provider used by [`poll_position`](Self::poll_position); `poll_position`
    /// reads that provider's cached location rather than registering a live
    /// `LocationListener`.
    fn start_watching(&self, accuracy: LocationAccuracy) -> Result<(), GeolocationError>;

    /// Stops watching location updates.
    fn stop_watching(&self) -> Result<(), GeolocationError>;

    /// Returns the current location permission status.
    fn permission_status(&self) -> PermissionStatus {
        PermissionStatus::NotDetermined
    }

    /// Requests location permission from the OS.
    fn request_permission(&self) -> PermissionStatus {
        PermissionStatus::Denied
    }

    /// Polls the next continuous location update, if available.
    fn poll_position(&self) -> Option<GeoPosition> {
        None
    }
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopGeolocationBackend;

impl GeolocationBackend for NoopGeolocationBackend {
    fn current_position(
        &self,
        _accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        Err(GeolocationError::Unsupported)
    }

    fn start_watching(&self, _accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
        Err(GeolocationError::Unsupported)
    }

    fn stop_watching(&self) -> Result<(), GeolocationError> {
        Err(GeolocationError::Unsupported)
    }
}

type HostGeolocationBackend = Arc<dyn GeolocationBackend + Send + Sync>;

static GEOLOCATION_HOST_BACKEND: RwLock<Option<HostGeolocationBackend>> = RwLock::new(None);

/// Registers a platform geolocation host bridge.
pub fn set_geolocation_host_backend(backend: HostGeolocationBackend) {
    if let Ok(mut guard) = GEOLOCATION_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host geolocation bridge.
pub fn clear_geolocation_host_backend() {
    if let Ok(mut guard) = GEOLOCATION_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host geolocation bridge, if any.
#[must_use]
pub fn geolocation_host_backend() -> Option<HostGeolocationBackend> {
    GEOLOCATION_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the current target has a native geolocation stack.
#[must_use]
pub const fn geolocation_platform_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "android",
        target_os = "windows",
        target_os = "linux"
    ))
}

/// Maps a desired accuracy hint to the CoreLocation `desiredAccuracy` value.
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_location_accuracy_value(accuracy: LocationAccuracy) -> f64 {
    match accuracy {
        LocationAccuracy::Low => 1000.0,
        LocationAccuracy::Balanced => 100.0,
        LocationAccuracy::High => -1.0,
    }
}

/// Returns the preferred Android `LocationManager` provider for an accuracy hint.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_location_provider(accuracy: LocationAccuracy) -> &'static str {
    match accuracy {
        LocationAccuracy::High => "gps",
        LocationAccuracy::Low | LocationAccuracy::Balanced => "network",
    }
}

/// Native geolocation backend.
///
/// - iOS: `CLLocationManager` (CoreLocation).
/// - Android: `LocationManager` via JNI (no Google Play Services required).
/// - Desktop: delegates to a registered host bridge when present, otherwise
///   returns an explicit unsupported/backend error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeGeolocationBackend;

impl GeolocationBackend for NativeGeolocationBackend {
    fn current_position(
        &self,
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        if let Some(host) = geolocation_host_backend() {
            return host.current_position(accuracy);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::current_position(accuracy);
        }
        #[cfg(target_os = "android")]
        {
            return android::current_position(accuracy);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if geolocation_platform_supported() {
                Err(GeolocationError::Backend(
                    "geolocation host bridge is not registered".to_owned(),
                ))
            } else {
                Err(GeolocationError::Unsupported)
            }
        }
    }

    fn start_watching(&self, accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
        if let Some(host) = geolocation_host_backend() {
            return host.start_watching(accuracy);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::start_watching(accuracy);
        }
        #[cfg(target_os = "android")]
        {
            return android::start_watching(accuracy);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if geolocation_platform_supported() {
                Err(GeolocationError::Backend(
                    "geolocation host bridge is not registered".to_owned(),
                ))
            } else {
                Err(GeolocationError::Unsupported)
            }
        }
    }

    fn stop_watching(&self) -> Result<(), GeolocationError> {
        if let Some(host) = geolocation_host_backend() {
            return host.stop_watching();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::stop_watching();
        }
        #[cfg(target_os = "android")]
        {
            return android::stop_watching();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if geolocation_platform_supported() {
                Err(GeolocationError::Backend(
                    "geolocation host bridge is not registered".to_owned(),
                ))
            } else {
                Err(GeolocationError::Unsupported)
            }
        }
    }

    fn permission_status(&self) -> PermissionStatus {
        if let Some(host) = geolocation_host_backend() {
            return host.permission_status();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::permission_status();
        }
        #[cfg(target_os = "android")]
        {
            return android::permission_status();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            PermissionStatus::NotDetermined
        }
    }

    fn request_permission(&self) -> PermissionStatus {
        if let Some(host) = geolocation_host_backend() {
            return host.request_permission();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::request_permission();
        }
        #[cfg(target_os = "android")]
        {
            return android::request_permission();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            PermissionStatus::Denied
        }
    }

    fn poll_position(&self) -> Option<GeoPosition> {
        if let Some(host) = geolocation_host_backend() {
            return host.poll_position();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::poll_position();
        }
        #[cfg(target_os = "android")]
        {
            return android::poll_position();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            None
        }
    }
}

/// A location fix paired with the timestamp it was produced at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationFix {
    pub position: GeoPosition,
    pub timestamp_ms: u64,
}

/// Timeout and freshness budgets for location requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocationSamplePolicy {
    pub timeout_ms: u64,
    pub max_age_ms: u64,
}

impl Default for LocationSamplePolicy {
    fn default() -> Self {
        Self {
            timeout_ms: 15_000,
            max_age_ms: 60_000,
        }
    }
}

impl LocationSamplePolicy {
    /// Creates a policy with explicit timeout and freshness budgets.
    #[must_use]
    pub const fn new(timeout_ms: u64, max_age_ms: u64) -> Self {
        Self {
            timeout_ms,
            max_age_ms,
        }
    }

    /// Returns `true` when a fix produced at `fix_timestamp_ms` is stale at `now_ms`.
    #[must_use]
    pub const fn is_stale(&self, fix_timestamp_ms: u64, now_ms: u64) -> bool {
        now_ms.saturating_sub(fix_timestamp_ms) > self.max_age_ms
    }
}

/// Tracks permission-gated one-shot and continuous location requests.
#[derive(Clone, Debug, Default)]
pub struct GeolocationSession {
    policy: LocationSamplePolicy,
    request_started_ms: Option<u64>,
    watching: bool,
    last_fix: Option<LocationFix>,
}

impl GeolocationSession {
    /// Creates a session using `policy`.
    #[must_use]
    pub const fn new(policy: LocationSamplePolicy) -> Self {
        Self {
            policy,
            request_started_ms: None,
            watching: false,
            last_fix: None,
        }
    }

    /// Marks the start of a one-shot request at `now_ms`.
    pub fn begin_one_shot(&mut self, now_ms: u64) {
        self.request_started_ms = Some(now_ms);
    }

    /// Marks the one-shot request complete.
    pub fn finish_one_shot(&mut self) {
        self.request_started_ms = None;
    }

    /// Returns `true` when an open request exceeded the configured timeout.
    #[must_use]
    pub fn is_timed_out(&self, now_ms: u64) -> bool {
        self.request_started_ms
            .is_some_and(|started| now_ms.saturating_sub(started) > self.policy.timeout_ms)
    }

    /// Returns `true` when continuous watching is active.
    #[must_use]
    pub const fn is_watching(&self) -> bool {
        self.watching
    }

    /// Returns the most recently accepted fix, regardless of freshness.
    #[must_use]
    pub const fn last_fix(&self) -> Option<LocationFix> {
        self.last_fix
    }

    /// Records a fix after validating coordinates.
    pub fn record_fix(&mut self, fix: LocationFix) -> Result<GeoPosition, GeolocationError> {
        if !fix.position.is_valid() {
            return Err(GeolocationError::Backend(
                "invalid coordinates from location backend".to_owned(),
            ));
        }
        self.last_fix = Some(fix);
        Ok(fix.position)
    }

    /// Returns the latest accepted position if it is still fresh at `now_ms`.
    #[must_use]
    pub fn fresh_position(&self, now_ms: u64) -> Option<GeoPosition> {
        let fix = self.last_fix?;
        (!self.policy.is_stale(fix.timestamp_ms, now_ms)).then_some(fix.position)
    }

    /// Returns the latest accepted position even if stale.
    #[must_use]
    pub fn cached_position(&self) -> Option<GeoPosition> {
        self.last_fix.map(|fix| fix.position)
    }

    fn ensure_permission(&self, backend: &dyn GeolocationBackend) -> Result<(), GeolocationError> {
        let status = match backend.permission_status() {
            PermissionStatus::NotDetermined => backend.request_permission(),
            status => status,
        };
        if status.is_granted() {
            Ok(())
        } else {
            Err(GeolocationError::PermissionDenied)
        }
    }

    /// Runs a permission-gated one-shot request and enforces the timeout budget.
    pub fn request_position(
        &mut self,
        accuracy: LocationAccuracy,
        now_ms: u64,
        backend: &dyn GeolocationBackend,
    ) -> Result<GeoPosition, GeolocationError> {
        self.ensure_permission(backend)?;
        self.begin_one_shot(now_ms);
        let started = std::time::Instant::now();
        let result = backend.current_position(accuracy);
        let timed_out =
            started.elapsed() > std::time::Duration::from_millis(self.policy.timeout_ms);
        self.finish_one_shot();
        if timed_out {
            return Err(GeolocationError::Timeout);
        }
        let position = result?;
        self.record_fix(LocationFix {
            position,
            timestamp_ms: now_ms,
        })
    }

    /// Starts continuous updates after permission is granted.
    pub fn start_watching(
        &mut self,
        accuracy: LocationAccuracy,
        backend: &dyn GeolocationBackend,
    ) -> Result<(), GeolocationError> {
        self.ensure_permission(backend)?;
        backend.start_watching(accuracy)?;
        self.watching = true;
        Ok(())
    }

    /// Stops continuous updates.
    pub fn stop_watching(
        &mut self,
        backend: &dyn GeolocationBackend,
    ) -> Result<(), GeolocationError> {
        backend.stop_watching()?;
        self.watching = false;
        Ok(())
    }

    /// Polls and records a continuous update, rejecting stale or invalid fixes.
    pub fn poll_update(
        &mut self,
        now_ms: u64,
        backend: &dyn GeolocationBackend,
    ) -> Option<GeoPosition> {
        if !self.watching {
            return None;
        }
        let position = backend.poll_position()?;
        if !position.is_valid() {
            return None;
        }
        self.last_fix = Some(LocationFix {
            position,
            timestamp_ms: now_ms,
        });
        Some(position)
    }
}

/// Requests a single position through the platform backend after permission gating.
pub fn request_native_position(
    accuracy: LocationAccuracy,
) -> Result<GeoPosition, GeolocationError> {
    let backend = NativeGeolocationBackend;
    let status = match backend.permission_status() {
        PermissionStatus::NotDetermined => backend.request_permission(),
        status => status,
    };
    if !status.is_granted() {
        return Err(GeolocationError::PermissionDenied);
    }
    backend.current_position(accuracy)
}

/// Starts continuous location updates through the platform backend.
pub fn start_native_location_watch(accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
    let backend = NativeGeolocationBackend;
    let status = match backend.permission_status() {
        PermissionStatus::NotDetermined => backend.request_permission(),
        status => status,
    };
    if !status.is_granted() {
        return Err(GeolocationError::PermissionDenied);
    }
    backend.start_watching(accuracy)
}

/// Stops continuous location updates through the platform backend.
pub fn stop_native_location_watch() -> Result<(), GeolocationError> {
    NativeGeolocationBackend.stop_watching()
}

/// Maps Android `Location.hasAccuracy()`/`getAccuracy()` into an optional accuracy.
#[cfg(any(target_os = "android", test))]
fn android_accuracy_m(has_accuracy: bool, accuracy: f32) -> Option<f32> {
    (has_accuracy && accuracy.is_finite() && accuracy >= 0.0).then_some(accuracy)
}

#[cfg(target_os = "ios")]
mod ios {
    use super::{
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

#[cfg(target_os = "android")]
mod android {
    use super::{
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
                env.exception_clear();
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

    pub(super) fn api_current_position(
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

    pub(super) fn current_position(
        accuracy: LocationAccuracy,
    ) -> Result<GeoPosition, GeolocationError> {
        api_current_position(accuracy)
    }

    pub(super) fn start_watching(accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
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

    pub(super) fn stop_watching() -> Result<(), GeolocationError> {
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
    pub(super) fn poll_position() -> Option<GeoPosition> {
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

    pub(super) fn permission_status() -> PermissionStatus {
        match attach(|env, activity| check_permission(env, activity)) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => PermissionStatus::NotDetermined,
        }
    }

    pub(super) fn request_permission() -> PermissionStatus {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_geolocation_backend_returns_unsupported() {
        let backend = NoopGeolocationBackend;
        let err = backend
            .current_position(LocationAccuracy::Balanced)
            .unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(GeolocationError::PermissionDenied.is_permission_denied());
        assert_eq!(
            backend.start_watching(LocationAccuracy::High),
            Err(GeolocationError::Unsupported)
        );
        assert_eq!(backend.stop_watching(), Err(GeolocationError::Unsupported));
    }

    #[test]
    fn android_accuracy_requires_has_accuracy_flag() {
        assert_eq!(android_accuracy_m(true, 12.5), Some(12.5));
        assert_eq!(android_accuracy_m(false, 0.0), None);
        assert_eq!(android_accuracy_m(true, f32::NAN), None);
        assert_eq!(android_accuracy_m(true, f32::INFINITY), None);
        assert_eq!(android_accuracy_m(true, -1.0), None);
    }

    #[test]
    fn validates_positions_and_computes_distance() {
        let tokyo = GeoPosition {
            latitude_deg: 35.6762,
            longitude_deg: 139.6503,
            accuracy_m: Some(10.0),
        };
        let osaka = GeoPosition {
            latitude_deg: 34.6937,
            longitude_deg: 135.5023,
            accuracy_m: None,
        };
        assert!(tokyo.is_valid());
        assert!(osaka.is_valid());
        let dist_km = tokyo.distance_meters_to(&osaka).unwrap() / 1000.0;
        assert!((390.0..=410.0).contains(&dist_km));

        let invalid = GeoPosition {
            latitude_deg: 91.0,
            longitude_deg: 0.0,
            accuracy_m: None,
        };
        assert!(!invalid.is_valid());
        assert_eq!(tokyo.distance_meters_to(&invalid), None);
    }

    const TOKYO: GeoPosition = GeoPosition {
        latitude_deg: 35.6762,
        longitude_deg: 139.6503,
        accuracy_m: Some(10.0),
    };

    struct MockLocation {
        permission: Mutex<PermissionStatus>,
        requested_permissions: Mutex<usize>,
        position: Mutex<Result<GeoPosition, GeolocationError>>,
        watch_started: Mutex<Vec<LocationAccuracy>>,
        watch_stopped: Mutex<usize>,
        updates: Mutex<Vec<GeoPosition>>,
    }

    impl MockLocation {
        fn new(permission: PermissionStatus) -> Self {
            Self {
                permission: Mutex::new(permission),
                requested_permissions: Mutex::new(0),
                position: Mutex::new(Ok(TOKYO)),
                watch_started: Mutex::new(Vec::new()),
                watch_stopped: Mutex::new(0),
                updates: Mutex::new(Vec::new()),
            }
        }
    }

    impl GeolocationBackend for MockLocation {
        fn current_position(
            &self,
            _accuracy: LocationAccuracy,
        ) -> Result<GeoPosition, GeolocationError> {
            self.position.lock().unwrap().clone()
        }
        fn start_watching(&self, accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
            self.watch_started.lock().unwrap().push(accuracy);
            Ok(())
        }
        fn stop_watching(&self) -> Result<(), GeolocationError> {
            *self.watch_stopped.lock().unwrap() += 1;
            Ok(())
        }
        fn permission_status(&self) -> PermissionStatus {
            *self.permission.lock().unwrap()
        }
        fn request_permission(&self) -> PermissionStatus {
            *self.requested_permissions.lock().unwrap() += 1;
            let mut permission = self.permission.lock().unwrap();
            if *permission == PermissionStatus::NotDetermined {
                *permission = PermissionStatus::Granted;
            }
            *permission
        }
        fn poll_position(&self) -> Option<GeoPosition> {
            let mut updates = self.updates.lock().unwrap();
            if updates.is_empty() {
                None
            } else {
                Some(updates.remove(0))
            }
        }
    }

    #[test]
    fn denied_permission_blocks_one_shot_and_watching() {
        let backend = MockLocation::new(PermissionStatus::Denied);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session.request_position(LocationAccuracy::High, 0, &backend),
            Err(GeolocationError::PermissionDenied)
        );
        assert_eq!(
            session.start_watching(LocationAccuracy::Low, &backend),
            Err(GeolocationError::PermissionDenied)
        );
        assert!(!session.is_watching());
        assert!(backend.watch_started.lock().unwrap().is_empty());
    }

    #[test]
    fn not_determined_prompts_once_and_nondeterministic_errors_propagate() {
        let backend = MockLocation::new(PermissionStatus::NotDetermined);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session
                .request_position(LocationAccuracy::Balanced, 0, &backend)
                .unwrap(),
            TOKYO
        );
        assert_eq!(*backend.requested_permissions.lock().unwrap(), 1);

        *backend.position.lock().unwrap() = Err(GeolocationError::Unavailable);
        assert_eq!(
            session.request_position(LocationAccuracy::Low, 10, &backend),
            Err(GeolocationError::Unavailable)
        );
    }

    #[test]
    fn timeout_and_stale_location_behavior() {
        let policy = LocationSamplePolicy::new(100, 500);
        let mut session = GeolocationSession::new(policy);
        session.begin_one_shot(1000);
        assert!(!session.is_timed_out(1100));
        assert!(session.is_timed_out(1101));
        session.finish_one_shot();
        assert!(!session.is_timed_out(5000));

        session
            .record_fix(LocationFix {
                position: TOKYO,
                timestamp_ms: 2000,
            })
            .unwrap();
        assert_eq!(session.fresh_position(2500), Some(TOKYO));
        assert_eq!(session.fresh_position(2501), None);
        assert_eq!(session.cached_position(), Some(TOKYO));
        assert!(policy.is_stale(0, 501));
        assert!(!policy.is_stale(0, 500));

        let invalid = GeoPosition {
            latitude_deg: f64::NAN,
            longitude_deg: 0.0,
            accuracy_m: None,
        };
        assert!(
            session
                .record_fix(LocationFix {
                    position: invalid,
                    timestamp_ms: 2000,
                })
                .is_err()
        );
        assert_eq!(session.cached_position(), Some(TOKYO));
    }

    #[test]
    fn continuous_updates_poll_and_drop_invalid_fixes() {
        let backend = MockLocation::new(PermissionStatus::Granted);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session.start_watching(LocationAccuracy::High, &backend),
            Ok(())
        );
        assert!(session.is_watching());
        assert_eq!(
            backend.watch_started.lock().unwrap().as_slice(),
            &[LocationAccuracy::High]
        );

        let osaka = GeoPosition {
            latitude_deg: 34.6937,
            longitude_deg: 135.5023,
            accuracy_m: Some(5.0),
        };
        backend.updates.lock().unwrap().push(TOKYO);
        backend.updates.lock().unwrap().push(GeoPosition {
            latitude_deg: 999.0,
            longitude_deg: 0.0,
            accuracy_m: None,
        });
        backend.updates.lock().unwrap().push(osaka);

        assert_eq!(session.poll_update(100, &backend), Some(TOKYO));
        assert_eq!(session.poll_update(200, &backend), None);
        assert_eq!(session.poll_update(300, &backend), Some(osaka));
        assert_eq!(session.fresh_position(350), Some(osaka));
        assert_eq!(session.stop_watching(&backend), Ok(()));
        assert!(!session.is_watching());
        assert_eq!(*backend.watch_stopped.lock().unwrap(), 1);
        assert_eq!(session.poll_update(400, &backend), None);
    }

    #[test]
    fn host_bridge_routes_permission_and_accuracy() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_geolocation_host_backend();

        let mock = Arc::new(MockLocation::new(PermissionStatus::Granted));
        set_geolocation_host_backend(Arc::clone(&mock) as HostGeolocationBackend);

        assert_eq!(
            request_native_position(LocationAccuracy::High).unwrap(),
            TOKYO
        );
        start_native_location_watch(LocationAccuracy::Low).unwrap();
        assert_eq!(
            mock.watch_started.lock().unwrap().as_slice(),
            &[LocationAccuracy::Low]
        );
        stop_native_location_watch().unwrap();
        assert_eq!(LocationAccuracy::High.as_str(), "high");

        *mock.permission.lock().unwrap() = PermissionStatus::Denied;
        assert_eq!(
            request_native_position(LocationAccuracy::Balanced),
            Err(GeolocationError::PermissionDenied)
        );

        clear_geolocation_host_backend();
        let err = request_native_position(LocationAccuracy::High);
        assert!(err.is_err());
    }
}

#[cfg(test)]
mod timeout_regression_tests {
    use super::*;
    use std::sync::Mutex;

    struct SlowBackend {
        delay: std::time::Duration,
        calls: Mutex<usize>,
    }

    impl GeolocationBackend for SlowBackend {
        fn current_position(
            &self,
            _accuracy: LocationAccuracy,
        ) -> Result<GeoPosition, GeolocationError> {
            *self.calls.lock().unwrap() += 1;
            std::thread::sleep(self.delay);
            Ok(GeoPosition {
                latitude_deg: 35.0,
                longitude_deg: 139.0,
                accuracy_m: Some(5.0),
            })
        }

        fn start_watching(&self, _accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
            Ok(())
        }

        fn stop_watching(&self) -> Result<(), GeolocationError> {
            Ok(())
        }

        fn permission_status(&self) -> PermissionStatus {
            PermissionStatus::Granted
        }
    }

    #[test]
    fn request_position_enforces_timeout_when_backend_exceeds_budget() {
        let backend = SlowBackend {
            delay: std::time::Duration::from_millis(15),
            calls: Mutex::new(0),
        };
        let mut session = GeolocationSession::new(LocationSamplePolicy::new(1, 60_000));
        assert_eq!(
            session.request_position(LocationAccuracy::High, 100, &backend),
            Err(GeolocationError::Timeout)
        );
        assert_eq!(*backend.calls.lock().unwrap(), 1);
        assert_eq!(session.cached_position(), None);
        assert!(!session.is_timed_out(100));

        let fast = SlowBackend {
            delay: std::time::Duration::ZERO,
            calls: Mutex::new(0),
        };
        let mut session = GeolocationSession::new(LocationSamplePolicy::new(1_000, 60_000));
        let position = session
            .request_position(LocationAccuracy::Balanced, 200, &fast)
            .unwrap();
        assert_eq!(position.latitude_deg, 35.0);
        assert_eq!(session.fresh_position(201), Some(position));
    }

    #[test]
    fn mobile_geolocation_helpers_map_platform_values() {
        use crate::platform::geolocation::{
            android_location_provider, ios_location_accuracy_value,
        };
        assert_eq!(ios_location_accuracy_value(LocationAccuracy::Low), 1000.0);
        assert_eq!(
            ios_location_accuracy_value(LocationAccuracy::Balanced),
            100.0
        );
        assert_eq!(ios_location_accuracy_value(LocationAccuracy::High), -1.0);
        assert_eq!(android_location_provider(LocationAccuracy::High), "gps");
        assert_eq!(android_location_provider(LocationAccuracy::Low), "network");
    }
}
