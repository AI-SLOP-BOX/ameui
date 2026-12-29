use super::*;

impl AmeRuntime {
    pub(crate) fn bump_binding_generation(&mut self, name: &str) -> u64 {
        let generation = {
            let entry = self.binding_generations.entry(name.to_owned()).or_default();
            *entry = entry.saturating_add(1);
            *entry
        };
        if let Some(key_fields) = self.virtual_list_key_fields.get(name) {
            for key_field in key_fields {
                self.validated_virtual_list_generations
                    .insert((name.to_owned(), key_field.clone()), generation);
            }
        }
        if let Some((root, _)) = name.split_once('.') {
            for (index, _) in name.match_indices('.') {
                let ancestor = &name[..index];
                let entry = self
                    .binding_generations
                    .entry(ancestor.to_owned())
                    .or_default();
                *entry = entry.saturating_add(1);
            }
            let entry = self.binding_generations.entry(root.to_owned()).or_default();
            *entry = entry.saturating_add(1);
        } else {
            let prefix = format!("{name}.");
            for (key, entry) in &mut self.binding_generations {
                if key.starts_with(&prefix) {
                    *entry = entry.saturating_add(1);
                }
            }
        }
        generation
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
                    ListBindingValidationError::FieldMismatch(detail) => {
                        let expected_name = item_record
                            .map(|item| format!("List<{item}>"))
                            .unwrap_or_else(|| expected.name().to_owned());
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!("binding `{name}` expects {expected_name} ({name}{detail})"),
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
        self.bump_binding_generation(name);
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
            if let Some(&handle) = self.binding_handles.get(name) {
                let _ = self.binding_arena.set(handle, value.clone());
            }
            self.states.insert(name.to_owned(), value);
        }
        self.refresh_binding_arena_paths(name);
        let leaf_only_fast_path = !name.contains('.')
            && self.binding_handles.contains_key(name)
            && self.can_fast_path_leaf_update();
        if !leaf_only_fast_path {
            self.invalidate_view_tree_for_bindings(&[name.to_owned()]);
        }
        Ok(())
    }

    pub fn resolve_state_path(
        &mut self,
        path: &crate::retained_tree::StatePath,
    ) -> Option<crate::retained_tree::BindingHandle> {
        let name = path
            .segments
            .iter()
            .map(|seg| match seg {
                crate::retained_tree::StatePathSegment::Field(f) => f.clone(),
                crate::retained_tree::StatePathSegment::KeyedId(id) => format!("id:{id}"),
                crate::retained_tree::StatePathSegment::Index(i) => i.to_string(),
            })
            .collect::<Vec<_>>()
            .join(".");
        if let Some(&handle) = self.binding_handles.get(&name) {
            return Some(handle);
        }
        let initial = self.states.get(&name)?.clone();
        let handle = self.binding_arena.resolve_or_insert(path.clone(), initial);
        self.binding_handles.insert(name.clone(), handle);
        self.binding_handle_names.insert(handle, name);
        Some(handle)
    }

    pub fn binding_handle(&self, name: &str) -> Option<crate::retained_tree::BindingHandle> {
        self.binding_handles.get(name).copied()
    }

    pub fn get_binding_by_handle(
        &self,
        handle: crate::retained_tree::BindingHandle,
    ) -> Option<&Value> {
        self.binding_arena.get(handle)
    }

    fn refresh_binding_arena_paths(&mut self, name: &str) {
        let mut candidates = Vec::new();
        let mut end = name.len();
        loop {
            candidates.push(name[..end].to_owned());
            match name[..end].rfind('.') {
                Some(position) => end = position,
                None => break,
            }
        }
        for candidate in candidates {
            let Some(handle) = self.binding_handles.get(&candidate).copied() else {
                continue;
            };
            let value = self
                .states
                .get(&candidate)
                .cloned()
                .or_else(|| {
                    let (root, path) = candidate.split_once('.')?;
                    let root_value = self.states.get(root)?;
                    value_at_path(root_value, path).cloned()
                });
            if let Some(value) = value {
                let _ = self.binding_arena.set(handle, value);
            }
        }
    }

    pub fn set_binding_by_handle(
        &mut self,
        handle: crate::retained_tree::BindingHandle,
        value: Value,
    ) -> Result<bool, Diagnostic> {
        let Some(name) = self.binding_handle_names.get(&handle).cloned() else {
            return Err(self.diagnostic(1, 1, "stale or unknown binding handle".to_owned()));
        };
        if self.binding_arena.get(handle) == Some(&value) {
            return Ok(false);
        }
        self.set_binding(&name, value)?;
        Ok(true)
    }

    /// Subscribes a retained leaf node to `handle` for direct fast-path updates.
    pub fn subscribe_leaf_binding(
        &mut self,
        handle: crate::retained_tree::BindingHandle,
        node: crate::retained_tree::RetainedNodeId,
        target: crate::retained_tree::LeafPropTarget,
    ) -> bool {
        self.binding_arena.subscribe_leaf_prop(handle, node, target)
    }

    /// Returns `true` when all dirty bindings in `binding_arena` target leaf
    /// properties only and can bypass `AmeRuntime::view_tree()` re-lowering.
    pub fn can_fast_path_leaf_update(&self) -> bool {
        self.binding_arena.can_fast_path_dirty()
    }

    /// Unsubscribes any `RetainedNodeId`s swept during the last `RetainedTree`
    /// reconciliation from `binding_arena` so unmounted nodes never retain stale subscriptions.
    pub fn unsubscribe_swept_nodes(
        &mut self,
        retained: &mut crate::retained_tree::RetainedTree,
    ) -> usize {
        let swept = retained.take_last_swept_ids();
        self.binding_arena.unsubscribe_nodes(&swept)
    }

    /// Applies dirty leaf-only binding updates directly to `view_tree` and
    /// `retained` in-place, refreshing `cached_view_tree` without re-running
    /// `AmeRuntime::view_tree()` lowering.
    pub fn try_drain_leaf_fast_path(
        &mut self,
        retained: &mut crate::retained_tree::RetainedTree,
        view_tree: &mut crate::view::ViewTree,
    ) -> bool {
        let Some(updates) = self.binding_arena.drain_dirty_leaf_updates() else {
            return false;
        };
        for (node_id, handle, target) in updates {
            if let (Some(value), Some(view_id)) = (
                self.binding_arena.get(handle),
                retained.get(node_id).map(|n| n.view_id),
            ) && apply_leaf_value_to_view_node(&mut view_tree.root, view_id, target, value)
            {
                retained.apply_leaf_prop_dirty(node_id, target);
            }
        }
        *self.cached_view_tree.borrow_mut() = Some(std::sync::Arc::new(view_tree.clone()));
        true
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
                    if contains_non_finite_float(record) {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!("binding `{binding}` cannot contain a non-finite Float"),
                        ));
                    }
                    let normalized = match normalize_binding_numbers(
                        AmeType::ListRecord,
                        Some(&record_name),
                        Value::List(vec![record.clone()]),
                        &self.records,
                    ) {
                        Value::List(mut one) if one.len() == 1 => one.remove(0),
                        _ => record.clone(),
                    };
                    validate_patch_record(
                        &normalized,
                        &record_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                    .map_err(|error| self.diagnostic(line, column, error))?;
                    patched[*index] = normalized;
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
                    if contains_non_finite_float(record) {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!("binding `{binding}` cannot contain a non-finite Float"),
                        ));
                    }
                    let normalized = match normalize_binding_numbers(
                        AmeType::ListRecord,
                        Some(&record_name),
                        Value::List(vec![record.clone()]),
                        &self.records,
                    ) {
                        Value::List(mut one) if one.len() == 1 => one.remove(0),
                        _ => record.clone(),
                    };
                    validate_patch_record(
                        &normalized,
                        &record_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                    .map_err(|error| self.diagnostic(line, column, error))?;
                    patched.insert(*index, normalized);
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
            crate::lang::ListBindingValidationError::FieldMismatch(detail) => self.diagnostic(
                line,
                column,
                format!("binding `{binding}` patch rejected ({binding}{detail})"),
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
        self.refresh_binding_arena_paths(binding);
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
    /// Maximum buffered haptic events retained when a host does not drain
    /// `take_pending_haptics` (prevents unbounded growth in standalone apps).
    pub(crate) const MAX_PENDING_HAPTICS: usize = 64;

    pub(crate) fn fire_haptic(
        &mut self,
        kind: crate::haptics::HapticKind,
        action_id: impl Into<String>,
    ) {
        let event = crate::haptics::HapticEvent::new(kind, action_id);
        if let Some(sink) = self.haptic_sink.as_mut() {
            (sink.0)(&event);
        }
        if self.pending_haptics.len() >= Self::MAX_PENDING_HAPTICS {
            let overflow = self.pending_haptics.len() + 1 - Self::MAX_PENDING_HAPTICS;
            self.pending_haptics.drain(0..overflow);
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
}

pub(super) fn apply_leaf_value_to_view_node(
    node: &mut crate::view::ViewNode,
    target_id: crate::view::ViewId,
    target: crate::retained_tree::LeafPropTarget,
    value: &Value,
) -> bool {
    if node.id == target_id {
        return match (&mut node.kind, target) {
            (
                crate::view::ViewKind::Text(text) | crate::view::ViewKind::SelectableText(text),
                crate::retained_tree::LeafPropTarget::TextContent,
            ) => {
                *text = match value {
                    Value::String(s) => s.clone(),
                    Value::Int(i) => i.to_string(),
                    Value::Float(f) => f.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => return false,
                };
                true
            }
            (
                crate::view::ViewKind::Slider {
                    value: v, min, max, ..
                },
                crate::retained_tree::LeafPropTarget::SliderValue,
            ) => {
                let next = match value {
                    Value::Float(f) => *f as f32,
                    Value::Int(i) => *i as f32,
                    _ => return false,
                };
                if !next.is_finite() {
                    return false;
                }
                *v = next.clamp(*min, *max);
                true
            }
            (
                crate::view::ViewKind::ProgressBar { value: v },
                crate::retained_tree::LeafPropTarget::ProgressBarValue,
            ) => {
                let next = match value {
                    Value::Int(i) => (*i).clamp(0, 100) as u8,
                    Value::Float(f) if f.is_finite() => f.round().clamp(0.0, 100.0) as u8,
                    _ => return false,
                };
                *v = next;
                true
            }
            (
                crate::view::ViewKind::Button { disabled, .. },
                crate::retained_tree::LeafPropTarget::ButtonDisabled,
            ) => {
                if let Value::Bool(b) = value {
                    *disabled = *b;
                    true
                } else {
                    false
                }
            }
            (
                crate::view::ViewKind::Button { tone, .. },
                crate::retained_tree::LeafPropTarget::ButtonTone,
            ) => {
                if let Value::String(s) = value {
                    *tone = match s.as_str() {
                        "primary" => crate::view::ButtonTone::Primary,
                        "secondary" => crate::view::ButtonTone::Secondary,
                        "destructive" => crate::view::ButtonTone::Destructive,
                        _ => return false,
                    };
                    true
                } else {
                    false
                }
            }
            (
                crate::view::ViewKind::Opacity { opacity, .. },
                crate::retained_tree::LeafPropTarget::Opacity,
            ) => {
                let next = match value {
                    Value::Float(f) => *f as f32,
                    Value::Int(i) => *i as f32,
                    _ => return false,
                };
                if !next.is_finite() {
                    return false;
                }
                *opacity = next.clamp(0.0, 1.0);
                true
            }
            _ => false,
        };
    }
    for child in &mut node.children {
        if apply_leaf_value_to_view_node(child, target_id, target, value) {
            return true;
        }
    }
    false
}
