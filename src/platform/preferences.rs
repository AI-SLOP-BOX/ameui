//! Lightweight unencrypted key-value preferences contract (#2617).
//!
//! Equivalent to Flutter's `shared_preferences`: `UserDefaults` on Apple
//! platforms, `SharedPreferences` on Android, a JSON file under the OS config
//! directory on desktop, and `localStorage` on Web. Secrets belong in
//! `secure_store`, not here.

#![warn(clippy::unwrap_used)]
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

/// Native preferences backend.
///
/// - iOS: stores values in `NSUserDefaults.standardUserDefaults` under the
///   `ame.prefs.<file_name>.` namespace.
/// - Android: stores the JSON preferences file under the app's private
///   `Context.getFilesDir()` directory.
/// - Other targets: report [`PreferencesError::Unsupported`].
#[derive(Clone, Copy, Debug)]
pub struct NativePreferencesBackend {
    file_name: &'static str,
}

impl NativePreferencesBackend {
    /// Creates a backend scoped to `file_name`.
    #[must_use]
    pub const fn new(file_name: &'static str) -> Self {
        Self { file_name }
    }

    /// Returns the backing file name.
    #[must_use]
    pub const fn file_name(&self) -> &'static str {
        self.file_name
    }
}

impl Default for NativePreferencesBackend {
    fn default() -> Self {
        Self::new("preferences")
    }
}

impl PreferencesBackend for NativePreferencesBackend {
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError> {
        validate_preferences_key(key)?;
        #[cfg(target_os = "ios")]
        {
            ios_defaults::get(self.file_name, key)
        }
        #[cfg(target_os = "android")]
        {
            self.android_file()?.get(key)
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            Err(PreferencesError::Unsupported)
        }
    }

    fn set(&self, key: &str, value: PreferencesValue) -> Result<(), PreferencesError> {
        validate_preferences_key(key)?;
        validate_preferences_value(&value)?;
        #[cfg(target_os = "ios")]
        {
            ios_defaults::set(self.file_name, key, value)
        }
        #[cfg(target_os = "android")]
        {
            self.android_file()?.set(key, value)
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = value;
            Err(PreferencesError::Unsupported)
        }
    }

    fn remove(&self, key: &str) -> Result<bool, PreferencesError> {
        validate_preferences_key(key)?;
        #[cfg(target_os = "ios")]
        {
            ios_defaults::remove(self.file_name, key)
        }
        #[cfg(target_os = "android")]
        {
            self.android_file()?.remove(key)
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            Ok(false)
        }
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        #[cfg(target_os = "ios")]
        {
            ios_defaults::keys(self.file_name)
        }
        #[cfg(target_os = "android")]
        {
            self.android_file()?.keys()
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            Ok(Vec::new())
        }
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        #[cfg(target_os = "ios")]
        {
            ios_defaults::clear(self.file_name)
        }
        #[cfg(target_os = "android")]
        {
            self.android_file()?.clear()
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            Err(PreferencesError::Unsupported)
        }
    }
}

#[cfg(target_os = "android")]
impl NativePreferencesBackend {
    fn android_file(&self) -> Result<FilePreferencesBackend, PreferencesError> {
        let dir = android_files_dir().ok_or_else(|| {
            PreferencesError::Io("Android app files directory is unavailable".to_string())
        })?;
        Ok(FilePreferencesBackend::new(
            dir.join(self.file_name).with_extension("json"),
        ))
    }
}

#[cfg(target_os = "android")]
fn android_files_dir() -> Option<PathBuf> {
    use jni::objects::JString;
    use jni::{Env, jni_sig, jni_str};

    let app = crate::platform::android::android_app()?;
    let (vm, act_ptr) = crate::platform::android::jni_vm_and_activity(app)?;
    vm.attach_current_thread(
        |env: &mut Env<'_>| -> Result<Option<PathBuf>, jni::errors::Error> {
            let result = (|| -> Result<Option<PathBuf>, jni::errors::Error> {
                let activity = crate::platform::android::activity_ref(env, act_ptr);
                let file = env
                    .call_method(
                        &*activity,
                        jni_str!("getFilesDir"),
                        jni_sig!("()Ljava/io/File;"),
                        &[],
                    )?
                    .l()?;
                if file.is_null() {
                    return Ok(None);
                }
                let path = env
                    .call_method(
                        &file,
                        jni_str!("getAbsolutePath"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                if path.is_null() {
                    return Ok(None);
                }
                let path = JString::cast_local(env, path)?.try_to_string(env)?;
                Ok(Some(PathBuf::from(path)))
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        },
    )
    .ok()
    .flatten()
}

#[cfg(target_os = "ios")]
mod ios_defaults {
    use super::*;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSNumber, NSString, NSUserDefaults};

    fn prefix(file_name: &str) -> String {
        format!("ame.prefs.{file_name}.")
    }

    fn ns_key(file_name: &str, key: &str) -> Retained<NSString> {
        NSString::from_str(&format!("{}{key}", prefix(file_name)))
    }

    fn decode(obj: Retained<AnyObject>) -> Option<PreferencesValue> {
        match obj.downcast::<NSNumber>() {
            Ok(number) => {
                // SAFETY: `objCType` returns a NUL-terminated C string owned by the NSNumber.
                let encoding = unsafe { *number.objCType().as_ptr() } as u8;
                Some(match encoding {
                    b'c' | b'B' => PreferencesValue::Bool(number.boolValue()),
                    b'd' | b'f' => PreferencesValue::F64(number.doubleValue()),
                    _ => PreferencesValue::I64(number.longLongValue()),
                })
            }
            Err(obj) => match obj.downcast::<NSString>() {
                Ok(text) => Some(PreferencesValue::String(text.to_string())),
                Err(obj) => {
                    let array = obj.downcast::<NSArray>().ok()?;
                    let mut values = Vec::new();
                    for item in array.iter() {
                        values.push(item.downcast_ref::<NSString>()?.to_string());
                    }
                    Some(PreferencesValue::StringList(values))
                }
            },
        }
    }

    pub(super) fn get(
        file_name: &str,
        key: &str,
    ) -> Result<Option<PreferencesValue>, PreferencesError> {
        let defaults = NSUserDefaults::standardUserDefaults();
        let ns_key = ns_key(file_name, key);
        Ok(defaults.objectForKey(&ns_key).and_then(decode))
    }

    pub(super) fn set(
        file_name: &str,
        key: &str,
        value: PreferencesValue,
    ) -> Result<(), PreferencesError> {
        validate_preferences_value(&value)?;
        let defaults = NSUserDefaults::standardUserDefaults();
        let ns_key = ns_key(file_name, key);
        match value {
            PreferencesValue::Bool(value) => defaults.setBool_forKey(value, &ns_key),
            PreferencesValue::I64(value) => {
                let object = NSNumber::numberWithLongLong(value);
                // SAFETY: NSNumber is an Objective-C object and the cast preserves the object.
                let object = unsafe { Retained::cast_unchecked::<AnyObject>(object) };
                // SAFETY: the key is an NSString and the value is an NSNumber.
                unsafe { defaults.setObject_forKey(Some(&*object), &ns_key) };
            }
            PreferencesValue::F64(value) => {
                let object = NSNumber::numberWithDouble(value);
                // SAFETY: NSNumber is an Objective-C object and the cast preserves the object.
                let object = unsafe { Retained::cast_unchecked::<AnyObject>(object) };
                // SAFETY: the key is an NSString and the value is an NSNumber.
                unsafe { defaults.setObject_forKey(Some(&*object), &ns_key) };
            }
            PreferencesValue::String(value) => {
                let object = NSString::from_str(&value);
                // SAFETY: NSString is an Objective-C object and the cast preserves the object.
                let object = unsafe { Retained::cast_unchecked::<AnyObject>(object) };
                // SAFETY: the key is an NSString and the value is an NSString.
                unsafe { defaults.setObject_forKey(Some(&*object), &ns_key) };
            }
            PreferencesValue::StringList(values) => {
                let items: Vec<Retained<NSString>> =
                    values.iter().map(|item| NSString::from_str(item)).collect();
                let object = NSArray::from_retained_slice(&items);
                // SAFETY: NSArray is an Objective-C object and the cast preserves the object.
                let object = unsafe { Retained::cast_unchecked::<AnyObject>(object) };
                // SAFETY: the key is an NSString and the value is an NSArray of NSString.
                unsafe { defaults.setObject_forKey(Some(&*object), &ns_key) };
            }
        }
        Ok(())
    }

    pub(super) fn remove(file_name: &str, key: &str) -> Result<bool, PreferencesError> {
        let defaults = NSUserDefaults::standardUserDefaults();
        let ns_key = ns_key(file_name, key);
        let existed = defaults.objectForKey(&ns_key).is_some();
        if existed {
            defaults.removeObjectForKey(&ns_key);
        }
        Ok(existed)
    }

    pub(super) fn keys(file_name: &str) -> Result<Vec<String>, PreferencesError> {
        let defaults = NSUserDefaults::standardUserDefaults();
        let prefix = prefix(file_name);
        let dictionary = defaults.dictionaryRepresentation();
        let mut keys: Vec<String> = dictionary
            .keys()
            .filter_map(|key| key.to_string().strip_prefix(&prefix).map(str::to_owned))
            .filter(|key| validate_preferences_key(key).is_ok())
            .collect();
        keys.sort();
        keys.dedup();
        Ok(keys)
    }

    pub(super) fn clear(file_name: &str) -> Result<(), PreferencesError> {
        let defaults = NSUserDefaults::standardUserDefaults();
        let prefix = prefix(file_name);
        let dictionary = defaults.dictionaryRepresentation();
        let full_keys: Vec<Retained<NSString>> = dictionary
            .keys()
            .filter_map(|key| {
                let text = key.to_string();
                text.starts_with(&prefix).then(|| NSString::from_str(&text))
            })
            .collect();
        for key in full_keys {
            defaults.removeObjectForKey(&key);
        }
        Ok(())
    }
}

/// Returns the native preferences backend for `file_name`.
#[must_use]
pub fn native_preferences_backend(file_name: &'static str) -> NativePreferencesBackend {
    NativePreferencesBackend::new(file_name)
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
