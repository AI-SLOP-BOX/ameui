//! Typed, poison-safe UI-thread completion channel for `NativeFileDialog` (#110).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::NativeFileDialog;

/// Outcome of a native file or folder dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
pub enum DialogOutcome {
    Picked(PathBuf),
    PickedMultiple(Vec<PathBuf>),
    Cancelled,
    Error(String),
}

/// Queue-backed, poison-safe completion handle for async dialogs.
///
/// Unlike a single-slot `Option<T>`, multiple completions never overwrite each
/// other, and a panicked producer never poisons future `try_take` / `drain` calls.
#[derive(Debug, Clone)]
pub struct FileDialogHandle<T> {
    queue: Arc<Mutex<VecDeque<T>>>,
}

impl<T> Default for FileDialogHandle<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> FileDialogHandle<T> {
    pub fn new() -> Self {
        Self {
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn push(&self, item: T) {
        let mut guard = self
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.push_back(item);
    }

    /// Pops the oldest pending completion on the UI thread, if any.
    pub fn try_take(&self) -> Option<T> {
        let mut guard = self
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.pop_front()
    }

    /// Drains all pending completions in FIFO order.
    pub fn drain(&self) -> Vec<T> {
        let mut guard = self
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.drain(..).collect()
    }

    pub fn is_empty(&self) -> bool {
        let guard = self
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.is_empty()
    }
}

const DIALOG_RESULT_PREFIX: &str = "\x1e__ame_dialog_result__:";

#[derive(Serialize, Deserialize)]
struct DialogResultEnvelope {
    id: String,
    outcome: DialogOutcome,
}

pub(crate) fn encode_dialog_result_message(id: &str, outcome: &DialogOutcome) -> Option<String> {
    let json = serde_json::to_string(&DialogResultEnvelope {
        id: id.to_owned(),
        outcome: outcome.clone(),
    })
    .ok()?;
    Some(format!("{DIALOG_RESULT_PREFIX}{json}"))
}

pub(crate) fn decode_dialog_result_message(message: &str) -> Option<(String, DialogOutcome)> {
    let payload = message.strip_prefix(DIALOG_RESULT_PREFIX)?;
    let env: DialogResultEnvelope = serde_json::from_str(payload).ok()?;
    Some((env.id, env.outcome))
}

impl NativeFileDialog {
    /// Spawns a file-picker dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn pick_file_handle(self) -> FileDialogHandle<DialogOutcome> {
        let handle = FileDialogHandle::new();
        let tx = handle.clone();
        std::thread::spawn(move || {
            let outcome = match self.pick_file() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            tx.push(outcome);
        });
        handle
    }

    /// Spawns a save-file dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn save_file_handle(self) -> FileDialogHandle<DialogOutcome> {
        let handle = FileDialogHandle::new();
        let tx = handle.clone();
        std::thread::spawn(move || {
            let outcome = match self.save_file() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            tx.push(outcome);
        });
        handle
    }

    /// Spawns a folder-picker dialog and returns a queue-backed handle to poll on the UI thread.
    pub fn pick_folder_handle(self) -> FileDialogHandle<DialogOutcome> {
        let handle = FileDialogHandle::new();
        let tx = handle.clone();
        std::thread::spawn(move || {
            let outcome = match self.pick_folder() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            tx.push(outcome);
        });
        handle
    }

    /// Spawns a file-picker dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn pick_file_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        let id = id.into();
        let sender = sender.clone();
        std::thread::spawn(move || {
            let outcome = match self.pick_file() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            if let Some(msg) = encode_dialog_result_message(&id, &outcome) {
                let _ = sender.send(msg);
            }
        });
    }

    /// Spawns a save-file dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn save_file_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        let id = id.into();
        let sender = sender.clone();
        std::thread::spawn(move || {
            let outcome = match self.save_file() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            if let Some(msg) = encode_dialog_result_message(&id, &outcome) {
                let _ = sender.send(msg);
            }
        });
    }

    /// Spawns a folder-picker dialog and marshals the [`DialogOutcome`] onto the UI event loop.
    pub fn pick_folder_ui(self, id: impl Into<String>, sender: &crate::app::AppEventSender) {
        let id = id.into();
        let sender = sender.clone();
        std::thread::spawn(move || {
            let outcome = match self.pick_folder() {
                Some(path) => DialogOutcome::Picked(path),
                None => DialogOutcome::Cancelled,
            };
            if let Some(msg) = encode_dialog_result_message(&id, &outcome) {
                let _ = sender.send(msg);
            }
        });
    }
}
