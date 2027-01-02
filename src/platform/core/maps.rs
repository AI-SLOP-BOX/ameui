//! Native map embedding contract (#2626) for MapKit and Google Maps SDK.
//!
//! The core stays dependency-free; concrete SDK bindings belong in the
//! optional `ameui-maps` plugin crate. Hosts without a binding use
//! [`NoopMapViewBackend`].

/// Geographic coordinate in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatLng {
    pub lat: f64,
    pub lng: f64,
}

impl LatLng {
    /// Creates a coordinate after validating ranges.
    pub fn new(lat: f64, lng: f64) -> Result<Self, MapError> {
        let value = Self { lat, lng };
        value.validate()?;
        Ok(value)
    }

    /// Validates finite coordinates within `[-90, 90]` and `[-180, 180]`.
    pub fn validate(&self) -> Result<(), MapError> {
        if !self.lat.is_finite() || !self.lng.is_finite() {
            return Err(MapError::InvalidCoordinate(
                "latitude/longitude must be finite".to_string(),
            ));
        }
        if !(-90.0..=90.0).contains(&self.lat) || !(-180.0..=180.0).contains(&self.lng) {
            return Err(MapError::InvalidCoordinate(
                "latitude/longitude out of range".to_string(),
            ));
        }
        Ok(())
    }
}

/// Camera position on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPosition {
    pub target: LatLng,
    pub zoom: f32,
    pub bearing: f32,
    pub tilt: f32,
}

impl CameraPosition {
    /// Validates zoom (`0.0..=24.0`), bearing (`0.0..360.0`), and tilt (`0.0..=60.0`).
    pub fn validate(&self) -> Result<(), MapError> {
        self.target.validate()?;
        if !self.zoom.is_finite() || !(0.0..=24.0).contains(&self.zoom) {
            return Err(MapError::InvalidCamera("zoom must be 0..=24".to_string()));
        }
        if !self.bearing.is_finite() || !(0.0..360.0).contains(&self.bearing) {
            return Err(MapError::InvalidCamera(
                "bearing must be 0..360".to_string(),
            ));
        }
        if !self.tilt.is_finite() || !(0.0..=60.0).contains(&self.tilt) {
            return Err(MapError::InvalidCamera("tilt must be 0..=60".to_string()));
        }
        Ok(())
    }
}

/// A marker pin on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapMarker {
    pub id: String,
    pub position: LatLng,
    pub title: Option<String>,
    pub snippet: Option<String>,
}

impl MapMarker {
    /// Validates the marker id and coordinates.
    pub fn validate(&self) -> Result<(), MapError> {
        validate_map_id(&self.id)?;
        self.position.validate()
    }
}

/// A polyline overlay on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPolyline {
    pub id: String,
    pub points: Vec<LatLng>,
    /// Stroke width in logical pixels; defaults to 4.0.
    pub width: f32,
    /// ARGB color; defaults to opaque blue.
    pub color_argb: u32,
}

impl MapPolyline {
    /// Creates a polyline with default styling.
    pub fn new(id: impl Into<String>, points: Vec<LatLng>) -> Self {
        Self {
            id: id.into(),
            points,
            width: 4.0,
            color_argb: 0xFF2F6FED,
        }
    }

    /// Validates id, point count, and style bounds.
    pub fn validate(&self) -> Result<(), MapError> {
        validate_map_id(&self.id)?;
        if self.points.len() < 2 {
            return Err(MapError::InvalidOverlay(
                "polyline requires at least two points".to_string(),
            ));
        }
        if self.points.len() > 10_000 {
            return Err(MapError::InvalidOverlay(
                "polyline exceeds 10000 points".to_string(),
            ));
        }
        for point in &self.points {
            point.validate()?;
        }
        if !self.width.is_finite() || !(0.5..=64.0).contains(&self.width) {
            return Err(MapError::InvalidOverlay(
                "polyline width must be 0.5..=64".to_string(),
            ));
        }
        Ok(())
    }
}

/// Validates an overlay/marker identifier.
pub fn validate_map_id(id: &str) -> Result<(), MapError> {
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        return Err(MapError::InvalidOverlay(
            "id must be 1..=128 printable characters".to_string(),
        ));
    }
    Ok(())
}

/// Errors reported by map backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapError {
    Unsupported,
    InvalidCoordinate(String),
    InvalidCamera(String),
    InvalidOverlay(String),
    Backend(String),
}

impl std::fmt::Display for MapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("map embedding is unsupported on this host"),
            Self::InvalidCoordinate(reason) => write!(f, "invalid coordinate: {reason}"),
            Self::InvalidCamera(reason) => write!(f, "invalid camera: {reason}"),
            Self::InvalidOverlay(reason) => write!(f, "invalid overlay: {reason}"),
            Self::Backend(reason) => write!(f, "map backend error: {reason}"),
        }
    }
}

impl std::error::Error for MapError {}

/// Backend contract for an embedded native map view.
pub trait MapViewBackend: Send + Sync {
    fn is_available(&self) -> bool;
    fn set_camera(&self, camera: CameraPosition) -> Result<(), MapError>;
    fn camera(&self) -> Result<CameraPosition, MapError>;
    fn set_markers(&self, markers: Vec<MapMarker>) -> Result<(), MapError>;
    fn set_polylines(&self, polylines: Vec<MapPolyline>) -> Result<(), MapError>;
    fn set_my_location_enabled(&self, enabled: bool) -> Result<(), MapError>;
}

/// No-op map backend used on hosts without a maps plugin.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopMapViewBackend;

impl MapViewBackend for NoopMapViewBackend {
    fn is_available(&self) -> bool {
        false
    }

    fn set_camera(&self, camera: CameraPosition) -> Result<(), MapError> {
        camera.validate()?;
        Err(MapError::Unsupported)
    }

    fn camera(&self) -> Result<CameraPosition, MapError> {
        Err(MapError::Unsupported)
    }

    fn set_markers(&self, markers: Vec<MapMarker>) -> Result<(), MapError> {
        for marker in &markers {
            marker.validate()?;
        }
        Err(MapError::Unsupported)
    }

    fn set_polylines(&self, polylines: Vec<MapPolyline>) -> Result<(), MapError> {
        for polyline in &polylines {
            polyline.validate()?;
        }
        Err(MapError::Unsupported)
    }

    fn set_my_location_enabled(&self, _enabled: bool) -> Result<(), MapError> {
        Err(MapError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokyo() -> LatLng {
        LatLng {
            lat: 35.6812,
            lng: 139.7671,
        }
    }

    #[test]
    fn coordinates_and_camera_validate() {
        assert!(LatLng::new(35.0, 139.0).is_ok());
        assert!(LatLng::new(91.0, 0.0).is_err());
        assert!(LatLng::new(0.0, 181.0).is_err());
        assert!(LatLng::new(f64::NAN, 0.0).is_err());
        let camera = CameraPosition {
            target: tokyo(),
            zoom: 12.0,
            bearing: 0.0,
            tilt: 30.0,
        };
        assert!(camera.validate().is_ok());
        let bad = CameraPosition {
            zoom: 30.0,
            ..camera
        };
        assert!(bad.validate().is_err());
        let bad = CameraPosition {
            tilt: -1.0,
            ..camera
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn markers_and_polylines_validate() {
        let marker = MapMarker {
            id: "m1".into(),
            position: tokyo(),
            title: Some("Tokyo".into()),
            snippet: None,
        };
        assert!(marker.validate().is_ok());
        assert!(
            MapMarker {
                id: "".into(),
                ..marker
            }
            .validate()
            .is_err()
        );
        let polyline = MapPolyline::new(
            "route",
            vec![
                tokyo(),
                LatLng {
                    lat: 35.7,
                    lng: 139.8,
                },
            ],
        );
        assert!(polyline.validate().is_ok());
        assert!(MapPolyline::new("short", vec![tokyo()]).validate().is_err());
        let bad_width = MapPolyline {
            width: 0.0,
            ..polyline
        };
        assert!(bad_width.validate().is_err());
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopMapViewBackend;
        assert!(!backend.is_available());
        let camera = CameraPosition {
            target: tokyo(),
            zoom: 10.0,
            bearing: 0.0,
            tilt: 0.0,
        };
        assert_eq!(backend.set_camera(camera), Err(MapError::Unsupported));
        assert_eq!(backend.camera(), Err(MapError::Unsupported));
        assert_eq!(
            backend.set_my_location_enabled(true),
            Err(MapError::Unsupported)
        );
    }
}
