// Tests moved out of form.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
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
