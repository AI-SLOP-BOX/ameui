use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static FILE_WRITE_ORDER: OnceLock<Mutex<(u64, HashMap<String, u64>)>> = OnceLock::new();
static FILE_WRITE_EXEC: Mutex<()> = Mutex::new(());

fn next_file_write_sequence(path: &str) -> u64 {
    let state = FILE_WRITE_ORDER.get_or_init(|| Mutex::new((0, HashMap::new())));
    let mut guard = state.lock().unwrap_or_else(|error| error.into_inner());
    guard.0 = guard.0.saturating_add(1);
    let sequence = guard.0;
    guard.1.insert(path.to_owned(), sequence);
    sequence
}

fn write_file_if_latest(path: &str, content: &[u8], sequence: u64) -> bool {
    let _exec = FILE_WRITE_EXEC
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let state = FILE_WRITE_ORDER.get_or_init(|| Mutex::new((0, HashMap::new())));
    let latest = state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .1
        .get(path)
        .copied();
    if latest.is_some_and(|latest| latest > sequence) {
        return true;
    }
    crate::atomic_file::write_file_atomic(std::path::Path::new(path), content).is_ok()
}

impl AmeRuntime {
    /// Dispatch a declared action. Host-declared actions are queued for the
    /// embedding application; presentation-local action blocks execute here.
    pub fn invoke_action(&mut self, name: &str) -> Result<(), Diagnostic> {
        self.invoke_action_with_context(name, None, None, crate::event::KeyModifiers::default())
    }

    pub(crate) fn invoke_action_with_context(
        &mut self,
        name: &str,
        value: Option<ActionValue>,
        target: Option<NodePath>,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<(), Diagnostic> {
        // REQ-513: a guarded action already in flight must not dispatch again.
        if self.async_guards.is_registered(name) {
            if self.async_guards.is_running(name) {
                return Ok(());
            }
            let _ = self.async_guards.try_begin(name);
        }
        let is_local_action = self.actions.contains_key(name) && !self.host_actions.contains(name);
        let result = self.invoke_action_with_context_inner(name, value, target, modifiers, false);
        let _ = is_local_action;
        if result.is_err() {
            self.async_guards.finish(name);
        }
        if let Some(binding) = self.action_toasts.get(name).cloned() {
            match &result {
                Ok(()) => {
                    if let Some(message) = binding.on_success {
                        self.propose_toast_with_priority(
                            message,
                            crate::notification::ToastTone::Success,
                            binding.priority,
                        );
                    }
                }
                Err(_) => {
                    if let Some(message) = binding.on_failure {
                        self.propose_toast_with_actions(
                            message,
                            crate::notification::ToastTone::Error,
                            binding.priority,
                            binding.retry_action.clone(),
                            binding.cancel_action.clone(),
                        );
                    }
                }
            }
        }
        result
    }

    pub(crate) fn invoke_action_with_context_inner(
        &mut self,
        name: &str,
        value: Option<ActionValue>,
        target: Option<NodePath>,
        modifiers: crate::event::KeyModifiers,
        from_undo_intrinsic: bool,
    ) -> Result<(), Diagnostic> {
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_dialog.clone())
        {
            return self.launch_file_dialog(spec, name);
        }
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_read.clone())
        {
            return self.launch_file_read(spec);
        }
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_write.clone())
        {
            return self.launch_file_write(spec);
        }
        // Built-in intrinsic: a dock action emitted by a declarative DockSpace
        // (or a host connected to the same wire format) is applied to the
        // dock layout held in the `binding` and written back so the next
        // render reflects the new topology.
        if let Some((binding, _action, _kind, _node)) = crate::docking::parse_host_action_id(name) {
            match self.states.get(&binding).cloned() {
                Some(Value::String(layout_str)) => {
                    let mut layout: crate::docking::DockLayout = match serde_json::from_str(
                        &layout_str,
                    ) {
                        Ok(layout) => layout,
                        Err(error) => {
                            return Err(self.diagnostic(
                                1,
                                1,
                                format!("DockSpace layout `{binding}` is not a valid DockLayout document: {error}"),
                            ));
                        }
                    };
                    let Some(_applied) =
                        crate::docking::apply_host_action(&mut layout, name, value.as_ref())
                    else {
                        // Not a host-applicable dock action kind.
                        return Ok(());
                    };
                    let json = serde_json::to_string(&layout).map_err(|error| {
                        self.diagnostic(
                            1,
                            1,
                            format!("could not serialize dock layout `{binding}` after dock action: {error}"),
                        )
                    })?;
                    self.set_binding(&binding, Value::String(json))?;
                    // Dock actions may also trigger the host's named action handler
                    // if it is registered (e.g. the host wants to log the event). The
                    // host can then distinguish dock vs ordinary calls by the `__ame_dock__`
                    // prefix and ignore accordingly.
                    return Ok(());
                }
                _ => {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!("dock action `{name}` targets binding `{binding}` which is not a String dock layout"),
                    ));
                }
            }
        }
        // Built-in intrinsic: a reserved action name with no user body performs
        // the runtime's own UndoHistory; users override by declaring statements.
        // The inverse action dispatched by the intrinsic is flagged
        // `from_undo_intrinsic` so the action's own `record_history` does NOT
        // fire and clear the redo stack — the undo flow is the system, not a
        // new user edit.
        let intrinsic_undo = name == "undo" || name == "redo";
        if intrinsic_undo {
            let has_body = self.actions.get(name).is_some_and(|body| !body.is_empty());
            if !has_body {
                // Per-binding undoable log first — user intent for empty shortcuts
                // is reverting the last tracked change. Fall back to action-name.
                if name == "undo" && self.undoable_undo_if_applicable() {
                    return Ok(());
                }
                if name == "redo" && self.undoable_redo_if_applicable() {
                    return Ok(());
                }
                let action = if name == "undo" {
                    self.undo()
                } else {
                    self.redo()
                };
                return match action {
                    Some(action) => self.invoke_action_with_context_inner(
                        &action,
                        None,
                        target.clone(),
                        modifiers,
                        true,
                    ),
                    None => Ok(()),
                };
            }
        }
        if self.host_actions.contains(name) {
            let drag_value_action = self.drag_value_actions.contains(name);
            if let Some(value) = &value {
                let actual = match value {
                    ActionValue::Text(_) if drag_value_action => AmeType::Float,
                    ActionValue::Text(_) => AmeType::String,
                    ActionValue::Checked(_) => AmeType::Bool,
                    ActionValue::Number(value) if value.is_finite() => AmeType::Float,
                    // Drop targets are declared as string-payload actions, but
                    // carry insertion position alongside that payload.
                    ActionValue::Drop { .. } | ActionValue::Selection { .. } => AmeType::String,
                    ActionValue::Number(_) => {
                        return Err(self.diagnostic(
                            1,
                            1,
                            "numeric host action value must be finite".to_owned(),
                        ));
                    }
                };
                // An unannotated host action is allowed to receive a control's
                // typed payload; only actions with an explicit type contract
                // need an exact match. Requiring Some(actual) here silently
                // discarded ordinary String/Bool control and recorder events.
                if !drag_value_action
                    && self
                        .host_action_types
                        .get(name)
                        .is_some_and(|expected| !expected.contains(&actual))
                {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "host action `{name}` does not accept {} values",
                            actual.name()
                        ),
                    ));
                }
            } else if self.host_action_types.contains_key(name) {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("host action `{name}` requires a typed value"),
                ));
            }
            self.pending_actions.push_back(HostAction {
                name: name.to_owned(),
                value,
                target,
            });
            return Ok(());
        }
        let statements = self
            .actions
            .get(name)
            .cloned()
            .ok_or_else(|| self.diagnostic(1, 1, format!("unknown action `{name}`")))?;
        let mut updates = HashMap::new();
        let mut locals = HashMap::new();
        let mut local_types = HashMap::new();
        self.execute_action_statements(
            &statements,
            modifiers,
            &mut updates,
            &mut locals,
            &mut local_types,
        )
        .map_err(|message| self.diagnostic(1, 1, message))?;
        let changed_bindings: Vec<_> = updates
            .iter()
            .filter(|(binding, value)| self.states.get(*binding) != Some(*value))
            .map(|(binding, _)| binding.clone())
            .collect();
        let any_undoable_changed = changed_bindings
            .iter()
            .any(|binding| self.undoable_bindings.contains(binding));
        let has_changes = !changed_bindings.is_empty();
        // Validate every changed collection before mutating generation metadata
        // so a rejected multi-binding action cannot leave partial bookkeeping.
        for binding in &changed_bindings {
            if let (Some(key_fields), Some(Value::List(items))) = (
                self.virtual_list_key_fields.get(binding),
                updates.get(binding),
            ) {
                for key_field in key_fields {
                    validate_virtual_list_keys(items, key_field).map_err(|message| {
                        let (line, column) = self.binding_location(binding);
                        self.diagnostic(line, column, format!("binding `{binding}`: {message}"))
                    })?;
                }
            }
        }
        for binding in &changed_bindings {
            self.bump_binding_generation(binding);
        }
        if has_changes {
            self.invalidate_view_tree_for_bindings(&changed_bindings);
        }
        self.states.extend(updates);
        for binding in &changed_bindings {
            self.refresh_binding_arena_paths(binding);
        }
        if any_undoable_changed {
            // Snapshot AFTER the update is committed so each action becomes one atomic step.
            let undoable_now = self.snapshot_undoable_bindings();
            let _ = self.undoable_log.record(name, undoable_now);
        }
        // REQ-247: when an action opts into undo/redo tracking by declaring
        // `undo: <action>`/`redo: <action>`, register the change so a later
        // `AmeRuntime::undo`/`redo` pops the caller's declared inverse work.
        if !from_undo_intrinsic
            && self.action_metadata.get(name).is_some_and(|metadata| {
                metadata.undo_action.is_some() || metadata.redo_action.is_some()
            })
        {
            self.record_history(name);
        }
        Ok(())
    }

    /// Apply a file-dialog completion: write the chosen path into the
    /// bind target, then automatically re-dispatch any file_read/file_write
    /// declared on the SAME action whose `path` matches that bind target.
    /// This makes `pick_file` + `file_read` (or `save_file` + `file_write`)
    /// a single standard `.ame` action.
    pub(crate) fn handle_file_dialog_completion(&mut self, completion: FileDialogCompletion) {
        let path_value = Value::Optional(
            completion
                .path
                .clone()
                .map(|path| Box::new(Value::String(path))),
        );
        if let Err(error) = self.set_binding(&completion.binding, path_value) {
            eprintln!("ame: could not apply file dialog result: {error}");
            return;
        }
        let Some(action_name) = completion.launched_by else {
            return;
        };
        // Even on cancel (path = None) the chained read resolves as null —
        // leaving the downstream `into` binding consistent with "no path".
        let Some(metadata) = self.action_metadata.get(&action_name).cloned() else {
            return;
        };
        if let Some(spec) = metadata.file_read
            && spec.path == completion.binding
        {
            let _ = self.launch_file_read(spec);
        }
        if let Some(spec) = metadata.file_write
            && spec.path == completion.binding
        {
            let _ = self.launch_file_write(spec);
        }
    }

    pub(crate) fn launch_file_dialog(
        &self,
        spec: FileDialogAction,
        launched_by: &str,
    ) -> Result<(), Diagnostic> {
        let Some(sender) = self.app_event_sender.clone() else {
            return Err(self.diagnostic(
                1,
                1,
                "native file dialogs are only available in the desktop runtime".to_owned(),
            ));
        };
        let mut dialog = crate::platform::NativeFileDialog::new();
        if let Some(title) = spec.title {
            dialog = dialog.set_title(title);
        }
        if let Some(directory) = spec.directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(file_name) = spec.file_name {
            dialog = dialog.set_file_name(file_name);
        }
        if let Some(filter_name) = spec.filter_name {
            let extensions = spec
                .extensions
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            dialog = dialog.add_filter(filter_name, &extensions);
        }
        let binding = spec.binding;
        let launched_by = launched_by.to_owned();
        let complete = move |path: Option<PathBuf>| {
            let completion = FileDialogCompletion {
                binding,
                path: path.map(|path| path.to_string_lossy().into_owned()),
                launched_by: Some(launched_by),
            };
            if let Ok(payload) = serde_json::to_string(&completion) {
                let _ = sender.send(format!("{FILE_DIALOG_COMPLETION_PREFIX}{payload}"));
            }
        };
        match spec.operation {
            FileDialogOperation::PickFile => dialog.pick_file_async(complete),
            FileDialogOperation::SaveFile => dialog.save_file_async(complete),
            FileDialogOperation::PickFolder => dialog.pick_folder_async(complete),
        }
        Ok(())
    }

    /// Loads the file at the path state into the `into` binding. Desktop
    /// runtimes read on a worker thread; runtimes without an event sender
    /// (headless previews) read inline so tests stay deterministic.
    pub(crate) fn launch_file_read(&mut self, spec: FileReadAction) -> Result<(), Diagnostic> {
        let path = match self.states.get(&spec.path) {
            Some(Value::String(path)) => Some(path.clone()),
            Some(Value::Optional(Some(value))) => match value.as_ref() {
                Value::String(path) => Some(path.clone()),
                other => {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "file_read path `{}` must be a String or String?, got {other:?}",
                            spec.path
                        ),
                    ));
                }
            },
            Some(Value::Optional(None)) => None,
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_read path `{}` must be a String or String?, got {other:?}",
                        spec.path
                    ),
                ));
            }
        };
        let apply = |runtime: &mut Self, content: Option<String>| {
            let value = Value::Optional(content.map(|content| Box::new(Value::String(content))));
            if let Err(error) = runtime.set_binding(&spec.into, value) {
                eprintln!("ame: could not apply file read result: {error}");
            }
        };
        let Some(path) = path else {
            // `path` binding is null (e.g. the user cancelled the dialog that
            // was going to fill it); the read resolves as null.
            apply(self, None);
            return Ok(());
        };
        match self.app_event_sender.clone() {
            Some(sender) => {
                let into = spec.into.clone();
                std::thread::spawn(move || {
                    match read_text_bounded_typed(std::path::Path::new(&path), MAX_FILE_READ_BYTES)
                    {
                        Ok(text) => {
                            let completion = FileReadCompletion {
                                into,
                                content: Some(text),
                            };
                            if let Ok(payload) = serde_json::to_string(&completion) {
                                let _ =
                                    sender.send(format!("{FILE_READ_COMPLETION_PREFIX}{payload}"));
                            }
                        }
                        Err(err) => {
                            // Do not send `content: None` on failure so the previous editor
                            // binding stays intact and no oversized completion is serialized.
                            let message =
                                format!("file_read `{path}` rejected: {}", err.message());
                            eprintln!("ame: {message}");
                            if let Ok(payload) =
                                serde_json::to_string(&FileReadError { message })
                            {
                                let _ = sender
                                    .send(format!("{FILE_READ_ERROR_PREFIX}{payload}"));
                            }
                        }
                    }
                });
            }
            None => {
                match read_text_bounded_typed(std::path::Path::new(&path), MAX_FILE_READ_BYTES) {
                    Ok(text) => apply(self, Some(text)),
                    Err(err) => {
                        let message = format!("file_read `{path}` rejected: {}", err.message());
                        eprintln!("ame: {message}");
                        self.propose_toast(message, crate::notification::ToastTone::Error);
                    }
                }
            }
        }
        Ok(())
    }

    /// Writes the `from` state to the file at the path state, reporting
    /// success through the optional `status` binding when declared.
    pub(crate) fn launch_file_write(&mut self, spec: FileWriteAction) -> Result<(), Diagnostic> {
        let path = match self.states.get(&spec.path) {
            Some(Value::String(path)) => Some(path.clone()),
            Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                Value::String(path) => Some(path.clone()),
                other => {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "file_write path `{}` must be a String or String?, got Optional({other:?})",
                            spec.path
                        ),
                    ));
                }
            },
            // A null path (e.g. the user cancelled the save dialog) resolves
            // the write as skipped — coherent with the cancelled-read null.
            Some(Value::Optional(None)) => None,
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_write path `{}` must be a String or String?, got {other:?}",
                        spec.path
                    ),
                ));
            }
        };
        let content = match self.states.get(&spec.from) {
            Some(Value::String(content)) => Some(content.clone()),
            Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                Value::String(content) => Some(content.clone()),
                other => {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "file_write source `{}` must be a String, got Some({other:?})",
                            spec.from
                        ),
                    ));
                }
            },
            // A null source is a no-op that reports an unsuccessful write.
            Some(Value::Optional(None)) => None,
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_write source `{}` must be a String, got {other:?}",
                        spec.from
                    ),
                ));
            }
        };
        let Some(path) = path else {
            // `path` binding is null (e.g. the user cancelled the dialog that
            // was going to fill it); the write resolves as skipped/failed.
            let apply = |runtime: &mut Self, success: bool| {
                if let Some(status) = &spec.status {
                    let value = Value::Optional(Some(Box::new(Value::Bool(success))));
                    if let Err(error) = runtime.set_binding(status, value) {
                        eprintln!("ame: could not apply file write status: {error}");
                    }
                }
            };
            apply(self, false);
            return Ok(());
        };
        let apply = |runtime: &mut Self, success: bool| {
            if let Some(status) = &spec.status {
                let value = Value::Optional(Some(Box::new(Value::Bool(success))));
                if let Err(error) = runtime.set_binding(status, value) {
                    eprintln!("ame: could not apply file write status: {error}");
                }
            }
        };
        match (self.app_event_sender.clone(), content) {
            (Some(sender), Some(content)) => {
                let status = spec.status.clone();
                let sequence = next_file_write_sequence(&path);
                std::thread::spawn(move || {
                    let success = write_file_if_latest(&path, content.as_bytes(), sequence);
                    if let Some(status) = status {
                        let completion = FileWriteCompletion { status, success };
                        if let Ok(payload) = serde_json::to_string(&completion) {
                            let _ = sender.send(format!("{FILE_WRITE_COMPLETION_PREFIX}{payload}"));
                        }
                    }
                });
            }
            (Some(sender), None) => {
                if let Some(status) = spec.status {
                    let completion = FileWriteCompletion {
                        status,
                        success: false,
                    };
                    if let Ok(payload) = serde_json::to_string(&completion) {
                        let _ = sender.send(format!("{FILE_WRITE_COMPLETION_PREFIX}{payload}"));
                    }
                }
            }
            (None, content) => {
                let sequence = next_file_write_sequence(&path);
                let success = content
                    .map(|content| write_file_if_latest(&path, content.as_bytes(), sequence))
                    .unwrap_or(false);
                apply(self, success);
            }
        }
        Ok(())
    }
}

impl AmeRuntime {
    /// Register an action as async-guarded: repeated dispatches are ignored
    /// until [`AmeRuntime::complete_async_action`] is called (REQ-513).
    pub fn guard_async_action(&mut self, name: &str) -> Result<(), Diagnostic> {
        if !self.actions.contains_key(name) && !self.host_actions.contains(name) {
            return Err(self.diagnostic(1, 1, format!("unknown action `{name}`")));
        }
        self.async_guards.register(name);
        Ok(())
    }

    /// True while a guarded action is awaiting its host-reported outcome.
    pub fn is_async_action_running(&self, name: &str) -> bool {
        self.async_guards.is_running(name)
    }

    /// Clear the busy guard and surface an automatic notification on failure.
    /// Success restores the action to an idle state without a toast.
    pub fn complete_async_action(&mut self, name: &str, outcome: Result<(), String>) {
        if !self.async_guards.finish_running(name) {
            return;
        }
        if let Err(message) = outcome {
            self.propose_toast(
                format!("{name} failed: {message}"),
                crate::notification::ToastTone::Error,
            );
        }
    }

    /// Cancel an in-flight guarded action and restore it to idle.
    pub fn cancel_async_action(&mut self, name: &str) {
        self.async_guards.finish(name);
    }
}

/// Conservative upper bound for declarative `file_read` payloads (16 MiB).
pub(crate) const MAX_FILE_READ_BYTES: u64 = 16 * 1024 * 1024;

/// Typed failure reason for bounded UTF-8 document reads (#1370).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoundedReadError {
    Io,
    TooLarge { max_bytes: u64 },
    InvalidUtf8,
}

impl BoundedReadError {
    #[allow(dead_code)]
    pub(crate) fn is_too_large(self) -> bool {
        matches!(self, Self::TooLarge { .. })
    }

    pub(crate) fn message(self) -> String {
        match self {
            Self::Io => "failed to read file".to_owned(),
            Self::TooLarge { max_bytes } => {
                format!("file exceeds maximum readable size of {max_bytes} bytes")
            }
            Self::InvalidUtf8 => "file is not valid UTF-8".to_owned(),
        }
    }
}

/// Reads a UTF-8 file incrementally up to `max_bytes`, distinguishing I/O errors,
/// oversized files, and invalid UTF-8.
pub(crate) fn read_text_bounded_typed(
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<String, BoundedReadError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| BoundedReadError::Io)?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| BoundedReadError::Io)?;
    if (buf.len() as u64) > max_bytes {
        return Err(BoundedReadError::TooLarge { max_bytes });
    }
    String::from_utf8(buf).map_err(|_| BoundedReadError::InvalidUtf8)
}

/// Reads a UTF-8 file incrementally up to `max_bytes`, returning `None` on I/O
/// error, invalid UTF-8, or when the file exceeds `max_bytes`.
#[allow(dead_code)]
pub(crate) fn read_text_bounded(path: &std::path::Path, max_bytes: u64) -> Option<String> {
    read_text_bounded_typed(path, max_bytes).ok()
}

#[cfg(test)]
mod bounded_read_tests {
    use super::*;

    #[test]
    fn read_text_bounded_enforces_limit_and_utf8() {
        let dir = std::env::temp_dir().join(format!(
            "ame_bounded_read_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let ok_path = dir.join("ok.txt");
        let big_path = dir.join("big.txt");
        let bad_utf8_path = dir.join("bad.txt");
        let _ = std::fs::write(&ok_path, "hello");
        let _ = std::fs::write(&big_path, "123456");
        let _ = std::fs::write(&bad_utf8_path, [0xff, 0xfe]);

        assert_eq!(read_text_bounded(&ok_path, 5), Some("hello".to_owned()));
        assert_eq!(read_text_bounded(&big_path, 5), None);
        assert_eq!(read_text_bounded(&bad_utf8_path, 5), None);
        assert_eq!(
            read_text_bounded_typed(&big_path, 5),
            Err(BoundedReadError::TooLarge { max_bytes: 5 })
        );
        assert_eq!(
            read_text_bounded_typed(&bad_utf8_path, 5),
            Err(BoundedReadError::InvalidUtf8)
        );
        assert_eq!(
            read_text_bounded_typed(&dir.join("missing.txt"), 5),
            Err(BoundedReadError::Io)
        );
        assert!(
            BoundedReadError::TooLarge { max_bytes: 5 }
                .message()
                .contains("5 bytes")
        );
        assert_eq!(
            BoundedReadError::InvalidUtf8.message(),
            "file is not valid UTF-8"
        );
        assert_eq!(BoundedReadError::Io.message(), "failed to read file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_text_bounded_typed_exact_boundary_and_empty_file() {
        let dir = std::env::temp_dir().join(format!(
            "ame_bounded_read_edge_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let empty = dir.join("empty.txt");
        let exact = dir.join("exact.txt");
        let over = dir.join("over.txt");
        let _ = std::fs::write(&empty, "");
        let _ = std::fs::write(&exact, "12345");
        let _ = std::fs::write(&over, "123456");

        assert_eq!(read_text_bounded_typed(&empty, 0), Ok(String::new()));
        assert_eq!(read_text_bounded_typed(&exact, 5), Ok("12345".to_owned()));
        assert_eq!(
            read_text_bounded_typed(&over, 5),
            Err(BoundedReadError::TooLarge { max_bytes: 5 })
        );
        assert!(BoundedReadError::TooLarge { max_bytes: 5 }.is_too_large());
        assert!(!BoundedReadError::InvalidUtf8.is_too_large());
        assert!(!BoundedReadError::Io.is_too_large());
        assert_eq!(read_text_bounded_typed(&dir, 5), Err(BoundedReadError::Io));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
