//! JSON-backed app state with atomic local-file replacement.

use super::{State, StateContext};
use serde::{Serialize, de::DeserializeOwned};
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
    pub fn persisted_state<T>(
        &self,
        key: &str,
        default: T,
    ) -> Result<PersistentState<T>, PersistentStateError>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
    {
        validate_component("state key", key)?;
        let path = self.directory.join(format!("{key}.json"));
        let value = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| {
                PersistentStateError(format!(
                    "{}: invalid persisted JSON: {error}",
                    path.display()
                ))
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => default,
            Err(error) => {
                return Err(PersistentStateError(format!("{}: {error}", path.display())));
            }
        };
        Ok(PersistentState {
            state: self.state_context.state(value),
            path,
        })
    }
}

/// A normal reactive Ame state value that saves its JSON representation after
/// each successful change.
pub struct PersistentState<T> {
    state: State<T>,
    path: PathBuf,
}

impl<T> Clone for PersistentState<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            path: self.path.clone(),
        }
    }
}

impl<T> PersistentState<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
{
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
        write_json_atomically(&self.path, &value)?;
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
        write_json_atomically(&self.path, &next)?;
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

fn write_json_atomically<T: Serialize>(path: &Path, value: &T) -> Result<(), PersistentStateError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| {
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
    use super::{Ordering, PersistentStateContext, StateContext, TEMP_FILE_ID, fs};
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
    fn persisted_state_rejects_corrupt_files_without_overwriting_them() {
        let directory = temp_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        fs::write(&path, "{").unwrap();
        let context =
            PersistentStateContext::at_directory(StateContext::default(), directory.clone());
        assert!(context.persisted_state("preferences", false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
        let _ = fs::remove_dir_all(directory);
    }
}
