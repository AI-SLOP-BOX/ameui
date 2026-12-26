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
pub trait HomeWidgetBridge {
    /// Stores a UTF-8 snapshot value under `key` in the shared widget container.
    fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError>;

    /// Reads a previously stored UTF-8 snapshot value for `key`.
    fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError>;

    /// Removes `key` from the shared widget container.
    fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError>;

    /// Requests the OS to reload widget timelines (all widgets when `None`).
    fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError>;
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
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct MemoryWidgetBridge {
        store: RefCell<BTreeMap<String, String>>,
        reloads: RefCell<Vec<Option<String>>>,
    }

    impl HomeWidgetBridge for MemoryWidgetBridge {
        fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError> {
            self.store
                .borrow_mut()
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError> {
            Ok(self.store.borrow().get(key).cloned())
        }

        fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError> {
            self.store.borrow_mut().remove(key);
            Ok(())
        }

        fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError> {
            self.reloads
                .borrow_mut()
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
            mem.reloads.borrow().as_slice(),
            &[Some("WeatherWidget".to_owned())]
        );
        mem.remove_value("headline").unwrap();
        assert_eq!(mem.get_value("headline").unwrap(), None);
    }
}
