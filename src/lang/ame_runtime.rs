use super::*;

/// configuration. Use [`AmeRuntime::view_tree`] to render and
/// [`AmeRuntime::invoke_action`] to execute a declared action.
#[derive(Debug)]
pub struct AmeRuntime {
    pub app_name: String,
    pub window: WindowConfig,
    pub(crate) edition: AmeEdition,
    pub(crate) theme: crate::theme::Theme,
    pub(crate) font_profile: Option<crate::font::FontProfile>,
    // Retain the selected preset separately because the C ABI reports light/dark
    // mode even when this runtime also carries per-app token overrides.
    pub(crate) theme_mode: ThemeMode,
    pub(crate) states: HashMap<String, Value>,
    pub(crate) state_types: HashMap<String, AmeType>,
    pub(crate) bindings: HashSet<String>,
    pub(crate) default_bindings: HashMap<String, Value>,
    pub(crate) shortcut_bindings: HashSet<String>,
    pub(crate) view: Widget,
    pub(crate) components: HashMap<String, Component>,
    pub(crate) binding_types: HashMap<String, AmeType>,
    pub(crate) select_option_ids: HashMap<String, Vec<String>>,
    pub(crate) records: HashMap<String, HashMap<String, AmeType>>,
    pub(crate) enum_variants: HashMap<u32, HashSet<String>>,
    pub(crate) enum_names: HashMap<u32, String>,
    pub(crate) record_names: HashMap<u32, String>,
    pub(crate) collection_types: HashMap<String, String>,
    pub(crate) actions: HashMap<String, Vec<ActionStatement>>,
    pub(crate) command_history: CommandHistory,
    pub(crate) selection_models: HashMap<String, SelectionModel>,
    pub(crate) action_metadata: HashMap<String, ActionMetadata>,
    pub(crate) app_event_sender: Option<crate::app::AppEventSender>,
    /// Host-owned outbox for `.ame`-proposed toasts. Desktop hosts can pop
    /// these on the next redraw to present however they want (banner, inbox,
    /// OS notification); headless hosts drain them with `drain_toasts()`.
    pub(crate) toast_queue: crate::notification::ToastQueue,
    /// Host-owned backup/version-history ledger. Ame does not snapshot app
    /// memory — hosts record snapshot metadata here and apply their own
    /// storage/retention decisions off `prune_backup_budget` results.
    pub(crate) backup_history: crate::backup::BackupHistory,
    /// Host-owned registry of saved/global searches. AmeUI keeps capacity,
    /// usage ranking and eviction; executing the search is the host's job.
    pub(crate) search_registry: crate::search::SavedSearchRegistry,
    /// When enabled, a `complete_backup(.., Failed, ..)` transition proposes a
    /// failure toast through the standard queue (AmeRuntime::drain_toasts).
    pub(crate) backup_failure_notify: bool,
    /// Action name → toast binding proposed by a `.toast(...)` modifier on a
    /// button. Drained by `invoke_action_with_context` — one entry per action
    /// id; `.toast` on a nested child wraps its immediate interactive surface.
    pub(crate) action_toasts: HashMap<String, crate::lang::list_binding::ActionToastBinding>,
    pub(crate) accessibility_adaptation: AccessibilityAdaptation,
    pub(crate) materials: HashMap<String, MaterialSpec>,
    pub(crate) settings: HashMap<String, SettingSpec>,
    pub(crate) window_snap: WindowSnapRules,
    pub(crate) workspace_restore: WorkspaceRestoreSpec,
    pub(crate) shortcut_conflict: ShortcutConflictSpec,
    pub(crate) shortcuts: Vec<Shortcut>,
    pub(crate) native_menus: Vec<NativeMenu>,
    pub(crate) translations: HashMap<String, HashMap<String, super::TranslationEntry>>,
    pub(crate) translation_locale_binding: Option<String>,
    pub(crate) translation_fallback_locale: Option<String>,
    pub(crate) host_actions: HashSet<String>,
    pub(crate) host_action_types: HashMap<String, AmeType>,
    pub(crate) drag_value_actions: HashSet<String>,
    pub(crate) current_modifiers: crate::event::KeyModifiers,
    pub(crate) pending_actions: Vec<HostAction>,
    pub(crate) pending_shortcut_capture: Option<PendingShortcutCapture>,
    pub(crate) virtual_list_ranges: HashMap<String, Range<usize>>,
    /// When semantics for "remembering" the total row count for a List binding
    /// so the host need not re-materialize the full source collection on every
    /// `set_virtual_list_ranges` refresh. `set_virtual_list_size` writes here.
    pub(crate) virtual_list_totals: HashMap<String, usize>,
    /// Remembers the absolute start index for a List binding that has been
    /// materialized with a partial window (REQ-355 phase 2); VirtualList
    /// lowering uses it to report correct absolute positions to the host.
    pub(crate) virtual_list_window_starts: HashMap<String, usize>,
    /// `.ame` bindings declared with the `undoable` prefix; changes to these
    /// are recorded into the global undo history (`undoable_log`).
    pub(crate) undoable_bindings: HashSet<String>,
    /// Global undo stack for `undoable` bindings; each entry remembers a
    /// snapshot of every tracked binding that changed during one action.
    pub(crate) undoable_log: crate::undo::UndoHistory<Vec<(String, Value)>>,
    /// Whether layout-move interpolation is on. Defaults false; set via
    /// `AmeRuntime::set_layout_motion_interpolation`.
    pub(crate) layout_motion_interpolation: bool,
    pub(crate) cached_view_tree: RefCell<Option<Arc<ViewTree>>>,
    // Bindings actually read by the most recently lowered tree. This lets
    // unrelated host state updates leave a valid tree cached.
    pub(crate) view_binding_dependencies: RefCell<HashSet<String>>,
    pub(crate) virtual_list_key_fields: HashMap<String, Vec<String>>,
    pub(crate) binding_generations: HashMap<String, u64>,
    pub(crate) binding_spans: HashMap<String, (usize, usize)>,
    /// `.ame` bindings declared with `= lazy` (host pushes slices later).
    pub(crate) lazy_bindings: HashSet<String>,
    pub(crate) validated_virtual_list_generations: HashMap<(String, String), u64>,
    pub(crate) tree_visibility_cache: TreeVisibilityCache,
    pub(crate) foreach_selection_cache: ForEachSelectionCache,
    pub(crate) virtual_list_source_indices: HashMap<String, usize>,
    pub(crate) frame_metrics_output: bool,
    pub(crate) layout_inspector_output: bool,
    /// Component-call memo (REQ-231): reusable subtree builds keyed on args
    /// and the generations of every binding the component body may read.
    pub(crate) component_memo: crate::lang::ComponentMemoCache,
    pub(crate) component_dependency_scans: crate::lang::ComponentDependencyScanCache,
    pub(crate) component_memo_hits: std::cell::Cell<u64>,
    pub(crate) component_memo_misses: std::cell::Cell<u64>,
    /// Haptic sink registered by the host; `None` (default) makes haptics
    /// a pure bookkeeping cost of a Vec::is_empty check.
    pub(crate) haptic_sink: Option<crate::haptics::HapticSink>,
    /// Haptics queued since the last `take_pending_haptics` drain.
    pub(crate) pending_haptics: Vec<crate::haptics::HapticEvent>,
    pub(crate) task_manager: Option<crate::task::TaskManager>,
    pub(crate) symbols: Vec<SymbolOccurrence>,
    pub(crate) task_status_bindings: HashMap<u64, runtime::tasks::TaskStatusBindings>,
    pub(crate) task_result_bindings: HashMap<u64, runtime::tasks::TaskResultBinding>,
    pub(crate) source: String,
    /// Host-owned image/asset registry (REQ-390): hosts register image bytes
    /// here with a stable key + revision; `AmeRuntime`'s `App::asset_store`
    /// returns a clone of this store so widgets like `AssetImage` can render
    /// in offscreen captures and native windows alike.
    pub(crate) assets: crate::asset::AssetStore,
    /// Non-fatal diagnostics recorded while lowering the current/last view
    /// tree (e.g. a Select binding matched no option and fell back to its
    /// previous/first valid id). Drained with `take_lowering_notes`.
    pub(crate) lowering_notes: RefCell<Vec<String>>,
    /// Per-Select-binding remembered option id; a later build with an
    /// unmatched binding falls back to this instead of canceling the tree.
    pub(crate) last_valid_select_ids: RefCell<HashMap<String, String>>,
}

impl AmeRuntime {
    /// Drains non-fatal lowering diagnostics recorded by the last tree build.
    pub fn take_lowering_notes(&self) -> Vec<String> {
        std::mem::take(&mut *self.lowering_notes.borrow_mut())
    }

    /// Register (or replace) an image asset for `AssetImage` widgets. The
    /// host supplies the bytes; Ame only stores and serves them. Keys are
    /// `(id, revision)` pairs, so a new revision shadows the old one.
    /// SVG payloads must be valid UTF-8.
    pub fn register_asset(
        &mut self,
        id: impl Into<String>,
        revision: u64,
        data: crate::asset::AssetData,
    ) -> Result<(), Diagnostic> {
        let key = crate::asset::AssetKey::new(id, revision)
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        self.assets.insert(key, Ok(data));
        Ok(())
    }

    /// Return the current key assignments as a versioned JSON document.
    /// The object is keyed by `.ame` binding name so hosts can persist it as-is.
    pub fn export_shortcut_bindings(&self) -> Result<String, Diagnostic> {
        let mut bindings = std::collections::BTreeMap::new();
        for name in &self.shortcut_bindings {
            let Some(Value::String(value)) = self.states.get(name) else {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("shortcut binding `{name}` is not a String"),
                ));
            };
            bindings.insert(name.clone(), value.clone());
        }
        serde_json::to_string(&ShortcutBindingsFile {
            version: 1,
            bindings,
        })
        .map_err(|error| self.diagnostic(1, 1, format!("could not serialize shortcuts: {error}")))
    }

    /// Import a versioned JSON document produced by `export_shortcut_bindings`.
    /// The update is validated in full before any live binding is changed.
    /// Serialize a host-owned `List<Record>` binding as versioned JSON suitable
    /// for app-settings persistence (Table `column_widths`, Table `selection`).
    /// Each record becomes one flat JSON object of Int/Float/Bool/String/null
    /// fields; enum and non-scalar fields are rejected.
    pub fn export_list_binding(&self, binding: &str) -> Result<String, Diagnostic> {
        if !self.bindings.contains(binding) {
            let (line, column) = self.binding_location(binding);
            return Err(self.diagnostic(line, column, format!("unknown binding `{binding}`")));
        }
        let Some(Value::List(items)) = self.states.get(binding) else {
            let (line, column) = self.binding_location(binding);
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{binding}` is not a List"),
            ));
        };
        let mut entries = Vec::with_capacity(items.len());
        for item in items {
            let Value::Record(fields) = item else {
                let (line, column) = self.binding_location(binding);
                return Err(self.diagnostic(
                    line,
                    column,
                    format!("binding `{binding}` contains a non-record item"),
                ));
            };
            let mut entry = std::collections::BTreeMap::new();
            for (field, value) in fields {
                let json = match value {
                    Value::Int(value) => serde_json::Value::from(*value),
                    Value::Float(value) => serde_json::Value::from(*value),
                    Value::Bool(value) => serde_json::Value::from(*value),
                    Value::String(value) => serde_json::Value::from(value.as_str()),
                    Value::Optional(Some(value)) => match value.as_ref() {
                        Value::Int(value) => serde_json::Value::from(*value),
                        Value::Float(value) => serde_json::Value::from(*value),
                        Value::Bool(value) => serde_json::Value::from(*value),
                        Value::String(value) => serde_json::Value::from(value.as_str()),
                        _ => {
                            return Err(self.diagnostic(
                                1,
                                1,
                                format!(
                                    "binding `{binding}` field `{field}` is not a scalar; nested values cannot be persisted"
                                ),
                            ));
                        }
                    },
                    Value::Optional(None) => serde_json::Value::Null,
                    _ => {
                        return Err(self.diagnostic(
                            1,
                            1,
                            format!(
                                "binding `{binding}` field `{field}` is not a scalar; nested values cannot be persisted"
                            ),
                        ));
                    }
                };
                entry.insert(field.clone(), json);
            }
            entries.push(entry);
        }
        serde_json::to_string(&crate::lang::BoundListFile {
            version: 1,
            binding: binding.to_owned(),
            entries,
        })
        .map_err(|error| {
            self.diagnostic(
                1,
                1,
                format!("could not serialize binding `{binding}`: {error}"),
            )
        })
    }

    /// Restore a `List<Record>` binding from JSON produced by
    /// `export_list_binding`. Validation happens in full before any live
    /// binding changes; on error the binding retains its previous value.
    pub fn import_list_binding(&mut self, binding: &str, json: &str) -> Result<(), Diagnostic> {
        let file: crate::lang::BoundListFile = serde_json::from_str(json).map_err(|error| {
            self.diagnostic(1, 1, format!("invalid binding settings JSON: {error}"))
        })?;
        if file.version != 1 {
            return Err(self.diagnostic(
                1,
                1,
                format!("unsupported binding settings version {}", file.version),
            ));
        }
        if file.binding != binding {
            return Err(self.diagnostic(
                1,
                1,
                format!(
                    "settings JSON is for binding `{}`, not the requested `{binding}`",
                    file.binding
                ),
            ));
        }
        let mut items = Vec::with_capacity(file.entries.len());
        for entry in file.entries {
            let mut fields = std::collections::BTreeMap::new();
            for (field, value) in entry {
                let record_value = match value {
                    serde_json::Value::Number(number) => {
                        if let Some(integer) = number.as_i64() {
                            Value::Int(integer)
                        } else if let Some(float) = number.as_f64() {
                            Value::Float(float)
                        } else {
                            return Err(self.diagnostic(
                                1,
                                1,
                                format!("field `{field}` contains an out-of-range number"),
                            ));
                        }
                    }
                    serde_json::Value::Bool(value) => Value::Bool(value),
                    serde_json::Value::String(value) => Value::String(value),
                    serde_json::Value::Null => Value::Optional(None),
                    _ => {
                        return Err(self.diagnostic(
                            1,
                            1,
                            format!(
                                "field `{field}` is not a scalar; nested values are not supported"
                            ),
                        ));
                    }
                };
                fields.insert(field, record_value);
            }
            items.push(Value::Record(fields));
        }
        // `set_binding` performs the full type/record/key validation; on a
        // bad entry it rejects the whole write, leaving the binding intact.
        self.set_binding(binding, Value::List(items))?;
        Ok(())
    }

    pub fn import_shortcut_bindings(&mut self, json: &str) -> Result<(), Diagnostic> {
        let file: ShortcutBindingsFile = serde_json::from_str(json).map_err(|error| {
            self.diagnostic(1, 1, format!("invalid shortcut settings JSON: {error}"))
        })?;
        if file.version != 1 {
            return Err(self.diagnostic(
                1,
                1,
                format!("unsupported shortcut settings version {}", file.version),
            ));
        }
        for (name, shortcut) in &file.bindings {
            if !self.shortcut_bindings.contains(name) {
                return Err(self.diagnostic(1, 1, format!("unknown shortcut binding `{name}`")));
            }
            if !shortcut.is_empty() && crate::event::Shortcut::parse(shortcut).is_err() {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("invalid shortcut `{shortcut}` for binding `{name}`"),
                ));
            }
        }
        for (name, shortcut) in file.bindings {
            self.set_binding(&name, Value::String(shortcut))?;
        }
        Ok(())
    }

    pub(crate) fn reset_shortcut_bindings(&mut self) {
        // Reset to the values declared in `.ame`, not empty strings: these are
        // the author's intended defaults and are captured before host edits.
        let defaults = self
            .shortcut_bindings
            .iter()
            .filter_map(|name| {
                self.default_bindings
                    .get(name)
                    .cloned()
                    .map(|value| (name.clone(), value))
            })
            .collect::<Vec<_>>();
        for (name, value) in defaults {
            let _ = self.set_binding(&name, value);
        }
    }

    /// Language edition selected by the project's `ame.toml` manifest.
    pub fn language_edition(&self) -> AmeEdition {
        self.edition
    }

    /// Returns selection model configured for a given target name.
    pub fn selection_model(&self, target: &str) -> Option<&SelectionModel> {
        self.selection_models.get(target)
    }

    /// Returns all registered selection models.
    pub fn selection_models(&self) -> &HashMap<String, SelectionModel> {
        &self.selection_models
    }

    pub fn accessibility_adaptation(&self) -> AccessibilityAdaptation {
        self.accessibility_adaptation
    }

    pub fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.materials.get(name)
    }

    pub fn materials(&self) -> &HashMap<String, MaterialSpec> {
        &self.materials
    }

    pub fn setting(&self, key: &str) -> Option<&SettingSpec> {
        self.settings.get(key)
    }

    pub fn settings(&self) -> &HashMap<String, SettingSpec> {
        &self.settings
    }

    pub fn window_snap(&self) -> &WindowSnapRules {
        &self.window_snap
    }

    pub fn workspace_restore(&self) -> &WorkspaceRestoreSpec {
        &self.workspace_restore
    }

    pub fn shortcut_conflict(&self) -> &ShortcutConflictSpec {
        &self.shortcut_conflict
    }

    /// Record a command into undo history.
    pub fn record_history(&mut self, command_name: &str) {
        if let Some(meta) = self.action_metadata.get(command_name) {
            let entry = HistoryEntry {
                command_name: command_name.to_string(),
                undo_action: meta.undo_action.clone(),
                redo_action: meta.redo_action.clone(),
            };
            self.command_history.record(entry);
        }
    }

    /// Perform automated undo, returning the action to invoke if available.
    pub fn undo(&mut self) -> Option<String> {
        let entry = self.command_history.pop_undo()?;
        entry.undo_action
    }

    /// Perform automated redo, returning the action to invoke if available.
    pub fn redo(&mut self) -> Option<String> {
        let entry = self.command_history.pop_redo()?;
        entry.redo_action
    }

    pub fn can_undo(&self) -> bool {
        self.command_history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.command_history.can_redo()
    }

    /// Returns action metadata for a given action name.
    pub fn action_metadata(&self, name: &str) -> Option<&ActionMetadata> {
        self.action_metadata.get(name)
    }

    /// Returns all registered action metadata.
    pub fn actions_metadata(&self) -> &HashMap<String, ActionMetadata> {
        &self.action_metadata
    }

    /// Returns list of actions configured for command palette discovery.
    /// Returns whether this runtime has any registered global shortcuts.
    pub fn has_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty()
    }

    pub fn palette_actions(&self) -> Vec<(&str, &ActionMetadata)> {
        self.action_metadata
            .iter()
            .filter(|(_, meta)| meta.palette)
            .map(|(name, meta)| (name.as_str(), meta))
            .collect()
    }

    pub fn state(&self, name: &str) -> Option<&Value> {
        self.states.get(name)
    }

    /// Returns the per-binding mutation generation counters. Purely a
    /// diagnostics/monitoring surface; hosts normally never read this.
    pub fn binding_generations(&self) -> &HashMap<String, u64> {
        &self.binding_generations
    }

    /// Enable periodic frame timing output for an interactive development preview.
    pub fn set_frame_metrics_output(&mut self, enabled: bool) {
        self.frame_metrics_output = enabled;
    }

    /// Enable layout-bound overlays in an interactive development preview.
    pub fn set_layout_inspector_output(&mut self, enabled: bool) {
        self.layout_inspector_output = enabled;
    }

    /// Exposes declared state values to an embedding host without requiring it
    /// to inspect the serialized view tree.
    pub fn states(&self) -> &HashMap<String, Value> {
        &self.states
    }

    /// Update a host-owned value bound to the UI. The value must keep the type
    /// declared by the `.ame` source.
    pub fn set_binding(&mut self, name: &str, value: Value) -> Result<(), Diagnostic> {
        let (root_name, nested_path) = name
            .split_once('.')
            .map_or((name, None), |(root, path)| (root, Some(path)));
        let (line, column) = self
            .binding_spans
            .get(name)
            .or_else(|| self.binding_spans.get(root_name))
            .copied()
            .unwrap_or((1, 1));
        if !self.bindings.contains(name) {
            return Err(self.diagnostic(line, column, format!("unknown binding `{name}`")));
        }
        if nested_path.is_some() && !self.bindings.contains(root_name) {
            return Err(self.diagnostic(
                line,
                column,
                format!("nested binding `{name}` has no host-owned root binding"),
            ));
        }
        // A host write that leaves a Select binding on a value the widget
        // cannot represent would fail tree lowering and blank the whole
        // window; reject it here so the last valid binding is retained.
        if let Some(allowed) = self.select_option_ids.get(name)
            && let Value::String(value) = &value
            && !allowed.iter().any(|id| id == value)
        {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{name}` value `{value}` is not one of its Select options"),
            ));
        }
        // FAST PATH: If the incoming value is identical to the currently stored value,
        // we can immediately return Ok(()). The existing value has already passed all
        // type verification, enum checking, and non-finite number checks when it was stored.
        let previous_value = nested_path
            .and_then(|path| {
                self.states
                    .get(root_name)
                    .and_then(|root| value_at_path(root, path))
            })
            .or_else(|| self.states.get(name));
        if previous_value == Some(&value) {
            return Ok(());
        }
        let Some(expected) = self.binding_types.get(name) else {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{name}` has no declared type; runtime state is inconsistent"),
            ));
        };
        if contains_non_finite_float(&value) {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{name}` cannot contain a non-finite Float"),
            ));
        }
        if let AmeType::Enum(enum_id) = expected {
            let is_valid = matches!(&value, Value::String(case)
                if self.enum_variants.get(enum_id).is_some_and(|variants| variants.contains(case)));
            if !is_valid {
                let type_name = self
                    .enum_names
                    .get(enum_id)
                    .map(String::as_str)
                    .unwrap_or("enum");
                return Err(self.diagnostic(
                    line,
                    column,
                    format!("binding `{name}` expects a valid `{type_name}` case"),
                ));
            }
        }
        let item_record = self.collection_types.get(name).map(String::as_str);
        // JSON has one numeric representation in JavaScript, and encoders in
        // several hosts serialize an integral Float (for example 1.0) as an
        // integer token. The declared binding type is authoritative, so accept
        // a safe integer token for Float fields and normalize it here.
        let value = normalize_binding_numbers(*expected, item_record, value, &self.records);
        let value = optionalize(*expected, value);
        // In case normalization changed the representation, check if the normalized value equals previous value.
        if previous_value == Some(&value) {
            return Ok(());
        }
        let list_validation = if *expected == AmeType::ListRecord {
            item_record.and_then(|record_name| {
                self.records.get(record_name).map(|record_fields| {
                    let key_fields = self
                        .virtual_list_key_fields
                        .get(name)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    validate_list_record_binding(
                        &value,
                        record_fields,
                        key_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                })
            })
        } else {
            None
        };
        if let Some(result) = list_validation {
            if let Err(error) = result {
                match error {
                    ListBindingValidationError::TypeMismatch => {
                        let expected_name = item_record
                            .map(|item| format!("List<{item}>"))
                            .unwrap_or_else(|| expected.name().to_owned());
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "binding `{name}` expects {expected_name}, got {}",
                                value.type_name()
                            ),
                        ));
                    }
                    ListBindingValidationError::Key(message) => {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!("binding `{name}`: {message}"),
                        ));
                    }
                }
            }
        } else if !value_matches_type(
            expected,
            item_record,
            &value,
            &self.records,
            &self.enum_variants,
        ) {
            let expected_name = item_record
                .map(|item| format!("List<{item}>"))
                .unwrap_or_else(|| expected.name().to_owned());
            return Err(self.diagnostic(
                line,
                column,
                format!(
                    "binding `{name}` expects {expected_name}, got {}",
                    value.type_name()
                ),
            ));
        }
        let generation = self.binding_generations.entry(name.to_owned()).or_default();
        *generation = generation.saturating_add(1);
        let generation = *generation;
        if let Some(key_fields) = self.virtual_list_key_fields.get(name) {
            for key_field in key_fields {
                self.validated_virtual_list_generations
                    .insert((name.to_owned(), key_field.clone()), generation);
            }
        }
        if let Some(path) = nested_path {
            let Some(mut root) = self.states.get(root_name).cloned() else {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("nested binding `{name}` has no runtime root value"),
                ));
            };
            if !set_value_at_path(&mut root, path, value) {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("nested binding path `{name}` no longer matches its record"),
                ));
            }
            self.states.insert(root_name.to_owned(), root);
        } else {
            self.states.insert(name.to_owned(), value);
        }
        self.invalidate_view_tree_for_bindings(&[name.to_owned()]);
        Ok(())
    }

    /// Applies a typed sequence of edits to a host-owned `List<Record>` binding
    /// atomically, returning the resulting row count. Every edit is validated
    /// before any state changes; a failing edit (out-of-bounds index, or a value
    /// that fails record/field validation or produces duplicate VirtualList keys)
    /// leaves the binding completely untouched. This is the incremental
    /// list-update path hosts use instead of swapping the whole binding via
    /// `set_binding` when only a few rows changed.
    pub fn apply_list_patch(
        &mut self,
        binding: &str,
        edits: &[ListEdit],
    ) -> Result<usize, Diagnostic> {
        let (line, column) = self.binding_spans.get(binding).copied().unwrap_or((1, 1));
        if !self.bindings.contains(binding) {
            return Err(self.diagnostic(line, column, format!("unknown binding `{binding}`")));
        }
        let Some(expected) = self.binding_types.get(binding).copied() else {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{binding}` has no declared type; runtime state is inconsistent"),
            ));
        };
        if expected != AmeType::ListRecord {
            return Err(self.diagnostic(
                line,
                column,
                format!(
                    "binding `{binding}` is not a List<Record>; apply_list_patch only edits lists"
                ),
            ));
        }
        let Some(record_name) = self.collection_types.get(binding).cloned() else {
            return Err(self.diagnostic(
                line,
                column,
                format!(
                    "binding `{binding}` has no declared record type; runtime state is inconsistent"
                ),
            ));
        };
        let Some(record_fields) = self.records.get(&record_name).cloned() else {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{binding}` references unknown record type `{record_name}`"),
            ));
        };
        let key_fields = self
            .virtual_list_key_fields
            .get(binding)
            .cloned()
            .unwrap_or_default();
        let Some(Value::List(items)) = self.states.get(binding).cloned() else {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{binding}` is not bound to a List"),
            ));
        };
        let mut patched = items;
        for edit in edits {
            match edit {
                ListEdit::Replace { index, record } => {
                    if *index >= patched.len() {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "apply_list_patch replace `{index}` out of bounds (len {})",
                                patched.len()
                            ),
                        ));
                    }
                    validate_patch_record(
                        record,
                        &record_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                    .map_err(|error| self.diagnostic(line, column, error))?;
                    patched[*index] = record.clone();
                }
                ListEdit::Insert { index, record } => {
                    if *index > patched.len() {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "apply_list_patch insert `{index}` out of bounds (len {})",
                                patched.len()
                            ),
                        ));
                    }
                    validate_patch_record(
                        record,
                        &record_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                    .map_err(|error| self.diagnostic(line, column, error))?;
                    patched.insert(*index, record.clone());
                }
                ListEdit::Delete { index } => {
                    if *index >= patched.len() {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "apply_list_patch delete `{index}` out of bounds (len {})",
                                patched.len()
                            ),
                        ));
                    }
                    patched.remove(*index);
                }
                ListEdit::Move { from, to } => {
                    if *from >= patched.len() {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "apply_list_patch move `from` `{from}` out of bounds (len {})",
                                patched.len()
                            ),
                        ));
                    }
                    if *to >= patched.len() {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "apply_list_patch move `to` `{to}` out of bounds (len {})",
                                patched.len()
                            ),
                        ));
                    }
                    let item = patched.remove(*from);
                    patched.insert(*to, item);
                }
            }
        }
        // Re-validate the full patched list for key uniqueness / duplicate triples.
        // Field-level check per edit guarantees the record bodies are sound, so
        // the remaining failure mode is a duplicate key across rows.
        crate::lang::validate_list_record_binding(
            &Value::List(patched.clone()),
            &record_fields,
            &key_fields,
            &self.records,
            &self.enum_variants,
        )
        .map_err(|error| match error {
            crate::lang::ListBindingValidationError::TypeMismatch => self.diagnostic(
                line,
                column,
                format!("binding `{binding}` patch produced a record that does not match the declared schema"),
            ),
            crate::lang::ListBindingValidationError::Key(message) => {
                self.diagnostic(line, column, format!("binding `{binding}` patch rejected: {message}"))
            }
        })?;
        // Commit: write the patched list, bump generation, and invalidate the
        // view tree exactly like set_binding does for a full swap.
        let generation = self
            .binding_generations
            .entry(binding.to_owned())
            .or_default();
        *generation = generation.saturating_add(1);
        let generation = *generation;
        for key_field in &key_fields {
            self.validated_virtual_list_generations
                .insert((binding.to_owned(), key_field.clone()), generation);
        }
        self.states.insert(binding.to_owned(), Value::List(patched));
        // Notification mirror of set_binding: hosts that watch generations
        // observe a monotonic bump only when the list actually changed.
        self.invalidate_view_tree_for_bindings(&[binding.to_owned()]);
        Ok(self
            .states
            .get(binding)
            .and_then(|value| match value {
                Value::List(items) => Some(items.len()),
                _ => None,
            })
            .unwrap_or(0))
    }

    /// Haptic hook. Hosts register a sink that receives one `HapticEvent`
    /// per user-confirmed action (button tap, selection change, stepper tick).
    /// The sink fires on the calling thread; hosts that prefer batching can
    /// leave the sink unset and drain via `take_pending_haptics`.
    pub fn set_haptic_sink(
        &mut self,
        sink: impl FnMut(&crate::haptics::HapticEvent) + Send + 'static,
    ) {
        self.haptic_sink = Some(crate::haptics::HapticSink(Box::new(sink)));
    }

    /// Removes a previously registered haptic sink.
    pub fn clear_haptic_sink(&mut self) {
        self.haptic_sink = None;
    }

    /// Drains the haptic queue in FIFO order.
    pub fn take_pending_haptics(&mut self) -> Vec<crate::haptics::HapticEvent> {
        std::mem::take(&mut self.pending_haptics)
    }

    /// Classification used by the runtime on the user-confirmed action path.
    pub(crate) fn haptic_kind_for_target(
        &self,
        target: crate::view::ViewId,
    ) -> crate::haptics::HapticKind {
        let Some(tree) = self.cached_view_tree_arc().ok() else {
            return crate::haptics::HapticKind::Tap;
        };
        let Some(node) = tree.node(target) else {
            return crate::haptics::HapticKind::Tap;
        };
        match &node.kind {
            crate::view::ViewKind::SelectionItem { .. } => crate::haptics::HapticKind::Selection,
            crate::view::ViewKind::Pagination { .. } => crate::haptics::HapticKind::Step,
            crate::view::ViewKind::Stepper { .. } => crate::haptics::HapticKind::Step,
            crate::view::ViewKind::Slider { .. } => crate::haptics::HapticKind::Step,
            _ => crate::haptics::HapticKind::Tap,
        }
    }

    /// Classify-emits exactly one haptic for a user-confirmed action, keyed
    /// to the host-declared action id.
    pub(crate) fn fire_haptic(
        &mut self,
        kind: crate::haptics::HapticKind,
        action_id: impl Into<String>,
    ) {
        let event = crate::haptics::HapticEvent::new(kind, action_id);
        if let Some(sink) = self.haptic_sink.as_mut() {
            (sink.0)(&event);
        }
        self.pending_haptics.push(event);
    }

    /// Snapshot every `.ame` `undoable` binding's current value. Used by
    /// the undoable log to capture an atomic step across multiple bindings.
    pub(crate) fn snapshot_undoable_bindings(&self) -> Vec<(String, Value)> {
        self.undoable_bindings
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    self.states.get(name).cloned().unwrap_or(Value::Int(0)),
                )
            })
            .collect()
    }

    /// Restore a tracked snapshot: writes each binding via the normal binding
    /// validation path so the view tree invalidates cleanly.
    pub(crate) fn restore_undoable_snapshot(
        &mut self,
        snapshot: Vec<(String, Value)>,
    ) -> Result<(), Diagnostic> {
        // Snapshot values come from the runtime's own state so `set_binding`
        // should never reject them; roll every written binding back if one
        // fails so an undo step is all-or-nothing across multiple bindings.
        let previous: Vec<(String, Value)> = snapshot
            .iter()
            .map(|(name, _)| {
                (
                    name.clone(),
                    self.states.get(name).cloned().unwrap_or(Value::Int(0)),
                )
            })
            .collect();
        for (index, (name, value)) in snapshot.iter().enumerate() {
            if let Err(error) = self.set_binding(name, value.clone()) {
                for (prev_name, prev_value) in previous.into_iter().take(index) {
                    let _ = self.set_binding(&prev_name, prev_value);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    /// Per-binding undo history for `.ame` `undoable bind` declarations.
    pub fn undoable_undo_if_applicable(&mut self) -> bool {
        let Some(_) = self.undoable_log.undo() else {
            return false;
        };
        let snapshot = self.undoable_log.current().clone();
        if self.restore_undoable_snapshot(snapshot).is_err() {
            // Rewind the history so an incomplete undo is not presented as done.
            let _ = self.undoable_log.redo();
            return false;
        }
        true
    }

    /// Per-binding redo history mirrors `undoable_undo_if_applicable`.
    pub fn undoable_redo_if_applicable(&mut self) -> bool {
        let Some(_) = self.undoable_log.redo() else {
            return false;
        };
        let snapshot = self.undoable_log.current().clone();
        if self.restore_undoable_snapshot(snapshot).is_err() {
            let _ = self.undoable_log.undo();
            return false;
        }
        true
    }

    /// Parser-resolved symbol occurrences for the language server.
    pub fn symbols(&self) -> &[SymbolOccurrence] {
        &self.symbols
    }

    /// Take the next named event emitted by a host action declaration.
    /// Direct-binding updates remain queued for [`Self::take_pending_event`].
    pub fn take_pending_action(&mut self) -> Option<String> {
        let index = self
            .pending_actions
            .iter()
            .position(|event| !event.is_binding_update())?;
        Some(self.pending_actions.remove(index).name)
    }

    /// Take a named host event together with its typed control value, if any.
    pub fn take_pending_event(&mut self) -> Option<HostAction> {
        if self.pending_actions.is_empty() {
            None
        } else {
            Some(self.pending_actions.remove(0))
        }
    }

    /// Launch a minimal desktop preview for this `.ame` program. Applications
    /// should embed the runtime in their host so host actions can be handled.
    pub fn run(self) -> Result<(), winit::error::EventLoopError> {
        crate::app::run(self)
    }

    /// Launch this `.ame` program from an Android `android_main` entry point.
    /// The `AndroidApp` handle connects winit to NativeActivity surface and
    /// lifecycle events.
    #[cfg(target_os = "android")]
    pub fn run_android(
        self,
        android_app: crate::app::AndroidApp,
    ) -> Result<(), winit::error::EventLoopError> {
        crate::app::run_android(android_app, self)
    }

    /// Launches a native preview and recompiles the source after each saved edit.
    /// A failed compile is reported to stderr while the last valid UI stays open.
    pub fn run_with_reload(
        self,
        path: impl Into<PathBuf>,
        initial_source: String,
    ) -> Result<(), winit::error::EventLoopError> {
        let path = path.into();
        let frame_metrics_output = self.frame_metrics_output;
        let layout_inspector_output = self.layout_inspector_output;
        crate::app::run_with(move |context| {
            let revision = context.state(0_u64);
            let (sender, receiver) = mpsc::channel();
            let (watch_sender, watch_receiver) = mpsc::channel();
            let watcher_wake = watch_sender.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let watcher_stop = Arc::clone(&stop);
            let watcher_revision = revision.clone();
            let watcher_path = path.clone();
            if let Err(error) = thread::Builder::new()
                .name("ame-preview-watch".to_owned())
                .spawn(move || {
                    watch_source(
                        watcher_path,
                        initial_source,
                        sender,
                        watcher_wake,
                        watch_receiver,
                        watcher_revision,
                        watcher_stop,
                    );
                })
            {
                eprintln!("amec preview: could not start file watcher: {error}");
            }
            PreviewApp {
                runtime: self,
                frame_metrics_output,
                layout_inspector_output,
                reload_error: None,
                receiver,
                revision,
                stop,
                watch_wake: watch_sender,
            }
        })
    }
}
