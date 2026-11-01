use super::*;

impl AmeRuntime {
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

    /// Record a host-owned edit into undo history. State-changing declarative
    /// commands are recorded automatically after a successful invocation.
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

    /// Returns the unified command view of declared actions, menu entries,
    /// and currently active shortcuts for editor tooling and host menus.
    pub fn command_registry(&self) -> crate::command::CommandRegistry {
        use crate::command::Command;

        let mut registry = crate::command::CommandRegistry::default();
        let mut ids: Vec<String> = self.actions.keys().cloned().collect();
        ids.extend(self.host_actions.iter().cloned());
        ids.extend(self.action_metadata.keys().cloned());
        for menu in &self.native_menus {
            ids.extend(menu.items.iter().map(|item| item.id.clone()));
        }
        ids.sort();
        ids.dedup();

        for id in ids {
            let metadata = self.action_metadata.get(&id);
            let menu_item = self
                .native_menus
                .iter()
                .flat_map(|menu| &menu.items)
                .find(|item| item.id == id);
            let mut command = Command::new(
                id.clone(),
                metadata
                    .and_then(|metadata| metadata.label.as_deref())
                    .or_else(|| menu_item.map(|item| item.label.as_str()))
                    .unwrap_or(&id),
            )
            .enabled(menu_item.is_none_or(|item| item.enabled));
            if let Some(metadata) = metadata {
                if let Some(description) = &metadata.description {
                    command = command.description(description.clone());
                }
                command = command
                    .in_palette(metadata.palette)
                    .in_context_menu(metadata.context_menu);
                if let Some(undo) = &metadata.undo_action {
                    command = command.undo_action(undo.clone());
                }
                if let Some(redo) = &metadata.redo_action {
                    command = command.redo_action(redo.clone());
                }
            }
            let _ = registry.register(command);
        }

        for shortcut in &self.shortcuts {
            let parsed = if let Some(binding) = &shortcut.binding {
                match self.states.get(binding) {
                    Some(Value::String(pattern)) => crate::event::Shortcut::parse(pattern).ok(),
                    _ => None,
                }
            } else {
                let platform = crate::platform::DesktopPlatform::current();
                Some(crate::event::Shortcut::new(
                    normalize_shortcut_key(&shortcut.key),
                    crate::event::KeyModifiers {
                        control: shortcut.modifiers.control
                            || (shortcut.modifiers.primary
                                && platform != crate::platform::DesktopPlatform::MacOs),
                        super_key: shortcut.modifiers.super_key
                            || (shortcut.modifiers.primary
                                && platform == crate::platform::DesktopPlatform::MacOs),
                        shift: shortcut.modifiers.shift,
                        alt: shortcut.modifiers.alt,
                    },
                ))
            };
            if let Some(parsed) = parsed {
                let _ = registry.add_shortcut(&shortcut.action, parsed);
            }
        }

        // Keep the runtime's established dynamic-before-static shortcut
        // precedence. Metadata and native menu shortcuts are added afterward
        // only when an action has no equivalent binding already registered.
        for (id, metadata) in &self.action_metadata {
            let Some(pattern) = metadata.shortcut.as_deref() else {
                continue;
            };
            if let Ok(shortcut) = crate::event::Shortcut::parse(pattern)
                && registry
                    .get(id)
                    .is_some_and(|registered| !registered.shortcuts().contains(&shortcut))
            {
                let _ = registry.add_shortcut(id, shortcut);
            }
        }
        for menu in &self.native_menus {
            for item in &menu.items {
                if let Some(shortcut) = &item.shortcut
                    && registry
                        .get(&item.id)
                        .is_some_and(|registered| !registered.shortcuts().contains(shortcut))
                {
                    let _ = registry.add_shortcut(&item.id, shortcut.clone());
                }
            }
        }

        registry
    }
}
