//! Automotive template contract for CarPlay and Android Auto (#2643).
//!
//! CarPlay (`CPTemplateApplicationScene`) and Android Auto (`Car App Library`)
//! require Apple/Google entitlements, so the concrete integration ships as the
//! official `ameui-car` plugin crate; this module only defines the data model.

use std::sync::{Arc, RwLock};

/// Connection state of the car platform session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CarConnectionState {
    #[default]
    Disconnected,
    Searching,
    Connected,
}

impl CarConnectionState {
    /// Returns `true` when a car head unit is connected.
    #[must_use]
    pub const fn is_connected(self) -> bool {
        matches!(self, Self::Connected)
    }
}

/// One row rendered inside a car list template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarListRow {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub is_playing: bool,
}

impl CarListRow {
    /// Returns `true` when the row has a non-empty id and title.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.title.trim().is_empty()
    }
}

/// Navigation maneuver shown in a car navigation template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarNavigationUpdate {
    pub maneuver: String,
    pub distance_meters: Option<u32>,
    pub eta_epoch_secs: Option<u64>,
}

/// Minimal template data model supported by both CarPlay and Android Auto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarTemplate {
    List {
        title: String,
        rows: Vec<CarListRow>,
    },
    NowPlaying {
        title: String,
        artist: Option<String>,
        is_playing: bool,
    },
    Navigation {
        destination: String,
        update: CarNavigationUpdate,
    },
}

/// User action reported back from a car template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarAction {
    RowSelected { row_id: String },
    PlayPausePressed,
    NextTrackPressed,
    PreviousTrackPressed,
    VoiceButtonPressed,
}

/// Callback invoked when the car head unit emits an action.
pub type CarActionCallback = Arc<dyn Fn(CarAction) + Send + Sync>;

/// Errors reported by a car platform backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarPlatformError {
    /// CarPlay / Android Auto is unsupported on this host.
    Unsupported,
    /// CarPlay/Android Auto entitlement was denied.
    PermissionDenied,
    /// An invalid template was rejected.
    InvalidTemplate(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl CarPlatformError {
    /// Returns `true` when the car platform is unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the car platform entitlement was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Validates a [`CarTemplate`] before it crosses the host boundary.
pub fn validate_car_template(template: &CarTemplate) -> Result<(), CarPlatformError> {
    match template {
        CarTemplate::List { title, rows } => {
            if title.trim().is_empty() {
                return Err(CarPlatformError::InvalidTemplate(
                    "list template title must not be empty".into(),
                ));
            }
            if rows.iter().any(|row| !row.is_valid()) {
                return Err(CarPlatformError::InvalidTemplate(
                    "car list row requires id and title".into(),
                ));
            }
            let mut seen = std::collections::HashSet::with_capacity(rows.len());
            for row in rows {
                if !seen.insert(row.id.trim()) {
                    return Err(CarPlatformError::InvalidTemplate(format!(
                        "duplicate car list row id: {}",
                        row.id.trim()
                    )));
                }
            }
            Ok(())
        }
        CarTemplate::NowPlaying { title, .. } => {
            if title.trim().is_empty() {
                return Err(CarPlatformError::InvalidTemplate(
                    "now playing title must not be empty".into(),
                ));
            }
            Ok(())
        }
        CarTemplate::Navigation {
            destination,
            update,
        } => {
            if destination.trim().is_empty() || update.maneuver.trim().is_empty() {
                return Err(CarPlatformError::InvalidTemplate(
                    "navigation template requires destination and maneuver".into(),
                ));
            }
            Ok(())
        }
    }
}

/// Host backend contract for CarPlay / Android Auto templates.
pub trait CarPlatformBackend {
    /// Returns the current connection state.
    fn connection_state(&self) -> CarConnectionState;

    /// Pushes a template update to the connected car head unit.
    fn update_template(&self, template: &CarTemplate) -> Result<(), CarPlatformError>;

    /// Pops the next queued car action, if any.
    fn poll_action(&self) -> Option<CarAction>;

    /// Registers a callback invoked for car actions.
    fn set_action_callback(&self, callback: Option<CarActionCallback>);
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopCarPlatformBackend;

impl CarPlatformBackend for NoopCarPlatformBackend {
    fn connection_state(&self) -> CarConnectionState {
        CarConnectionState::Disconnected
    }

    fn update_template(&self, _template: &CarTemplate) -> Result<(), CarPlatformError> {
        Err(CarPlatformError::Unsupported)
    }

    fn poll_action(&self) -> Option<CarAction> {
        None
    }

    fn set_action_callback(&self, _callback: Option<CarActionCallback>) {}
}

type HostCarPlatformBackend = Arc<dyn CarPlatformBackend + Send + Sync>;

static CAR_PLATFORM_HOST_BACKEND: RwLock<Option<HostCarPlatformBackend>> = RwLock::new(None);

/// Registers the platform CarPlay / Android Auto bridge.
pub fn set_car_platform_host_backend(backend: HostCarPlatformBackend) {
    if let Ok(mut guard) = CAR_PLATFORM_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered car platform bridge.
pub fn clear_car_platform_host_backend() {
    if let Ok(mut guard) = CAR_PLATFORM_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered car platform bridge, if any.
#[must_use]
pub fn car_platform_host_backend() -> Option<HostCarPlatformBackend> {
    CAR_PLATFORM_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Native car platform backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeCarPlatformBackend;

impl CarPlatformBackend for NativeCarPlatformBackend {
    fn connection_state(&self) -> CarConnectionState {
        car_platform_host_backend().map_or(CarConnectionState::Disconnected, |host| {
            host.connection_state()
        })
    }

    fn update_template(&self, template: &CarTemplate) -> Result<(), CarPlatformError> {
        validate_car_template(template)?;
        car_platform_host_backend().map_or(Err(CarPlatformError::Unsupported), |host| {
            host.update_template(template)
        })
    }

    fn poll_action(&self) -> Option<CarAction> {
        car_platform_host_backend().and_then(|host| host.poll_action())
    }

    fn set_action_callback(&self, callback: Option<CarActionCallback>) {
        if let Some(host) = car_platform_host_backend() {
            host.set_action_callback(callback);
        }
    }
}

/// Pushes a template through the native car platform backend.
pub fn update_native_car_template(template: &CarTemplate) -> Result<(), CarPlatformError> {
    NativeCarPlatformBackend.update_template(template)
}

#[cfg(test)]
mod tests {
    use super::*;

    static HOST_LOCK: RwLock<()> = RwLock::new(());

    struct MockCar {
        templates: RwLock<Vec<CarTemplate>>,
        actions: RwLock<Vec<CarAction>>,
    }

    impl CarPlatformBackend for MockCar {
        fn connection_state(&self) -> CarConnectionState {
            CarConnectionState::Connected
        }

        fn update_template(&self, template: &CarTemplate) -> Result<(), CarPlatformError> {
            self.templates.write().unwrap().push(template.clone());
            Ok(())
        }

        fn poll_action(&self) -> Option<CarAction> {
            let mut actions = self.actions.write().unwrap();
            if actions.is_empty() {
                None
            } else {
                Some(actions.remove(0))
            }
        }

        fn set_action_callback(&self, callback: Option<CarActionCallback>) {
            if let Some(callback) = callback {
                callback(CarAction::PlayPausePressed);
            }
        }
    }

    #[test]
    fn noop_car_backend_reports_unsupported() {
        let backend = NoopCarPlatformBackend;
        assert_eq!(backend.connection_state(), CarConnectionState::Disconnected);
        assert!(!backend.connection_state().is_connected());
        let template = CarTemplate::NowPlaying {
            title: "Track".into(),
            artist: None,
            is_playing: true,
        };
        assert!(
            backend
                .update_template(&template)
                .unwrap_err()
                .is_unsupported()
        );
        assert_eq!(backend.poll_action(), None);
        assert!(CarPlatformError::PermissionDenied.is_permission_denied());
    }

    #[test]
    fn validates_car_template_variants() {
        let valid = CarTemplate::List {
            title: "Library".into(),
            rows: vec![CarListRow {
                id: "row-1".into(),
                title: "Album".into(),
                subtitle: Some("Artist".into()),
                is_playing: false,
            }],
        };
        assert!(validate_car_template(&valid).is_ok());

        let duplicate = CarTemplate::List {
            title: "Library".into(),
            rows: vec![
                CarListRow {
                    id: "row-1".into(),
                    title: "A".into(),
                    subtitle: None,
                    is_playing: false,
                },
                CarListRow {
                    id: "row-1".into(),
                    title: "B".into(),
                    subtitle: None,
                    is_playing: false,
                },
            ],
        };
        assert!(matches!(
            validate_car_template(&duplicate),
            Err(CarPlatformError::InvalidTemplate(_))
        ));
        assert!(
            validate_car_template(&CarTemplate::List {
                title: " ".into(),
                rows: vec![],
            })
            .is_err()
        );
        assert!(
            validate_car_template(&CarTemplate::NowPlaying {
                title: "".into(),
                artist: None,
                is_playing: false,
            })
            .is_err()
        );
        assert!(
            validate_car_template(&CarTemplate::Navigation {
                destination: "Station".into(),
                update: CarNavigationUpdate {
                    maneuver: "".into(),
                    distance_meters: None,
                    eta_epoch_secs: None,
                },
            })
            .is_err()
        );
    }

    #[test]
    fn host_bridge_forwards_templates_and_actions() {
        let _guard = HOST_LOCK.write().unwrap();
        let mock = Arc::new(MockCar {
            templates: RwLock::new(Vec::new()),
            actions: RwLock::new(vec![CarAction::RowSelected {
                row_id: "row-1".into(),
            }]),
        });
        set_car_platform_host_backend(Arc::clone(&mock) as HostCarPlatformBackend);

        let native = NativeCarPlatformBackend;
        assert!(native.connection_state().is_connected());
        let template = CarTemplate::NowPlaying {
            title: "Track".into(),
            artist: Some("Artist".into()),
            is_playing: true,
        };
        update_native_car_template(&template).unwrap();
        assert_eq!(mock.templates.read().unwrap().as_slice(), &[template]);

        assert!(
            mock.update_template(&CarTemplate::NowPlaying {
                title: "Bad".into(),
                artist: None,
                is_playing: true,
            })
            .is_ok()
        );

        clear_car_platform_host_backend();
        assert!(
            native
                .update_template(&CarTemplate::NowPlaying {
                    title: "Track".into(),
                    artist: None,
                    is_playing: false,
                })
                .unwrap_err()
                .is_unsupported()
        );
    }
}
