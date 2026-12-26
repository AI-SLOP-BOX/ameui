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
}
