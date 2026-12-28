//! Form field values and validation state shared by application views.

use std::collections::HashMap;

type Validator = Box<dyn Fn(&str) -> Option<String> + Send + Sync + 'static>;
type CrossValidator =
    Box<dyn Fn(&HashMap<String, String>) -> Option<String> + Send + Sync + 'static>;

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

/// Error returned by [`FormState::try_submit_if_settled`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormSubmitError {
    /// At least one field has an in-flight asynchronous validation.
    ValidationPending,
    /// Synchronous validation failed; contains per-field error messages.
    InvalidFields(HashMap<String, String>),
}

/// Opaque generation token used to reject stale asynchronous validation results.
static NEXT_FORM_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_form_id() -> u64 {
    NEXT_FORM_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormValidationToken {
    form_id: u64,
    field_id: String,
    revision: u64,
}

struct FormField {
    state: FormFieldState,
    validators: Vec<Validator>,
    sync_error: Option<String>,
    async_error: Option<String>,
    validation_revision: u64,
}

fn update_effective_error(field: &mut FormField) {
    field.state.error = field
        .sync_error
        .clone()
        .or_else(|| field.async_error.clone());
}

/// A validator that watches other fields ("item-to-item dependency") and
/// attaches its message to `field_id`, e.g. a range like `start <= end`.
struct FormLink {
    field_id: String,
    watched: Vec<String>,
    validator: CrossValidator,
}

/// Owns named text fields and runs their synchronous validators together.
///
/// This model deliberately leaves asynchronous validation to task scopes; a
/// delayed network response should be attached to a keyed task and only applied
/// while its request is current.
pub struct FormState {
    form_id: u64,
    errors_visible: bool,
    fields: HashMap<String, FormField>,
    links: Vec<FormLink>,
}

impl Default for FormState {
    fn default() -> Self {
        Self {
            form_id: next_form_id(),
            errors_visible: true,
            fields: HashMap::new(),
            links: Vec::new(),
        }
    }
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
                sync_error: None,
                async_error: None,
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

    /// Append an item-to-item dependency validator. The validator receives a
    /// snapshot of every field value and returns a message (or none) which is
    /// attached to `field`. Editing any `watched` field re-runs the pipeline
    /// for `field` (same "previously validated only" policy as per-field
    /// validators), so related fields converge on a consistent state as the
    /// user edits. `add_validator` errors take precedence over cross-field
    /// errors for the same field.
    pub fn add_cross_field_validator(
        &mut self,
        field: &str,
        watched: &[&str],
        validator: impl Fn(&HashMap<String, String>) -> Option<String> + Send + Sync + 'static,
    ) -> bool {
        if watched.is_empty() || !self.fields.contains_key(field) {
            return false;
        }
        if watched.iter().any(|name| !self.fields.contains_key(*name)) {
            return false;
        }
        self.links.push(FormLink {
            field_id: field.to_owned(),
            watched: watched.iter().map(|name| (*name).to_owned()).collect(),
            validator: Box::new(validator),
        });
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
        let _ = field; // drop the field borrow; invalidate and revalidate targets below
        // Invalidate async validation for the changed field and every field
        // that declares a dependency on `id`, then re-run sync/cross-field
        // validators for previously validated targets in a stable order.
        let mut targets = vec![id.to_owned()];
        for link in &self.links {
            if link.watched.iter().any(|name| name == id) {
                targets.push(link.field_id.clone());
            }
        }
        targets.sort();
        targets.dedup();
        for target in targets {
            if let Some(field) = self.fields.get_mut(&target) {
                field.validation_revision = field.validation_revision.wrapping_add(1);
                field.state.is_validating = false;
                field.async_error = None;
                update_effective_error(field);
                field.state.should_show_error &= field.state.error.is_some();
            }
            if !self
                .fields
                .get(&target)
                .is_some_and(|f| f.state.is_validated)
            {
                continue;
            }
            self.run_pipeline(&target);
            if let Some(field) = self.fields.get_mut(&target) {
                field.state.should_show_error =
                    self.errors_visible && field.state.is_touched && field.state.error.is_some();
            }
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
        if !self.fields.contains_key(id) {
            return None;
        }
        if let Some(field) = self.fields.get_mut(id) {
            field.validation_revision = field.validation_revision.wrapping_add(1);
            field.state.is_validating = false;
        }
        self.run_pipeline(id);
        if let Some(field) = self.fields.get_mut(id) {
            field.state.is_touched = true;
            field.state.should_show_error =
                self.errors_visible && field.state.error.is_some();
            Some(field.state.error.is_none())
        } else {
            None
        }
    }

    /// Begins an asynchronous validation for the field's current value. Apply
    /// its eventual result with `finish_async_validation`; edits, resets, or a
    /// newer validation invalidate this token so an old response cannot win.
    pub fn begin_async_validation(&mut self, id: &str) -> Option<FormValidationToken> {
        if !self.fields.contains_key(id) {
            return None;
        }
        let _ = self.validate_field(id);
        let field = self.fields.get_mut(id)?;
        field.validation_revision = field.validation_revision.wrapping_add(1);
        field.async_error = None;
        update_effective_error(field);
        field.state.is_validated = true;
        field.state.is_validating = true;
        field.state.is_touched = true;
        field.state.should_show_error = self.errors_visible;
        Some(FormValidationToken {
            form_id: self.form_id,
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
        if token.form_id != self.form_id {
            return false;
        }
        let Some(field) = self.fields.get_mut(&token.field_id) else {
            return false;
        };
        if field.validation_revision != token.revision || !field.state.is_validating {
            return false;
        }
        let errors_visible = self.errors_visible;
        field.async_error = error;
        field.state.is_validating = false;
        update_effective_error(field);
        field.state.should_show_error = errors_visible && field.state.error.is_some();
        true
    }

    /// Validate every registered field in deterministic ID order.
    /// Returns whether the whole form passed.
    pub fn validate(&mut self) -> bool {
        let mut valid = true;
        let mut ids: Vec<String> = self.fields.keys().cloned().collect();
        ids.sort();
        for id in ids {
            if let Some(field) = self.fields.get_mut(&id) {
                field.validation_revision = field.validation_revision.wrapping_add(1);
                field.state.is_validating = false;
            }
            self.run_pipeline(&id);
            if let Some(field) = self.fields.get_mut(&id) {
                field.state.is_touched = true;
                field.state.should_show_error =
                    self.errors_visible && field.state.error.is_some();
                valid &= field.state.error.is_none();
            }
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
        self.errors_visible = visible;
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

    /// Returns `true` if any field has an in-flight asynchronous validation.
    pub fn has_pending_validation(&self) -> bool {
        self.fields.values().any(|field| field.state.is_validating)
    }

    /// Snapshot of all current field values keyed by field ID.
    pub fn values(&self) -> HashMap<String, String> {
        self.fields
            .iter()
            .map(|(id, field)| (id.clone(), field.state.value.clone()))
            .collect()
    }

    /// Snapshot of all current validation errors keyed by field ID.
    pub fn errors(&self) -> HashMap<String, String> {
        self.fields
            .iter()
            .filter_map(|(id, field)| {
                field
                    .state
                    .error
                    .as_ref()
                    .map(|err| (id.clone(), err.clone()))
            })
            .collect()
    }

    /// Atomically validates every field and returns a snapshot of all values
    /// only when the entire form is valid. On failure, reveals all errors and
    /// returns the error map keyed by field ID.
    pub fn try_submit(&mut self) -> Result<HashMap<String, String>, HashMap<String, String>> {
        if self.validate() {
            Ok(self.values())
        } else {
            Err(self.errors())
        }
    }

    /// Like [`Self::try_submit`], but fails cleanly without cancelling any
    /// in-flight asynchronous validation token.
    pub fn try_submit_if_settled(&mut self) -> Result<HashMap<String, String>, FormSubmitError> {
        if self.has_pending_validation() {
            return Err(FormSubmitError::ValidationPending);
        }
        self.try_submit().map_err(FormSubmitError::InvalidFields)
    }

    /// Run the full validation pipeline for one field: its own validators
    /// first (first message wins), then the registered cross-field dependency
    /// validators in declaration order. Sets `is_validated` and the `error`
    /// slot; leaves `is_touched`/`should_show_error` to the callers.
    fn run_pipeline(&mut self, id: &str) {
        // Snapshot values before borrowing the target field mutably.
        let snapshot: HashMap<String, String> = self
            .fields
            .iter()
            .map(|(key, field)| (key.clone(), field.state.value.clone()))
            .collect();
        let Self { fields, links, .. } = self;
        let Some(field) = fields.get_mut(id) else {
            return;
        };
        field.state.is_validated = true;
        field.sync_error = field
            .validators
            .iter()
            .find_map(|validator| validator(&field.state.value));
        if field.sync_error.is_none() {
            for link in links.iter() {
                if link.field_id != id {
                    continue;
                }
                if let Some(message) = (link.validator)(&snapshot) {
                    field.sync_error = Some(message);
                    break;
                }
            }
        }
        update_effective_error(field);
    }

    pub fn reset(&mut self) {
        for field in self.fields.values_mut() {
            field.validation_revision = field.validation_revision.wrapping_add(1);
            field.state.value.clone_from(&field.state.initial_value);
            field.sync_error = None;
            field.async_error = None;
            field.state.error = None;
            field.state.is_dirty = false;
            field.state.is_touched = false;
            field.state.is_validated = false;
            field.state.is_validating = false;
            field.state.should_show_error = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_field_range_validator_flags_end_before_start() {
        let mut form = FormState::default();
        assert!(form.add_field("start", "2027-06-01"));
        assert!(form.add_field("end", "2026-12-31"));
        assert!(
            form.add_cross_field_validator("end", &["start", "end"], |values| {
                match (values.get("start"), values.get("end")) {
                    (Some(start), Some(end)) if start > end => {
                        Some("End must be on or after Start".to_owned())
                    }
                    _ => None,
                }
            })
        );
        // Dependent not validated yet: no error, form validates the bad range in validation.
        assert_eq!(form.field("end").unwrap().error, None);
        assert!(!form.validate());
        assert_eq!(
            form.field("end").unwrap().error.as_deref(),
            Some("End must be on or after Start")
        );

        // Fixing Start clears the cross error reactively through the watched-field path.
        assert!(form.set_value("start", "2026-01-01"));
        assert_eq!(form.field("end").unwrap().error, None);
        assert!(form.is_valid());
        // Breaking Start again returns the cross error without another validate() call.
        assert!(form.set_value("start", "2028-06-01"));
        assert_eq!(
            form.field("end").unwrap().error.as_deref(),
            Some("End must be on or after Start")
        );
    }

    #[test]
    fn cross_field_validator_requires_registered_fields() {
        let mut form = FormState::default();
        assert!(form.add_field("a", ""));
        assert!(!form.add_cross_field_validator("a", &["missing"], |_| None));
        assert!(!form.add_cross_field_validator("missing_field", &["a"], |_| None));
        assert!(!form.add_cross_field_validator("a", &[], |_| None));
    }

    #[test]
    fn cross_field_validator_defers_to_field_validator_error() {
        let mut form = FormState::default();
        assert!(form.add_field("start", ""));
        assert!(form.add_field("end", ""));
        // Per-field validator fires on both fields before any cross validator.
        assert!(form.add_validator("end", |value| {
            value.is_empty().then(|| "End is required".to_owned())
        }));
        assert!(
            form.add_cross_field_validator("end", &["start", "end"], |_values| {
                Some("cross message that must lose".to_owned())
            })
        );
        assert!(!form.validate());
        assert_eq!(
            form.field("end").unwrap().error.as_deref(),
            Some("End is required")
        );
    }

    #[test]
    fn cross_field_dependent_error_resolves_when_watched_field_catches_up() {
        let mut form = FormState::default();
        assert!(form.add_field("start", ""));
        assert!(form.add_field("end", ""));
        assert!(
            form.add_cross_field_validator("end", &["start", "end"], |values| {
                let start = values.get("start").map(String::as_str).unwrap_or("");
                let end = values.get("end").map(String::as_str).unwrap_or("");
                (!start.is_empty() && !end.is_empty() && start > end)
                    .then(|| "Start cannot be after End".to_owned())
            })
        );
        assert!(form.validate());
        // Break the invariant via the watched field only.
        assert!(form.set_value("start", "2027-01-01"));
        assert_eq!(form.field("end").unwrap().error, None);
        // Now break via the dependent field and watch it re-run through typing.
        assert!(form.set_value("end", "2026-01-01"));
        assert!(!form.is_valid());
        assert_eq!(
            form.field("end").unwrap().error.as_deref(),
            Some("Start cannot be after End")
        );
    }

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

        form.set_errors_visible(false);
        assert!(!form.validate_field("name").unwrap());
        assert!(!form.field("name").unwrap().should_show_error);
        let token = form.begin_async_validation("name").unwrap();
        assert!(!form.field("name").unwrap().should_show_error);
        form.finish_async_validation(token, Some("Name is required".to_owned()));
        assert!(!form.field("name").unwrap().should_show_error);
        assert!(!form.validate());
        assert!(!form.field("name").unwrap().should_show_error);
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

    #[test]
    fn try_submit_is_atomic_and_preserves_pending_async_validation() {
        let mut form = FormState::default();
        assert!(form.add_field("email", ""));
        assert!(form.add_field("name", "Ame"));
        assert!(form.add_validator("email", |v| {
            (!v.contains('@')).then(|| "Invalid email".to_owned())
        }));

        let errs = form.try_submit().expect_err("invalid form must not submit");
        assert_eq!(errs.get("email").map(String::as_str), Some("Invalid email"));
        assert!(form.field("email").unwrap().should_show_error);
        assert!(!errs.contains_key("name"));

        assert!(form.set_value("email", "ok@example.com"));
        let token = form.begin_async_validation("email").unwrap();
        assert!(form.has_pending_validation());
        assert_eq!(
            form.try_submit_if_settled(),
            Err(FormSubmitError::ValidationPending)
        );
        // Async token must still be accepted because try_submit_if_settled did not cancel it.
        assert!(form.finish_async_validation(token, None));
        let submitted = form.try_submit_if_settled().expect("settled valid form");
        assert_eq!(
            submitted.get("email").map(String::as_str),
            Some("ok@example.com")
        );
        assert_eq!(submitted.get("name").map(String::as_str), Some("Ame"));
    }

    #[test]
    fn try_submit_if_settled_preserves_async_validation_errors() {
        let mut form = FormState::default();
        assert!(form.add_field("name", "taken"));
        assert!(form.add_validator("name", |v| v.is_empty().then(|| "Required".to_owned())));

        let token = form.begin_async_validation("name").unwrap();
        assert!(form.finish_async_validation(token, Some("Already taken".to_owned())));
        assert!(!form.is_valid());
        assert_eq!(
            form.errors().get("name").map(String::as_str),
            Some("Already taken")
        );
        assert_eq!(
            form.try_submit_if_settled(),
            Err(FormSubmitError::InvalidFields(HashMap::from([(
                "name".to_owned(),
                "Already taken".to_owned()
            )])))
        );

        // Sync validation failure takes precedence over async error.
        assert!(form.set_value("name", ""));
        let sync_token = form.begin_async_validation("name").unwrap();
        assert!(form.finish_async_validation(sync_token, Some("Already taken".to_owned())));
        assert_eq!(
            form.try_submit_if_settled(),
            Err(FormSubmitError::InvalidFields(HashMap::from([(
                "name".to_owned(),
                "Required".to_owned()
            )])))
        );

        // Editing to a valid value clears the prior async error and allows submit
        // once a new async check passes.
        assert!(form.set_value("name", "available"));
        let ok_token = form.begin_async_validation("name").unwrap();
        assert_eq!(
            form.try_submit_if_settled(),
            Err(FormSubmitError::ValidationPending)
        );
        assert!(form.finish_async_validation(ok_token, None));
        assert!(form.try_submit_if_settled().is_ok());
    }

    #[test]
    fn watched_field_edit_invalidates_dependent_async_validation_token() {
        let mut form = FormState::default();
        assert!(form.add_field("start", "1"));
        assert!(form.add_field("end", "2"));
        assert!(form.add_cross_field_validator("end", &["start"], |values| {
            (values["start"] > values["end"]).then(|| "end before start".to_owned())
        }));
        assert!(form.validate());

        // Stale async success after watched field invalidates the range must be rejected.
        let token = form.begin_async_validation("end").unwrap();
        assert!(form.set_value("start", "3"));
        assert_eq!(
            form.errors().get("end").map(String::as_str),
            Some("end before start")
        );
        assert!(!form.finish_async_validation(token, None));
        assert_eq!(
            form.errors().get("end").map(String::as_str),
            Some("end before start")
        );

        // Reverse order: stale async failure after watched field fixes the range must be rejected.
        let stale_fail = form.begin_async_validation("end").unwrap();
        assert!(form.set_value("start", "1"));
        assert!(form.errors().is_empty());
        assert!(!form.finish_async_validation(stale_fail, Some("stale failure".to_owned())));
        assert!(form.errors().is_empty());
        assert!(form.is_valid());
    }
}
