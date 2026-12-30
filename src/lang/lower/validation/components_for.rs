use super::*;

pub(super) fn validate_components_and_loops(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    match widget {
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            let component = ctx
                .components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if ctx.component_stack.contains(name) {
                return Err(format!("recursive component definition involving `{name}`"));
            }
            crate::lang::parser::component_slots::resolve_component_call(
                name,
                &component.slots,
                children.as_deref(),
            )?;
            let has_defaults = component.parameters.iter().any(|p| p.default.is_some());
            if !has_defaults && arguments.len() != component.parameters.len() {
                return Err(format!(
                    "component `{name}` expects {} arguments, got {}",
                    component.parameters.len(),
                    arguments.len()
                ));
            }
            let mut argument_values = HashMap::new();
            for (argument_name, expression) in arguments {
                if !component
                    .parameters
                    .iter()
                    .any(|p| p.name == *argument_name)
                {
                    return Err(format!(
                        "unknown argument `{argument_name}` for component `{name}`"
                    ));
                }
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
                validate_widget(children, ctx)?;
            }
            // A List<Record> parameter is a ForEach source in the component
            // body, exactly like a top-level list `bind`. Scope the binding
            // set and collection types the same way so the for-each
            // validation below accepts it.
            let mut scoped_collection_types = ctx.collection_types.clone();
            let mut scoped_bindings = ctx.bindings.clone();
            let mut scoped_types = ctx.state_types.clone();
            for parameter in &component.parameters {
                let expression = argument_values
                    .get(parameter.name.as_str())
                    .copied()
                    .or(parameter.default.as_ref())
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
                                ctx.actions,
                                ctx.host_actions,
                                ctx.state_types,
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
                    check_expression(expression, ctx.state_types)?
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
                    ctx.records,
                    &mut scoped_types,
                );
                if let Some(record_name) = &parameter.record_name {
                    scoped_bindings.insert(parameter.name.clone());
                    scoped_collection_types.insert(parameter.name.clone(), record_name.clone());
                }
            }
            ctx.component_stack.push(name.clone());
            let result = validate_widget(
                &component.body,
                &mut WidgetValidationCtx {
                    state_types: &scoped_types,
                    actions: ctx.actions,
                    host_actions: ctx.host_actions,
                    host_action_types: ctx.host_action_types,
                    bindings: &scoped_bindings,
                    components: ctx.components,
                    component_stack: ctx.component_stack,
                    records: ctx.records,
                    record_ids: ctx.record_ids,
                    collection_types: &scoped_collection_types,
                },
            );
            ctx.component_stack.pop();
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
                let Some(payloads) = ctx.host_action_types.get(&param_key).cloned() else {
                    continue;
                };
                let Some(expression) = argument_values.get(parameter.name.as_str()) else {
                    continue;
                };
                let Expr::Variable(action_name) = expression else {
                    continue;
                };
                let target_key = if ctx.state_types.get(action_name) == Some(&AmeType::Action) {
                    match ctx.component_stack.last() {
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
                        ctx.host_action_types,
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
            if !ctx.bindings.contains(collection) {
                return Err(format!(
                    "{label} requires an app-level list `bind`, got `{collection}`"
                ));
            }
            if ctx.state_types.get(collection) != Some(&AmeType::ListRecord) {
                return Err(format!(
                    "{label} source `{collection}` must have type List<Record>"
                ));
            }
            let record_name = ctx
                .collection_types
                .get(collection)
                .ok_or_else(|| format!("{label} source `{collection}` has no record type"))?;
            let fields = ctx
                .records
                .get(record_name)
                .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("record `{record_name}` has no stable key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err(format!("{label} key `{key_field}` must be Int or String"));
            }
            if ctx.state_types.contains_key(item_name) {
                return Err(format!("{label} item name `{item_name}` shadows app state"));
            }
            let item_type = ctx
                .record_ids
                .get(record_name)
                .copied()
                .map(AmeType::Record)
                .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
            let mut item_types = ctx.state_types.clone();
            item_types.insert(item_name.clone(), item_type);
            for (field, ty) in fields {
                let path = format!("{item_name}.{field}");
                item_types.insert(path.clone(), *ty);
                super::parser::insert_record_path_types(&path, *ty, ctx.records, &mut item_types);
            }
            let adaptive_grid = match widget {
                Widget::ForEach { adaptive_grid, .. }
                | Widget::VirtualList { adaptive_grid, .. } => adaptive_grid,
                _ => &None,
            };
            if let Some(options) = adaptive_grid {
                let spec = crate::view::AdaptiveGridSpec {
                    min_item_width: options.min_item_width,
                    max_item_width: options.max_item_width,
                    max_columns: options.max_columns,
                    spacing: 0,
                };
                if !spec.is_valid() {
                    return Err(format!(
                        "{label} adaptive-grid parameters are outside the supported ranges"
                    ));
                }
                let spacing_type = check_expression(&options.spacing, &item_types)?;
                if !matches!(spacing_type, AmeType::Int | AmeType::Float) {
                    return Err(format!(
                        "{label} grid spacing must evaluate to Int or Float"
                    ));
                }
            }
            let (filter, sort_by) = match widget {
                Widget::ForEach {
                    filter, sort_by, ..
                }
                | Widget::VirtualList {
                    filter, sort_by, ..
                }
                | Widget::HorizontalVirtualList {
                    filter, sort_by, ..
                } => (filter, sort_by),
                _ => (&None, &None),
            };
            if let Some(filter) = filter
                && check_expression(filter, &item_types)? != AmeType::Bool
            {
                return Err(format!("{label} where condition must be Bool"));
            }
            if let Some(sort_by) = sort_by {
                let Some(sort_type) = fields.get(sort_by) else {
                    return Err(format!(
                        "record `{record_name}` has no sort field `{sort_by}`"
                    ));
                };
                if !matches!(
                    sort_type,
                    AmeType::Int | AmeType::Float | AmeType::Bool | AmeType::String
                ) {
                    return Err(format!("{label} sort field `{sort_by}` must be scalar"));
                }
            }
            if let Widget::VirtualList {
                variable_height: Some(expr),
                ..
            } = widget
                && check_expression(expr, &item_types)? != AmeType::Bool
            {
                return Err("VirtualList variable_height must be Bool".to_owned());
            }
            if let Widget::VirtualList {
                empty: Some(empty),
                ..
            } = widget
            {
                validate_widget(empty, ctx)?;
            }
            validate_widget(
                body,
                &mut WidgetValidationCtx {
                    state_types: &item_types,
                    actions: ctx.actions,
                    host_actions: ctx.host_actions,
                    host_action_types: ctx.host_action_types,
                    bindings: ctx.bindings,
                    components: ctx.components,
                    component_stack: ctx.component_stack,
                    records: ctx.records,
                    record_ids: ctx.record_ids,
                    collection_types: ctx.collection_types,
                },
            )?;
        }

        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod default_param_tests {
    #[test]
    fn component_parameters_support_default_values_and_overrides() {
        let source = r#"
app DefaultParamProbe {
  window { title: "Defaults" size: 400, 200 min_size: 200, 100 }
  component Pill(label: String, prefix: String = "ON") {
    Text("{prefix}: {label}")
  }
  view {
    VStack(spacing: 8) {
      Pill(label: "Ready")
      Pill(label: "Busy", prefix: "OFF")
    }
  }
}
"#;
        let runtime = crate::lang::compile("default_params.ame", source)
            .expect("component defaults should compile");
        let tree = runtime.view_tree().expect("view tree should lower");
        let debug = format!("{tree:?}");
        assert!(
            debug.contains("ON: Ready"),
            "expected default prefix: {debug}"
        );
        assert!(
            debug.contains("OFF: Busy"),
            "expected overridden prefix: {debug}"
        );
    }
}
