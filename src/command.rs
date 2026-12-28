//! Stable command metadata shared by menus, shortcuts, palettes, and controls.

use std::collections::{BTreeMap, HashMap};

use crate::event::Shortcut;
use serde::{Deserialize, Serialize};

/// A user-visible application operation with a stable identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    id: String,
    label: String,
    description: Option<String>,
    shortcuts: Vec<Shortcut>,
    enabled: bool,
    palette: bool,
    context_menu: bool,
    undo_action: Option<String>,
    redo_action: Option<String>,
}

impl Command {
    /// Creates a command. Registration validates its id and visible label.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            shortcuts: Vec::new(),
            enabled: true,
            palette: false,
            context_menu: false,
            undo_action: None,
            redo_action: None,
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Adds a shortcut using Ame's shared platform-aware shortcut grammar.
    pub fn shortcut(mut self, pattern: &str) -> Result<Self, String> {
        self.shortcuts.push(Shortcut::parse(pattern)?);
        Ok(self)
    }

    /// Adds an already parsed shortcut, useful when importing native menu
    /// declarations that have already resolved platform modifiers.
    pub fn with_shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcuts.push(shortcut);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn in_palette(mut self, visible: bool) -> Self {
        self.palette = visible;
        self
    }

    pub fn in_context_menu(mut self, visible: bool) -> Self {
        self.context_menu = visible;
        self
    }

    pub fn undo_action(mut self, id: impl Into<String>) -> Self {
        self.undo_action = Some(id.into());
        self
    }

    pub fn redo_action(mut self, id: impl Into<String>) -> Self {
        self.redo_action = Some(id.into());
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn description_text(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn shortcuts(&self) -> &[Shortcut] {
        &self.shortcuts
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_in_palette(&self) -> bool {
        self.palette
    }

    pub fn is_in_context_menu(&self) -> bool {
        self.context_menu
    }

    pub fn undo_action_id(&self) -> Option<&str> {
        self.undo_action.as_deref()
    }

    pub fn redo_action_id(&self) -> Option<&str> {
        self.redo_action.as_deref()
    }
}

/// Errors found while adding command declarations to a registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRegistryError {
    InvalidId,
    InvalidLabel,
    DuplicateId(String),
    UnknownId(String),
    InvalidShortcut(String),
}

impl std::fmt::Display for CommandRegistryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => {
                formatter.write_str("command ids must contain 1–128 non-whitespace characters")
            }
            Self::InvalidLabel => {
                formatter.write_str("command labels must contain 1–256 non-whitespace characters")
            }
            Self::DuplicateId(id) => write!(formatter, "command id `{id}` is already registered"),
            Self::UnknownId(id) => write!(formatter, "command id `{id}` is not registered"),
            Self::InvalidShortcut(id) => {
                write!(
                    formatter,
                    "command `{id}` has an empty or oversized shortcut key"
                )
            }
        }
    }
}

impl std::error::Error for CommandRegistryError {}

/// Ordered command definitions and their shared shortcut dispatch table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandRegistry {
    commands: Vec<Command>,
    by_id: HashMap<String, usize>,
    shortcuts: Vec<(usize, Shortcut)>,
}

/// Persistable per-command shortcut overrides for an application's preferences.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeybindingOverrides(BTreeMap<String, Vec<Shortcut>>);

impl KeybindingOverrides {
    pub fn set(&mut self, command_id: impl Into<String>, shortcuts: Vec<Shortcut>) {
        self.0.insert(command_id.into(), shortcuts);
    }

    pub fn remove(&mut self, command_id: &str) -> Option<Vec<Shortcut>> {
        self.0.remove(command_id)
    }

    pub fn get(&self, command_id: &str) -> Option<&[Shortcut]> {
        self.0.get(command_id).map(Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl CommandRegistry {
    /// Registers a command and appends its declared shortcuts in order.
    pub fn register(&mut self, command: Command) -> Result<(), CommandRegistryError> {
        if command.id.trim().is_empty()
            || command.id.chars().count() > 128
            || command.id.chars().any(char::is_whitespace)
        {
            return Err(CommandRegistryError::InvalidId);
        }
        if command.label.trim().is_empty() || command.label.chars().count() > 256 {
            return Err(CommandRegistryError::InvalidLabel);
        }
        if self.by_id.contains_key(&command.id) {
            return Err(CommandRegistryError::DuplicateId(command.id));
        }
        if command
            .shortcuts
            .iter()
            .any(|shortcut| shortcut.key.trim().is_empty() || shortcut.key.len() > 64)
        {
            return Err(CommandRegistryError::InvalidShortcut(command.id));
        }
        let index = self.commands.len();
        self.by_id.insert(command.id.clone(), index);
        self.shortcuts.extend(
            command
                .shortcuts
                .iter()
                .cloned()
                .map(|shortcut| (index, shortcut)),
        );
        self.commands.push(command);
        Ok(())
    }

    /// Adds another shortcut to an already registered command.
    pub fn add_shortcut(
        &mut self,
        id: &str,
        shortcut: Shortcut,
    ) -> Result<(), CommandRegistryError> {
        let Some(&index) = self.by_id.get(id) else {
            return Err(CommandRegistryError::UnknownId(id.to_owned()));
        };
        if shortcut.key.trim().is_empty() || shortcut.key.len() > 64 {
            return Err(CommandRegistryError::InvalidShortcut(id.to_owned()));
        }
        self.commands[index].shortcuts.push(shortcut.clone());
        self.shortcuts.push((index, shortcut));
        Ok(())
    }

    /// Updates a registered command's enabled flag, returning the previous value.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<bool, CommandRegistryError> {
        let Some(&index) = self.by_id.get(id) else {
            return Err(CommandRegistryError::UnknownId(id.to_owned()));
        };
        let previous = self.commands[index].enabled;
        self.commands[index].enabled = enabled;
        Ok(previous)
    }

    /// Clears every shortcut bound to `id`, returning the number removed.
    pub fn clear_shortcuts(&mut self, id: &str) -> Result<usize, CommandRegistryError> {
        let Some(&index) = self.by_id.get(id) else {
            return Err(CommandRegistryError::UnknownId(id.to_owned()));
        };
        let removed = self.commands[index].shortcuts.len();
        self.commands[index].shortcuts.clear();
        self.shortcuts
            .retain(|(entry_index, _)| *entry_index != index);
        Ok(removed)
    }

    /// Applies persisted overrides atomically. Commands omitted from the map
    /// keep their declared defaults; an empty list clears one command's keys.
    pub fn apply_keybinding_overrides(
        &mut self,
        overrides: &KeybindingOverrides,
    ) -> Result<(), CommandRegistryError> {
        for (id, shortcuts) in &overrides.0 {
            if !self.by_id.contains_key(id) {
                return Err(CommandRegistryError::UnknownId(id.clone()));
            }
            if shortcuts
                .iter()
                .any(|shortcut| shortcut.key.trim().is_empty() || shortcut.key.len() > 64)
            {
                return Err(CommandRegistryError::InvalidShortcut(id.clone()));
            }
        }

        for (id, shortcuts) in &overrides.0 {
            let index = self.by_id[id];
            self.commands[index].shortcuts.clone_from(shortcuts);
        }
        let previous = std::mem::take(&mut self.shortcuts);
        let mut priority: HashMap<usize, usize> = HashMap::new();
        for (rank, (index, _)) in previous.iter().enumerate() {
            priority.entry(*index).or_insert(rank);
        }
        let mut entries: Vec<(usize, (usize, Shortcut))> = Vec::new();
        for (index, shortcut) in previous {
            let entry = (index, shortcut);
            if self.commands[index].shortcuts.contains(&entry.1) {
                let rank = priority.get(&index).copied().unwrap_or(usize::MAX);
                entries.push((rank, entry));
            }
        }
        for (index, command) in self.commands.iter().enumerate() {
            for shortcut in &command.shortcuts {
                let entry = (index, shortcut.clone());
                if !entries.iter().any(|(_, existing)| existing == &entry) {
                    let rank = priority.get(&index).copied().unwrap_or(usize::MAX);
                    entries.push((rank, entry));
                }
            }
        }
        entries.sort_by_key(|(rank, _)| *rank);
        self.shortcuts = entries.into_iter().map(|(_, entry)| entry).collect();
        Ok(())
    }

    /// Captures active bindings in a serializable form for preference storage.
    pub fn keybinding_overrides(&self) -> KeybindingOverrides {
        KeybindingOverrides(
            self.commands
                .iter()
                .map(|command| (command.id.clone(), command.shortcuts.clone()))
                .collect(),
        )
    }

    pub fn get(&self, id: &str) -> Option<&Command> {
        self.by_id
            .get(id)
            .and_then(|index| self.commands.get(*index))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    pub fn palette_commands(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter().filter(|command| command.palette)
    }

    /// Commands opted into context menus. Disabled commands remain in the
    /// iterator so hosts can render them consistently with menu-bar items.
    pub fn context_menu_commands(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter().filter(|command| command.context_menu)
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn has_shortcuts(&self) -> bool {
        self.shortcuts
            .iter()
            .any(|(index, _)| self.commands[*index].enabled)
    }

    /// Returns every ambiguous exact chord. Dispatch remains deterministic:
    /// the first registered enabled command wins, while tooling can surface
    /// these pairs as actionable diagnostics.
    pub fn shortcut_conflicts(&self) -> Vec<(&Command, &Command, &Shortcut)> {
        let mut conflicts = Vec::new();
        for (entry_index, (left_index, left_shortcut)) in self.shortcuts.iter().enumerate() {
            if !self.commands[*left_index].enabled {
                continue;
            }
            for (right_index, right_shortcut) in self.shortcuts.iter().skip(entry_index + 1) {
                if left_index == right_index
                    || !self.commands[*right_index].enabled
                    || !left_shortcut.key.eq_ignore_ascii_case(&right_shortcut.key)
                    || left_shortcut.modifiers != right_shortcut.modifiers
                {
                    continue;
                }
                conflicts.push((
                    &self.commands[*left_index],
                    &self.commands[*right_index],
                    left_shortcut,
                ));
            }
        }
        conflicts
    }

    /// Returns the first enabled command matching this exact key and modifier mask.
    pub fn command_for_shortcut(
        &self,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Option<&Command> {
        self.shortcuts
            .iter()
            .find(|(index, shortcut)| {
                self.commands[*index].enabled && shortcut.matches(key, modifiers)
            })
            .and_then(|(index, _)| self.commands.get(*index))
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, CommandRegistry, CommandRegistryError};
    use crate::event::{KeyModifiers, Shortcut};

    #[test]
    fn registry_routes_one_command_from_shortcut_and_palette_metadata() {
        let command = Command::new("file.save", "Save")
            .description("Save the active document")
            .shortcut("Primary+S")
            .unwrap()
            .in_palette(true)
            .undo_action("edit.undo");
        let id = command.id().to_owned();
        let mut registry = CommandRegistry::default();
        registry.register(command).unwrap();

        let primary = Shortcut::parse("Primary+S").unwrap();
        let command = registry
            .command_for_shortcut(&primary.key, primary.modifiers)
            .expect("shortcut resolves to a command");
        assert_eq!(command.id(), id);
        assert_eq!(command.label(), "Save");
        assert_eq!(command.description_text(), Some("Save the active document"));
        assert_eq!(command.undo_action_id(), Some("edit.undo"));
        assert_eq!(registry.palette_commands().count(), 1);
    }

    #[test]
    fn disabled_commands_do_not_claim_shortcut_or_palette_results() {
        let shortcut = Shortcut::new("S", KeyModifiers::default());
        let mut registry = CommandRegistry::default();
        registry
            .register(
                Command::new("file.save", "Save")
                    .enabled(false)
                    .in_palette(true),
            )
            .unwrap();
        registry.add_shortcut("file.save", shortcut).unwrap();

        assert!(!registry.has_shortcuts());
        assert!(
            registry
                .command_for_shortcut("S", KeyModifiers::default())
                .is_none()
        );
    }

    #[test]
    fn context_menu_commands_preserve_disabled_items_for_host_rendering() {
        let mut registry = CommandRegistry::default();
        registry
            .register(
                Command::new("edit.rename", "Rename")
                    .enabled(false)
                    .in_context_menu(true),
            )
            .unwrap();
        let commands = registry.context_menu_commands().collect::<Vec<_>>();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id(), "edit.rename");
        assert!(!commands[0].is_enabled());
    }

    #[test]
    fn registry_rejects_duplicate_ids_and_ambiguous_labels() {
        let mut registry = CommandRegistry::default();
        registry
            .register(Command::new("file.save", "Save"))
            .unwrap();
        assert_eq!(
            registry.register(Command::new("file.save", "Save")),
            Err(CommandRegistryError::DuplicateId("file.save".to_owned()))
        );
        assert_eq!(
            registry.register(Command::new("file.open", "  ")),
            Err(CommandRegistryError::InvalidLabel)
        );
    }

    #[test]
    fn registry_reports_enabled_shortcut_conflicts_without_changing_order() {
        let mut registry = CommandRegistry::default();
        for id in ["file.save", "document.save"] {
            registry
                .register(Command::new(id, id).shortcut("Primary+S").unwrap())
                .unwrap();
        }
        let conflicts = registry.shortcut_conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].0.id(), "file.save");
        assert_eq!(conflicts[0].1.id(), "document.save");
        let chord = conflicts[0].2;
        assert_eq!(
            registry
                .command_for_shortcut(&chord.key, chord.modifiers)
                .map(Command::id),
            Some("file.save")
        );
    }

    #[test]
    fn set_enabled_and_clear_shortcuts_update_dispatch() {
        let mut registry = CommandRegistry::default();
        registry
            .register(
                Command::new("file.save", "Save")
                    .shortcut("Primary+S")
                    .unwrap(),
            )
            .unwrap();
        let chord = Shortcut::parse("Primary+S").unwrap();
        assert_eq!(registry.set_enabled("file.save", false), Ok(true));
        assert!(
            registry
                .command_for_shortcut(&chord.key, chord.modifiers)
                .is_none()
        );
        assert_eq!(registry.set_enabled("file.save", true), Ok(false));
        assert!(
            registry
                .command_for_shortcut(&chord.key, chord.modifiers)
                .is_some()
        );
        assert_eq!(registry.clear_shortcuts("file.save"), Ok(1));
        assert!(
            registry
                .command_for_shortcut(&chord.key, chord.modifiers)
                .is_none()
        );
        assert_eq!(
            registry.set_enabled("missing", true),
            Err(CommandRegistryError::UnknownId("missing".to_owned()))
        );
    }
}
