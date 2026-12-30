//! Opt-in mobile home-screen widget data bridge (`WidgetKit` / `AppWidget`).
//!
//! Provides a key-value snapshot store contract (App Group `UserDefaults` /
//! Android `SharedPreferences`) and timeline reload trigger.

/// Errors returned by a home-screen widget data bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeWidgetError {
    /// Home-screen widgets are unavailable on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl HomeWidgetError {
    /// Returns `true` when home-screen widgets are unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host bridge contract for sharing snapshot data with home-screen widgets.
pub trait HomeWidgetBridge: Send + Sync {
    /// Stores a UTF-8 snapshot value under `key` in the shared widget container.
    fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError>;

    /// Reads a previously stored UTF-8 snapshot value for `key`.
    fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError>;

    /// Removes `key` from the shared widget container.
    fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError>;

    /// Requests the OS to reload widget timelines (all widgets when `None`).
    fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError>;
}

type HostHomeWidgetBridge = std::sync::Arc<dyn HomeWidgetBridge>;

static HOST_HOME_WIDGET_BRIDGE: std::sync::OnceLock<
    std::sync::Mutex<Option<HostHomeWidgetBridge>>,
> = std::sync::OnceLock::new();

fn host_home_widget_slot() -> &'static std::sync::Mutex<Option<HostHomeWidgetBridge>> {
    HOST_HOME_WIDGET_BRIDGE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host home-screen widget bridge (for example an
/// Android `AppWidgetManager` / `SharedPreferences` or iOS `WidgetKit` /
/// App Group `UserDefaults` shim). Registering `None` clears the host bridge,
/// causing [`NativeHomeWidgetBridge`] to return
/// [`HomeWidgetError::Unsupported`].
pub fn register_host_home_widget_bridge(bridge: Option<std::sync::Arc<dyn HomeWidgetBridge>>) {
    if let Ok(mut slot) = host_home_widget_slot().lock() {
        *slot = bridge;
    }
}

/// Native home-widget bridge that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards snapshot reads, writes, removals, and
///   reload requests.
/// - No adapter registered: returns explicit [`HomeWidgetError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeHomeWidgetBridge;

impl HomeWidgetBridge for NativeHomeWidgetBridge {
    fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError> {
        let Ok(slot) = host_home_widget_slot().lock() else {
            return Err(HomeWidgetError::Unsupported);
        };
        match slot.as_ref() {
            Some(bridge) => bridge.set_value(key, value),
            None => Err(HomeWidgetError::Unsupported),
        }
    }

    fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError> {
        let Ok(slot) = host_home_widget_slot().lock() else {
            return Err(HomeWidgetError::Unsupported);
        };
        match slot.as_ref() {
            Some(bridge) => bridge.get_value(key),
            None => Err(HomeWidgetError::Unsupported),
        }
    }

    fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError> {
        let Ok(slot) = host_home_widget_slot().lock() else {
            return Err(HomeWidgetError::Unsupported);
        };
        match slot.as_ref() {
            Some(bridge) => bridge.remove_value(key),
            None => Err(HomeWidgetError::Unsupported),
        }
    }

    fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError> {
        let Ok(slot) = host_home_widget_slot().lock() else {
            return Err(HomeWidgetError::Unsupported);
        };
        match slot.as_ref() {
            Some(bridge) => bridge.reload(widget_kind),
            None => Err(HomeWidgetError::Unsupported),
        }
    }
}

/// Stores a snapshot value and immediately requests a widget timeline reload.
pub fn set_and_reload(
    bridge: &dyn HomeWidgetBridge,
    key: &str,
    value: &str,
    widget_kind: Option<&str>,
) -> Result<(), HomeWidgetError> {
    bridge.set_value(key, value)?;
    bridge.reload(widget_kind)
}

/// Default no-op bridge for platforms without home-screen widget support.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHomeWidgetBridge;

impl HomeWidgetBridge for NoopHomeWidgetBridge {
    fn set_value(&self, _key: &str, _value: &str) -> Result<(), HomeWidgetError> {
        Err(HomeWidgetError::Unsupported)
    }

    fn get_value(&self, _key: &str) -> Result<Option<String>, HomeWidgetError> {
        Err(HomeWidgetError::Unsupported)
    }

    fn remove_value(&self, _key: &str) -> Result<(), HomeWidgetError> {
        Err(HomeWidgetError::Unsupported)
    }

    fn reload(&self, _widget_kind: Option<&str>) -> Result<(), HomeWidgetError> {
        Err(HomeWidgetError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryWidgetBridge {
        store: Mutex<BTreeMap<String, String>>,
        reloads: Mutex<Vec<Option<String>>>,
    }

    impl HomeWidgetBridge for MemoryWidgetBridge {
        fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError> {
            self.store
                .lock()
                .unwrap()
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError> {
            Ok(self.store.lock().unwrap().get(key).cloned())
        }

        fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError> {
            self.store.lock().unwrap().remove(key);
            Ok(())
        }

        fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError> {
            self.reloads
                .lock()
                .unwrap()
                .push(widget_kind.map(str::to_owned));
            Ok(())
        }
    }

    #[test]
    fn stores_reads_removes_and_reloads_widget_snapshot() {
        let noop = NoopHomeWidgetBridge;
        assert!(noop.set_value("k", "v").unwrap_err().is_unsupported());

        let mem = MemoryWidgetBridge::default();
        set_and_reload(&mem, "headline", "Sunny", Some("WeatherWidget")).unwrap();
        assert_eq!(mem.get_value("headline").unwrap(), Some("Sunny".to_owned()));
        assert_eq!(
            mem.reloads.lock().unwrap().as_slice(),
            &[Some("WeatherWidget".to_owned())]
        );
        mem.remove_value("headline").unwrap();
        assert_eq!(mem.get_value("headline").unwrap(), None);
    }
}
