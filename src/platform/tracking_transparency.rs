//! AppTrackingTransparency (ATT) and advertising identifier contract (#2645).

use std::sync::{Arc, RwLock};

/// Current ATT authorization status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TrackingStatus {
    #[default]
    NotDetermined,
    Restricted,
    Denied,
    Authorized,
}

impl TrackingStatus {
    /// Returns `true` when ad tracking was authorized by the user.
    #[must_use]
    pub const fn is_authorized(self) -> bool {
        matches!(self, Self::Authorized)
    }
}

/// Errors reported by a tracking transparency backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackingTransparencyError {
    /// ATT is unsupported on this OS version or host.
    Unsupported,
    /// Tracking permission was denied or restricted.
    PermissionDenied,
    /// Host backend returned an error description.
    Backend(String),
}

impl TrackingTransparencyError {
    /// Returns `true` when ATT is unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when tracking permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for ATT (`ATTrackingManager`) / GAID adapters.
pub trait TrackingTransparencyBackend {
    /// Returns the current tracking authorization status.
    fn status(&self) -> TrackingStatus;

    /// Shows the ATT prompt and returns the resulting status.
    fn request_authorization(&self) -> Result<TrackingStatus, TrackingTransparencyError>;

    /// Returns the advertising identifier when tracking is authorized, or
    /// `None` when all-zero / unavailable.
    fn advertising_id(&self) -> Result<Option<String>, TrackingTransparencyError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTrackingTransparencyBackend;

impl TrackingTransparencyBackend for NoopTrackingTransparencyBackend {
    fn status(&self) -> TrackingStatus {
        TrackingStatus::NotDetermined
    }

    fn request_authorization(&self) -> Result<TrackingStatus, TrackingTransparencyError> {
        Err(TrackingTransparencyError::Unsupported)
    }

    fn advertising_id(&self) -> Result<Option<String>, TrackingTransparencyError> {
        Err(TrackingTransparencyError::Unsupported)
    }
}

type HostTrackingBackend = Arc<dyn TrackingTransparencyBackend + Send + Sync>;

static TRACKING_HOST_BACKEND: RwLock<Option<HostTrackingBackend>> = RwLock::new(None);

/// Registers the platform ATT / GAID bridge.
pub fn set_tracking_transparency_host_backend(backend: HostTrackingBackend) {
    if let Ok(mut guard) = TRACKING_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered tracking transparency bridge.
pub fn clear_tracking_transparency_host_backend() {
    if let Ok(mut guard) = TRACKING_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered tracking transparency bridge, if any.
#[must_use]
pub fn tracking_transparency_host_backend() -> Option<HostTrackingBackend> {
    TRACKING_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Native tracking transparency backend delegating to a host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTrackingTransparencyBackend;

impl TrackingTransparencyBackend for NativeTrackingTransparencyBackend {
    fn status(&self) -> TrackingStatus {
        tracking_transparency_host_backend()
            .map_or(TrackingStatus::NotDetermined, |host| host.status())
    }

    fn request_authorization(&self) -> Result<TrackingStatus, TrackingTransparencyError> {
        tracking_transparency_host_backend()
            .map_or(Err(TrackingTransparencyError::Unsupported), |host| {
                host.request_authorization()
            })
    }

    fn advertising_id(&self) -> Result<Option<String>, TrackingTransparencyError> {
        let host =
            tracking_transparency_host_backend().ok_or(TrackingTransparencyError::Unsupported)?;
        let id = host.advertising_id()?;
        match id {
            Some(value) if is_zero_advertising_id(&value) => Ok(None),
            other => Ok(other),
        }
    }
}

/// Returns `true` when an advertising identifier is all zeros or a hyphen-only
/// placeholder that must be treated as unavailable.
#[must_use]
pub fn is_zero_advertising_id(id: &str) -> bool {
    let trimmed = id.trim();
    trimmed.is_empty()
        || trimmed
            .chars()
            .all(|ch| ch == '0' || ch == '-' || ch == ' ')
}

/// Requests ATT authorization through the native backend.
pub fn request_tracking_authorization() -> Result<TrackingStatus, TrackingTransparencyError> {
    NativeTrackingTransparencyBackend.request_authorization()
}

/// Returns the advertising identifier through the native backend.
pub fn native_advertising_id() -> Result<Option<String>, TrackingTransparencyError> {
    NativeTrackingTransparencyBackend.advertising_id()
}

#[cfg(test)]
mod tests {
    use super::*;

    static HOST_LOCK: RwLock<()> = RwLock::new(());

    struct MockTracking {
        granted: bool,
    }

    impl TrackingTransparencyBackend for MockTracking {
        fn status(&self) -> TrackingStatus {
            if self.granted {
                TrackingStatus::Authorized
            } else {
                TrackingStatus::NotDetermined
            }
        }

        fn request_authorization(&self) -> Result<TrackingStatus, TrackingTransparencyError> {
            Ok(self.status())
        }

        fn advertising_id(&self) -> Result<Option<String>, TrackingTransparencyError> {
            Ok(Some(
                if self.granted {
                    "12345678-1234-1234-1234-1234567890ab"
                } else {
                    "00000000-0000-0000-0000-000000000000"
                }
                .into(),
            ))
        }
    }

    #[test]
    fn noop_tracking_backend_reports_unsupported() {
        let backend = NoopTrackingTransparencyBackend;
        assert_eq!(backend.status(), TrackingStatus::NotDetermined);
        assert!(
            backend
                .request_authorization()
                .unwrap_err()
                .is_unsupported()
        );
        assert!(backend.advertising_id().unwrap_err().is_unsupported());
        assert!(TrackingStatus::Authorized.is_authorized());
        assert!(!TrackingStatus::Denied.is_authorized());
        assert!(TrackingTransparencyError::PermissionDenied.is_permission_denied());
    }

    #[test]
    fn zero_advertising_ids_are_treated_as_unavailable() {
        assert!(is_zero_advertising_id(
            "00000000-0000-0000-0000-000000000000"
        ));
        assert!(is_zero_advertising_id(""));
        assert!(is_zero_advertising_id("--------------------"));
        assert!(!is_zero_advertising_id(
            "12345678-1234-1234-1234-1234567890ab"
        ));
    }

    #[test]
    fn host_bridge_forwards_status_request_and_ad_id() {
        let _guard = HOST_LOCK.write().unwrap();
        assert_eq!(
            NativeTrackingTransparencyBackend.status(),
            TrackingStatus::NotDetermined
        );
        assert!(
            request_tracking_authorization()
                .unwrap_err()
                .is_unsupported()
        );

        set_tracking_transparency_host_backend(Arc::new(MockTracking { granted: true }));
        assert_eq!(
            NativeTrackingTransparencyBackend.status(),
            TrackingStatus::Authorized
        );
        assert_eq!(
            request_tracking_authorization().unwrap(),
            TrackingStatus::Authorized
        );
        assert_eq!(
            native_advertising_id().unwrap().as_deref(),
            Some("12345678-1234-1234-1234-1234567890ab")
        );

        clear_tracking_transparency_host_backend();
        set_tracking_transparency_host_backend(Arc::new(MockTracking { granted: false }));
        assert_eq!(native_advertising_id().unwrap(), None);
        clear_tracking_transparency_host_backend();
    }
}
