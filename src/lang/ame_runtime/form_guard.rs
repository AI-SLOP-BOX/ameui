//! REQ-514: runtime submit guard backed by declarative field validation.
//!
//! A host registers rules for a binding ([`AmeRuntime::register_field_validation`])
//! and routes a submit button through [`AmeRuntime::submit_validated`] instead
//! of a plain `invoke_action`. The guard validates the binding's current value,
//! writes the linked error text into the declared error binding, and suppresses
//! the submit action whenever a rule fails. No `.ame` parser changes are
//! required for this API (see the DSL residual note in `crate::form_validation`).

use super::*;
use crate::form_validation::{FieldValidationSpec, ValidationRule, validate};

/// Result of a guarded submit attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitOutcome {
    /// Every rule passed and the submit action was dispatched.
    Dispatched,
    /// A rule failed: the error message was linked and the action was skipped.
    Rejected,
}

impl AmeRuntime {
    /// Declare the validation rules for `binding`. `error_binding` must be a
    /// declared `String` binding in the `.ame` source; it receives the linked
    /// message (empty string again once the field becomes valid).
    pub fn register_field_validation(
        &mut self,
        binding: &str,
        error_binding: impl Into<String>,
        rules: Vec<ValidationRule>,
    ) {
        self.field_validations.insert(
            binding.to_owned(),
            FieldValidationSpec::new(error_binding, rules),
        );
        self.validation_errors
            .insert(binding.to_owned(), String::new());
    }

    /// The most recent linked error message for `binding`, or `None` when the
    /// field is unregistered or currently valid.
    pub fn validation_error(&self, binding: &str) -> Option<&str> {
        self.validation_errors
            .get(binding)
            .map(String::as_str)
            .filter(|message| !message.is_empty())
    }

    /// Validate `binding`, then dispatch `action` only when all rules pass.
    ///
    /// On failure the linked message is recorded in both the runtime error map
    /// and the declared error binding, and `action` is **not** invoked.
    /// On success the error state is cleared, `action` is invoked and
    /// [`SubmitOutcome::Dispatched`] is returned.
    pub fn submit_validated(
        &mut self,
        binding: &str,
        action: &str,
    ) -> Result<SubmitOutcome, Diagnostic> {
        let Some(spec) = self.field_validations.get(binding).cloned() else {
            // No declared rules: a plain submit (kept explicit so hosts that
            // forget registration do not accidentally gain a silent guard).
            self.invoke_action(action)?;
            return Ok(SubmitOutcome::Dispatched);
        };
        let text = self
            .states
            .get(binding)
            .map(value_as_text)
            .unwrap_or_default();
        match validate(&text, &spec.rules) {
            Some(message) => {
                self.validation_errors
                    .insert(binding.to_owned(), message.clone());
                self.set_binding(&spec.error_binding, Value::String(message))?;
                Ok(SubmitOutcome::Rejected)
            }
            None => {
                self.validation_errors
                    .insert(binding.to_owned(), String::new());
                self.set_binding(&spec.error_binding, Value::String(String::new()))?;
                self.invoke_action(action)?;
                Ok(SubmitOutcome::Dispatched)
            }
        }
    }

    /// Atomically validate every binding in `bindings`, updating every field's
    /// linked error state (setting failing messages and clearing valid ones),
    /// and dispatch `action` exactly once only if all fields pass.
    pub fn submit_validated_all(
        &mut self,
        bindings: &[&str],
        action: &str,
    ) -> Result<SubmitOutcome, Diagnostic> {
        let mut all_valid = true;
        for binding in bindings {
            let Some(spec) = self.field_validations.get(*binding).cloned() else {
                continue;
            };
            let text = self
                .states
                .get(*binding)
                .map(value_as_text)
                .unwrap_or_default();
            match validate(&text, &spec.rules) {
                Some(message) => {
                    all_valid = false;
                    self.validation_errors
                        .insert((*binding).to_owned(), message.clone());
                    self.set_binding(&spec.error_binding, Value::String(message))?;
                }
                None => {
                    self.validation_errors
                        .insert((*binding).to_owned(), String::new());
                    self.set_binding(&spec.error_binding, Value::String(String::new()))?;
                }
            }
        }
        if all_valid {
            self.invoke_action(action)?;
            Ok(SubmitOutcome::Dispatched)
        } else {
            Ok(SubmitOutcome::Rejected)
        }
    }
}

fn value_as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Int(number) => number.to_string(),
        Value::Float(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Optional(Some(inner)) => value_as_text(inner),
        Value::Optional(None) | Value::List(_) | Value::Record(_) => String::new(),
    }
}
