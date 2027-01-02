//! Thin smart home contract for `HomeKit`, Google Home / `Matter` plugins (#2642).
//!
//! Entitlements and vendor SDKs live in an official plugin crate
//! (`ameui-smarthome`); this module only defines the host-neutral boundary.

use std::sync::{Arc, RwLock};

/// A smart home instance exposed by the platform backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartHome {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
}

impl SmartHome {
    /// Returns `true` when the home has a non-empty identifier and name.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.name.trim().is_empty()
    }
}

/// A room inside a [`SmartHome`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartRoom {
    pub id: String,
    pub home_id: String,
    pub name: String,
}

impl SmartRoom {
    /// Returns `true` when the room has a non-empty identifier and name.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.home_id.trim().is_empty()
            && !self.name.trim().is_empty()
    }
}

/// A smart home accessory and its current state payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartAccessory {
    pub id: String,
    pub name: String,
    pub room_id: Option<String>,
    /// Opaque JSON state payload (for example `{"on": true}`).
    pub state_json: String,
}

impl SmartAccessory {
    /// Returns `true` when the accessory has a non-empty identifier and state.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.name.trim().is_empty()
            && !self.state_json.trim().is_empty()
    }
}

/// Errors reported by a smart home backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmartHomeError {
    /// Smart home APIs are unsupported on the current host.
    Unsupported,
    /// Required entitlement or permission was denied.
    PermissionDenied,
    /// The requested home, room, or accessory was not found.
    NotFound,
    /// Host backend returned an error description.
    Backend(String),
}

impl SmartHomeError {
    /// Returns `true` when smart home APIs are unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the required permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for `HomeKit` / Google Home / `Matter` integrations.
pub trait SmartHomeBackend {
    /// Lists every home visible to the app.
    fn homes(&self) -> Result<Vec<SmartHome>, SmartHomeError>;

    /// Lists rooms inside `home_id`.
    fn rooms(&self, home_id: &str) -> Result<Vec<SmartRoom>, SmartHomeError>;

    /// Lists accessories inside `room_id`.
    fn accessories(&self, room_id: &str) -> Result<Vec<SmartAccessory>, SmartHomeError>;

    /// Reads the current state JSON of `accessory_id`.
    fn read_state(&self, accessory_id: &str) -> Result<String, SmartHomeError>;

    /// Writes a new state JSON payload to `accessory_id`.
    fn write_state(&self, accessory_id: &str, state_json: &str) -> Result<(), SmartHomeError>;

    /// Starts commissioning for a new `Matter` / `HomeKit` accessory and
    /// returns the resulting accessory identifier.
    fn commission(&self, payload_json: &str) -> Result<String, SmartHomeError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSmartHomeBackend;

impl SmartHomeBackend for NoopSmartHomeBackend {
    fn homes(&self) -> Result<Vec<SmartHome>, SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }

    fn rooms(&self, _home_id: &str) -> Result<Vec<SmartRoom>, SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }

    fn accessories(&self, _room_id: &str) -> Result<Vec<SmartAccessory>, SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }

    fn read_state(&self, _accessory_id: &str) -> Result<String, SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }

    fn write_state(&self, _accessory_id: &str, _state_json: &str) -> Result<(), SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }

    fn commission(&self, _payload_json: &str) -> Result<String, SmartHomeError> {
        Err(SmartHomeError::Unsupported)
    }
}

type HostSmartHomeBackend = Arc<dyn SmartHomeBackend + Send + Sync>;

static SMART_HOME_HOST_BACKEND: RwLock<Option<HostSmartHomeBackend>> = RwLock::new(None);

/// Registers the platform smart home bridge (`HomeKit` / Google Home).
pub fn set_smart_home_host_backend(backend: HostSmartHomeBackend) {
    if let Ok(mut guard) = SMART_HOME_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered smart home bridge.
pub fn clear_smart_home_host_backend() {
    if let Ok(mut guard) = SMART_HOME_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered smart home bridge, if any.
#[must_use]
pub fn smart_home_host_backend() -> Option<HostSmartHomeBackend> {
    SMART_HOME_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Native smart home backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSmartHomeBackend;

impl SmartHomeBackend for NativeSmartHomeBackend {
    fn homes(&self) -> Result<Vec<SmartHome>, SmartHomeError> {
        smart_home_host_backend().map_or(Err(SmartHomeError::Unsupported), |host| host.homes())
    }

    fn rooms(&self, home_id: &str) -> Result<Vec<SmartRoom>, SmartHomeError> {
        if home_id.trim().is_empty() {
            return Err(SmartHomeError::Backend("home_id must not be empty".into()));
        }
        smart_home_host_backend()
            .map_or(Err(SmartHomeError::Unsupported), |host| host.rooms(home_id))
    }

    fn accessories(&self, room_id: &str) -> Result<Vec<SmartAccessory>, SmartHomeError> {
        if room_id.trim().is_empty() {
            return Err(SmartHomeError::Backend("room_id must not be empty".into()));
        }
        smart_home_host_backend().map_or(Err(SmartHomeError::Unsupported), |host| {
            host.accessories(room_id)
        })
    }

    fn read_state(&self, accessory_id: &str) -> Result<String, SmartHomeError> {
        if accessory_id.trim().is_empty() {
            return Err(SmartHomeError::Backend(
                "accessory_id must not be empty".into(),
            ));
        }
        smart_home_host_backend().map_or(Err(SmartHomeError::Unsupported), |host| {
            host.read_state(accessory_id)
        })
    }

    fn write_state(&self, accessory_id: &str, state_json: &str) -> Result<(), SmartHomeError> {
        if accessory_id.trim().is_empty() {
            return Err(SmartHomeError::Backend(
                "accessory_id must not be empty".into(),
            ));
        }
        validate_state_json(state_json)?;
        smart_home_host_backend().map_or(Err(SmartHomeError::Unsupported), |host| {
            host.write_state(accessory_id, state_json)
        })
    }

    fn commission(&self, payload_json: &str) -> Result<String, SmartHomeError> {
        validate_state_json(payload_json)?;
        smart_home_host_backend().map_or(Err(SmartHomeError::Unsupported), |host| {
            host.commission(payload_json)
        })
    }
}

fn validate_state_json(state_json: &str) -> Result<(), SmartHomeError> {
    if state_json.trim().is_empty() {
        return Err(SmartHomeError::Backend(
            "smart home state_json must not be empty".into(),
        ));
    }
    serde_json::from_str::<serde_json::Value>(state_json)
        .map(|_| ())
        .map_err(|error| SmartHomeError::Backend(format!("invalid state_json: {error}")))
}

/// Lists homes through the native smart home backend.
pub fn list_smart_home_homes() -> Result<Vec<SmartHome>, SmartHomeError> {
    NativeSmartHomeBackend.homes()
}

/// Writes accessory state through the native smart home backend.
pub fn write_smart_home_state(accessory_id: &str, state_json: &str) -> Result<(), SmartHomeError> {
    NativeSmartHomeBackend.write_state(accessory_id, state_json)
}

/// Commissions an accessory through the native smart home backend.
pub fn commission_smart_home_accessory(payload_json: &str) -> Result<String, SmartHomeError> {
    NativeSmartHomeBackend.commission(payload_json)
}

#[cfg(test)]
mod tests {
    use super::*;

    static HOST_LOCK: RwLock<()> = RwLock::new(());

    struct MockSmartHome {
        written: RwLock<Vec<(String, String)>>,
    }

    impl SmartHomeBackend for MockSmartHome {
        fn homes(&self) -> Result<Vec<SmartHome>, SmartHomeError> {
            Ok(vec![SmartHome {
                id: "home-1".into(),
                name: "Main".into(),
                is_primary: true,
            }])
        }

        fn rooms(&self, home_id: &str) -> Result<Vec<SmartRoom>, SmartHomeError> {
            Ok(vec![SmartRoom {
                id: "room-1".into(),
                home_id: home_id.into(),
                name: "Living Room".into(),
            }])
        }

        fn accessories(&self, room_id: &str) -> Result<Vec<SmartAccessory>, SmartHomeError> {
            Ok(vec![SmartAccessory {
                id: "acc-1".into(),
                name: "Lamp".into(),
                room_id: Some(room_id.into()),
                state_json: r#"{"on":true}"#.into(),
            }])
        }

        fn read_state(&self, _accessory_id: &str) -> Result<String, SmartHomeError> {
            Ok(r#"{"on":true}"#.into())
        }

        fn write_state(&self, accessory_id: &str, state_json: &str) -> Result<(), SmartHomeError> {
            self.written
                .write()
                .unwrap()
                .push((accessory_id.into(), state_json.into()));
            Ok(())
        }

        fn commission(&self, _payload_json: &str) -> Result<String, SmartHomeError> {
            Ok("acc-2".into())
        }
    }

    #[test]
    fn noop_smart_home_backend_reports_unsupported() {
        let backend = NoopSmartHomeBackend;
        assert!(backend.homes().unwrap_err().is_unsupported());
        assert!(backend.rooms("home").unwrap_err().is_unsupported());
        assert!(backend.accessories("room").unwrap_err().is_unsupported());
        assert!(backend.read_state("acc").unwrap_err().is_unsupported());
        assert!(
            backend
                .write_state("acc", "{}")
                .unwrap_err()
                .is_unsupported()
        );
        assert!(backend.commission("{}").unwrap_err().is_unsupported());
        assert!(SmartHomeError::PermissionDenied.is_permission_denied());
        assert!(!SmartHomeError::Backend("x".into()).is_unsupported());
    }

    #[test]
    fn validates_home_room_and_accessory_records() {
        assert!(
            SmartHome {
                id: "h".into(),
                name: "Home".into(),
                is_primary: false
            }
            .is_valid()
        );
        assert!(
            !SmartHome {
                id: " ".into(),
                name: "Home".into(),
                is_primary: true
            }
            .is_valid()
        );
        assert!(
            !SmartRoom {
                id: "r".into(),
                home_id: "".into(),
                name: "Room".into()
            }
            .is_valid()
        );
        assert!(
            SmartAccessory {
                id: "a".into(),
                name: "Lamp".into(),
                room_id: None,
                state_json: "{}".into()
            }
            .is_valid()
        );
    }

    #[test]
    fn host_bridge_forwards_operations_and_clears() {
        let _guard = HOST_LOCK.write().unwrap();
        let mock = Arc::new(MockSmartHome {
            written: RwLock::new(Vec::new()),
        });
        set_smart_home_host_backend(Arc::clone(&mock) as HostSmartHomeBackend);

        let native = NativeSmartHomeBackend;
        assert_eq!(list_smart_home_homes().unwrap()[0].id, "home-1");
        assert_eq!(native.rooms("home-1").unwrap()[0].id, "room-1");
        assert_eq!(native.accessories("room-1").unwrap()[0].id, "acc-1");
        assert_eq!(native.read_state("acc-1").unwrap(), r#"{"on":true}"#);
        write_smart_home_state("acc-1", r#"{"on":false}"#).unwrap();
        assert_eq!(
            mock.written.read().unwrap().as_slice(),
            &[("acc-1".to_string(), r#"{"on":false}"#.to_string())]
        );
        assert_eq!(commission_smart_home_accessory("{}").unwrap(), "acc-2");

        assert!(native.write_state("", "{}").is_err());
        assert!(native.write_state("acc-1", "not json").is_err());
        assert!(native.commission("").is_err());

        clear_smart_home_host_backend();
        assert!(native.homes().unwrap_err().is_unsupported());
    }
}
