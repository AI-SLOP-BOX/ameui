//! AR session contract for ARKit and ARCore (#2629).
//!
//! Only the thin cross-platform contract lives in core; platform bindings
//! belong in the optional `ameui-ar` plugin crate. Hosts without a binding use
//! [`NoopArSessionBackend`].

/// AR capability and installation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArAvailability {
    Supported,
    UnsupportedDevice,
    NotInstalled,
    PermissionDenied,
}

impl ArAvailability {
    #[must_use]
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::Supported)
    }
}

/// AR session lifecycle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ArSessionState {
    #[default]
    Idle,
    Running,
    Paused,
}

/// Plane orientation detected by the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArPlaneAlignment {
    Horizontal,
    Vertical,
}

/// A detected real-world plane.
#[derive(Clone, Debug, PartialEq)]
pub struct ArPlane {
    pub id: String,
    pub alignment: ArPlaneAlignment,
    /// Plane center in AR world space (meters).
    pub center: [f32; 3],
    /// Plane extent (meters) along its local axes.
    pub extent: [f32; 2],
}

/// Result of a hit test from a screen point.
#[derive(Clone, Debug, PartialEq)]
pub struct ArHitTestResult {
    pub distance: f32,
    pub world_position: [f32; 3],
    pub plane_id: Option<String>,
}

/// A tracked anchor placed in world space.
#[derive(Clone, Debug, PartialEq)]
pub struct ArAnchor {
    pub id: String,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
}

impl ArAnchor {
    /// Validates finite transform components and a non-empty id.
    pub fn validate(&self) -> Result<(), ArError> {
        if self.id.trim().is_empty() || self.id.len() > 128 {
            return Err(ArError::InvalidAnchor(
                "anchor id must be 1..=128 characters".to_string(),
            ));
        }
        if !finite3(self.position) || !finite3(self.rotation) {
            return Err(ArError::InvalidAnchor(
                "anchor transform must be finite".to_string(),
            ));
        }
        Ok(())
    }
}

fn finite3(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// Errors reported by AR backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArError {
    Unsupported,
    PermissionDenied,
    InvalidState(String),
    InvalidAnchor(String),
    InvalidHitTest(String),
    Backend(String),
}

impl std::fmt::Display for ArError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("AR is unsupported on this host"),
            Self::PermissionDenied => f.write_str("camera permission was denied"),
            Self::InvalidState(reason) => write!(f, "invalid AR session state: {reason}"),
            Self::InvalidAnchor(reason) => write!(f, "invalid AR anchor: {reason}"),
            Self::InvalidHitTest(reason) => write!(f, "invalid hit test: {reason}"),
            Self::Backend(reason) => write!(f, "AR backend error: {reason}"),
        }
    }
}

impl std::error::Error for ArError {}

/// AR session events.
#[derive(Clone, Debug, PartialEq)]
pub enum ArSessionEvent {
    StateChanged(ArSessionState),
    PlaneDetected(ArPlane),
    PlaneUpdated(ArPlane),
}

/// Callback for AR session events.
pub type ArSessionListener = std::sync::Arc<dyn Fn(ArSessionEvent) + Send + Sync>;

/// Backend contract for ARKit/ARCore sessions.
pub trait ArSessionBackend: Send + Sync {
    fn availability(&self) -> ArAvailability;
    fn state(&self) -> ArSessionState;
    fn start(&self, listener: Option<ArSessionListener>) -> Result<(), ArError>;
    fn pause(&self) -> Result<(), ArError>;
    fn resume(&self) -> Result<(), ArError>;
    fn stop(&self) -> Result<(), ArError>;
    fn set_plane_detection(&self, enabled: bool) -> Result<(), ArError>;
    fn hit_test(&self, x: f32, y: f32) -> Result<Vec<ArHitTestResult>, ArError>;
    fn add_anchor(&self, anchor: ArAnchor) -> Result<(), ArError>;
    fn remove_anchor(&self, id: &str) -> Result<(), ArError>;
    fn anchors(&self) -> Vec<ArAnchor>;
}

/// No-op AR backend used when no `ameui-ar` plugin is available.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopArSessionBackend;

impl ArSessionBackend for NoopArSessionBackend {
    fn availability(&self) -> ArAvailability {
        ArAvailability::UnsupportedDevice
    }

    fn state(&self) -> ArSessionState {
        ArSessionState::Idle
    }

    fn start(&self, _listener: Option<ArSessionListener>) -> Result<(), ArError> {
        Err(ArError::Unsupported)
    }

    fn pause(&self) -> Result<(), ArError> {
        Err(ArError::Unsupported)
    }

    fn resume(&self) -> Result<(), ArError> {
        Err(ArError::Unsupported)
    }

    fn stop(&self) -> Result<(), ArError> {
        Err(ArError::Unsupported)
    }

    fn set_plane_detection(&self, _enabled: bool) -> Result<(), ArError> {
        Err(ArError::Unsupported)
    }

    fn hit_test(&self, x: f32, y: f32) -> Result<Vec<ArHitTestResult>, ArError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(ArError::InvalidHitTest(
                "hit test point must be finite".to_string(),
            ));
        }
        Err(ArError::Unsupported)
    }

    fn add_anchor(&self, anchor: ArAnchor) -> Result<(), ArError> {
        anchor.validate()?;
        Err(ArError::Unsupported)
    }

    fn remove_anchor(&self, id: &str) -> Result<(), ArError> {
        if id.trim().is_empty() {
            return Err(ArError::InvalidAnchor(
                "anchor id must not be empty".to_string(),
            ));
        }
        Err(ArError::Unsupported)
    }

    fn anchors(&self) -> Vec<ArAnchor> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> ArAnchor {
        ArAnchor {
            id: "a1".into(),
            position: [0.0, 1.0, -2.0],
            rotation: [0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn availability_and_anchor_validation() {
        assert!(ArAvailability::Supported.is_supported());
        assert!(!ArAvailability::UnsupportedDevice.is_supported());
        assert!(anchor().validate().is_ok());
        assert!(
            ArAnchor {
                id: " ".into(),
                ..anchor()
            }
            .validate()
            .is_err()
        );
        assert!(
            ArAnchor {
                position: [f32::NAN, 0.0, 0.0],
                ..anchor()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopArSessionBackend;
        assert_eq!(backend.availability(), ArAvailability::UnsupportedDevice);
        assert_eq!(backend.state(), ArSessionState::Idle);
        assert_eq!(backend.start(None), Err(ArError::Unsupported));
        assert_eq!(backend.pause(), Err(ArError::Unsupported));
        assert_eq!(backend.resume(), Err(ArError::Unsupported));
        assert_eq!(backend.stop(), Err(ArError::Unsupported));
        assert_eq!(backend.set_plane_detection(true), Err(ArError::Unsupported));
        assert!(matches!(
            backend.hit_test(f32::NAN, 0.0),
            Err(ArError::InvalidHitTest(_))
        ));
        assert_eq!(backend.hit_test(0.5, 0.5), Err(ArError::Unsupported));
        assert_eq!(backend.add_anchor(anchor()), Err(ArError::Unsupported));
        assert_eq!(backend.remove_anchor("a1"), Err(ArError::Unsupported));
        assert!(backend.anchors().is_empty());
    }
}
