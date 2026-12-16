//! REQ-578: static validation of the declarative rotary `Knob`.
//!
//! Parsing checks literal bounds; this module re-checks them for programmatically
//! constructed widgets and enforces the binding/action contracts shared with
//! the other numeric controls.

use super::*;

pub(crate) fn validate_knob(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<(), String> {
    let Widget::Knob {
        binding,
        min,
        max,
        action,
        step,
        default,
        name,
    } = widget
    else {
        return Ok(());
    };
    validate_numeric_control_value_path(binding, "Knob", ctx.state_types, ctx.bindings)?;
    if !min.is_finite()
        || !max.is_finite()
        || min >= max
        || *min < -(f32::MAX as f64)
        || *max > f32::MAX as f64
    {
        return Err("Knob bounds must be finite f32 values with min < max".to_owned());
    }
    if let Some(step) = step
        && (!step.is_finite() || *step < 0.0 || *step > max - min)
    {
        return Err(
            "Knob step must be finite, non-negative, and no larger than max - min".to_owned(),
        );
    }
    if let Some(default) = default
        && (!default.is_finite() || *default < *min || *default > *max)
    {
        return Err("Knob default must be finite and within [min, max]".to_owned());
    }
    if name
        .as_ref()
        .is_some_and(|name| name.trim().is_empty() || name.chars().count() > 128)
    {
        return Err("Knob name must contain 1-128 characters".to_owned());
    }
    if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
        return Err(format!("Knob requires a declared action `{action}`"));
    }
    register_host_action_type(
        action,
        AmeType::Float,
        "Knob",
        ctx.host_action_types,
        ctx.state_types,
        ctx.component_stack,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(step: Option<f64>, default: Option<f64>) -> Widget {
        Widget::Knob {
            binding: "gain".to_owned(),
            min: 0.0,
            max: 100.0,
            action: "changed".to_owned(),
            step,
            default,
            name: None,
        }
    }

    fn validate_with(
        widget: &Widget,
        state_types: &HashMap<String, AmeType>,
        host_actions: &HashSet<String>,
    ) -> Result<(), String> {
        let actions = HashMap::new();
        let mut action_types = HashMap::new();
        let bindings = HashSet::new();
        let components = HashMap::new();
        let mut component_stack = Vec::new();
        let records = HashMap::new();
        let collection_types = HashMap::new();
        let mut ctx = WidgetValidationCtx {
            state_types,
            actions: &actions,
            host_actions,
            host_action_types: &mut action_types,
            bindings: &bindings,
            components: &components,
            component_stack: &mut component_stack,
            records: &records,
            collection_types: &collection_types,
        };
        validate_knob(widget, &mut ctx)
    }

    fn validate(widget: &Widget) -> Result<(), String> {
        let state_types = HashMap::from([("gain".to_owned(), AmeType::Float)]);
        let host_actions = HashSet::from(["changed".to_owned()]);
        validate_with(widget, &state_types, &host_actions)
    }

    #[test]
    fn knob_validation_accepts_finite_configuration() {
        assert!(validate(&widget(Some(5.0), Some(25.0))).is_ok());
        assert!(validate(&widget(Some(0.0), None)).is_ok());
    }

    #[test]
    fn knob_validation_rejects_bad_step_and_default() {
        let bad_step = validate(&widget(Some(-1.0), None)).unwrap_err();
        assert!(bad_step.contains("Knob step must be finite"), "{bad_step}");
        let wide_step = validate(&widget(Some(101.0), None)).unwrap_err();
        assert!(
            wide_step.contains("Knob step must be finite"),
            "{wide_step}"
        );
        let bad_default = validate(&widget(None, Some(101.0))).unwrap_err();
        assert!(
            bad_default.contains("Knob default must be finite"),
            "{bad_default}"
        );
    }

    #[test]
    fn knob_validation_rejects_missing_action_and_wrong_binding_type() {
        let mut state_types = HashMap::from([("gain".to_owned(), AmeType::String)]);
        let host_actions = HashSet::new();
        let error = validate_with(&widget(None, None), &state_types, &host_actions).unwrap_err();
        assert!(error.contains("Float or Int"), "{error}");

        state_types.insert("gain".to_owned(), AmeType::Float);
        let error = validate_with(&widget(None, None), &state_types, &host_actions).unwrap_err();
        assert!(error.contains("Knob requires a declared action"), "{error}");
    }
}
