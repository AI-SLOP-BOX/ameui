use super::*;

/// Unwraps a synthetic single-child `Widget::Stack { axis: Vertical, spacing: 0, align_items: None }`
/// wrapper produced by `parse_widget_block` for an `If` branch (#728).
fn unwrap_synthetic_if_branch(widget: &Widget) -> &Widget {
    match widget {
        Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        } if children.len() == 1 => &children[0],
        other => other,
    }
}

pub(super) fn lower_dynamic(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::Responsive {
            breakpoint,
            regular_breakpoint,
            narrow,
            regular,
            wide,
        } => View::Responsive {
            breakpoint: *breakpoint,
            regular_breakpoint: *regular_breakpoint,
            compact: Some(Box::new(lower_widget(
                narrow,
                states,
                components,
                component_stack,
            )?)),
            regular: regular
                .as_deref()
                .map(|widget| {
                    lower_widget(widget, states, components, component_stack).map(Box::new)
                })
                .transpose()?,
            wide: Box::new(lower_widget(wide, states, components, component_stack)?),
        },
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            let value = evaluate(condition, states)?;
            let Value::Bool(condition_value) = value else {
                return Err("If condition must evaluate to Bool".to_owned());
            };
            // REQ-204 constant folding: a provably compile-time-constant
            // condition yields the same result for every frame, so fold at
            // lowering time and emit just the taken branch. `.ame` sources
            // like `If(true)` / `If(1 + 1 == 2)` never produce a `View::If`
            // at all. Runtime-dependent conditions fall through to the
            // ordinary placeholder path below.
            // Collapse synthetic single-child `Stack(axis: Vertical, spacing: 0, align_items: None)`
            // wrappers inserted by `parse_widget_block` on `If` branches (#728). The surrounding
            // `Conditional` container already applies column/stretch flex via
            // `branch_switch_container_style`, so unwrapping avoids redundant NodePath depth.
            if crate::lang::expression_is_constant(condition) {
                return match (condition_value, else_widget) {
                    (true, _) => lower_widget(
                        unwrap_synthetic_if_branch(then_widget),
                        states,
                        components,
                        component_stack,
                    )
                    .map(Some),
                    (false, Some(widget)) => lower_widget(
                        unwrap_synthetic_if_branch(widget),
                        states,
                        components,
                        component_stack,
                    )
                    .map(Some),
                    (false, None) => Ok(Some(View::VStack(Vec::new()))),
                };
            }
            // REQ-379: lower only the active branch. The `View::If` payload
            // for the inactive branch is a zero-cost placeholder — `build_node`
            // drops it — so non-visible screens pay no lowering cost and their
            // windowed collections never consume virtual-list ordinals
            // (keeping the IDs in `virtual_list_source_indices` stable).
            if condition_value {
                View::If {
                    condition: true,
                    then_view: Box::new(lower_widget(
                        unwrap_synthetic_if_branch(then_widget),
                        states,
                        components,
                        component_stack,
                    )?),
                    else_view: None,
                }
            } else {
                View::If {
                    condition: false,
                    then_view: Box::new(View::VStack(Vec::new())),
                    else_view: else_widget
                        .as_deref()
                        .map(|widget| {
                            lower_widget(
                                unwrap_synthetic_if_branch(widget),
                                states,
                                components,
                                component_stack,
                            )
                            .map(Box::new)
                        })
                        .transpose()?,
                }
            }
        }
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            let component = components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if component_stack.contains(name) {
                return Err(format!("recursive component expansion involving `{name}`"));
            }
            // Evaluate argument expressions up front so a memo key can be
            // computed before any lowering work is done (REQ-231). The same
            // evaluated values feed the local scope, so lowering happens
            // exactly once.
            let argument_map: HashMap<_, _> = arguments
                .iter()
                .map(|(argument_name, expression)| (argument_name.as_str(), expression))
                .collect();
            let mut evaluated_arguments = Vec::with_capacity(component.parameters.len());
            for parameter in &component.parameters {
                let expression = argument_map
                    .get(parameter.name.as_str())
                    .copied()
                    .or(parameter.default.as_ref())
                    .ok_or_else(|| {
                        format!("component `{name}` missing argument `{}`", parameter.name)
                    })?;
                // REQ-632: an `Action` parameter carries an action NAME, not a
                // state value. A bare ident is either an enclosing component's
                // `Action` parameter (already resolved in scope, shadowing a
                // same-named app action) or a declared app/host action
                // validated to exist. Resolution is eager so every scope level
                // stores a fully resolved id.
                let value = if parameter.ty == AmeType::Action {
                    match expression {
                        Expr::Variable(action_name) => {
                            match states.get(&format!("{ACTION_PARAM_SCOPE_PREFIX}{action_name}")) {
                                Some(Value::String(resolved)) => Value::String(resolved.clone()),
                                _ => Value::String(action_name.clone()),
                            }
                        }
                        _ => {
                            return Err(format!(
                                "component `{name}` argument `{}` expects an action name",
                                parameter.name
                            ));
                        }
                    }
                } else {
                    let value = match evaluate(expression, states)? {
                        Value::String(text)
                            if matches!(expression, Expr::Literal(Value::String(_)))
                                && text.contains('{') =>
                        {
                            Value::String(render_template(&text, states)?)
                        }
                        other => other,
                    };
                    super::optionalize(parameter.ty, value)
                };
                evaluated_arguments.push((parameter.name.clone(), value));
            }
            // REQ-231: a component whose body contains a windowed collection
            // cannot be safely memoized — a host virtual-list range/window
            // push invalidates the tree but does not bump any binding
            // generation, so a memo hit would replay stale rows. Bypass the
            // memo for those bodies (the ordinal/root id decision is
            // unaffected). See `collect_virtual_tree_sources` for the set of
            // windowed widgets.
            let mut visiting = std::collections::HashSet::from([name.clone()]);
            let has_windowed = crate::lang::list_binding::has_windowed_descendant(
                &component.body,
                components,
                &mut visiting,
            );

            // Memoize pure presentational component calls keyed on the
            // arguments and every binding the body may read. Hit path is a
            // shallow Arc clone plus a rebasing walk; miss path builds the
            // candidate node standalone and caches it for the next build.
            let memo_key = (children.is_none() && !has_windowed).then(|| {
                let mut dependencies = Vec::new();
                for dependency in states.component_dependencies(name).iter() {
                    dependencies.push((
                        dependency.clone(),
                        states.binding_generation(dependency).unwrap_or_default(),
                    ));
                }
                crate::lang::ComponentMemoKey {
                    component: name.clone(),
                    args_key: format!("{evaluated_arguments:?}"),
                    dependencies,
                }
            });
            if let Some(cached) = memo_key
                .as_ref()
                .and_then(|key| states.component_memo_lookup(key))
            {
                View::EmbeddedArc(cached)
            } else {
                let memoize = memo_key.is_some() && !component.has_children_slot;
                let mut local_states = ScopedState::new(states);
                local_states.slot = children.as_deref().map(|widget| {
                    if matches!(widget, Widget::Slot) {
                        states.slot_binding().unwrap_or((widget, states))
                    } else {
                        (widget, states)
                    }
                });
                for (parameter_index, (parameter_name, value)) in
                    evaluated_arguments.iter().enumerate()
                {
                    local_states.insert(parameter_name, value.clone());
                    // REQ-632: publish `Action` parameters under the reserved
                    // scope key so `resolve_action_id` can substitute the
                    // call site's action into the body's `action:` wires.
                    if component.parameters[parameter_index].ty == AmeType::Action {
                        local_states.insert(
                            &format!("{ACTION_PARAM_SCOPE_PREFIX}{parameter_name}"),
                            value.clone(),
                        );
                    }
                }
                component_stack.push(name.clone());
                let lowered =
                    lower_widget(&component.body, &local_states, components, component_stack);
                component_stack.pop();
                let lowered = lowered?;

                if !memoize {
                    return Ok(Some(lowered));
                }

                // Build the standalone candidate for the cache. `.ame` views
                // never register Rust callbacks (buttons wire action ids by
                // string), so an untouched registry means the cached node is
                // reusable verbatim. If anything registered, never cache.
                let mut scratch_id = 0_u64;
                let mut scratch_actions = crate::view::registry::ActionRegistry::default();
                let standalone = crate::view::builder::build_node(
                    lowered,
                    &mut scratch_id,
                    &mut scratch_actions,
                    &crate::view::NodePath {
                        segments: Vec::new(),
                    },
                )
                .map_err(|error| error.to_string())?;
                let node = std::sync::Arc::new(standalone);
                if scratch_actions.is_empty() {
                    if let Some(key) = memo_key {
                        states.component_memo_store(key, std::sync::Arc::clone(&node));
                    }
                    View::EmbeddedArc(node)
                } else {
                    View::EmbeddedTree(crate::view::ViewTree {
                        version: crate::view::ViewTree::CURRENT_VERSION,
                        root: std::sync::Arc::unwrap_or_clone(node),
                    })
                }
            }
        }
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            filter,
            sort_by,
            sort_descending,
            height,
            row_height,
            overscan,
            adaptive_grid,
            source_id,
            selection,
            select_action,
            body,
        } => {
            let value = states
                .get(collection)
                .ok_or_else(|| format!("unknown list binding `{collection}`"))?;
            let Value::List(items) = value else {
                return Err(format!(
                    "ForEach source `{collection}` is not a List<Record> binding"
                ));
            };
            let selected_indices = states.foreach_selection(
                items,
                ForEachSelectionSpec {
                    source_id,
                    collection,
                    item_name,
                    key_field,
                    filter: filter.as_ref(),
                    sort_by: sort_by.as_deref(),
                    sort_descending: *sort_descending,
                    validate_keys: height.is_some(),
                },
            )?;
            let total_count = selected_indices.len();
            let window = match (height, row_height, overscan) {
                (Some(height), Some(row_height), Some(overscan)) => {
                    let grid_spec = adaptive_grid
                        .as_ref()
                        .map(|options| -> Result<crate::view::AdaptiveGridSpec, String> {
                            let spacing = match evaluate(&options.spacing, states)? {
                                Value::Int(value) => value as u32,
                                Value::Float(value)
                                    if value.is_finite() && (0.0..=256.0).contains(&value) =>
                                {
                                    value as u32
                                }
                                _ => {
                                    return Err(
                                        "ForEach grid spacing must be a number 0-256".to_owned()
                                    );
                                }
                            };
                            let spec = crate::view::AdaptiveGridSpec {
                                min_item_width: options.min_item_width,
                                max_item_width: options.max_item_width,
                                max_columns: options.max_columns,
                                spacing,
                            };
                            if !spec.is_valid() {
                                return Err(
                                    "ForEach grid parameters are outside the supported ranges"
                                        .to_owned(),
                                );
                            }
                            Ok(spec)
                        })
                        .transpose()?;
                    let estimated_columns = grid_spec.as_ref().map_or(1, |spec| {
                        crate::layout::AdaptiveGridMetrics::resolve(
                            1200.0,
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            1,
                        )
                        .map_or(1, |metrics| metrics.columns)
                    });
                    let initial_count = (((*height as usize).div_ceil(*row_height as usize))
                        .saturating_add(*overscan as usize)
                        .max(1)
                        * estimated_columns)
                        .min(total_count);
                    let (requested_id, requested) = states
                        .virtual_list_range_with_id(source_id)
                        .map(|(id, range)| (id, range.unwrap_or(0..initial_count)))
                        .unwrap_or_else(|| (source_id.to_owned(), 0..initial_count));
                    let start = requested.start.min(total_count);
                    let end = requested.end.max(start).min(total_count);
                    Some((
                        *height,
                        *row_height,
                        *overscan,
                        start,
                        end,
                        grid_spec,
                        requested_id,
                    ))
                }
                (None, None, None) => None,
                _ => return Err("ForEach window configuration is incomplete".to_owned()),
            };
            let (start, end) = window
                .as_ref()
                .map(|(_, _, _, start, end, _, _)| (*start, *end))
                .unwrap_or((0, total_count));
            // REQ-544: the selection binding holds stable keys (scalar or
            // record fields), so selected state survives virtualization.
            let selected_keys: std::collections::BTreeSet<String> = match selection {
                Some(binding) => match states.get(binding) {
                    Some(Value::List(values)) => values
                        .iter()
                        .filter_map(|value| match value {
                            Value::String(text) => Some(text.clone()),
                            Value::Int(number) => Some(number.to_string()),
                            Value::Record(fields) => match fields.get(key_field) {
                                Some(Value::String(text)) => Some(text.clone()),
                                Some(Value::Int(number)) => Some(number.to_string()),
                                _ => None,
                            },
                            _ => None,
                        })
                        .collect(),
                    _ => {
                        return Err(format!(
                            "ForEach selection binding `{binding}` is not a List"
                        ));
                    }
                },
                None => std::collections::BTreeSet::new(),
            };
            let mut rows = Vec::with_capacity(end - start);
            for index in &selected_indices[start..end] {
                let item = items
                    .get(*index)
                    .ok_or_else(|| "ForEach selection index is out of range".to_owned())?;
                let Value::Record(fields) = item else {
                    return Err(format!(
                        "ForEach source `{collection}` contains a non-record item"
                    ));
                };
                let key_value = fields.get(key_field).ok_or_else(|| {
                    format!("ForEach key field `{key_field}` is missing from an item")
                })?;
                let key = stable_key(key_value)?;
                let key_text = match key_value {
                    Value::String(text) => text.clone(),
                    Value::Int(number) => number.to_string(),
                    _ => return Err("ForEach keys must be String or Int".to_owned()),
                };
                let row_states = RecordScope::new(states, item_name, item);
                let row = lower_widget(body, &row_states, components, component_stack)?;
                let row = match select_action {
                    Some(action) => View::selection_item(
                        row,
                        source_id.clone(),
                        key_text.clone(),
                        action.clone(),
                        selected_keys.contains(&key_text),
                    ),
                    None => row,
                };
                rows.push((key, row));
            }
            if let Some((height, row_height, overscan, start, _, grid_spec, window_source_id)) =
                window
            {
                if let Some(spec) = grid_spec {
                    View::virtual_list_grid_windowed(
                        height,
                        row_height,
                        overscan,
                        total_count,
                        start,
                        window_source_id,
                        spec,
                        rows,
                    )
                } else {
                    View::virtual_list_windowed(
                        height,
                        row_height,
                        overscan,
                        total_count,
                        start,
                        window_source_id,
                        rows,
                    )
                }
            } else {
                View::ForEach(rows)
            }
        }

        _ => return Ok(None),
    };
    Ok(Some(view))
}
