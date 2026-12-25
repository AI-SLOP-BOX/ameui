//! Permission-aware geolocation API contract.
//!
//! Covers iOS/macOS `CLLocationManager`, Android `FusedLocation` /
//! `LocationManager`, Linux `GeoClue2`, and Windows `Geolocator`.

/// Desired location accuracy hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LocationAccuracy {
    Low,
    #[default]
    Balanced,
    High,
}

/// Geographic coordinate fix reported by the platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoPosition {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub accuracy_m: Option<f32>,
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
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for one-shot and continuous location queries.
pub trait GeolocationBackend {
    /// Requests a single location fix at the requested `accuracy`.
    fn current_position(&self, accuracy: LocationAccuracy) -> Result<GeoPosition, GeolocationError>;

    /// Starts watching location updates.
    fn start_watching(&self, accuracy: LocationAccuracy) -> Result<(), GeolocationError>;

    /// Stops watching location updates.
    fn stop_watching(&self) -> Result<(), GeolocationError>;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_geolocation_backend_returns_unsupported() {
        let backend = NoopGeolocationBackend;
        assert_eq!(
            backend.current_position(LocationAccuracy::Balanced),
            Err(GeolocationError::Unsupported)
        );
        assert_eq!(
            backend.start_watching(LocationAccuracy::High),
            Err(GeolocationError::Unsupported)
        );
        assert_eq!(backend.stop_watching(), Err(GeolocationError::Unsupported));
    }
}
