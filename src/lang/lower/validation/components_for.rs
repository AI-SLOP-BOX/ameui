// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

pub(super) fn validate_components_and_loops(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, Vec<AmeType>>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    match widget {
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            let component = components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if component_stack.contains(name) {
                return Err(format!("recursive component definition involving `{name}`"));
            }
            if component.has_children_slot != children.is_some() {
                return Err(if component.has_children_slot {
                    format!("component `{name}` requires child content for its `slot`")
                } else {
                    format!("component `{name}` does not declare a `slot`")
                });
            }
            if arguments.len() != component.parameters.len() {
                return Err(format!(
                    "component `{name}` expects {} arguments, got {}",
                    component.parameters.len(),
                    arguments.len()
                ));
            }
            let mut argument_values = HashMap::new();
            for (argument_name, expression) in arguments {
                if argument_values
                    .insert(argument_name.as_str(), expression)
                    .is_some()
                {
                    return Err(format!(
                        "duplicate argument `{argument_name}` for component `{name}`"
                    ));
                }
            }
            if let Some(children) = children {
                validate_widget(
                    children,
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
            // A List<Record> parameter is a ForEach source in the component
            // body, exactly like a top-level list `bind`. Scope the binding
            // set and collection types the same way so the for-each
            // validation below accepts it.
            let mut scoped_collection_types = collection_types.clone();
            let mut scoped_bindings = bindings.clone();
            let mut scoped_types = state_types.clone();
            for parameter in &component.parameters {
                let expression = argument_values
                    .get(parameter.name.as_str())
                    .ok_or_else(|| {
                        format!(
                            "component `{name}` is missing argument `{}`",
                            parameter.name
                        )
                    })?;
                // REQ-632: an `Action` parameter takes an action NAME — a
                // declared app action, a host action, or an `Action`-typed
                // parameter of the enclosing component (nested passing).
                let actual = if parameter.ty == AmeType::Action {
                    match expression {
                        Expr::Variable(action_name) => {
                            if known_action(
                                action_name,
                                actions,
                                host_actions,
                                state_types,
                            ) {
                                AmeType::Action
                            } else {
                                return Err(format!(
                                    "component `{name}` argument `{}` expects Action: unknown action `{action_name}`",
                                    parameter.name
                                ));
                            }
                        }
                        _ => {
                            return Err(format!(
                                "component `{name}` argument `{}` expects Action: pass an action name",
                                parameter.name
                            ));
                        }
                    }
                } else {
                    check_expression(expression, state_types)?
                };
                let optional_promotion = matches!(
                    (parameter.ty, actual),
                    (AmeType::Optional(ScalarType::Int), AmeType::Int)
                        | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                        | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                        | (AmeType::Optional(ScalarType::String), AmeType::String)
                );
                if actual != parameter.ty
                    && !optional_promotion
                    && !(matches!(parameter.ty, AmeType::Optional(_))
                        && is_null_literal(expression))
                {
                    return Err(format!(
                        "component `{name}` argument `{}` expects {}, got {}",
                        parameter.name,
                        parameter.ty.name(),
                        actual.name()
                    ));
                }
                // A nested component's lexical parameters may shadow its
                // caller's parameters; only parameters colliding with app
                // state are rejected when the component is declared. Record
                // parameters expose their field paths so the body type-checks.
                scoped_types.insert(parameter.name.clone(), parameter.ty);
                crate::lang::collect_record_paths_for(
                    &parameter.name,
                    parameter.ty,
                    records,
                    &mut scoped_types,
                );
                if let Some(record_name) = &parameter.record_name {
                    scoped_bindings.insert(parameter.name.clone());
                    scoped_collection_types.insert(parameter.name.clone(), record_name.clone());
                }
            }
            component_stack.push(name.clone());
            let result = validate_widget(
                &component.body,
                &scoped_types,
                actions,
                host_actions,
                host_action_types,
                &scoped_bindings,
                components,
                component_stack,
                records,
                &scoped_collection_types,
            );
            component_stack.pop();
            result?;
            // REQ-632: transfer each `Action` parameter's payload type onto
            // the resolved action id. The body walk recorded the payload under
            // the per-component-parameter key; sharing one host action across
            // components keeps its payload type consistent here.
            for parameter in &component.parameters {
                if parameter.ty != AmeType::Action {
                    continue;
                }
                let param_key = format!("{name}\u{0}{}", parameter.name);
                let Some(payloads) = host_action_types.get(&param_key).cloned() else {
                    continue;
                };
                let Some(expression) = argument_values.get(parameter.name.as_str()) else {
                    continue;
                };
                let Expr::Variable(action_name) = expression else {
                    continue;
                };
                let target_key = if state_types.get(action_name) == Some(&AmeType::Action) {
                    match component_stack.last() {
                        Some(enclosing) => format!("{enclosing}\u{0}{action_name}"),
                        None => action_name.clone(),
                    }
                } else {
                    action_name.clone()
                };
                for payload in payloads {
                    register_action_payload(
                        &target_key,
                        payload,
                        "component parameter",
                        host_action_types,
                    )?;
                }
            }
        }
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            body,
            ..
        }
        | Widget::VirtualList {
            collection,
            item_name,
            key_field,
            body,
            ..
        }
        | Widget::HorizontalVirtualList {
            collection,
            item_name,
            key_field,
            body,
            ..
        } => {
            let label = if matches!(widget, Widget::VirtualList { .. }) {
                "VirtualList"
            } else if matches!(widget, Widget::HorizontalVirtualList { .. }) {
                "HorizontalVirtualList"
            } else {
                "ForEach"
            };
            if let Widget::VirtualList {
                height,
                row_height,
                overscan,
                ..
            } = widget
                && (*height == 0
                    || *height > 16_384
                    || *row_height == 0
                    || *row_height > 4096
                    || *overscan > 64)
            {
                return Err("VirtualList height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
            }
            if let Widget::HorizontalVirtualList {
                width,
                height,
                item_width,
                variable_width,
                overscan,
                ..
            } = widget
                && (*width == 0
                    || *width > 16_384
                    || *height == 0
                    || *height > 16_384
                    || (!*variable_width
                        && item_width.is_none_or(|value| value == 0 || value > 4_096))
                    || *overscan > 64)
            {
                return Err("HorizontalVirtualList width/height/item_width must be in range; overscan at most 64".to_owned());
            }
            if let Widget::ForEach {
                height,
                row_height,
                overscan,
                ..
            } = widget
            {
                match (height, row_height, overscan) {
                    (None, None, None) => {}
                    (Some(height), Some(row_height), Some(overscan))
                        if (1..=16_384).contains(height)
                            && (1..=4096).contains(row_height)
                            && *overscan <= 64 => {}
                    (Some(_), Some(_), Some(_)) => {
                        return Err("ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
                    }
                    _ => {
                        return Err("ForEach window configuration requires height, row_height, and overscan together".to_owned());
                    }
                }
            }
            if !bindings.contains(collection) {
                return Err(format!(
                    "{label} requires an app-level list `bind`, got `{collection}`"
                ));
            }
            if state_types.get(collection) != Some(&AmeType::ListRecord) {
                return Err(format!(
                    "{label} source `{collection}` must have type List<Record>"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("{label} source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("record `{record_name}` has no stable key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err(format!("{label} key `{key_field}` must be Int or String"));
            }
            if state_types.contains_key(item_name) {
                return Err(format!("{label} item name `{item_name}` shadows app state"));
            }
            let mut item_types = state_types.clone();
            item_types.insert(item_name.clone(), AmeType::ListRecord);
            for (field, ty) in fields {
                let path = format!("{item_name}.{field}");
                item_types.insert(path.clone(), *ty);
                super::parser::insert_record_path_types(&path, *ty, records, &mut item_types);
            }
            if let Widget::ForEach {
                filter: Some(filter),
                ..
            } = widget
                && check_expression(filter, &item_types)? != AmeType::Bool
            {
                return Err("ForEach where condition must be Bool".to_owned());
            }
            if let Widget::ForEach {
                sort_by: Some(sort_by),
                ..
            } = widget
            {
                let Some(sort_type) = fields.get(sort_by) else {
                    return Err(format!(
                        "record `{record_name}` has no sort field `{sort_by}`"
                    ));
                };
                if !matches!(
                    sort_type,
                    AmeType::Int | AmeType::Float | AmeType::Bool | AmeType::String
                ) {
                    return Err(format!("ForEach sort field `{sort_by}` must be scalar"));
                }
            }
            validate_widget(
                body,
                &item_types,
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
