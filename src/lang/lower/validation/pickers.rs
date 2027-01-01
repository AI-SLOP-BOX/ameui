use super::*;

#[path = "knob_args.rs"]
mod knob_args;

#[path = "picker_literals.rs"]
mod picker_literals;
pub(crate) use picker_literals::{
    validate_curve_editor_literals, validate_gradient_picker_literals,
};

/// Clamp the value fed to a lowered `View::Slider`.
///
/// A stale config value or a host write mid-animation can hand a host-owned
/// `Float` binding a value outside `[min, max]` (or a non-finite value). Lowering
/// must sanitize that value instead of letting the whole tree fail validation;
/// the binding itself is intentionally left untouched so the host still sees
/// the value it wrote. Non-finite values fall back to the range midpoint,
/// computed in `f64` so wide `f32` bounds cannot overflow.
pub(crate) fn clamp_slider_value(value: f64, min: f64, max: f64) -> f32 {
    let (lo, hi) = (min.min(max) as f32, min.max(max) as f32);
    if !lo.is_finite() || !hi.is_finite() {
        return if lo.is_finite() { lo } else { 0.0 };
    }
    let value = value as f32;
    if !value.is_finite() {
        let mid = ((f64::from(lo) + f64::from(hi)) * 0.5) as f32;
        return if mid.is_finite() {
            mid.clamp(lo, hi)
        } else {
            lo
        };
    }
    value.clamp(lo, hi)
}

fn validate_f32_bounds(min: f64, max: f64, control: &str) -> Result<(), String> {
    if !min.is_finite()
        || !max.is_finite()
        || min >= max
        || min < -(f32::MAX as f64)
        || max > f32::MAX as f64
        || !((max as f32) - (min as f32)).is_finite()
    {
        return Err(format!(
            "{control} bounds must be finite f32 values with min < max"
        ));
    }
    Ok(())
}

pub(super) fn validate_pickers(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    match widget {
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            ..
        } => {
            match ctx.state_types.get(binding) {
                Some(AmeType::Float | AmeType::Int) => {}
                Some(other) => {
                    return Err(format!(
                        "Stepper binding `{binding}` must be Float or Int, got {other:?}"
                    ));
                }
                None if ctx.bindings.contains(binding) => {}
                None => return Err(format!("unknown Stepper binding `{binding}`")),
            }
            if *step <= 0.0 || !step.is_finite() {
                return Err("Stepper step must be a positive number".to_owned());
            }
            if !min.is_finite() || !max.is_finite() || min > max {
                return Err("Stepper bounds must be finite with min <= max".to_owned());
            }
        }
        Widget::ColorPicker { binding, .. } => match ctx.state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "ColorPicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if ctx.bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown ColorPicker binding `{binding}`"));
            }
        },
        Widget::Slider {
            binding,
            min,
            max,
            action,
            disabled,
            ..
        } => {
            validate_numeric_control_value_path(binding, "Slider", ctx.state_types, ctx.bindings)?;
            validate_f32_bounds(*min, *max, "Slider")?;
            if let Some(disabled) = disabled
                && check_expression(disabled, ctx.state_types)? != AmeType::Bool
            {
                return Err("Slider disabled expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!("Slider requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Float,
                    "Slider",
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
        }
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            validate_numeric_control_value_path(
                binding,
                "ValueSlider",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_f32_bounds(*min, *max, "ValueSlider")?;
            if unit.chars().count() > 16 || *precision > 3 {
                return Err("ValueSlider unit or precision is invalid".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!(
                    "ValueSlider requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Float,
                    "ValueSlider",
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
        }
        Widget::DragValue {
            binding,
            min,
            max,
            action,
            compact,
            fine_step,
            default,
            precision,
            ..
        } => {
            validate_numeric_control_value_path(
                binding,
                "DragValue",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_f32_bounds(*min, *max, "DragValue")?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("DragValue requires a declared action `{action}`"));
            }
            // REQ-542: reject malformed compact-mode options with an honest
            // diagnostic instead of silently ignoring them at lowering time.
            if let Some(compact) = compact
                && check_expression(compact, ctx.state_types)? != AmeType::Bool
            {
                return Err("DragValue compact expression must be Bool".to_owned());
            }
            for (name, expression) in [
                ("fine_step", fine_step.as_ref()),
                ("default", default.as_ref()),
            ] {
                if let Some(expression) = expression
                    && !matches!(
                        check_expression(expression, ctx.state_types)?,
                        AmeType::Float | AmeType::Int
                    )
                {
                    return Err(format!("DragValue {name} expression must be numeric"));
                }
            }
            if let Some(precision) = precision
                && check_expression(precision, ctx.state_types)? != AmeType::Int
            {
                return Err("DragValue precision expression must be Int 0..=6".to_owned());
            }
            register_host_action_type(
                action,
                AmeType::Float,
                "DragValue",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::Knob { .. } => knob_args::validate_knob(
            widget,
            ctx.state_types,
            ctx.actions,
            ctx.host_actions,
            ctx.host_action_types,
            ctx.bindings,
            ctx.component_stack,
        )?,
        Widget::PieMenu {
            items,
            action,
            radius,
            cancel_threshold,
        } => {
            if items.is_empty() || items.len() > 16 {
                return Err("PieMenu requires between 1 and 16 items".to_owned());
            }
            if items
                .iter()
                .any(|item| item.trim().is_empty() || item.chars().count() > 64)
            {
                return Err("PieMenu item labels must contain 1-64 characters".to_owned());
            }
            if !radius.is_finite() || *radius <= 0.0 || *radius > 1024.0 {
                return Err("PieMenu radius must be finite and in (0, 1024]".to_owned());
            }
            if !cancel_threshold.is_finite()
                || *cancel_threshold < 0.0
                || *cancel_threshold > *radius
            {
                return Err("PieMenu cancel_threshold must be finite, >= 0 and <= radius".to_owned());
            }
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("PieMenu requires a declared action `{action}`"));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "PieMenu",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::NodeGraph {
            nodes,
            on_move,
            on_connect,
        } => {
            validate_control_value_path(
                nodes,
                AmeType::ListRecord,
                "NodeGraph",
                ctx.state_types,
                ctx.bindings,
            )?;
            for action in [on_move, on_connect] {
                if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!("NodeGraph requires a declared action `{action}`"));
                }
            }
        }
        Widget::Vec2Pad {
            x_binding,
            y_binding,
            min,
            max,
            action,
            ..
        }
        | Widget::ColorWheel {
            x_binding,
            y_binding,
            min,
            max,
            action,
            ..
        } => {
            validate_f32_bounds(*min, *max, "2D widget")?;
            validate_numeric_control_value_path(
                x_binding,
                "Vec2Pad",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_numeric_control_value_path(
                y_binding,
                "Vec2Pad",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("2D widget requires a declared action `{action}`"));
            }
            register_host_action_type(
                action,
                AmeType::Float,
                "Vec2Pad",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            min,
            max,
            value_action,
            unit_action,
            options,
        } => {
            validate_numeric_control_value_path(
                value_binding,
                "UnitPicker value",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_control_value_path(
                unit_binding,
                AmeType::String,
                "UnitPicker unit",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_f32_bounds(*min, *max, "UnitPicker")?;
            if !known_action(value_action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "UnitPicker requires a declared value action `{value_action}`"
                ));
            }
            if !known_action(unit_action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "UnitPicker requires a declared unit action `{unit_action}`"
                ));
            }
            register_host_action_type(
                value_action,
                AmeType::Float,
                "UnitPicker",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
            register_host_action_type(
                unit_action,
                AmeType::String,
                "UnitPicker",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
            if options.is_empty() || options.len() > 64 {
                return Err("UnitPicker must contain 1–64 unit options".to_owned());
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("UnitPicker labels must contain 1–1024 characters".to_owned());
            }
            for option in options {
                validate_template(&option.label, ctx.state_types)?;
            }
        }
        Widget::ColorSwatches { binding, colors } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "ColorSwatches",
                ctx.state_types,
                ctx.bindings,
            )?;
            if colors.is_empty() || colors.len() > 32 {
                return Err("ColorSwatches must contain 1–32 colors".to_owned());
            }
            let mut seen = HashSet::new();
            for color in colors {
                let Some(hex) = color.strip_prefix('#') else {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                };
                if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                }
                if !seen.insert(color.to_ascii_uppercase()) {
                    return Err("ColorSwatches cannot contain duplicate colors".to_owned());
                }
            }
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            reset_action,
            import_action,
            export_action,
            categories,
        } => {
            validate_control_value_path(
                category_binding,
                AmeType::String,
                "ShortcutEditor category",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_control_value_path(
                search_binding,
                AmeType::String,
                "ShortcutEditor search",
                ctx.state_types,
                ctx.bindings,
            )?;
            for action in [reset_action, import_action, export_action] {
                if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!(
                        "ShortcutEditor requires declared action `{action}`"
                    ));
                }
            }
            if categories.is_empty() || categories.len() > 64 {
                return Err("ShortcutEditor must contain 1–64 categories".to_owned());
            }
            let mut category_ids = HashSet::new();
            let mut binding_ids = HashSet::new();
            for category in categories {
                if category.id == "all"
                    || category.label.trim().is_empty()
                    || !category_ids.insert(&category.id)
                    || category.groups.is_empty()
                {
                    return Err("ShortcutEditor category metadata is invalid".to_owned());
                }
                for group in &category.groups {
                    if group.title.trim().is_empty() || group.bindings.is_empty() {
                        return Err(
                            "ShortcutEditor groups need a title and at least one keybinding"
                                .to_owned(),
                        );
                    }
                    for item in &group.bindings {
                        if item.id.trim().is_empty()
                            || item.label.trim().is_empty()
                            || !binding_ids.insert(&item.id)
                        {
                            return Err("ShortcutEditor keybinding metadata is invalid".to_owned());
                        }
                        validate_control_value_path(
                            &item.binding,
                            AmeType::String,
                            "ShortcutEditor keybinding",
                            ctx.state_types,
                            ctx.bindings,
                        )?;
                        if !known_action(
                            &item.record_action,
                            ctx.actions,
                            ctx.host_actions,
                            ctx.state_types,
                        ) {
                            return Err(format!(
                                "ShortcutEditor requires declared recording action `{}`",
                                item.record_action
                            ));
                        }
                    }
                }
            }
        }
        Widget::AdaptiveLabel {
            full_label,
            compact_label,
            breakpoint,
        } => {
            if full_label.trim().is_empty()
                || compact_label.trim().is_empty()
                || full_label.chars().count() > 256
                || compact_label.chars().count() > 256
            {
                return Err("AdaptiveLabel labels must contain 1–256 characters".to_owned());
            }
            if !(96..=2048).contains(breakpoint) {
                return Err("AdaptiveLabel breakpoint must be between 96 and 2048".to_owned());
            }
        }
        Widget::Tabs {
            binding,
            action,
            keep_alive: _,
            tabs,
        } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "Tabs",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("Tabs requires a declared action `{action}`"));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "Tabs",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
            for tab in tabs {
                validate_template(&tab.label, ctx.state_types)?;
                validate_widget(&tab.content, ctx)?;
            }
        }
        Widget::Select {
            binding,
            action,
            options,
            options_source,
            searchable: _,
            disabled,
        } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "Select",
                ctx.state_types,
                ctx.bindings,
            )?;
            if let Some(source) = options_source {
                let source_ty = check_expression(source, ctx.state_types)?;
                if source_ty != AmeType::ListRecord {
                    return Err(format!(
                        "Select `options` source must have type List<Record>, got {source_ty:?}"
                    ));
                }
            } else {
                let mut ids = HashSet::new();
                let untyped_items = HashSet::new();
                super::menu_validation::validate_select_option_nodes(
                    options,
                    ctx.state_types,
                    ctx.records,
                    ctx.collection_types,
                    &untyped_items,
                    &mut ids,
                )?;
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, ctx.state_types)? != AmeType::Bool
            {
                return Err("Select disabled expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!("Select requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::String,
                    "Select",
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
        }
        Widget::CurveEditor { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "CurveEditor",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("CurveEditor requires a declared action `{action}`"));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "CurveEditor",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::GradientPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "GradientPicker",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "GradientPicker requires a declared action `{action}`"
                ));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "GradientPicker",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::FontPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "FontPicker",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("FontPicker requires a declared action `{action}`"));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "FontPicker",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
        }
        Widget::Diff { old, new, mode: _ } => match (old, new) {
            (DiffSource::Template(old), DiffSource::Template(new)) => {
                validate_template(old, ctx.state_types)?;
                validate_template(new, ctx.state_types)?;
            }
            (DiffSource::Expression(old), DiffSource::Expression(new)) => {
                for expression in [old, new] {
                    if matches!(
                        check_expression(expression, ctx.state_types)?,
                        AmeType::ListRecord | AmeType::Record(_)
                    ) {
                        return Err("Diff expressions must produce scalar values".to_owned());
                    }
                }
            }
            _ => {
                return Err("Diff sides must both be templates or both be expressions".to_owned());
            }
        },
        Widget::CommandPalette {
            commands,
            action,
            placeholder,
            autofocus,
        } => {
            if let Some(autofocus) = autofocus
                && check_expression(autofocus, ctx.state_types)? != AmeType::Bool
            {
                return Err("CommandPalette autofocus expression must have type Bool".to_owned());
            }
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "CommandPalette requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "CommandPalette",
                ctx.host_action_types,
                ctx.state_types,
                ctx.component_stack,
            )?;
            if commands.is_empty() || commands.len() > 1024 {
                return Err("CommandPalette must contain between 1 and 1024 commands".to_owned());
            }
            let mut ids = HashSet::new();
            super::menu_validation::validate_command_palette_nodes(
                commands,
                ctx.state_types,
                ctx.records,
                ctx.collection_types,
                &mut ids,
            )?;
            if let Some(placeholder) = placeholder
                && placeholder.chars().count() > 256
            {
                return Err(
                    "CommandPalette placeholders must contain at most 256 characters".to_owned(),
                );
            }
        }

        _ => return Ok(false),
    }
    Ok(true)
}
