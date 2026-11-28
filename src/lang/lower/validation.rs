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
#[path = "validation/containers_effects.rs"]
mod containers_effects;
pub(crate) use containers_effects::clamp_split_pane_ratio;
#[path = "validation/dynamic.rs"]
mod dynamic;
#[path = "validation/inputs.rs"]
mod inputs;
#[path = "validation/modifiers.rs"]
mod modifiers;
#[path = "validation/pickers.rs"]
mod pickers;
pub(crate) use pickers::clamp_slider_value;
pub(crate) use pickers::validate_curve_editor_literals;
pub(crate) use pickers::validate_gradient_picker_literals;
#[path = "validation/text_display.rs"]
mod text_display;
#[path = "validation/timeline.rs"]
mod timeline;

pub(crate) fn validate_widget(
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
) -> Result<(), String> {
    if paint_effect::validate_paint_effect_call(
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
    if media::validate_media_call(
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

/// REQ-632: `Action` parameters have no fixed payload type until the call
/// site is known, so their payload registration is keyed per component
/// parameter; `components_for` transfers it onto the resolved host action at
/// each call site. Plain actions keep their raw id as the key.
pub(super) fn register_host_action_type(
    action: &str,
    value_type: AmeType,
    context: &'static str,
    action_types: &mut HashMap<String, (AmeType, &'static str)>,
    state_types: &HashMap<String, AmeType>,
    component_stack: &[String],
) -> Result<(), String> {
    let key = if state_types.get(action) == Some(&AmeType::Action) {
        match component_stack.last() {
            Some(component) => format!("{component}\u{0}{action}"),
            None => action.to_owned(),
        }
    } else {
        action.to_owned()
    };
    register_action_payload(&key, value_type, context, action_types)
}

/// Register a payload type under an already-resolved key.
pub(super) fn register_action_payload(
    key: &str,
    value_type: AmeType,
    context: &'static str,
    action_types: &mut HashMap<String, (AmeType, &'static str)>,
) -> Result<(), String> {
    if let Some((previous, previous_context)) =
        action_types.insert(key.to_owned(), (value_type, context))
        && previous != value_type
    {
        // Parser::validation_error resolves the first backtick-delimited
        // identifier to a real source token. Lead with the widget whose payload
        // triggered the conflict so the diagnostic points at that widget's
        // declaration instead of, e.g., the shared action declaration.
        return Err(format!(
            "`{context}` uses host action `{key}` with incompatible value types {} (via {previous_context}) and {} (via {context}); separate the action per control kind, or collapse payloads to one type",
            previous.name(),
            value_type.name()
        ));
    }
    Ok(())
}
