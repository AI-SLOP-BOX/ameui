//! Demonstrates `ame_ui::form::FormState` (including item-to-item cross-field
//! validators) wired into a validation-driven `.ame` form. Validation stays
//! host-owned; the screen renders the `invalid:` borders and error captions
//! the host writes into bindings.

use ame_ui::{
    app::{self, App, WindowConfig},
    event::{ActionValue, AmeEvent},
    form::FormState,
    lang::{AmeRuntime, Value, compile},
    view::ViewTree,
};

struct FormValidationApp {
    ui: AmeRuntime,
    form: FormState,
}

impl FormValidationApp {
    fn new() -> Self {
        let mut form = FormState::default();
        assert!(form.add_field("email", ""));
        assert!(form.add_field("confirm", ""));
        assert!(form.add_validator("email", |value| {
            let trimmed = value.trim();
            if !trimmed.contains('@') || !trimmed.contains('.') {
                Some("Enter a valid email address".to_owned())
            } else {
                None
            }
        }));
        // Item-to-item dependency: confirm must equal email. watches = [email, confirm]
        assert!(
            form.add_cross_field_validator("confirm", &["email", "confirm"], |values| {
                match (values.get("email"), values.get("confirm")) {
                    (Some(email), Some(confirm)) => {
                        if email.trim() != confirm.trim() {
                            Some("Email addresses do not match".to_owned())
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            })
        );
        Self {
            ui: compile(
                "form_validation_runtime.ame",
                include_str!("form_validation_runtime.ame"),
            )
            .expect("form_validation_runtime.ame compiles"),
            form,
        }
    }

    fn update_field(&mut self, id: &str, text: &str) {
        if !self.form.set_value(id, text) {
            eprintln!("form has no field `{id}`");
            return;
        }
        // Live validation: full pipeline for both fields each keystroke.
        // Cross-field validators only see the watched values, so this stays
        // consistent as either field changes.
        let _ = self.form.validate();
        let email = self.form.field("email").expect("email field exists");
        let confirm = self.form.field("confirm").expect("confirm field exists");
        let updates: [(&str, Value); 4] = [
            ("email_invalid", Value::Bool(email.should_show_error)),
            (
                "email_error",
                Value::String(if email.should_show_error {
                    email.error.clone().unwrap_or_default()
                } else {
                    String::new()
                }),
            ),
            ("confirm_invalid", Value::Bool(confirm.should_show_error)),
            (
                "confirm_error",
                Value::String(if confirm.should_show_error {
                    confirm.error.clone().unwrap_or_default()
                } else {
                    String::new()
                }),
            ),
        ];
        for (name, value) in updates {
            if let Err(error) = self.ui.set_binding(name, value) {
                eprintln!("could not push {name}: {error}");
            }
        }
    }
}

impl App for FormValidationApp {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        // `invalid:` borders are driven by bools written in on_event.
        self.ui.view_tree().ok()
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::ActionInvoked {
                action_id,
                value: Some(ActionValue::Text(text)),
                ..
            } if action_id == "email_changed" || action_id == "confirm_changed" => {
                let field_id = if action_id == "email_changed" {
                    "email"
                } else {
                    "confirm"
                };
                self.update_field(field_id, text);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> FormValidationApp {
        FormValidationApp::new()
    }

    #[test]
    fn mismatching_confirm_flags_error_and_recovers_on_fix() {
        let mut app = app();
        app.update_field("email", "hero@example.com");
        // Live validation marks the not-yet-filled confirm as mismatched.
        assert_eq!(app.ui.state("confirm_invalid"), Some(&Value::Bool(true)));
        assert_eq!(
            app.ui.state("confirm_error"),
            Some(&Value::String("Email addresses do not match".to_owned()))
        );
        // Typing the matching confirm clears the cross-field error.
        app.update_field("confirm", "hero@example.com");
        assert_eq!(app.ui.state("confirm_invalid"), Some(&Value::Bool(false)));
        assert_eq!(app.ui.state("email_invalid"), Some(&Value::Bool(false)));
        // A malformed email flags the local validator next.
        app.update_field("email", "not-an-email");
        assert_eq!(
            app.ui.state("email_error"),
            Some(&Value::String("Enter a valid email address".to_owned()))
        );
        assert_eq!(app.ui.state("email_invalid"), Some(&Value::Bool(true)));
    }

    #[test]
    fn cross_field_validation_reacts_to_watched_email_edits() {
        let mut app = app();
        app.update_field("email", "one@example.com");
        app.update_field("confirm", "one@example.com");
        assert_eq!(app.ui.state("confirm_invalid"), Some(&Value::Bool(false)));
        // Editing the watched field re-runs the dependent validation.
        app.update_field("email", "two@example.com");
        assert_eq!(
            app.ui.state("confirm_error"),
            Some(&Value::String("Email addresses do not match".to_owned())),
        );
        assert_eq!(app.ui.state("confirm_invalid"), Some(&Value::Bool(true)));
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(FormValidationApp::new())?;
    Ok(())
}
