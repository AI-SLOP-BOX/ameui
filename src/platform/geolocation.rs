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
            return ios_backend::current_position(accuracy);
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::current_position(accuracy);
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
            return ios_backend::start_watching(accuracy);
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::start_watching(accuracy);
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
            return ios_backend::stop_watching();
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::stop_watching();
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
            return ios_backend::permission_status();
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::permission_status();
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
            return ios_backend::request_permission();
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::request_permission();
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
            return ios_backend::poll_position();
        }
        #[cfg(target_os = "android")]
        {
            return android_backend::poll_position();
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

#[path = "geolocation/part01.rs"]
mod part01;
#[allow(unused_imports)]
pub(crate) use part01::*;
#[path = "geolocation/part02.rs"]
mod part02;
#[allow(unused_imports)]
pub(crate) use part02::*;
#[path = "geolocation/part03.rs"]
mod part03;
#[allow(unused_imports)]
pub(crate) use part03::*;
