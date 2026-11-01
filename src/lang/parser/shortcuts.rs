//! Static and binding-driven keyboard shortcut declarations.

use super::*;

impl Parser {
    pub(super) fn parse_shortcut(
        &mut self,
        bindings: &HashSet<String>,
        binding_types: &HashMap<String, AmeType>,
        conflict_policy: &super::super::ShortcutConflictSpec,
        shortcuts: &mut Vec<Shortcut>,
        line: usize,
        column: usize,
    ) -> Result<(), Diagnostic> {
        let binding = if matches!(&self.current().kind, TokenKind::Ident(name) if name == "bind") {
            self.advance();
            let binding = self.take_ident("shortcut binding name")?;
            if !bindings.contains(&binding) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("shortcut refers to unknown binding `{binding}`"),
                ));
            }
            if binding_types.get(&binding) != Some(&AmeType::String) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("shortcut binding `{binding}` must have type String"),
                ));
            }
            Some(binding)
        } else {
            None
        };
        if let Some(binding) = binding {
            self.expect_keyword("action")?;
            let action = self.take_ident("shortcut action name")?;
            self.expect_symbol(';')?;
            shortcuts.push(Shortcut {
                key: String::new(),
                modifiers: ShortcutModifiers::default(),
                action,
                binding: Some(binding),
            });
            return Ok(());
        }

        let mut modifiers = ShortcutModifiers::default();
        loop {
            if self.at_symbol('+') {
                self.advance();
            }
            let TokenKind::Ident(name) = &self.current().kind else {
                break;
            };
            let slot = match name.as_str() {
                "Primary" => Some(&mut modifiers.primary),
                "Shift" => Some(&mut modifiers.shift),
                "Alt" => Some(&mut modifiers.alt),
                "Control" => Some(&mut modifiers.control),
                "Super" => Some(&mut modifiers.super_key),
                _ => None,
            };
            let Some(slot) = slot else { break };
            if *slot {
                return Err(self.error_here(format!("duplicate shortcut modifier `{name}`")));
            }
            *slot = true;
            self.advance();
        }
        let key = self.take_string("shortcut key")?;
        if key.trim().is_empty() || key.len() > 32 {
            return Err(self.error_here("shortcut key must contain 1 to 32 characters"));
        }
        self.expect_keyword("action")?;
        let action = self.take_ident("shortcut action name")?;
        self.expect_symbol(';')?;

        let existing_index = shortcuts.iter().position(|existing| {
            existing.binding.is_none()
                && existing.key.eq_ignore_ascii_case(&key)
                && existing.modifiers.primary == modifiers.primary
                && existing.modifiers.shift == modifiers.shift
                && existing.modifiers.alt == modifiers.alt
                && existing.modifiers.control == modifiers.control
                && existing.modifiers.super_key == modifiers.super_key
        });
        if let Some(index) = existing_index {
            match conflict_policy.strategy.as_str() {
                "last_wins" => {
                    shortcuts[index] = Shortcut {
                        key,
                        modifiers,
                        action,
                        binding: None,
                    };
                }
                "first_wins" => {}
                _ => {
                    return Err(self.error_at(line, column, "duplicate keyboard shortcut"));
                }
            }
        } else {
            shortcuts.push(Shortcut {
                key,
                modifiers,
                action,
                binding: None,
            });
        }
        Ok(())
    }
}
