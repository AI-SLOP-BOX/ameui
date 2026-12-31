use super::*;

#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    pub key: String,
    pub ty_name: String,
    pub label: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowSnapRules {
    pub snap_to: Vec<String>,
    pub gap: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkspaceRestoreSpec {
    pub persist_items: Vec<String>,
    pub restore_on_launch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortcutConflictSpec {
    pub strategy: String,
    pub log_conflicts: bool,
}

impl Default for ShortcutConflictSpec {
    fn default() -> Self {
        Self {
            strategy: "first_wins".to_string(),
            log_conflicts: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandHistory {
    pub undo_stack: Vec<HistoryEntry>,
    pub redo_stack: Vec<HistoryEntry>,
    pub max_depth: usize,
}

impl CommandHistory {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(10),
        }
    }

    pub fn record(&mut self, entry: HistoryEntry) {
        if entry.undo_action.is_some() {
            self.undo_stack.push(entry);
            let excess = self.undo_stack.len().saturating_sub(self.max_depth);
            if excess > 0 {
                self.undo_stack.drain(0..excess);
            }
            self.redo_stack.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn pop_redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionMetadata {
    pub label: Option<String>,
    pub shortcut: Option<String>,
    pub palette: bool,
    pub context_menu: bool,
    pub description: Option<String>,
    pub undo_action: Option<String>,
    pub redo_action: Option<String>,
    pub file_dialog: Option<FileDialogAction>,
    pub file_read: Option<FileReadAction>,
    pub file_write: Option<FileWriteAction>,
}

/// A standard file-read action: loads `path` (a String state holding a file
/// path) into `into` (a `String?` or String state) with UTF-8 contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReadAction {
    pub path: String,
    pub into: String,
}

/// A standard file-write action: writes `from` (a String state) to the file
/// at `path` (a String state), reporting success through the optional
/// `status` Bool?/Bool state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWriteAction {
    pub path: String,
    pub from: String,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDialogOperation {
    PickFile,
    SaveFile,
    PickFolder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogAction {
    pub operation: FileDialogOperation,
    pub binding: String,
    pub title: Option<String>,
    pub filter_name: Option<String>,
    pub extensions: Vec<String>,
    pub directory: Option<String>,
    pub file_name: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileDialogCompletion {
    pub(crate) binding: String,
    pub(crate) path: Option<String>,
    /// Name of the action that launched this dialog, used to chain standard
    /// file I/O (file_read/file_write declared on the same action). Empty when
    /// the completion came from a host without action scoping (test hooks).
    #[serde(default)]
    pub(crate) launched_by: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileReadCompletion {
    pub(crate) into: String,
    pub(crate) content: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileReadError {
    pub(crate) message: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileWriteCompletion {
    pub(crate) status: String,
    pub(crate) success: bool,
}

pub(crate) const FILE_DIALOG_COMPLETION_PREFIX: &str = "__ame_file_dialog_completion__";
pub(crate) const FILE_READ_COMPLETION_PREFIX: &str = "__ame_file_read_completion__";
pub(crate) const FILE_READ_ERROR_PREFIX: &str = "__ame_file_read_error__";
pub(crate) const FILE_WRITE_COMPLETION_PREFIX: &str = "__ame_file_write_completion__";

#[derive(Debug, Clone)]
pub(crate) struct Shortcut {
    pub key: String,
    pub modifiers: ShortcutModifiers,
    pub action: String,
}
