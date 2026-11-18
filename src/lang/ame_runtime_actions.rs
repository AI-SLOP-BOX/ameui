use super::*;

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
        let result = self.invoke_action_with_context_inner(name, value, target, modifiers, false);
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
                        .is_some_and(|expected| expected != &actual)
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
            self.pending_actions.push(HostAction {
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
        self.execute_action_statements(&statements, modifiers, &mut updates, &mut locals)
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
            let generation = self.binding_generations.entry(binding.clone()).or_default();
            *generation = generation.saturating_add(1);
            if let Some(key_fields) = self.virtual_list_key_fields.get(binding) {
                for key_field in key_fields {
                    self.validated_virtual_list_generations
                        .insert((binding.clone(), key_field.clone()), *generation);
                }
            }
        }
        if has_changes {
            self.invalidate_view_tree_for_bindings(&changed_bindings);
        }
        self.states.extend(updates);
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

    fn launch_file_dialog(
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
    fn launch_file_read(&mut self, spec: FileReadAction) -> Result<(), Diagnostic> {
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
            let apply = |runtime: &mut Self, content: Option<String>| {
                let value =
                    Value::Optional(content.map(|content| Box::new(Value::String(content))));
                if let Err(error) = runtime.set_binding(&spec.into, value) {
                    eprintln!("ame: could not apply file read result: {error}");
                }
            };
            apply(self, None);
            return Ok(());
        };
        match self.app_event_sender.clone() {
            Some(sender) => {
                let into = spec.into.clone();
                std::thread::spawn(move || {
                    let content = std::fs::read_to_string(&path).ok();
                    let completion = FileReadCompletion { into, content };
                    if let Ok(payload) = serde_json::to_string(&completion) {
                        let _ = sender.send(format!("{FILE_READ_COMPLETION_PREFIX}{payload}"));
                    }
                });
            }
            None => {
                let content = std::fs::read_to_string(&path).ok();
                apply(self, content);
            }
        }
        Ok(())
    }

    /// Writes the `from` state to the file at the path state, reporting
    /// success through the optional `status` binding when declared.
    fn launch_file_write(&mut self, spec: FileWriteAction) -> Result<(), Diagnostic> {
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
                std::thread::spawn(move || {
                    let success = std::fs::write(&path, content).is_ok();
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
                let success = content
                    .map(|content| std::fs::write(&path, content).is_ok())
                    .unwrap_or(false);
                apply(self, success);
            }
        }
        Ok(())
    }

    fn execute_action_statements(
        &self,
        statements: &[ActionStatement],
        modifiers: crate::event::KeyModifiers,
        updates: &mut HashMap<String, Value>,
        locals: &mut HashMap<String, Value>,
    ) -> Result<(), String> {
        for statement in statements {
            match statement {
                ActionStatement::Assignment(assignment) => {
                    let is_local = locals.contains_key(&assignment.name);
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let value = evaluate(&assignment.value, &state)?;
                    let value = self
                        .state_types
                        .get(&assignment.name)
                        .copied()
                        .map(|ty| optionalize(ty, value.clone()))
                        .unwrap_or(value);
                    if is_local {
                        locals.insert(assignment.name.clone(), value);
                        continue;
                    }
                    if let Some((root_name, path)) = assignment.name.split_once('.') {
                        let Some(mut root) = updates
                            .get(root_name)
                            .cloned()
                            .or_else(|| self.states.get(root_name).cloned())
                        else {
                            return Err(format!(
                                "nested state `{}` has no root record",
                                assignment.name
                            ));
                        };
                        if !set_value_at_path(&mut root, path, value) {
                            return Err(format!(
                                "nested state path `{}` is invalid",
                                assignment.name
                            ));
                        }
                        updates.insert(root_name.to_owned(), root);
                    } else {
                        updates.insert(assignment.name.clone(), value);
                    }
                }
                ActionStatement::LocalBinding { name, value } => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let value = evaluate(value, &state)?;
                    locals.insert(name.clone(), value);
                }
                ActionStatement::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        locals,
                        modifiers,
                    };
                    let branch = match evaluate(condition, &state)? {
                        Value::Bool(true) => then_branch,
                        Value::Bool(false) => else_branch,
                        _ => return Err("if condition did not evaluate to Bool".to_owned()),
                    };
                    // Lexical scope for the branch: bindings created inside die
                    // at the branch boundary. Assignments to a local bound
                    // before the branch keep the outer binding alive.
                    let keys_before: std::collections::HashSet<String> =
                        locals.keys().cloned().collect();
                    self.execute_action_statements(branch, modifiers, updates, locals)?;
                    locals.retain(|key, _| keys_before.contains(key));
                }
            }
        }
        Ok(())
    }

    /// Dispatch a control event emitted by a text field or checkbox.
    pub fn invoke_action_with_value(
        &mut self,
        name: &str,
        value: ActionValue,
    ) -> Result<(), Diagnostic> {
        if !self.host_actions.contains(name) {
            return Err(self.diagnostic(1, 1, format!("unknown host action `{name}`")));
        }
        self.invoke_action_with_context(
            name,
            Some(value),
            None,
            crate::event::KeyModifiers::default(),
        )
    }

    pub fn view_tree(&self) -> Result<ViewTree, Diagnostic> {
        self.cached_view_tree_arc().map(|tree| (*tree).clone())
    }

    /// Returns the cached (or freshly built) view tree behind an `Arc`.
    /// Repeated calls while the tree is cached all hand back the same Arc,
    /// so hosts can inspect an immutable snapshot for free instead of deep
    /// cloning the tree per query. `view_tree` remains for owners that
    /// require an owned value. Exposing the Arc makes it impossible to
    /// accidentally materialize a second copy in tight host loops.
    pub fn view_tree_arc(&self) -> Result<Arc<ViewTree>, Diagnostic> {
        self.cached_view_tree_arc()
    }

    /// Component-call memo diagnostics (REQ-231): (hits, misses) across all
    /// tree builds this runtime performed. Useful for hosts and perf probes.
    pub fn component_memo_stats(&self) -> (u64, u64) {
        (
            self.component_memo_hits.get(),
            self.component_memo_misses.get(),
        )
    }

    /// Shared view-tree cache fast path.
    pub(crate) fn cached_view_tree_arc(&self) -> Result<Arc<ViewTree>, Diagnostic> {
        if let Some(tree) = self.cached_view_tree.borrow().as_ref() {
            return Ok(Arc::clone(tree));
        }
        let tree = Arc::new(self.build_view_tree()?);
        *self.cached_view_tree.borrow_mut() = Some(Arc::clone(&tree));
        Ok(tree)
    }

    pub(crate) fn invalidate_view_tree(&self) {
        *self.cached_view_tree.borrow_mut() = None;
    }

    pub(crate) fn invalidate_view_tree_for_bindings(&self, changed: &[String]) {
        if self.cached_view_tree.borrow().is_none() {
            return;
        }
        let dependencies = self.view_binding_dependencies.borrow();
        let affects_view = changed.iter().any(|name| {
            dependencies.iter().any(|dependency| {
                dependency == name
                    || dependency
                        .strip_prefix(name)
                        .is_some_and(|suffix| suffix.starts_with('.'))
                    || name
                        .strip_prefix(dependency)
                        .is_some_and(|suffix| suffix.starts_with('.'))
            })
        });
        drop(dependencies);
        if affects_view {
            self.invalidate_view_tree();
        }
    }

    fn build_view_tree(&self) -> Result<ViewTree, Diagnostic> {
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        let started = Instant::now();
        // Notes accumulate across tree builds; draining here means callers
        // see only what the *current* build produced.
        self.lowering_notes.borrow_mut().clear();
        let lookup = RuntimeLookup {
            states: &self.states,
            translations: &self.translations,
            translation_locale_binding: self.translation_locale_binding.as_deref(),
            translation_fallback_locale: self.translation_fallback_locale.as_deref(),
            materials: &self.materials,
            virtual_list_ranges: &self.virtual_list_ranges,
            virtual_list_totals: &self.virtual_list_totals,
            virtual_list_window_starts: &self.virtual_list_window_starts,
            binding_generations: &self.binding_generations,
            validated_virtual_list_generations: &self.validated_virtual_list_generations,
            tree_visibility_cache: &self.tree_visibility_cache,
            foreach_selection_cache: &self.foreach_selection_cache,
            virtual_list_source_indices: &self.virtual_list_source_indices,
            virtual_list_range_cursors: RefCell::new(HashMap::new()),
            reads: RefCell::new(HashSet::new()),
            notes: &self.lowering_notes,
            last_valid_select_ids: &self.last_valid_select_ids,
            lazy_bindings: &self.lazy_bindings,
            component_memo: &self.component_memo,
            component_dependency_scans: &self.component_dependency_scans,
            component_memo_hits: &self.component_memo_hits,
            component_memo_misses: &self.component_memo_misses,
            components: &self.components,
        };
        let view = lower::lower_widget(&self.view, &lookup, &self.components, &mut Vec::new())
            .map_err(|message| self.diagnostic(1, 1, message))?;
        let dependencies = lookup.reads.borrow().clone();
        let lowered = Instant::now();
        // VirtualList source IDs are stamped by the lowering itself via
        // `virtual_list_range_with_id`: every windowed widget owns a static
        // source id allocated at parse time (both If branches included), so
        // the `ame-vl-{index}-{ordinal}` key on each node is stable across
        // rebuilds even though non-active If branches are no longer lowered
        // (REQ-374/REQ-379).
        let tree = view
            .build()
            .map(|built| built.tree)
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        // Track only the active branches of this snapshot. A state change
        // which switches a branch invalidates the tree and refreshes this set.
        *self.view_binding_dependencies.borrow_mut() = dependencies;
        if profile {
            let mut pending = vec![&tree.root];
            let mut nodes = 0usize;
            while let Some(node) = pending.pop() {
                nodes += 1;
                pending.extend(&node.children);
            }
            eprintln!(
                "ame-ui .ame tree lower={:.2}ms build_validate={:.2}ms nodes={nodes}",
                lowered.duration_since(started).as_secs_f64() * 1000.0,
                Instant::now().duration_since(lowered).as_secs_f64() * 1000.0,
            );
        }
        Ok(tree)
    }

    /// Return the current `.ame` UI as a subtree that can be composed with
    /// Rust-authored `View` nodes during a gradual migration.
    pub fn embedded_view(&self) -> Result<View, Diagnostic> {
        self.view_tree().map(View::embedded_tree)
    }

    /// Resolve where a binding is declared, falling back to `(1, 1)` when the
    /// name isn't a registered host binding. Callers use this instead of the
    /// hard-coded `(1, 1)` so host errors point at the actual declaration.
    pub(crate) fn binding_location(&self, name: &str) -> (usize, usize) {
        self.binding_spans
            .get(name)
            .copied()
            .or_else(|| {
                name.split_once('.')
                    .and_then(|(root, _)| self.binding_spans.get(root).copied())
            })
            .unwrap_or((1, 1))
    }

    pub(crate) fn diagnostic(&self, line: usize, column: usize, message: String) -> Diagnostic {
        Diagnostic {
            source: self.source.clone(),
            line,
            column,
            message,
            related: Vec::new(),
        }
    }
}

impl AmeRuntime {
    pub(crate) fn finish_shortcut_capture(&mut self) -> Option<PendingShortcutCapture> {
        let pending = self.pending_shortcut_capture.take()?;
        self.states.remove(SHORTCUT_RECORDING_STATE);
        self.invalidate_view_tree();
        Some(pending)
    }

    pub(crate) fn capture_shortcut_key(
        &mut self,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> bool {
        let key = normalize_shortcut_key(key);
        if key.eq_ignore_ascii_case("Escape") {
            if let Some(capture) = self.finish_shortcut_capture() {
                // Keep the row ID and outcome together for hosts that persist shortcut changes.
                let result = format!("{}\t<canceled>", capture.binding_id);
                let _ = self.invoke_action_with_context(
                    &capture.action,
                    Some(ActionValue::Text(result)),
                    None,
                    modifiers,
                );
            }
            return true;
        }
        if matches!(
            key.to_ascii_lowercase().as_str(),
            "shift" | "control" | "ctrl" | "alt" | "super" | "meta"
        ) {
            return true;
        }

        let assignment = if modifiers.is_empty()
            && (key.eq_ignore_ascii_case("Backspace") || key.eq_ignore_ascii_case("Delete"))
        {
            String::new()
        } else {
            let mut parts = Vec::with_capacity(4);
            if modifiers.is_primary() {
                parts.push("Primary");
            } else {
                if modifiers.control {
                    parts.push("Ctrl");
                }
                if modifiers.super_key {
                    parts.push("Win");
                }
            }
            if modifiers.alt {
                parts.push("Alt");
            }
            if modifiers.shift {
                parts.push("Shift");
            }
            let printable_key = if key.chars().count() == 1 {
                key.to_ascii_uppercase()
            } else {
                key
            };
            let pattern = if parts.is_empty() {
                printable_key
            } else {
                format!("{}+{printable_key}", parts.join("+"))
            };
            if crate::event::Shortcut::parse(&pattern).is_err() {
                return true;
            }
            pattern
        };
        let Some(capture) = self.finish_shortcut_capture() else {
            return true;
        };
        if let Err(error) = self.set_binding(&capture.binding, Value::String(assignment.clone())) {
            eprintln!(
                "ame: could not record shortcut `{}`: {error}",
                capture.binding_id
            );
        }
        // The row ID disambiguates shared record actions; the binding itself is already updated.
        let result = format!("{}\t{assignment}", capture.binding_id);
        let _ = self.invoke_action_with_context(
            &capture.action,
            Some(ActionValue::Text(result)),
            None,
            modifiers,
        );
        true
    }
}
