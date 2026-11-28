// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::widget_misc::WidgetMisc;
use super::*;

pub(super) fn validate_modifiers(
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
    match widget {
        Widget::DragSource {
            payload,
            action,
            child,
        } => {
            if !matches!(
                check_expression(payload, state_types)?,
                AmeType::String | AmeType::Int
            ) {
                return Err("DragSource payload expression must produce String or Int".to_owned());
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "DragSource requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, "DragSource", host_action_types, state_types, component_stack)?;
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
        Widget::GestureSurface {
            pinch,
            pan_x,
            pan_y,
            child,
        } => {
            for binding in [pinch.as_ref(), pan_x.as_ref(), pan_y.as_ref()]
                .into_iter()
                .flatten()
            {
                validate_control_value_path(
                    binding,
                    AmeType::Float,
                    "GestureSurface",
                    state_types,
                    bindings,
                )
                .map_err(|error| error.to_string())?;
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
        Widget::DropTarget {
            action,
            accepts,
            preview,
            bind,
            key,
            group,
            selected,
            insertion,
            child,
        } => {
            const DROP_CATEGORIES: [&str; 7] = [
                "file",
                "image",
                "audio",
                "video",
                "text",
                "internal",
                "dock_panel",
            ];
            for name in accepts {
                if !DROP_CATEGORIES.contains(&name.to_ascii_lowercase().as_str()) {
                    return Err(format!(
                        "unknown DropTarget accept category `{name}`; expected file, image, audio, video, text, internal, or dock_panel"
                    ));
                }
            }
            if let Some(preview) = preview
                && ![
                    "insertion_marker",
                    "dock",
                    "outline",
                    "highlight",
                    "ghost",
                    "none",
                ]
                .contains(&preview.as_str())
            {
                return Err(format!(
                    "unknown DropTarget preview `{preview}`; expected insertion_marker, dock, outline, highlight, ghost, or none"
                ));
            }
            // REQ-544: a reorder target carries a stable row key and may
            // declare its selection group / selected state declaratively.
            if let Some(key) = key {
                let key_type = check_expression(key, state_types)?;
                if !matches!(key_type, AmeType::String | AmeType::Int) {
                    return Err("DropTarget `key` must be a String or Int expression".to_owned());
                }
            }
            if let Some(selected) = selected
                && check_expression(selected, state_types)? != AmeType::Bool
            {
                return Err("DropTarget `selected` must be a Bool expression".to_owned());
            }
            if let Some(group) = group
                && !bindings.contains(group)
            {
                return Err(format!(
                    "DropTarget selection group `{group}` is not a declared binding"
                ));
            }
            if let Some(insertion) = insertion
                && crate::selection::reorder::Insertion::parse(insertion).is_none()
            {
                return Err(format!(
                    "unknown DropTarget insertion position `{insertion}`; expected before, inside, or after"
                ));
            }
            if let Some(binding) = bind.as_ref() {
                crate::lang::eval::validate_control_value_path(
                    binding,
                    AmeType::String,
                    "DropTarget",
                    state_types,
                    bindings,
                )?;
                // Implicit binding action is generated by lowering; the
                // dropped file path lands in `binding` without a host.
                debug_assert!(is_implicit_binding_action(
                    &(super::IMPLICIT_BINDING_ACTION_PREFIX.to_owned() + binding)
                ));
            } else {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "DropTarget requires a declared host action `{action}`"
                    ));
                }
                register_host_action_type(
                    action,
                    AmeType::String,
                    "DropTarget",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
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
        Widget::MenuBar { menus } => {
            for (label, items) in menus {
                if label.trim().is_empty() || label.chars().count() > 256 {
                    return Err("MenuBar menu labels must contain 1–256 characters".to_owned());
                }
                for (item_label, action) in items {
                    if item_label.trim().is_empty() || item_label.chars().count() > 256 {
                        return Err("MenuBar item labels must contain 1–256 characters".to_owned());
                    }
                    if !known_action(action, actions, host_actions, state_types) {
                        return Err(format!("MenuBarItem requires declared action `{action}`"));
                    }
                }
            }
        }
        Widget::ContextMenu { items, child } => {
            for (label, action) in items {
                validate_template(label, state_types)?;
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "ContextMenu requires declared host action `{action}`"
                    ));
                }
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
        Widget::SyncScroll {
            views,
            proportional: _,
            child,
        } => {
            let unique = views.iter().collect::<HashSet<_>>();
            if views.len() < 2
                || unique.len() != views.len()
                || views
                    .iter()
                    .any(|id| id.trim().is_empty() || id.chars().count() > 128)
            {
                return Err(
                    "SyncScroll requires at least two distinct valid viewport IDs".to_owned(),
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
        Widget::HoverAction {
            enter_action,
            exit_action,
            hover_group,
            child,
            ..
        } => {
            if enter_action.is_none() && exit_action.is_none() {
                return Err("HoverAction requires an `enter` or `exit` action".to_owned());
            }
            for (role, action) in [("enter", enter_action), ("exit", exit_action)] {
                if let Some(action) = action
                    && !known_action(action, actions, host_actions, state_types)
                {
                    return Err(format!("unknown HoverAction {role} action `{action}`"));
                }
            }
            if let Some(group) = hover_group
                && (group.is_empty() || group.len() > 128)
            {
                return Err("HoverAction group must be 1–128 characters".to_owned());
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
        Widget::Material { child, .. }
        | Widget::Offset { child, .. }
        | Widget::PointerLighting { child, .. } => {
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
        Widget::Tooltip { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => {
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
        Widget::CompositeInput { children, .. } => {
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
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => {
            if !state_types.contains_key(collection) && !bindings.contains(collection) {
                return Err(format!("unknown collection `{collection}` in EmptyState"));
            }
            validate_widget(
                on_empty,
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
        Widget::EditableText {
            binding,
            action,
            cancel_action,
            ..
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown editable text binding `{binding}`"));
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("unknown editable text action `{action}`"));
            }
            if let Some(cancel) = cancel_action
                && !known_action(cancel, actions, host_actions, state_types)
            {
                return Err(format!("unknown editable text cancel action `{cancel}`"));
            }
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            cancelled,
            timeout,
            content,
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown async status binding `{binding}`"));
            }
            validate_widget(
                loading,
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
            if let Some(err_widget) = error {
                validate_widget(
                    err_widget,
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
            if let Some(canc_widget) = cancelled {
                validate_widget(
                    canc_widget,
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
            if let Some(tout_widget) = timeout {
                validate_widget(
                    tout_widget,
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

        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::DynamicMaterial {
                intensity,
                drift,
                child,
                ..
            } => {
                for (label, expression) in [("intensity", intensity), ("drift", drift)] {
                    let Some(expression) = expression else {
                        continue;
                    };
                    if check_expression(expression, state_types)? != AmeType::Float {
                        return Err(format!("material_dynamic {label} must have type Float"));
                    }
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
            WidgetMisc::ManagedOverlay {
                id,
                dismiss_action,
                base,
                overlay,
                ..
            } => {
                let show_id = format!("show_{id}");
                let is_bool_state = state_types.get(id) == Some(&AmeType::Bool)
                    || state_types.get(&show_id) == Some(&AmeType::Bool);
                // A declared non-Bool state is always a mistake. An entirely
                // unknown overlay id stays valid: the overlay lowers to its base
                // until the host controls the Bool value at runtime.
                if !is_bool_state
                    && (state_types.contains_key(id)
                        || state_types.contains_key(&show_id)
                        || bindings.contains(id)
                        || bindings.contains(&show_id))
                {
                    return Err(format!(
                        "ManagedOverlay `{id}` requires a Bool state or binding"
                    ));
                }
                if let Some(action) = dismiss_action
                    && !known_action(action, actions, host_actions, state_types)
                {
                    return Err(format!("unknown ManagedOverlay dismiss action `{action}`"));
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
                    overlay,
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
            _ => {}
        },
        _ => return Ok(false),
    }
    Ok(true)
}
