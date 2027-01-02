//! Background geolocation and geofence monitoring contract (#2634).
//!
//! Covers iOS `CLLocationManager` (`allowsBackgroundLocationUpdates` +
//! region monitoring) and Android foreground service + `GeofencingClient`.
//! Permission and battery policy remain host responsibilities; the contract
//! reports [`GeofenceError::PermissionDenied`] explicitly.

use std::sync::Arc;

/// Transition trigger for a monitored geofence region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GeofenceTrigger {
    Enter,
    Exit,
    Dwell,
}

/// A circular geofence region.
#[derive(Clone, Debug, PartialEq)]
pub struct GeofenceRegion {
    pub id: String,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub radius_m: f64,
    pub triggers: Vec<GeofenceTrigger>,
}

impl GeofenceRegion {
    /// Creates a region with Enter and Exit triggers.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        latitude_deg: f64,
        longitude_deg: f64,
        radius_m: f64,
    ) -> Self {
        Self {
            id: id.into(),
            latitude_deg,
            longitude_deg,
            radius_m,
            triggers: vec![GeofenceTrigger::Enter, GeofenceTrigger::Exit],
        }
    }

    /// Validates id, WGS84 coordinates, radius, and trigger list.
    pub fn validate(&self) -> Result<(), GeofenceError> {
        if self.id.trim().is_empty() {
            return Err(GeofenceError::InvalidRegion(
                "region id must not be empty".to_string(),
            ));
        }
        if !self.latitude_deg.is_finite() || !(-90.0..=90.0).contains(&self.latitude_deg) {
            return Err(GeofenceError::InvalidRegion(
                "latitude must be finite and in -90..=90".to_string(),
            ));
        }
        if !self.longitude_deg.is_finite() || !(-180.0..=180.0).contains(&self.longitude_deg) {
            return Err(GeofenceError::InvalidRegion(
                "longitude must be finite and in -180..=180".to_string(),
            ));
        }
        if !self.radius_m.is_finite() || self.radius_m <= 0.0 {
            return Err(GeofenceError::InvalidRegion(
                "radius must be finite and greater than zero".to_string(),
            ));
        }
        if self.triggers.is_empty() {
            return Err(GeofenceError::InvalidRegion(
                "at least one trigger is required".to_string(),
            ));
        }
        Ok(())
    }
}

/// Power/battery settings for continuous background location updates.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BackgroundLocationSettings {
    /// Minimum distance between location updates (meters).
    pub distance_filter_m: f64,
    /// Automatically pause updates when the device is stationary.
    pub pauses_updates: bool,
    /// Keep tracking after the app is terminated (platform dependent).
    pub stop_on_terminate: bool,
}

impl BackgroundLocationSettings {
    /// Validates the distance filter.
    pub fn validate(&self) -> Result<(), GeofenceError> {
        if !self.distance_filter_m.is_finite() || self.distance_filter_m < 0.0 {
            return Err(GeofenceError::InvalidRegion(
                "distance_filter_m must be finite and non-negative".to_string(),
            ));
        }
        Ok(())
    }
}

/// Event emitted when a geofence transition is observed.
#[derive(Clone, Debug, PartialEq)]
pub struct GeofenceEvent {
    pub region_id: String,
    pub trigger: GeofenceTrigger,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
}

/// Errors reported by a background location backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeofenceError {
    /// Background location is unavailable on this platform.
    Unsupported,
    /// Location permission (often "always") was denied.
    PermissionDenied,
    /// A region or settings value failed validation.
    InvalidRegion(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl GeofenceError {
    /// Returns `true` when background location is unsupported.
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

/// Host backend contract for background location tracking and geofences.
pub trait BackgroundLocationBackend: Send + Sync {
    /// Starts background location updates with `settings`.
    fn start(&self, settings: &BackgroundLocationSettings) -> Result<(), GeofenceError>;

    /// Stops background location updates and removes geofences.
    fn stop(&self) -> Result<(), GeofenceError>;

    /// Returns `true` while background tracking is active.
    fn is_tracking(&self) -> bool;

    /// Registers a geofence region.
    fn add_geofence(&self, region: &GeofenceRegion) -> Result<(), GeofenceError>;

    /// Removes a registered geofence by id.
    fn remove_geofence(&self, region_id: &str) -> Result<(), GeofenceError>;

    /// Polls the next geofence transition event, if any.
    fn poll_event(&self) -> Option<GeofenceEvent>;
}

type HostBackgroundLocationBackend = Arc<dyn BackgroundLocationBackend>;

static HOST_BACKGROUND_LOCATION_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostBackgroundLocationBackend>>,
> = std::sync::OnceLock::new();

fn host_background_location_slot()
-> &'static std::sync::Mutex<Option<HostBackgroundLocationBackend>> {
    HOST_BACKGROUND_LOCATION_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_background_location_backend() -> Option<HostBackgroundLocationBackend> {
    let slot = host_background_location_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host background location backend.
pub fn register_host_background_location_backend(
    backend: Option<Arc<dyn BackgroundLocationBackend>>,
) {
    if let Ok(mut slot) = host_background_location_slot().lock() {
        *slot = backend;
    }
}

/// Native background location backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBackgroundLocationBackend;

impl BackgroundLocationBackend for NativeBackgroundLocationBackend {
    fn start(&self, settings: &BackgroundLocationSettings) -> Result<(), GeofenceError> {
        settings.validate()?;
        host_background_location_backend()
            .map_or(Err(GeofenceError::Unsupported), |b| b.start(settings))
    }

    fn stop(&self) -> Result<(), GeofenceError> {
        host_background_location_backend().map_or(Err(GeofenceError::Unsupported), |b| b.stop())
    }

    fn is_tracking(&self) -> bool {
        host_background_location_backend().is_some_and(|b| b.is_tracking())
    }

    fn add_geofence(&self, region: &GeofenceRegion) -> Result<(), GeofenceError> {
        region.validate()?;
        host_background_location_backend()
            .map_or(Err(GeofenceError::Unsupported), |b| b.add_geofence(region))
    }

    fn remove_geofence(&self, region_id: &str) -> Result<(), GeofenceError> {
        host_background_location_backend().map_or(Err(GeofenceError::Unsupported), |b| {
            b.remove_geofence(region_id)
        })
    }

    fn poll_event(&self) -> Option<GeofenceEvent> {
        host_background_location_backend().and_then(|b| b.poll_event())
    }
}

/// Default no-op background location backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBackgroundLocationBackend;

impl BackgroundLocationBackend for NoopBackgroundLocationBackend {
    fn start(&self, settings: &BackgroundLocationSettings) -> Result<(), GeofenceError> {
        settings.validate()?;
        Err(GeofenceError::Unsupported)
    }

    fn stop(&self) -> Result<(), GeofenceError> {
        Err(GeofenceError::Unsupported)
    }

    fn is_tracking(&self) -> bool {
        false
    }

    fn add_geofence(&self, region: &GeofenceRegion) -> Result<(), GeofenceError> {
        region.validate()?;
        Err(GeofenceError::Unsupported)
    }

    fn remove_geofence(&self, _region_id: &str) -> Result<(), GeofenceError> {
        Err(GeofenceError::Unsupported)
    }

    fn poll_event(&self) -> Option<GeofenceEvent> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_validation() {
        let region = GeofenceRegion::new("office", 35.68, 139.76, 150.0);
        assert!(region.validate().is_ok());
        let bad_lat = GeofenceRegion::new("x", 91.0, 0.0, 10.0);
        assert!(matches!(
            bad_lat.validate(),
            Err(GeofenceError::InvalidRegion(_))
        ));
        let bad_radius = GeofenceRegion::new("x", 0.0, 0.0, 0.0);
        assert!(bad_radius.validate().is_err());
        let mut no_triggers = GeofenceRegion::new("x", 0.0, 0.0, 10.0);
        no_triggers.triggers.clear();
        assert!(no_triggers.validate().is_err());
    }

    #[test]
    fn noop_backend_returns_unsupported() {
        let backend = NoopBackgroundLocationBackend;
        let err = backend
            .start(&BackgroundLocationSettings::default())
            .unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(!backend.is_tracking());
        assert!(
            backend
                .add_geofence(&GeofenceRegion::new("a", 0.0, 0.0, 5.0))
                .is_err()
        );
        assert_eq!(backend.poll_event(), None);
    }

    #[test]
    fn host_backend_forwards_geofence_events() {
        use std::sync::Mutex;
        struct Fake {
            regions: Mutex<Vec<String>>,
        }
        impl BackgroundLocationBackend for Fake {
            fn start(&self, _s: &BackgroundLocationSettings) -> Result<(), GeofenceError> {
                Ok(())
            }
            fn stop(&self) -> Result<(), GeofenceError> {
                Ok(())
            }
            fn is_tracking(&self) -> bool {
                true
            }
            fn add_geofence(&self, r: &GeofenceRegion) -> Result<(), GeofenceError> {
                self.regions.lock().unwrap().push(r.id.clone());
                Ok(())
            }
            fn remove_geofence(&self, _id: &str) -> Result<(), GeofenceError> {
                Ok(())
            }
            fn poll_event(&self) -> Option<GeofenceEvent> {
                Some(GeofenceEvent {
                    region_id: "office".to_string(),
                    trigger: GeofenceTrigger::Enter,
                    latitude_deg: 35.68,
                    longitude_deg: 139.76,
                })
            }
        }
        let fake = Arc::new(Fake {
            regions: Mutex::new(Vec::new()),
        });
        register_host_background_location_backend(Some(fake.clone()));
        let native = NativeBackgroundLocationBackend;
        native
            .start(&BackgroundLocationSettings::default())
            .unwrap();
        assert!(native.is_tracking());
        native
            .add_geofence(&GeofenceRegion::new("office", 35.68, 139.76, 100.0))
            .unwrap();
        assert_eq!(*fake.regions.lock().unwrap(), vec!["office".to_string()]);
        assert_eq!(native.poll_event().unwrap().trigger, GeofenceTrigger::Enter);
        register_host_background_location_backend(None);
        assert!(native.is_tracking() == false);
    }
}
