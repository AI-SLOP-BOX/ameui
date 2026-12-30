//! JSON-backed app state with atomic local-file replacement.

use super::{State, StateContext};
use serde::{Serialize, de::DeserializeOwned};

/// Upper bound for one persisted state JSON file. State files hold small UI
/// values, so a larger payload is treated as corrupt/hostile input instead of
/// being loaded monolithically into memory.
const MAX_PERSISTED_STATE_BYTES: usize = 4 * 1024 * 1024;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(1);

/// Error loading, encoding, or saving a persisted state value.
#[derive(Debug)]
pub struct PersistentStateError(String);

impl std::fmt::Display for PersistentStateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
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
            serde_json::from_value(val)
                .map_err(|error| PersistentStateError(format!("invalid persisted JSON: {error}")))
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
            Err(error) => {
                let path = self.path_for(key)?;
                // Only isolate files we could open: transient I/O errors must
                // propagate rather than discard healthy persisted state.
                if fs::File::open(&path).is_err() {
                    return Err(error);
                }
                let _ = quarantine_corrupt_file(&path);
                Ok(PersistentState {
                    state: self.state_context.state(default),
                    path,
                    version: 1,
                })
            }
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
        let value = match crate::atomic_file::read_file_bounded(&path, MAX_PERSISTED_STATE_BYTES) {
            Ok(bytes) => {
                let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
                    PersistentStateError(format!(
                        "{}: invalid persisted JSON: {error}",
                        path.display()
                    ))
                })?;
                if let Some(obj) = raw.as_object()
                    && let (Some(ver), Some(data)) =
                        (obj.get("version").and_then(|v| v.as_u64()), obj.get("data"))
                    && obj.len() == 2
                {
                    let version = u32::try_from(ver).map_err(|_| {
                        PersistentStateError(format!(
                            "{}: persisted state version {ver} is out of range",
                            path.display()
                        ))
                    })?;
                    migrate(version, data.clone())?
                } else {
                    serde_json::from_value::<T>(raw).map_err(|error| {
                        PersistentStateError(format!(
                            "{}: invalid persisted JSON: {error}",
                            path.display()
                        ))
                    })?
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => default,
            Err(error) => {
                return Err(PersistentStateError(format!("{}: {error}", path.display())));
            }
        };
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
        return Err(PersistentStateError(format!(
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
        PersistentStateError(
            "could not locate the user's application configuration directory".into(),
        )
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
    let bytes = serde_json::to_vec_pretty(&envelope).map_err(|error| {
        PersistentStateError(format!("could not encode persisted state: {error}"))
    })?;
    let parent = path.parent().ok_or_else(|| {
        PersistentStateError("persisted state path has no parent directory".into())
    })?;
    fs::create_dir_all(parent)
        .map_err(|error| PersistentStateError(format!("{}: {error}", parent.display())))?;

    let (temporary, mut file) = loop {
        let id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".ame-state-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(PersistentStateError(format!(
                    "{}: {error}",
                    temporary.display()
                )));
            }
        }
    };
    let result = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        #[cfg_attr(target_arch = "wasm32", allow(clippy::drop_non_drop))]
        drop(file);
        crate::atomic_file::replace_file(&temporary, path)?;
        crate::atomic_file::sync_directory(parent)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(PersistentStateError(format!("{}: {error}", path.display())));
    }
    Ok(())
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
