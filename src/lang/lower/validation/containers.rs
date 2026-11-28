// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::containers_effects::validate_containers_effects;
use super::*;

pub(super) fn validate_containers(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    if validate_containers_effects(
        widget,
        state_types,
        actions,
        host_actions,
        host_action_types,
        bindings,
        components,
        component_stack,
        records,
        collection_types,
    )? {
        return Ok(true);
    }

    match widget {
        Widget::Canvas(_) | Widget::Slot => {}
        Widget::Ledger { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Center(children) | Widget::Card(children) => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::CardStyled { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            if let Some(action) = dismiss_action
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "overlay refers to unknown dismissal action `{action}`"
                ));
            }
            if let Some(action) = dismiss_action
                && host_action_types.contains_key(action)
            {
                return Err(format!(
                    "overlay dismissal action `{action}` cannot require a value"
                ));
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Indent { depth, child } => {
            if check_expression(depth, state_types)? != AmeType::Int {
                return Err("Indent depth expression must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
        } => {
            if *horizontal > 16_384 || *vertical > 16_384 {
                return Err("Padding must not exceed 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Static { child } | Widget::AnimatedVisibility { child } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MaxWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MaxWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Frame {
            width,
            height,
            child,
            ..
        } => {
            if [width, height]
                .into_iter()
                .flatten()
                .any(|dimension| !(1..=16_384).contains(dimension))
            {
                return Err(
                    "Frame dimensions must be between 1 and 16384 logical pixels".to_owned(),
                );
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            if !matches!(
                check_expression(height, state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("RelativeFrame height must have type Int or Float".to_owned());
            }
            if min_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || max_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || matches!((min_height, max_height), (Some(min), Some(max)) if min > max)
            {
                return Err("RelativeFrame height bounds must be 1–32768 and ordered".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => {
            if !matches!(
                check_expression(width, state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("RelativeWidth width must have type Int or Float".to_owned());
            }
            if min_width.is_some_and(|value| !(1..=32_768).contains(&value))
                || max_width.is_some_and(|value| !(1..=32_768).contains(&value))
                || matches!((min_width, max_width), (Some(min), Some(max)) if min > max)
            {
                return Err("RelativeWidth bounds must be 1–32768 and ordered".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MinWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MinWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Grow { weight, child } => {
            if !(1..=64).contains(weight) {
                return Err("Grow weight must be between 1 and 64".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Align { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            if check_expression(open, state_types)? != AmeType::Bool {
                return Err("Dialog open condition must be Bool".to_owned());
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "Dialog refers to unknown dismissal action `{action}`"
                ));
            }
            if host_action_types.contains_key(action) {
                return Err(format!(
                    "Dialog dismissal action `{action}` cannot require a value"
                ));
            }
            validate_widget(
                base,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::NavigationItem {
            label,
            width,
            selected_expr,
            group,
            key,
            action,
            compact_expr,
            child,
        } => {
            if label.chars().count() == 0 || label.chars().count() > 128 {
                return Err("NavigationItem label must be 1-128 characters".to_owned());
            }
            if *width == 0 || *width > 32_768 {
                return Err(
                    "NavigationItem width must be between 1 and 32768 logical pixels".to_owned(),
                );
            }
            if group.chars().count() == 0 || group.chars().count() > 128 {
                return Err("NavigationItem group must be 1-128 characters".to_owned());
            }
            if key.chars().count() == 0 || key.chars().count() > 1024 {
                return Err("NavigationItem key must be 1-1024 characters".to_owned());
            }
            if check_expression(selected_expr, state_types)? != AmeType::Bool {
                return Err("NavigationItem selected condition must be Bool".to_owned());
            }
            if let Some(compact) = compact_expr
                && check_expression(compact, state_types)? != AmeType::Bool
            {
                return Err("NavigationItem compact condition must be Bool".to_owned());
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "NavigationItem refers to unknown action `{action}`"
                ));
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ZoomLod {
            min_scale,
            max_scale,
            detailed_child,
            simple_child,
        } => {
            if !min_scale.is_finite()
                || !max_scale.is_finite()
                || *min_scale < 0.0
                || *min_scale >= *max_scale
            {
                return Err(
                    "ZoomLod bounds must be finite with 0 <= min_scale < max_scale".to_owned()
                );
            }
            validate_widget(
                detailed_child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                simple_child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
