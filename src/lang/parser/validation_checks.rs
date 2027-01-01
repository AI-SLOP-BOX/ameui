//! Action, view/component, translation/menu, and state/collection validation checks.

use super::*;

pub(crate) struct ActionBlockCheckCtx<'a> {
    pub action_name: &'a str,
    pub action_lines: &'a HashMap<String, (usize, usize)>,
    pub state_types: &'a HashMap<String, AmeType>,
    pub working_types: &'a mut HashMap<String, AmeType>,
    pub local_names: &'a mut std::collections::HashSet<String>,
    pub diagnostics: &'a mut Vec<Diagnostic>,
}

pub(crate) struct ViewValidationCtx<'a> {
    pub view: &'a Widget,
    pub components: &'a HashMap<String, Component>,
    pub state_types: &'a HashMap<String, AmeType>,
    pub actions: &'a HashMap<String, Vec<ActionStatement>>,
    pub host_actions: &'a HashSet<String>,
    pub host_action_types: &'a mut HashMap<String, Vec<AmeType>>,
    pub bindings: &'a HashSet<String>,
    pub records: &'a HashMap<String, HashMap<String, AmeType>>,
    pub record_ids: &'a HashMap<String, u32>,
    pub collection_types: &'a HashMap<String, String>,
}

impl Parser {
    pub(crate) fn validate_actions_and_assignments(
        &self,
        actions: &HashMap<String, Vec<ActionStatement>>,
        action_lines: &HashMap<String, (usize, usize)>,
        state_types: &HashMap<String, AmeType>,
    ) -> Result<(), Diagnostic> {
        let mut action_diagnostics = Vec::new();
        // Actions live in a HashMap for fast lookup at runtime. Validate them in
        // source order so the primary diagnostic stays stable across builds.
        let mut action_names: Vec<_> = actions.keys().collect();
        action_names.sort_by_key(|name| action_lines.get(*name).copied().unwrap_or_default());
        for action_name in action_names {
            let statements = &actions[action_name];
            let mut working_types = state_types.clone();
            let mut local_names = std::collections::HashSet::new();
            self.check_action_block(
                statements,
                &mut ActionBlockCheckCtx {
                    action_name,
                    action_lines,
                    state_types,
                    working_types: &mut working_types,
                    local_names: &mut local_names,
                    diagnostics: &mut action_diagnostics,
                },
            );
        }
        if !action_diagnostics.is_empty() {
            let mut primary = action_diagnostics.remove(0);
            primary.related = action_diagnostics;
            return Err(primary);
        }
        Ok(())
    }

    pub(crate) fn check_action_block(
        &self,
        statements: &[ActionStatement],
        ctx: &mut ActionBlockCheckCtx<'_>,
    ) {
        let ActionBlockCheckCtx {
            action_name,
            action_lines,
            state_types,
            working_types,
            local_names,
            diagnostics,
        } = ctx;
        let action_name = *action_name;
        for statement in statements {
            let (line, column) = action_lines[action_name];
            match statement {
                ActionStatement::Assignment(assignment) => {
                    if super::VIEWPORT_DIMENSIONS.contains(&assignment.name.as_str()) {
                        diagnostics.push(self.error_at(
                            line,
                            column,
                            format!("`{}` is a read-only viewport dimension", assignment.name),
                        ));
                        continue;
                    }
                    if self.constants.contains_key(&assignment.name) {
                        diagnostics.push(self.error_at(
                            line,
                            column,
                            format!("cannot assign to immutable constant `{}`", assignment.name),
                        ));
                        continue;
                    }
                    let is_local = local_names.contains(&assignment.name);
                    let expected = if is_local {
                        working_types.get(&assignment.name).copied()
                    } else {
                        state_types.get(&assignment.name).copied()
                    };
                    let Some(expected) = expected else {
                        diagnostics.push(
                            self.validation_error(format!("unknown state `{}`", assignment.name)),
                        );
                        continue;
                    };
                    let actual = match check_expression(&assignment.value, working_types) {
                        Ok(actual) => actual,
                        Err(message) => {
                            diagnostics.push(self.error_at(line, column, message.to_string()));
                            continue;
                        }
                    };
                    if actual != expected
                        && !(matches!(expected, AmeType::Optional(_))
                            && is_null_literal(&assignment.value))
                        && !matches!(
                            (expected, actual),
                            (AmeType::Optional(ScalarType::Int), AmeType::Int)
                                | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                                | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                                | (AmeType::Optional(ScalarType::String), AmeType::String)
                        )
                    {
                        diagnostics.push(self.error_at(
                            line,
                            column,
                            format!(
                                "cannot assign {} to {} state `{}`",
                                actual.name(),
                                expected.name(),
                                assignment.name
                            ),
                        ));
                    }
                }
                ActionStatement::LocalBinding { name, value, .. } => {
                    if local_names.contains(name) {
                        diagnostics.push(self.error_at(
                            line,
                            column,
                            format!("local action binding `{name}` is declared more than once"),
                        ));
                        continue;
                    }
                    if working_types.contains_key(name) || self.constants.contains_key(name) {
                        diagnostics.push(self.error_at(
                            line,
                            column,
                            format!("local action binding `{name}` shadows app state or constant"),
                        ));
                        continue;
                    }
                    match check_expression(value, working_types) {
                        Ok(actual) => {
                            working_types.insert(name.clone(), actual);
                            local_names.insert(name.clone());
                        }
                        Err(message) => {
                            diagnostics.push(self.error_at(line, column, message.to_string()));
                        }
                    }
                }
                ActionStatement::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    match check_expression(condition, working_types) {
                        Ok(AmeType::Bool) => {}
                        Ok(actual) => {
                            diagnostics.push(self.error_at(
                                line,
                                column,
                                format!("if condition must be Bool, got {}", actual.name()),
                            ));
                        }
                        Err(message) => {
                            diagnostics.push(self.error_at(line, column, message.to_string()));
                        }
                    }
                    // Lexical branch scope, mirroring the executor: locals
                    // created inside a branch are invisible afterwards.
                    let mut then_types = working_types.clone();
                    let mut then_locals = local_names.clone();
                    self.check_action_block(
                        then_branch,
                        &mut ActionBlockCheckCtx {
                            action_name,
                            action_lines,
                            state_types,
                            working_types: &mut then_types,
                            local_names: &mut then_locals,
                            diagnostics,
                        },
                    );
                    let mut else_types = working_types.clone();
                    let mut else_locals = local_names.clone();
                    self.check_action_block(
                        else_branch,
                        &mut ActionBlockCheckCtx {
                            action_name,
                            action_lines,
                            state_types,
                            working_types: &mut else_types,
                            local_names: &mut else_locals,
                            diagnostics,
                        },
                    );
                }
            }
        }
    }
}

impl Parser {
    pub(crate) fn validate_view_and_components(
        &self,
        ctx: ViewValidationCtx<'_>,
    ) -> Result<(), Diagnostic> {
        let ViewValidationCtx {
            view,
            components,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            records,
            record_ids,
            collection_types,
        } = ctx;
        let mut component_stack = Vec::new();
        if let Err(message) = super::lower::validate_widget(
            view,
            &mut super::lower::WidgetValidationCtx {
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack: &mut component_stack,
                records,
                record_ids,
                collection_types,
            },
        ) {
            let mut diagnostics = self.collect_widget_diagnostics(
                view,
                &WidgetDiagnosticsCtx {
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    records,
                    record_ids,
                    collection_types,
                },
            );
            if diagnostics.is_empty() {
                diagnostics.push(self.validation_error(message));
            }
            if let Some(primary) = diagnostics_into_primary(diagnostics) {
                return Err(primary);
            }
        }
        let mut component_diagnostics = Vec::new();
        // Keep validation order deterministic; otherwise which component error
        // becomes primary can vary with randomized HashMap iteration order.
        let mut component_names: Vec<_> = components.keys().collect();
        component_names.sort();
        for component_name in component_names {
            let component = &components[component_name];
            let mut component_types = state_types.clone();
            let mut component_bindings = bindings.clone();
            let mut component_collection_types = collection_types.clone();
            for parameter in &component.parameters {
                if component_types
                    .insert(parameter.name.clone(), parameter.ty)
                    .is_some()
                {
                    return Err(self.validation_error(format!(
                        "component parameter `{}` shadows app state",
                        parameter.name
                    )));
                }
                crate::lang::collect_record_paths_for(
                    &parameter.name,
                    parameter.ty,
                    records,
                    &mut component_types,
                );
                if let Some(record_name) = &parameter.record_name {
                    component_bindings.insert(parameter.name.clone());
                    component_collection_types.insert(parameter.name.clone(), record_name.clone());
                }
            }
            // REQ-632: push the component name so `register_host_action_type`
            // can key `Action` parameter payloads per component parameter.
            let mut body_stack = vec![component_name.clone()];
            if let Err(message) = super::lower::validate_widget(
                &component.body,
                &mut super::lower::WidgetValidationCtx {
                    state_types: &component_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings: &component_bindings,
                    components,
                    component_stack: &mut body_stack,
                    records,
                    record_ids,
                    collection_types: &component_collection_types,
                },
            ) {
                let mut diagnostics = self.collect_widget_diagnostics(
                    &component.body,
                    &WidgetDiagnosticsCtx {
                        state_types: &component_types,
                        actions,
                        host_actions,
                        host_action_types,
                        bindings: &component_bindings,
                        components,
                        records,
                        record_ids,
                        collection_types: &component_collection_types,
                    },
                );
                if diagnostics.is_empty() {
                    diagnostics.push(self.validation_error(message));
                }
                component_diagnostics.extend(diagnostics);
            }
            if component_diagnostics.len() >= 32 {
                component_diagnostics.truncate(32);
                break;
            }
        }
        if let Some(primary) = diagnostics_into_primary(component_diagnostics) {
            return Err(primary);
        }
        Ok(())
    }
}

pub(crate) struct TranslationMenuValidationSpec<'a> {
    pub(crate) translation_locale_binding: Option<&'a str>,
    pub(crate) translation_literal_locale: Option<&'a str>,
    pub(crate) translation_fallback_locale: Option<&'a str>,
    pub(crate) window_title: &'a str,
    pub(crate) translations: &'a HashMap<String, HashMap<String, super::TranslationEntry>>,
    pub(crate) state_types: &'a HashMap<String, AmeType>,
    pub(crate) view: &'a Widget,
    pub(crate) components: &'a HashMap<String, Component>,
    pub(crate) shortcuts: &'a [Shortcut],
    pub(crate) native_menus: &'a [NativeMenu],
    pub(crate) actions: &'a HashMap<String, Vec<ActionStatement>>,
}

impl Parser {
    pub(crate) fn validate_translations_and_menus(
        &self,
        spec: TranslationMenuValidationSpec<'_>,
    ) -> Result<(), Diagnostic> {
        let TranslationMenuValidationSpec {
            translation_locale_binding,
            translation_literal_locale,
            translation_fallback_locale,
            window_title,
            translations,
            state_types,
            view,
            components,
            shortcuts,
            native_menus,
            actions,
        } = spec;
        if let Some(locale_binding) = translation_locale_binding
            && state_types.get(locale_binding) != Some(&AmeType::String)
        {
            return Err(self.validation_error(format!(
                "translations locale `{locale_binding}` must name a String state or binding"
            )));
        }

        validate_template(window_title, state_types)
            .map_err(|error| self.validation_error(error.to_string()))?;

        let mut locales: Vec<_> = translations.iter().collect();
        locales.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
        let mut templates: Vec<&str> = Vec::new();
        for (_, entries) in &locales {
            let mut keys: Vec<_> = entries.iter().collect();
            keys.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
            for (_, entry) in keys {
                for template in entry.templates() {
                    validate_template(template, state_types)
                        .map_err(|error| self.validation_error(error.to_string()))?;
                    templates.push(template);
                }
            }
        }
        templates.push(window_title);
        templates.extend(widget_templates(view));
        let mut component_names: Vec<_> = components.keys().collect();
        component_names.sort();
        for component_name in component_names {
            templates.extend(widget_templates(&components[component_name].body));
        }
        for menu in native_menus {
            templates.push(menu.title.as_str());
            let mut items: Vec<&crate::app::NativeMenuItem> = menu.items.iter().collect();
            while let Some(item) = items.pop() {
                if !item.separator {
                    templates.push(item.label.as_str());
                }
                items.extend(item.submenu.iter());
            }
        }
        let fallback_locale = translation_fallback_locale;
        for template in templates {
            for key in localization_references(template) {
                if translation_locale_binding.is_none() && translation_literal_locale.is_none() {
                    return Err(self.translation_error(
                        key,
                        format!("localized template `{key}` requires a `translations` block"),
                    ));
                }
                if !fallback_locale
                    .and_then(|locale| translations.get(locale))
                    .is_some_and(|entries| entries.contains_key(key))
                {
                    return Err(self.translation_error(
                        key,
                        format!(
                            "translation key `{key}` in `{template}` is missing from the fallback locale"
                        ),
                    ));
                }
            }
        }

        for shortcut in shortcuts {
            if !actions.contains_key(&shortcut.action) {
                return Err(self.validation_error(format!(
                    "shortcut refers to unknown action `{}`",
                    shortcut.action
                )));
            }
        }

        let mut native_menu_actions = HashSet::new();
        for menu in native_menus {
            for item in &menu.items {
                if !actions.contains_key(&item.id) {
                    return Err(self.validation_error(format!(
                        "native menu item `{}` refers to unknown action `{}`",
                        item.label, item.id
                    )));
                }
                if !native_menu_actions.insert(item.id.clone()) {
                    return Err(self.validation_error(format!(
                        "native menu action id `{}` is used more than once",
                        item.id
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Parser {
    pub(crate) fn validate_state_and_collection_types(
        &self,
        collection_types: &HashMap<String, String>,
        states: &HashMap<String, Value>,
        state_types: &HashMap<String, AmeType>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        enum_variants: &HashMap<u32, HashSet<String>>,
    ) -> Result<(), Diagnostic> {
        let location_error = |name: &str, message: String| {
            if let Some((line, column)) = self.declaration_location(name) {
                self.error_at(line, column, message)
            } else {
                self.validation_error(message)
            }
        };
        let mut collections: Vec<_> = collection_types.iter().collect();
        collections.sort_by(|(a, _), (b, _)| {
            self.declaration_location(a.as_str())
                .unwrap_or((usize::MAX, usize::MAX))
                .cmp(
                    &self
                        .declaration_location(b.as_str())
                        .unwrap_or((usize::MAX, usize::MAX)),
                )
                .then_with(|| a.as_str().cmp(b.as_str()))
        });
        for (collection, record_name) in collections {
            let Some(fields) = records.get(record_name) else {
                if record_name == "Record" {
                    if let Some(Value::List(items)) = states.get(collection)
                        && !items.iter().all(|item| matches!(item, Value::Record(_)))
                    {
                        return Err(location_error(
                            collection,
                            format!("initial value for `{collection}` must be a List of Records"),
                        ));
                    }
                    continue;
                }
                return Err(location_error(
                    collection,
                    format!("unknown record type `{record_name}` for `{collection}`"),
                ));
            };
            if let Some(value) = states.get(collection)
                && let Err(error) = crate::lang::list_binding::validate_list_record_binding(
                    value,
                    fields,
                    &[],
                    records,
                    enum_variants,
                )
            {
                let message = match error {
                    crate::lang::list_binding::ListBindingValidationError::TypeMismatch => format!(
                        "initial value for `{collection}` does not match List<{record_name}> (got {})",
                        value.type_name()
                    ),
                    crate::lang::list_binding::ListBindingValidationError::FieldMismatch(
                        detail,
                    ) => format!(
                        "initial value for `{collection}` does not match List<{record_name}> ({collection}{detail})"
                    ),
                    crate::lang::list_binding::ListBindingValidationError::Key(msg) => msg,
                };
                return Err(location_error(collection, message));
            }
        }
        let mut state_entries: Vec<_> = state_types.iter().collect();
        state_entries.sort_by(|(a, _), (b, _)| {
            self.declaration_location(a.as_str())
                .unwrap_or((usize::MAX, usize::MAX))
                .cmp(
                    &self
                        .declaration_location(b.as_str())
                        .unwrap_or((usize::MAX, usize::MAX)),
                )
                .then_with(|| a.as_str().cmp(b.as_str()))
        });
        for (name, ty) in state_entries {
            if let AmeType::Record(record_id) = ty
                && let Some(value) = states.get(name)
                && !value_matches_type(ty, None, value, records, enum_variants)
            {
                return Err(location_error(
                    name,
                    format!("initial value for `{name}` does not match record type #{record_id}"),
                ));
            }
        }
        Ok(())
    }
}
