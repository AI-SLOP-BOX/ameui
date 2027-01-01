//! Lightweight unencrypted key-value preferences contract (#2617).
//!
//! Equivalent to Flutter's `shared_preferences`: `UserDefaults` on Apple
//! platforms, `SharedPreferences` on Android, a JSON file under the OS config
//! directory on desktop, and `localStorage` on Web. Secrets belong in
//! `secure_store`, not here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Maximum accepted preference key length, in bytes.
pub const MAX_PREFERENCES_KEY_LEN: usize = 128;

/// Maximum accepted preference file size, in bytes.
pub const MAX_PREFERENCES_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// A supported preference value.
#[derive(Clone, Debug, PartialEq)]
pub enum PreferencesValue {
    Bool(bool),
    I64(i64),
    F64(f64),
    String(String),
    StringList(Vec<String>),
}

impl PreferencesValue {
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I64(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::F64(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_string_list(&self) -> Option<&[String]> {
        match self {
            Self::StringList(value) => Some(value),
            _ => None,
        }
    }
}

/// Errors returned by preference backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreferencesError {
    InvalidKey(String),
    InvalidValue(String),
    Unsupported,
    Io(String),
    Corrupt(String),
}

impl std::fmt::Display for PreferencesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidKey(reason) => write!(f, "invalid preference key: {reason}"),
            Self::InvalidValue(reason) => write!(f, "invalid preference value: {reason}"),
            Self::Unsupported => f.write_str("preferences backend is unsupported on this host"),
            Self::Io(reason) => write!(f, "preferences storage error: {reason}"),
            Self::Corrupt(reason) => write!(f, "preferences store is corrupt: {reason}"),
        }
    }
}

impl std::error::Error for PreferencesError {}

/// Validates a preference value that a serializing backend must be able to
/// round-trip. JSON has no representation for NaN or infinity, so accepting
/// them would silently write `null` (corrupting the whole preferences file on
/// the next load).
pub(crate) fn validate_preferences_value(value: &PreferencesValue) -> Result<(), PreferencesError> {
    if let PreferencesValue::F64(v) = value
        && !v.is_finite()
    {
        return Err(PreferencesError::InvalidValue(
            "float must be finite".to_string(),
        ));
    }
    Ok(())
}

/// Validates a preference key: non-empty, bounded, and free of control chars.
pub fn validate_preferences_key(key: &str) -> Result<(), PreferencesError> {
    if key.trim().is_empty() {
        return Err(PreferencesError::InvalidKey(
            "key must not be empty".to_string(),
        ));
    }
    if key.len() > MAX_PREFERENCES_KEY_LEN {
        return Err(PreferencesError::InvalidKey(format!(
            "key exceeds {MAX_PREFERENCES_KEY_LEN} bytes"
        )));
    }
    if key.chars().any(char::is_control) {
        return Err(PreferencesError::InvalidKey(
            "key must not contain control characters".to_string(),
        ));
    }
    Ok(())
}

/// Platform preference storage backend.
pub trait PreferencesBackend: Send + Sync {
    /// Reads the value stored under `key`.
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError>;
    /// Stores `value` under `key`.
    fn set(&self, key: &str, value: PreferencesValue) -> Result<(), PreferencesError>;
    /// Removes `key` and returns whether it existed.
    fn remove(&self, key: &str) -> Result<bool, PreferencesError>;
    /// Lists all stored keys in sorted order.
    fn keys(&self) -> Result<Vec<String>, PreferencesError>;
    /// Removes every stored value.
    fn clear(&self) -> Result<(), PreferencesError>;
}

/// Default backend when no host adapter is available. Reads succeed with
/// `None`, writes fail with [`PreferencesError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPreferencesBackend;

impl PreferencesBackend for NoopPreferencesBackend {
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError> {
        validate_preferences_key(key)?;
        Ok(None)
    }

    fn set(&self, key: &str, _value: PreferencesValue) -> Result<(), PreferencesError> {
        validate_preferences_key(key)?;
        Err(PreferencesError::Unsupported)
    }

    fn remove(&self, key: &str) -> Result<bool, PreferencesError> {
        validate_preferences_key(key)?;
        Ok(false)
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        Ok(Vec::new())
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        Err(PreferencesError::Unsupported)
    }
}

/// In-memory backend used for tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct MemoryPreferencesBackend {
    values: std::sync::Mutex<BTreeMap<String, PreferencesValue>>,
}

impl MemoryPreferencesBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl PreferencesBackend for MemoryPreferencesBackend {
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError> {
        validate_preferences_key(key)?;
        let map = self
            .values
            .lock()
            .map_err(|_| PreferencesError::Io("preferences lock poisoned".to_string()))?;
        Ok(map.get(key).cloned())
    }

    fn set(&self, key: &str, value: PreferencesValue) -> Result<(), PreferencesError> {
        validate_preferences_key(key)?;
        validate_preferences_value(&value)?;
        self.values
            .lock()
            .map_err(|_| PreferencesError::Io("preferences lock poisoned".to_string()))?
            .insert(key.to_string(), value);
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<bool, PreferencesError> {
        validate_preferences_key(key)?;
        Ok(self
            .values
            .lock()
            .map_err(|_| PreferencesError::Io("preferences lock poisoned".to_string()))?
            .remove(key)
            .is_some())
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        Ok(self
            .values
            .lock()
            .map_err(|_| PreferencesError::Io("preferences lock poisoned".to_string()))?
            .keys()
            .cloned()
            .collect())
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        self.values
            .lock()
            .map_err(|_| PreferencesError::Io("preferences lock poisoned".to_string()))?
            .clear();
        Ok(())
    }
}

fn value_to_json(value: &PreferencesValue) -> serde_json::Value {
    match value {
        PreferencesValue::Bool(v) => serde_json::json!({ "t": "b", "v": v }),
        PreferencesValue::I64(v) => serde_json::json!({ "t": "i", "v": v }),
        PreferencesValue::F64(v) => serde_json::json!({ "t": "f", "v": v }),
        PreferencesValue::String(v) => serde_json::json!({ "t": "s", "v": v }),
        PreferencesValue::StringList(v) => serde_json::json!({ "t": "l", "v": v }),
    }
}

fn value_from_json(value: &serde_json::Value) -> Option<PreferencesValue> {
    let tag = value.get("t")?.as_str()?;
    let payload = value.get("v")?;
    match tag {
        "b" => payload.as_bool().map(PreferencesValue::Bool),
        "i" => payload.as_i64().map(PreferencesValue::I64),
        "f" => payload.as_f64().map(PreferencesValue::F64),
        "s" => payload
            .as_str()
            .map(|s| PreferencesValue::String(s.to_string())),
        "l" => payload.as_array().and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .map(PreferencesValue::StringList)
        }),
        _ => None,
    }
}

/// Desktop file-backed backend storing preferences as JSON and writing updates
/// atomically (write temp file in the same directory, then rename).
#[derive(Clone, Debug)]
pub struct FilePreferencesBackend {
    path: PathBuf,
}

impl FilePreferencesBackend {
    /// Creates a backend rooted at `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Uses the OS configuration directory (`config_dir/<file_name>`).
    #[must_use]
    pub fn in_config_dir(file_name: &str) -> Option<Self> {
        crate::platform::os_dirs::app_config_dir()
            .map(|dir| Self::new(dir.join(file_name).with_extension("json")))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_map(&self) -> Result<BTreeMap<String, PreferencesValue>, PreferencesError> {
        let bytes = match crate::atomic_file::read_file_bounded(
            &self.path,
            MAX_PREFERENCES_FILE_BYTES as usize,
        ) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                return Err(PreferencesError::Corrupt(
                    "preferences file exceeds size limit".to_string(),
                ));
            }
            Err(err) => return Err(PreferencesError::Io(err.kind().to_string())),
        };
        let text = String::from_utf8(bytes).map_err(|_| {
            PreferencesError::Corrupt("preferences file is not valid UTF-8".to_string())
        })?;
        let root: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| PreferencesError::Corrupt("invalid JSON".to_string()))?;
        let Some(object) = root.as_object() else {
            return Err(PreferencesError::Corrupt(
                "preferences root must be an object".to_string(),
            ));
        };
        let mut map = BTreeMap::new();
        for (key, value) in object {
            validate_preferences_key(key)?;
            let parsed = value_from_json(value)
                .ok_or_else(|| PreferencesError::Corrupt("unknown value encoding".to_string()))?;
            map.insert(key.clone(), parsed);
        }
        Ok(map)
    }

    fn write_map(&self, map: &BTreeMap<String, PreferencesValue>) -> Result<(), PreferencesError> {
        let mut object = serde_json::Map::new();
        for (key, value) in map {
            validate_preferences_value(value)?;
            object.insert(key.clone(), value_to_json(value));
        }
        let text = serde_json::to_string_pretty(&serde_json::Value::Object(object))
            .map_err(|err| PreferencesError::Io(err.to_string()))?;
        if text.len() as u64 > MAX_PREFERENCES_FILE_BYTES {
            return Err(PreferencesError::Io(
                "preferences data exceeds size limit".to_string(),
            ));
        }
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|err| PreferencesError::Io(err.kind().to_string()))?;
        crate::atomic_file::write_file_atomic(&self.path, text.as_bytes())
            .map_err(|err| PreferencesError::Io(err.kind().to_string()))
    }
}

impl PreferencesBackend for FilePreferencesBackend {
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError> {
        validate_preferences_key(key)?;
        Ok(self.read_map()?.get(key).cloned())
    }

    fn set(&self, key: &str, value: PreferencesValue) -> Result<(), PreferencesError> {
        validate_preferences_key(key)?;
        validate_preferences_value(&value)?;
        let mut map = self.read_map()?;
        map.insert(key.to_string(), value);
        self.write_map(&map)
    }

    fn remove(&self, key: &str) -> Result<bool, PreferencesError> {
        validate_preferences_key(key)?;
        let mut map = self.read_map()?;
        let removed = map.remove(key).is_some();
        if removed {
            self.write_map(&map)?;
        }
        Ok(removed)
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        Ok(self.read_map()?.into_keys().collect())
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        self.write_map(&BTreeMap::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_keys() {
        assert!(validate_preferences_key("theme").is_ok());
        assert!(validate_preferences_key("").is_err());
        assert!(validate_preferences_key("   ").is_err());
        assert!(validate_preferences_key("bad\nkey").is_err());
        assert!(validate_preferences_key(&"k".repeat(MAX_PREFERENCES_KEY_LEN + 1)).is_err());
    }

    #[test]
    fn memory_backend_roundtrip_and_types() {
        let backend = MemoryPreferencesBackend::new();
        assert_eq!(backend.get("missing").unwrap(), None);
        backend.set("dark", PreferencesValue::Bool(true)).unwrap();
        backend.set("count", PreferencesValue::I64(-4)).unwrap();
        backend.set("scale", PreferencesValue::F64(1.25)).unwrap();
        backend
            .set("name", PreferencesValue::String("ame".into()))
            .unwrap();
        backend
            .set(
                "tags",
                PreferencesValue::StringList(vec!["a".into(), "b".into()]),
            )
            .unwrap();
        assert_eq!(
            backend
                .get("dark")
                .unwrap()
                .as_ref()
                .and_then(PreferencesValue::as_bool),
            Some(true)
        );
        assert_eq!(
            backend
                .get("tags")
                .unwrap()
                .as_ref()
                .and_then(PreferencesValue::as_string_list)
                .map(<[String]>::len),
            Some(2)
        );
        assert_eq!(
            backend.keys().unwrap(),
            vec!["count", "dark", "name", "scale", "tags"]
        );
        assert!(backend.remove("dark").unwrap());
        assert!(!backend.remove("dark").unwrap());
        backend.clear().unwrap();
        assert!(backend.keys().unwrap().is_empty());
    }

    #[test]
    fn noop_backend_is_read_empty_write_unsupported() {
        let backend = NoopPreferencesBackend;
        assert_eq!(backend.get("k").unwrap(), None);
        assert_eq!(
            backend.set("k", PreferencesValue::Bool(true)),
            Err(PreferencesError::Unsupported)
        );
        assert_eq!(backend.remove("k"), Ok(false));
        assert_eq!(
            backend.set("bad\nkey", PreferencesValue::Bool(true)),
            Err(PreferencesError::InvalidKey(
                "key must not contain control characters".to_string()
            ))
        );
    }

    #[test]
    fn file_backend_persists_all_types_across_instances() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-preferences-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("prefs.json");
        let backend = FilePreferencesBackend::new(&path);
        assert_eq!(backend.get("nope").unwrap(), None);
        backend.set("flag", PreferencesValue::Bool(false)).unwrap();
        backend.set("i", PreferencesValue::I64(42)).unwrap();
        backend.set("f", PreferencesValue::F64(0.5)).unwrap();
        backend
            .set("s", PreferencesValue::String("hello".into()))
            .unwrap();
        backend
            .set(
                "l",
                PreferencesValue::StringList(vec!["x".into(), "y".into()]),
            )
            .unwrap();

        let reopened = FilePreferencesBackend::new(&path);
        assert_eq!(
            reopened.get("flag").unwrap(),
            Some(PreferencesValue::Bool(false))
        );
        assert_eq!(reopened.get("i").unwrap(), Some(PreferencesValue::I64(42)));
        assert_eq!(reopened.get("f").unwrap(), Some(PreferencesValue::F64(0.5)));
        assert_eq!(
            reopened.get("s").unwrap(),
            Some(PreferencesValue::String("hello".into()))
        );
        assert_eq!(
            reopened.get("l").unwrap(),
            Some(PreferencesValue::StringList(vec!["x".into(), "y".into()]))
        );
        assert!(reopened.remove("i").unwrap());
        assert_eq!(reopened.get("i").unwrap(), None);
        let listing = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(listing, 1, "atomic write must not leave temp files behind");
        reopened.clear().unwrap();
        assert!(reopened.keys().unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_backend_rejects_corrupt_json() {
        let dir =
            std::env::temp_dir().join(format!("ameui-preferences-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prefs.json");
        std::fs::write(&path, "{ not json").unwrap();
        let backend = FilePreferencesBackend::new(&path);
        assert!(matches!(
            backend.get("k"),
            Err(PreferencesError::Corrupt(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_backend_rejects_non_finite_float_without_corrupting_store() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-preferences-nonfinite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("prefs.json");
        let backend = FilePreferencesBackend::new(&path);
        backend
            .set("theme", PreferencesValue::String("dark".into()))
            .unwrap();

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f32::NAN as f64] {
            assert!(matches!(
                backend.set("scale", PreferencesValue::F64(bad)),
                Err(PreferencesError::InvalidValue(_))
            ));
        }
        // The rejected write left the store intact and readable.
        backend.set("scale", PreferencesValue::F64(1.25)).unwrap();
        let reopened = FilePreferencesBackend::new(&path);
        assert_eq!(
            reopened.get("theme").unwrap(),
            Some(PreferencesValue::String("dark".into()))
        );
        assert_eq!(
            reopened.get("scale").unwrap(),
            Some(PreferencesValue::F64(1.25))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_backend_rejects_oversized_file_and_symlink() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-preferences-bounds-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prefs.json");
        std::fs::write(&path, vec![b' '; MAX_PREFERENCES_FILE_BYTES as usize + 1]).unwrap();
        let backend = FilePreferencesBackend::new(&path);
        assert!(matches!(
            backend.get("k"),
            Err(PreferencesError::Corrupt(_))
        ));

        #[cfg(unix)]
        {
            let real = dir.join("real.json");
            std::fs::write(&real, r#"{"k":{"t":"b","v":true}}"#).unwrap();
            let link = dir.join("link.json");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            let symlinked = FilePreferencesBackend::new(&link);
            assert!(symlinked.get("k").is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_get_reports_poisoned_lock_as_io_error() {
        let backend = MemoryPreferencesBackend::new();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = backend.values.lock().unwrap();
            panic!("poison preferences lock");
        }));
        assert!(matches!(
            backend.get("theme"),
            Err(PreferencesError::Io(_))
        ));
    }
}
