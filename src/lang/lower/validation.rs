//! Semantic validation of AST widgets prior to lowering.

// These dispatch helpers share the same explicit validation context.
#![allow(clippy::too_many_arguments)]

use super::*;

#[path = "validation/collections.rs"]
mod collections;
#[path = "validation/components_for.rs"]
mod components_for;
#[path = "validation/containers.rs"]
mod containers;
#[path = "validation/dynamic.rs"]
mod dynamic;
#[path = "validation/inputs.rs"]
mod inputs;
#[path = "validation/modifiers.rs"]
mod modifiers;
#[path = "validation/pickers.rs"]
mod pickers;
#[path = "validation/text_display.rs"]
mod text_display;
#[path = "validation/timeline.rs"]
mod timeline;

pub(crate) fn validate_widget(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, AmeType>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<(), String> {
    if containers::validate_containers(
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
        return Ok(());
    }
    if dynamic::validate_dynamic(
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
        return Ok(());
    }
    if timeline::validate_timeline(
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
        return Ok(());
    }
    if pickers::validate_pickers(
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
        return Ok(());
    }
    if collections::validate_collections(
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
        return Ok(());
    }
    if modifiers::validate_modifiers(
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
        return Ok(());
    }
    if text_display::validate_text_display(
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
        return Ok(());
    }
    if components_for::validate_components_and_loops(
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
        return Ok(());
    }
    if inputs::validate_inputs(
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
        return Ok(());
    }
    Ok(())
}

pub(super) fn is_implicit_binding_action(action: &str) -> bool {
    action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
}

pub(super) fn register_host_action_type(
    action: &str,
    value_type: AmeType,
    action_types: &mut HashMap<String, AmeType>,
) -> Result<(), String> {
    if let Some(previous) = action_types.insert(action.to_owned(), value_type)
        && previous != value_type
    {
        return Err(format!(
            "host action `{action}` is used with incompatible value types {} and {}",
            previous.name(),
            value_type.name()
        ));
    }
    Ok(())
}
