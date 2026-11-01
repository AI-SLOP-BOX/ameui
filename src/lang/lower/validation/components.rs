use super::*;

pub(super) fn validate_component_call(
    name: &str,
    arguments: &[(String, Expr)],
    children: Option<&Widget>,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    let component = context
        .components
        .get(name)
        .ok_or_else(|| format!("unknown component `{name}`"))?;
    if context.component_stack.iter().any(|entry| entry == name) {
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
            context.state_types,
            context.actions,
            context.host_actions,
            context.host_action_types,
            context.bindings,
            context.components,
            context.component_stack,
            context.records,
            context.collection_types,
        )?;
    }

    let mut scoped_types = context.state_types.clone();
    for parameter in &component.parameters {
        let expression = argument_values
            .get(parameter.name.as_str())
            .ok_or_else(|| {
                format!(
                    "component `{name}` is missing argument `{}`",
                    parameter.name
                )
            })?;
        let actual = check_expression(expression, context.state_types)?;
        let optional_promotion = matches!(
            (parameter.ty, actual),
            (AmeType::Optional(ScalarType::Int), AmeType::Int)
                | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                | (AmeType::Optional(ScalarType::String), AmeType::String)
        );
        if actual != parameter.ty
            && !optional_promotion
            && !(matches!(parameter.ty, AmeType::Optional(_)) && is_null_literal(expression))
        {
            return Err(format!(
                "component `{name}` argument `{}` expects {}, got {}",
                parameter.name,
                parameter.ty.name(),
                actual.name()
            ));
        }
        // Nested component parameters are lexical and may shadow the caller's
        // parameters. App-state collisions are checked at component declaration.
        scoped_types.insert(parameter.name.clone(), parameter.ty);
    }

    context.component_stack.push(name.to_owned());
    let result = validate_widget(
        &component.body,
        &scoped_types,
        context.actions,
        context.host_actions,
        context.host_action_types,
        context.bindings,
        context.components,
        context.component_stack,
        context.records,
        context.collection_types,
    );
    context.component_stack.pop();
    result
}
