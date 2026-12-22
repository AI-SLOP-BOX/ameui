use super::*;

use crate::form_validation::ValidationRule;

/// REQ-514 discriminating pins for declarative input validation.
///
/// The submit path is routed through `AmeRuntime::submit_validated`: an invalid
/// field must link its error message to the `FormField` error binding and must
/// NOT dispatch the submit action; a valid field must clear the error and DO
/// dispatch the action.
const SOURCE: &str = r#"
app FormValidationProbe {
  window { title: "Probe" size: 320, 320 min_size: 240, 200 }
  bind email: String = "";
  bind email_error: String = "";
  state submit_count: Int = 0;
  action submit { submit_count = submit_count + 1; }
  view {
    FormField("Email address", error: email_error) {
      TextField(email, "name@example.com", action: submit)
    }
  }
}
"#;

fn runtime() -> AmeRuntime {
    let mut runtime = compile("req514_form_validation.ame", SOURCE).expect("source compiles");
    runtime.register_field_validation(
        "email",
        "email_error",
        vec![
            ValidationRule::required_with("Email is required"),
            ValidationRule::regex_with(r"^[^@]+@[^@]+\.[^@]+$", "Enter a valid email"),
        ],
    );
    runtime
}

fn submit_count(runtime: &AmeRuntime) -> i64 {
    match runtime.state("submit_count") {
        Some(Value::Int(count)) => *count,
        other => panic!("submit_count should be an Int, got {other:?}"),
    }
}

#[test]
fn invalid_submit_records_error_and_suppresses_action() {
    let mut runtime = runtime();
    assert_eq!(submit_count(&runtime), 0);

    let outcome = runtime
        .submit_validated("email", "submit")
        .expect("submit works");

    assert_eq!(
        outcome,
        SubmitOutcome::Rejected,
        "empty field must be rejected"
    );
    assert_eq!(
        runtime.validation_error("email"),
        Some("Email is required"),
        "the linked rule message must be recorded"
    );
    assert_eq!(
        runtime.state("email_error"),
        Some(&Value::String("Email is required".to_owned())),
        "the error message must be written to the declared error binding"
    );
    assert_eq!(
        submit_count(&runtime),
        0,
        "a rejected submit must NOT invoke the submit action"
    );
}

#[test]
fn malformed_but_nonempty_input_is_rejected_by_regex() {
    let mut runtime = runtime();
    runtime
        .set_binding("email", Value::String("not-an-email".to_owned()))
        .expect("email set");

    let outcome = runtime
        .submit_validated("email", "submit")
        .expect("submit works");

    assert_eq!(outcome, SubmitOutcome::Rejected);
    assert_eq!(
        runtime.validation_error("email"),
        Some("Enter a valid email"),
        "the regex rule's linked message must be shown"
    );
    assert_eq!(
        submit_count(&runtime),
        0,
        "no dispatch while the field is invalid"
    );
}

#[test]
fn valid_submit_clears_error_and_dispatches_action() {
    let mut runtime = runtime();
    runtime
        .submit_validated("email", "submit")
        .expect("first invalid submit");
    assert_eq!(submit_count(&runtime), 0);

    runtime
        .set_binding("email", Value::String("ada@example.com".to_owned()))
        .expect("email set");

    let outcome = runtime
        .submit_validated("email", "submit")
        .expect("submit works");

    assert_eq!(
        outcome,
        SubmitOutcome::Dispatched,
        "valid input must be accepted"
    );
    assert_eq!(
        runtime.validation_error("email"),
        None,
        "error must be cleared"
    );
    assert_eq!(
        runtime.state("email_error"),
        Some(&Value::String(String::new())),
        "error binding must be emptied so the FormField hides the caption"
    );
    assert_eq!(
        submit_count(&runtime),
        1,
        "an accepted submit must dispatch the action exactly once"
    );
}

#[test]
fn error_message_is_rendered_by_the_form_field() {
    let mut runtime = runtime();
    runtime
        .submit_validated("email", "submit")
        .expect("invalid submit");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(
        json.contains("Email is required"),
        "the linked error message must be visible through the FormField error binding"
    );
}

#[test]
fn numeric_range_rule_guards_submit() {
    let source = r#"
app AgeProbe {
  window { title: "Age" size: 320, 200 min_size: 240, 160 }
  bind age: String = "";
  bind age_error: String = "";
  state submit_count: Int = 0;
  action submit { submit_count = submit_count + 1; }
  view { TextField(age, "age", action: submit) }
}
"#;
    let mut runtime = compile("req514_age.ame", source).expect("compiles");
    runtime.register_field_validation(
        "age",
        "age_error",
        vec![ValidationRule::range_with(
            1.0,
            120.0,
            "Enter an age between 1 and 120",
        )],
    );

    runtime
        .set_binding("age", Value::String("200".to_owned()))
        .expect("age set");
    assert_eq!(
        runtime
            .submit_validated("age", "submit")
            .expect("submit works"),
        SubmitOutcome::Rejected
    );
    assert_eq!(
        runtime.validation_error("age"),
        Some("Enter an age between 1 and 120")
    );
    assert_eq!(submit_count(&runtime), 0);

    runtime
        .set_binding("age", Value::String("42".to_owned()))
        .expect("age set");
    assert_eq!(
        runtime
            .submit_validated("age", "submit")
            .expect("submit works"),
        SubmitOutcome::Dispatched
    );
    assert_eq!(submit_count(&runtime), 1);
}
