//! Form field values and validation state shared by application views.

use std::collections::HashMap;

type Validator = Box<dyn Fn(&str) -> Option<String> + Send + Sync + 'static>;

/// Observable state for one form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormFieldState {
    pub value: String,
    pub initial_value: String,
    pub error: Option<String>,
    pub is_dirty: bool,
    pub is_touched: bool,
    pub is_validated: bool,
    /// Whether an asynchronous validator is currently running for this value.
    pub is_validating: bool,
    /// Whether the view should currently display `error` to the user.
    pub should_show_error: bool,
}

/// Opaque generation token used to reject stale asynchronous validation results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormValidationToken {
    field_id: String,
    revision: u64,
}

struct FormField {
    state: FormFieldState,
    validators: Vec<Validator>,
    validation_revision: u64,
}

/// Owns named text fields and runs their synchronous validators together.
///
/// This model deliberately leaves asynchronous validation to task scopes; a
/// delayed network response should be attached to a keyed task and only applied
/// while its request is current.
#[derive(Default)]
pub struct FormState {
    fields: HashMap<String, FormField>,
}

impl FormState {
    /// Register a field once. Returns `false` if its identifier is already in use.
    pub fn add_field(&mut self, id: impl Into<String>, initial_value: impl Into<String>) -> bool {
        let id = id.into();
        if id.is_empty() || self.fields.contains_key(&id) {
            return false;
        }
        let value = initial_value.into();
        self.fields.insert(
            id,
            FormField {
                state: FormFieldState {
                    initial_value: value.clone(),
                    value,
                    error: None,
                    is_dirty: false,
                    is_touched: false,
                    is_validated: false,
                    is_validating: false,
                    should_show_error: false,
                },
                validators: Vec::new(),
                validation_revision: 0,
            },
        );
        true
    }

    /// Append a validator. The first returned message becomes the field error.
    pub fn add_validator(
        &mut self,
        id: &str,
        validator: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> bool {
        let Some(field) = self.fields.get_mut(id) else {
            return false;
        };
        field.validators.push(Box::new(validator));
        true
    }

    /// Set a value and update its dirty flag against the registered initial value.
    /// Validation is rerun only after the field has been validated once.
    pub fn set_value(&mut self, id: &str, value: impl Into<String>) -> bool {
        let Some(field) = self.fields.get_mut(id) else {
            return false;
        };
        let value = value.into();
        if field.state.value == value {
            return true;
        }
        field.state.value = value;
        field.state.is_dirty = field.state.value != field.state.initial_value;
        field.validation_revision = field.validation_revision.wrapping_add(1);
        field.state.is_validating = false;
        if field.state.is_validated {
            validate_field(field);
            field.state.should_show_error &= field.state.error.is_some();
        }
        true
    }

    /// Mark a field as interacted with, typically on blur or submit.
    pub fn mark_touched(&mut self, id: &str) -> bool {
        let Some(field) = self.fields.get_mut(id) else {
            return false;
        };
        field.state.is_touched = true;
        true
    }

    /// Validate one field and return whether it passed.
    pub fn validate_field(&mut self, id: &str) -> Option<bool> {
        let field = self.fields.get_mut(id)?;
        field.validation_revision = field.validation_revision.wrapping_add(1);
        field.state.is_validating = false;
        validate_field(field);
        field.state.is_touched = true;
        field.state.should_show_error = field.state.error.is_some();
        Some(field.state.error.is_none())
    }

    /// Begins an asynchronous validation for the field's current value. Apply
    /// its eventual result with `finish_async_validation`; edits, resets, or a
    /// newer validation invalidate this token so an old response cannot win.
    pub fn begin_async_validation(&mut self, id: &str) -> Option<FormValidationToken> {
        let field = self.fields.get_mut(id)?;
        field.validation_revision = field.validation_revision.wrapping_add(1);
        field.state.is_validated = true;
        field.state.is_validating = true;
        field.state.is_touched = true;
        field.state.should_show_error = true;
        Some(FormValidationToken {
            field_id: id.to_owned(),
            revision: field.validation_revision,
        })
    }

    /// Applies the result of the matching asynchronous validation. Returns
    /// `false` when the field changed or a newer request superseded this one.
    pub fn finish_async_validation(
        &mut self,
        token: FormValidationToken,
        error: Option<String>,
    ) -> bool {
        let Some(field) = self.fields.get_mut(&token.field_id) else {
            return false;
        };
        if field.validation_revision != token.revision || !field.state.is_validating {
            return false;
        }
        field.state.error = error;
        field.state.is_validating = false;
        field.state.should_show_error = field.state.error.is_some();
        true
    }

    /// Validate every registered field. Returns whether the whole form passed.
    pub fn validate(&mut self) -> bool {
        let mut valid = true;
        for field in self.fields.values_mut() {
            field.validation_revision = field.validation_revision.wrapping_add(1);
            field.state.is_validating = false;
            validate_field(field);
            field.state.is_touched = true;
            field.state.should_show_error = field.state.error.is_some();
            valid &= field.state.error.is_none();
        }
        valid
    }

    /// Read a snapshot of a field's value and interaction/validation state.
    pub fn field(&self, id: &str) -> Option<&FormFieldState> {
        self.fields.get(id).map(|field| &field.state)
    }

    /// Controls whether registered validation messages are displayed. This is
    /// useful when a form validates eagerly but should reveal errors on submit.
    pub fn set_errors_visible(&mut self, visible: bool) {
        for field in self.fields.values_mut() {
            field.state.should_show_error =
                visible && field.state.is_validated && field.state.error.is_some();
        }
    }

    pub fn is_valid(&self) -> bool {
        self.fields.values().all(|field| {
            !field.state.is_validating && (!field.state.is_validated || field.state.error.is_none())
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.fields.values().any(|field| field.state.is_dirty)
    }

    pub fn is_touched(&self) -> bool {
        self.fields.values().any(|field| field.state.is_touched)
    }

    pub fn reset(&mut self) {
        for field in self.fields.values_mut() {
            field.validation_revision = field.validation_revision.wrapping_add(1);
            field.state.value.clone_from(&field.state.initial_value);
            field.state.error = None;
            field.state.is_dirty = false;
            field.state.is_touched = false;
            field.state.is_validated = false;
            field.state.is_validating = false;
            field.state.should_show_error = false;
        }
    }
}

fn validate_field(field: &mut FormField) {
    field.state.is_validated = true;
    field.state.error = field
        .validators
        .iter()
        .find_map(|validator| validator(&field.state.value));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_tracks_dirty_touched_and_revalidates_after_edit() {
        let mut form = FormState::default();
        assert!(form.add_field("email", ""));
        assert!(form.add_field("name", ""));
        assert!(form.add_validator("email", |value| {
            if value.contains('@') {
                None
            } else {
                Some("Enter a valid email".to_owned())
            }
        }));
        assert!(!form.validate());
        assert_eq!(
            form.field("email").unwrap().error.as_deref(),
            Some("Enter a valid email")
        );
        assert!(form.field("email").unwrap().should_show_error);
        assert!(form.field("email").unwrap().is_touched);
        assert!(form.field("name").unwrap().is_validated);
        assert!(form.field("name").unwrap().is_touched);

        assert!(form.set_value("email", "person@example.com"));
        assert!(form.is_valid());
        assert!(form.is_dirty());
        assert_eq!(form.field("email").unwrap().error, None);
        assert!(!form.field("email").unwrap().should_show_error);
    }

    #[test]
    fn validation_messages_can_be_hidden_until_submit_and_revealed_afterward() {
        let mut form = FormState::default();
        assert!(form.add_field("name", ""));
        assert!(form.add_validator("name", |value| {
            value.is_empty().then(|| "Name is required".to_owned())
        }));

        assert!(!form.validate());
        assert!(form.field("name").unwrap().should_show_error);
        form.set_errors_visible(false);
        let field = form.field("name").unwrap();
        assert_eq!(field.error.as_deref(), Some("Name is required"));
        assert!(!field.should_show_error);

        form.set_errors_visible(true);
        assert!(form.field("name").unwrap().should_show_error);
    }

    #[test]
    fn reset_restores_initial_values_and_clears_interaction_state() {
        let mut form = FormState::default();
        assert!(form.add_field("name", "Ame"));
        assert!(form.set_value("name", "Edited"));
        assert!(form.mark_touched("name"));
        form.reset();
        let field = form.field("name").unwrap();
        assert_eq!(field.value, "Ame");
        assert!(!field.is_dirty);
        assert!(!field.is_touched);
        assert!(!field.is_validated);
        assert!(!field.is_validating);
        assert!(!field.should_show_error);
    }

    #[test]
    fn asynchronous_validation_discards_results_for_old_values_and_requests() {
        let mut form = FormState::default();
        assert!(form.add_field("username", "old"));

        let stale_value = form
            .begin_async_validation("username")
            .expect("field exists");
        assert!(form.field("username").unwrap().is_validating);
        assert!(form.set_value("username", "new"));
        assert!(!form.finish_async_validation(stale_value, Some("already taken".to_owned())));
        assert!(!form.field("username").unwrap().is_validating);
        assert_eq!(form.field("username").unwrap().error, None);

        let stale_request = form.begin_async_validation("username").unwrap();
        let current_request = form.begin_async_validation("username").unwrap();
        assert!(!form.finish_async_validation(stale_request, Some("old response".to_owned())));
        assert!(!form.is_valid(), "pending validation is not a valid form");
        assert!(form.finish_async_validation(current_request, None));
        assert_eq!(form.field("username").unwrap().error, None);
        assert!(!form.field("username").unwrap().is_validating);

        let reset_request = form.begin_async_validation("username").unwrap();
        form.reset();
        assert!(!form.finish_async_validation(reset_request, Some("stale".to_owned())));
        assert!(!form.field("username").unwrap().is_validating);
    }
}
