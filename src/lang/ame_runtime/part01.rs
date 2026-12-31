use super::*;

impl AmeRuntime {
    pub fn declared_action_names(&self) -> Vec<String> {
        self.actions.keys().cloned().collect()
    }
    /// REQ-509: mapping of binding/state names to their `persist("...")` keys.
    /// Hosts use this, together with the pure `crate::persist` helpers, to save
    /// values on change and restore them at startup.
    pub fn persisted_bindings(&self) -> &HashMap<String, String> {
        &self.persist_bindings
    }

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
        self.invalidate_view_tree();
        Ok(())
    }

    /// Register (or replace) an in-memory RGBA bitmap for `Bitmap` widgets.
    ///
    /// `pixels` must contain exactly `width * height * 4` bytes in RGBA order.
    /// The bitmap is encoded as PNG once and stored under `(id, revision)` like
    /// any other host asset, so changing the revision swaps live thumbnails.
    pub fn register_bitmap(
        &mut self,
        id: impl Into<String>,
        revision: u64,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(), Diagnostic> {
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(self.diagnostic(1, 1, "bitmap dimensions must be 1..=8192".to_owned()));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| self.diagnostic(1, 1, "bitmap dimensions overflow".to_owned()))?;
        if pixels.len() != expected {
            return Err(self.diagnostic(
                1,
                1,
                format!("bitmap expects {expected} RGBA bytes, got {}", pixels.len()),
            ));
        }
        let image = image::RgbaImage::from_raw(width, height, pixels.to_vec())
            .ok_or_else(|| self.diagnostic(1, 1, "could not allocate bitmap pixels".to_owned()))?;
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut encoded, image::ImageFormat::Png)
            .map_err(|error| self.diagnostic(1, 1, format!("bitmap PNG encode failed: {error}")))?;
        let data = crate::asset::AssetData::new(crate::asset::AssetMime::Png, encoded.into_inner())
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        self.register_asset(id, revision, data)
    }

    /// Remove a previously registered `(id, revision)` asset entry, freeing
    /// host-supplied image bytes when thumbnails leave the active window.
    /// Returns `true` if an entry was removed.
    pub fn remove_asset(
        &mut self,
        id: impl Into<String>,
        revision: u64,
    ) -> Result<bool, Diagnostic> {
        let key = crate::asset::AssetKey::new(id, revision)
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        Ok(self.assets.remove(&key).is_some())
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
            if self
                .binding_types
                .get(name)
                .is_some_and(|ty| *ty != AmeType::String)
            {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("shortcut binding `{name}` must be a String binding"),
                ));
            }
            if !shortcut.is_empty() && crate::event::Shortcut::parse(shortcut).is_err() {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("invalid shortcut `{shortcut}` for binding `{name}`"),
                ));
            }
        }
        let mut previous: Vec<(String, Value)> = Vec::with_capacity(file.bindings.len());
        for (name, shortcut) in file.bindings {
            let old_value = self.states.get(&name).cloned();
            if let Err(error) = self.set_binding(&name, Value::String(shortcut)) {
                for (previous_name, previous_value) in previous {
                    let _ = self.set_binding(&previous_name, previous_value);
                }
                return Err(error);
            }
            if let Some(old_value) = old_value {
                previous.push((name, old_value));
            }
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

    /// Returns whether this runtime has any registered global shortcuts.
    pub fn has_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty()
    }

    /// Returns list of actions configured for command palette discovery.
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
    /// Refreshes reactive OS environment tokens read by `.ame` views.
    ///
    /// Hosts call this through `App::try_shared_view_tree*`; it is also safe to
    /// call directly after a safe-area, IME, or system-theme change.
    pub fn sync_environment_tokens(&mut self) {
        let is_dark = matches!(self.theme_mode, ThemeMode::Dark)
            || (matches!(self.theme_mode, ThemeMode::Light) && self.system_dark == Some(true));
        let _ = crate::platform::sync_theme_system_bars(is_dark);
        crate::platform::refresh_soft_keyboard_inset_from_platform();
        let safe = crate::platform::safe_area_insets();
        let ime = crate::platform::soft_keyboard_inset().height;
        let updates = [
            ("is_dark", Value::Bool(is_dark)),
            ("safe_area_top", Value::Float(f64::from(safe.top))),
            ("safe_area_right", Value::Float(f64::from(safe.right))),
            ("safe_area_bottom", Value::Float(f64::from(safe.bottom))),
            ("safe_area_left", Value::Float(f64::from(safe.left))),
            ("safe_top", Value::Float(f64::from(safe.top))),
            ("safe_right", Value::Float(f64::from(safe.right))),
            ("safe_bottom", Value::Float(f64::from(safe.bottom))),
            ("safe_left", Value::Float(f64::from(safe.left))),
            ("ime_height", Value::Float(f64::from(ime))),
        ];
        let mut changed = false;
        for (name, value) in updates {
            if self.states.get(name) != Some(&value) {
                self.states.insert(name.to_owned(), value);
                self.bump_binding_generation(name);
                changed = true;
            }
        }
        if changed {
            self.invalidate_view_tree();
        }
    }

    /// Public read-back of a declared binding. Hosts can assert that a value
    /// they pushed with `set_binding` reached the runtime without reaching
    /// into internal state.
    pub fn binding(&self, name: &str) -> Option<&Value> {
        self.states.get(name)
    }

    /// Replace one keyed record in a list binding without rebuilding the
    /// whole list on the host side. Returns `Ok(true)` when a row matched.
    /// The key is the first `String`/`Int` field of each record (normally `id`).
    pub fn patch_list_item(
        &mut self,
        list_name: &str,
        key_value: &str,
        record: Value,
    ) -> Result<bool, String> {
        let mut items = match self.states.get(list_name) {
            Some(Value::List(items)) => items.clone(),
            Some(other) => {
                return Err(format!(
                    "binding `{list_name}` is {}, not a list",
                    other.type_name()
                ));
            }
            None => return Err(format!("binding `{list_name}` does not exist")),
        };
        let identity = |item: &Value| -> Option<String> {
            let Value::Record(fields) = item else {
                return None;
            };
            for name in ["id", "key", "uuid"] {
                if let Some(value) = fields.get(name) {
                    match value {
                        Value::String(text) => return Some(text.clone()),
                        Value::Int(id) => return Some(id.to_string()),
                        _ => {}
                    }
                }
            }
            fields.values().find_map(|value| match value {
                Value::String(text) => Some(text.clone()),
                Value::Int(id) => Some(id.to_string()),
                _ => None,
            })
        };
        let Some(index) = items
            .iter()
            .position(|item| identity(item).as_deref() == Some(key_value))
        else {
            return Ok(false);
        };
        items[index] = record;
        self.set_binding(list_name, Value::List(items))
            .map_err(|error| error.to_string())?;
        Ok(true)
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

    /// Return the stable viewport range key for a named virtualized `ForEach`
    /// source and its 0-based occurrence ordinal, matching the keys accepted by
    /// `App::set_virtual_list_ranges`.
    pub fn for_each_viewport_id(&self, name: &str, index: usize) -> Option<String> {
        let source_index = *self.virtual_list_source_indices.get(name)?;
        Some(virtual_list_source_id(source_index, index))
    }
}
