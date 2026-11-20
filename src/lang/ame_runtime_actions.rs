use super::*;

mod part01;
mod part02;

impl AmeRuntime {
    pub(crate) fn finish_shortcut_capture(&mut self) -> Option<PendingShortcutCapture> {
        let pending = self.pending_shortcut_capture.take()?;
        self.states.remove(SHORTCUT_RECORDING_STATE);
        self.invalidate_view_tree();
        Some(pending)
    }

    pub(crate) fn capture_shortcut_key(
        &mut self,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> bool {
        let key = normalize_shortcut_key(key);
        if key.eq_ignore_ascii_case("Escape") {
            if let Some(capture) = self.finish_shortcut_capture() {
                // Keep the row ID and outcome together for hosts that persist shortcut changes.
                let result = format!("{}\t<canceled>", capture.binding_id);
                let _ = self.invoke_action_with_context(
                    &capture.action,
                    Some(ActionValue::Text(result)),
                    None,
                    modifiers,
                );
            }
            return true;
        }
        if matches!(
            key.to_ascii_lowercase().as_str(),
            "shift" | "control" | "ctrl" | "alt" | "super" | "meta"
        ) {
            return true;
        }

        let assignment = if modifiers.is_empty()
            && (key.eq_ignore_ascii_case("Backspace") || key.eq_ignore_ascii_case("Delete"))
        {
            String::new()
        } else {
            let mut parts = Vec::with_capacity(4);
            if modifiers.is_primary() {
                parts.push("Primary");
            } else {
                if modifiers.control {
                    parts.push("Ctrl");
                }
                if modifiers.super_key {
                    parts.push("Win");
                }
            }
            if modifiers.alt {
                parts.push("Alt");
            }
            if modifiers.shift {
                parts.push("Shift");
            }
            let printable_key = if key.chars().count() == 1 {
                key.to_ascii_uppercase()
            } else {
                key
            };
            let pattern = if parts.is_empty() {
                printable_key
            } else {
                format!("{}+{printable_key}", parts.join("+"))
            };
            if crate::event::Shortcut::parse(&pattern).is_err() {
                return true;
            }
            pattern
        };
        let Some(capture) = self.finish_shortcut_capture() else {
            return true;
        };
        if let Err(error) = self.set_binding(&capture.binding, Value::String(assignment.clone())) {
            eprintln!(
                "ame: could not record shortcut `{}`: {error}",
                capture.binding_id
            );
        }
        // The row ID disambiguates shared record actions; the binding itself is already updated.
        let result = format!("{}\t{assignment}", capture.binding_id);
        let _ = self.invoke_action_with_context(
            &capture.action,
            Some(ActionValue::Text(result)),
            None,
            modifiers,
        );
        true
    }
}
