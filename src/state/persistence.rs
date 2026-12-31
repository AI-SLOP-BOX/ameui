//! JSON-backed app state with atomic local-file replacement.

use super::{State, StateContext};
use serde::{Serialize, de::DeserializeOwned};

/// Upper bound for one persisted state JSON file. State files hold small UI
/// values, so a larger payload is treated as corrupt/hostile input instead of
/// being loaded monolithically into memory.
const MAX_PERSISTED_STATE_BYTES: usize = 4 * 1024 * 1024;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PersistentStateErrorKind {
    Corrupt,
    UnsupportedVersion,
    Other,
}

/// Error loading, encoding, or saving a persisted state value.
#[derive(Debug)]
pub struct PersistentStateError {
    message: String,
    kind: PersistentStateErrorKind,
}

impl PersistentStateError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: PersistentStateErrorKind::Other,
        }
    }

    fn corrupt(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: PersistentStateErrorKind::Corrupt,
        }
    }

    fn unsupported_version(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: PersistentStateErrorKind::UnsupportedVersion,
        }
    }

    fn is_corrupt(&self) -> bool {
        self.kind == PersistentStateErrorKind::Corrupt
    }
}

impl std::fmt::Display for PersistentStateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PersistentStateError {}

/// A namespaced set of persisted values associated with one application ID.
#[derive(Clone)]
pub struct PersistentStateContext {
    state_context: StateContext,
    directory: PathBuf,
}

impl PersistentStateContext {
    /// Creates a context rooted at the platform configuration directory
    /// for `app_id` (macOS Application Support, Windows APPDATA, or
    /// Linux XDG_CONFIG_HOME / ~/.config). The directory is created on first save.
    pub fn new(state_context: StateContext, app_id: &str) -> Result<Self, PersistentStateError> {
        validate_component("application ID", app_id)?;
        let base = config_directory()?;
        Ok(Self {
            state_context,
            directory: base.join(app_id),
        })
    }

    #[cfg(test)]
    fn at_directory(state_context: StateContext, directory: PathBuf) -> Self {
        Self {
            state_context,
            directory,
        }
    }

    /// Load a JSON value or use `default` on first launch. Values are written
    /// atomically whenever `set` or `update` changes them.
    pub fn path_for(&self, key: &str) -> Result<PathBuf, PersistentStateError> {
        validate_component("state key", key)?;
        Ok(self.directory.join(format!("{key}.json")))
    }

    pub fn persisted_state<T>(
        &self,
        key: &str,
        default: T,
    ) -> Result<PersistentState<T>, PersistentStateError>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
    {
        self.persisted_state_versioned(key, 1, default, |_ver, val| {
            serde_json::from_value(val).map_err(|error| {
                PersistentStateError::corrupt(format!("invalid persisted JSON: {error}"))
            })
        })
    }

    pub fn persisted_state_recovering<T>(
        &self,
        key: &str,
        default: T,
    ) -> Result<PersistentState<T>, PersistentStateError>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
    {
        match self.persisted_state(key, default.clone()) {
            Ok(state) => Ok(state),
            Err(error) if error.is_corrupt() => {
                let path = self.path_for(key)?;
                // Only isolate regular files: transient I/O errors and state
                // written by newer versions must propagate rather than be
                // discarded as corruption.
                if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_file())
                {
                    return Err(error);
                }
                let _ = quarantine_corrupt_file(&path);
                Ok(PersistentState {
                    state: self.state_context.state(default),
                    path,
                    version: 1,
                })
            }
            Err(error) => Err(error),
        }
    }

    pub fn persisted_state_versioned<T, F>(
        &self,
        key: &str,
        current_version: u32,
        default: T,
        mut migrate: F,
    ) -> Result<PersistentState<T>, PersistentStateError>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
        F: FnMut(u32, serde_json::Value) -> Result<T, PersistentStateError>,
    {
        let path = self.path_for(key)?;
        let (value, migrated) = match crate::atomic_file::read_file_bounded(
            &path,
            MAX_PERSISTED_STATE_BYTES,
        ) {
            Ok(bytes) => {
                let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
                    PersistentStateError::corrupt(format!(
                        "{}: invalid persisted JSON: {error}",
                        path.display()
                    ))
                })?;
                if let Some(obj) = raw.as_object()
                    && obj.len() == 2
                    && let (Some(ver), Some(data)) =
                        (obj.get("version").and_then(|v| v.as_u64()), obj.get("data"))
                {
                    let version = u32::try_from(ver).map_err(|_| {
                        PersistentStateError::corrupt(format!(
                            "{}: persisted state version {ver} is out of range",
                            path.display()
                        ))
                    })?;
                    if version > current_version {
                        return Err(PersistentStateError::unsupported_version(format!(
                            "{}: persisted state version {version} is newer than supported version {current_version}",
                            path.display()
                        )));
                    }
                    let value = if version < current_version {
                        migrate(version, data.clone())?
                    } else {
                        serde_json::from_value::<T>(data.clone()).map_err(|error| {
                            PersistentStateError::corrupt(format!(
                                "{}: invalid persisted JSON: {error}",
                                path.display()
                            ))
                        })?
                    };
                    (value, version < current_version)
                } else {
                    let value = serde_json::from_value::<T>(raw).map_err(|error| {
                        PersistentStateError::corrupt(format!(
                            "{}: invalid persisted JSON: {error}",
                            path.display()
                        ))
                    })?;
                    (value, false)
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (default, false),
            Err(error) => {
                let message = format!("{}: {error}", path.display());
                return Err(if error.kind() == std::io::ErrorKind::InvalidData {
                    PersistentStateError::corrupt(message)
                } else {
                    PersistentStateError::new(message)
                });
            }
        };
        if migrated {
            write_json_atomically_versioned(&path, current_version, &value)?;
        }
        Ok(PersistentState {
            state: self.state_context.state(value),
            path,
            version: current_version,
        })
    }
}

#[derive(serde::Serialize)]
struct StateEnvelope<'a, T: ?Sized> {
    version: u32,
    data: &'a T,
}

fn quarantine_corrupt_file(path: &Path) -> std::io::Result<PathBuf> {
    let seq = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let backup = path.with_file_name(format!("{name}.corrupt-{}-{seq}", std::process::id()));
    fs::rename(path, &backup)?;
    Ok(backup)
}

/// A normal reactive Ame state value that saves its JSON representation after
/// each successful change.
pub struct PersistentState<T> {
    state: State<T>,
    path: PathBuf,
    version: u32,
}

impl<T> Clone for PersistentState<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            path: self.path.clone(),
            version: self.version,
        }
    }
}

impl<T> PersistentState<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
{
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reset(&self, default: T) -> Result<(), PersistentStateError> {
        self.set(default)
    }

    pub fn get(&self) -> T {
        self.state.get()
    }

    /// Save the value before publishing it to the reactive state cell.
    pub fn set(&self, value: T) -> Result<(), PersistentStateError> {
        let mut current = self
            .state
            .value
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if *current == value {
            return Ok(());
        }
        write_json_atomically_versioned(&self.path, self.version, &value)?;
        *current = value;
        drop(current);
        self.state
            .invalidator
            .notify(self.state.id, self.state.dependency_tracked);
        Ok(())
    }

    /// Apply an update, persist it, then notify dependent views. On write
    /// failure the in-memory value remains unchanged.
    pub fn update(&self, update: impl FnOnce(&mut T)) -> Result<bool, PersistentStateError> {
        let mut current = self
            .state
            .value
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let mut next = current.clone();
        update(&mut next);
        if *current == next {
            return Ok(false);
        }
        write_json_atomically_versioned(&self.path, self.version, &next)?;
        *current = next;
        drop(current);
        self.state
            .invalidator
            .notify(self.state.id, self.state.dependency_tracked);
        Ok(true)
    }

    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        self.state.with(read)
    }
}

fn validate_component(label: &str, value: &str) -> Result<(), PersistentStateError> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(PersistentStateError::new(format!(
            "{label} must contain only ASCII letters, digits, dot, underscore, or hyphen"
        )));
    }
    Ok(())
}

fn config_directory() -> Result<PathBuf, PersistentStateError> {
    #[cfg(target_os = "macos")]
    let directory = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join("Library/Application Support"));
    #[cfg(target_os = "windows")]
    let directory = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let directory = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let directory: Option<PathBuf> = None;

    directory.ok_or_else(|| {
        PersistentStateError::new("could not locate the user's application configuration directory")
    })
}

fn write_json_atomically_versioned<T: Serialize>(
    path: &Path,
    version: u32,
    value: &T,
) -> Result<(), PersistentStateError> {
    let envelope = StateEnvelope {
        version,
        data: value,
    };
    let bytes = crate::persist::encode(&envelope).map_err(|error| {
        PersistentStateError::new(format!("could not encode persisted state: {error}"))
    })?;
    let parent = path
        .parent()
        .ok_or_else(|| PersistentStateError::new("persisted state path has no parent directory"))?;
    fs::create_dir_all(parent)
        .map_err(|error| PersistentStateError::new(format!("{}: {error}", parent.display())))?;
    crate::atomic_file::write_file_atomic(path, &bytes)
        .map_err(|error| PersistentStateError::new(format!("{}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_PERSISTED_STATE_BYTES, Ordering, PersistentStateContext, StateContext, TEMP_FILE_ID, fs,
    };
    use std::path::PathBuf;

    fn temp_directory() -> PathBuf {
        std::env::temp_dir().join(format!(
            "ame-persistent-state-{}-{}",
            std::process::id(),
            TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn persisted_state_loads_defaults_and_reopens_saved_values() {
        let directory = temp_directory();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        let state = context
            .persisted_state("workspace", vec!["home".to_owned()])
            .unwrap();
        assert_eq!(state.get(), ["home"]);
        assert!(state.update(|routes| routes.push("editor".into())).unwrap());
        drop(state);

        let reopened =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone())
                .persisted_state("workspace", Vec::<String>::new())
                .unwrap();
        assert_eq!(reopened.get(), ["home", "editor"]);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn versioned_state_rejects_out_of_range_envelope_version() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("preferences.json"),
            r#"{"version":4294967297,"data":true}"#,
        )
        .unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        let error = context
            .persisted_state_versioned("preferences", 1, false, |_version, _value| Ok(true))
            .err()
            .expect("out-of-range version must be rejected");
        assert!(error.to_string().contains("out of range"));
        assert_eq!(
            fs::read_to_string(directory.join("preferences.json")).unwrap(),
            r#"{"version":4294967297,"data":true}"#
        );
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn persisted_state_rejects_oversized_files_before_parsing() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_PERSISTED_STATE_BYTES as u64 + 1)
            .unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        let error = context
            .persisted_state("preferences", false)
            .err()
            .expect("oversized persisted state must be rejected");
        assert!(
            error.to_string().contains("exceeds bounded read limit"),
            "{error}"
        );
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            MAX_PERSISTED_STATE_BYTES as u64 + 1
        );

        let recovered = context
            .persisted_state_recovering("preferences", true)
            .unwrap();
        assert!(recovered.get());
        assert!(
            fs::read_dir(&directory)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("corrupt-"))
        );
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn versioned_state_rejects_newer_format_without_quarantining_it() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let original = r#"{"version":2,"data":true}"#;
        fs::write(&path, original).unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());

        let error = context
            .persisted_state_versioned("preferences", 1, false, |_version, _value| Ok(false))
            .err()
            .expect("a newer persisted-state version must be rejected");
        assert!(
            error.to_string().contains("newer than supported"),
            "{error}"
        );

        let error = context
            .persisted_state_recovering("preferences", true)
            .err()
            .expect("recovery must not quarantine state from a newer app version");
        assert!(
            error.to_string().contains("newer than supported"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(
            fs::read_dir(&directory)
                .unwrap()
                .flatten()
                .all(|entry| !entry.file_name().to_string_lossy().contains("corrupt-"))
        );
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn versioned_state_writes_migrated_value_at_current_version() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        fs::write(&path, r#"{"version":1,"data":"dark"}"#).unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());

        let state = context
            .persisted_state_versioned::<String, _>(
                "preferences",
                2,
                "light".to_owned(),
                |version, value| {
                    assert_eq!(version, 1);
                    let old: String = serde_json::from_value(value).unwrap();
                    Ok(format!("{old}:migrated"))
                },
            )
            .unwrap();
        assert_eq!(state.get(), "dark:migrated");

        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], 2);
        assert_eq!(stored["data"], "dark:migrated");

        let reopened = context
            .persisted_state_versioned::<String, _>(
                "preferences",
                2,
                "light".to_owned(),
                |_version, _value| panic!("current-version data must decode without migration"),
            )
            .unwrap();
        assert_eq!(reopened.get(), "dark:migrated");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn persisted_state_rejects_non_finite_floats_without_clobbering_saved_state() {
        let directory = temp_directory();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        let state = context.persisted_state("display_scale", 1.0_f64).unwrap();
        state.set(2.0).unwrap();
        let error = state.set(f64::NAN).unwrap_err();
        assert!(error.to_string().contains("non-finite"), "{error}");
        assert_eq!(state.get(), 2.0);
        let error = state.set(f64::INFINITY).unwrap_err();
        assert!(error.to_string().contains("non-finite"), "{error}");
        assert_eq!(state.get(), 2.0);

        let reopened = context.persisted_state("display_scale", 1.0_f64).unwrap();
        assert_eq!(reopened.get(), 2.0);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn persisted_state_rejects_corrupt_files_without_overwriting_them() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        fs::write(&path, "{").unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        assert!(context.persisted_state("preferences", false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
        let recovered = context
            .persisted_state_recovering("preferences", true)
            .unwrap();
        assert!(recovered.get());
        assert_eq!(recovered.path(), path);
        assert!(
            fs::read_dir(&directory)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("corrupt-"))
        );
        let _ = fs::remove_dir_all(directory);
    }
}

#[cfg(test)]
mod envelope_detection_tests {
    use super::{Ordering, PersistentStateContext, StateContext, TEMP_FILE_ID, fs};
    use std::path::PathBuf;

    fn temp_directory() -> PathBuf {
        std::env::temp_dir().join(format!(
            "ame-persistent-envelope-{}-{}",
            std::process::id(),
            TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn legacy_object_with_version_and_data_fields_is_not_a_newer_envelope() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let original = r#"{"version":99,"data":true,"label":"legacy"}"#;
        fs::write(&path, original).unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        let state = context
            .persisted_state_versioned::<serde_json::Value, _>(
                "preferences",
                1,
                serde_json::json!({}),
                |_version, _value| panic!("legacy value must not be migrated"),
            )
            .expect("legacy payload with extra fields must load");
        assert_eq!(
            state.get(),
            serde_json::from_str::<serde_json::Value>(original).unwrap()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let _ = fs::remove_dir_all(directory);
    }
}
