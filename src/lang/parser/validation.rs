//! Semantic validation and diagnostic recovery helpers for the Ame parser.

// Keep parser validation inputs explicit across the extracted validator module.
#![allow(clippy::too_many_arguments)]

use super::widget_misc::WidgetMisc;
use super::*;

impl Parser {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_widget_diagnostics(
        &self,
        widget: &Widget,
        state_types: &HashMap<String, AmeType>,
        actions: &HashMap<String, Vec<ActionStatement>>,
        host_actions: &HashSet<String>,
        host_action_types: &HashMap<String, (AmeType, &'static str)>,
        bindings: &HashSet<String>,
        components: &HashMap<String, Component>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        collection_types: &HashMap<String, String>,
    ) -> Vec<Diagnostic> {
        const MAX_DIAGNOSTICS: usize = 32;
        let mut local_host_types = host_action_types.clone();
        let result = super::lower::validate_widget(
            widget,
            state_types,
            actions,
            host_actions,
            &mut local_host_types,
            bindings,
            components,
            &mut Vec::new(),
            records,
            collection_types,
        );
        let Err(message) = result else {
            return Vec::new();
        };

        let mut nested = Vec::new();
        match widget {
            Widget::ForEach {
                collection,
                item_name,
                body,
                ..
            }
            | Widget::VirtualList {
                collection,
                item_name,
                body,
                ..
            }
            | Widget::HorizontalVirtualList {
                collection,
                item_name,
                body,
                ..
            } => {
                if let Some(fields) = collection_types
                    .get(collection)
                    .and_then(|record_name| records.get(record_name))
                {
                    let mut item_types = state_types.clone();
                    item_types.insert(item_name.clone(), AmeType::ListRecord);
                    for (field, ty) in fields {
                        item_types.insert(format!("{item_name}.{field}"), *ty);
                    }
                    nested.extend(self.collect_widget_diagnostics(
                        body,
                        &item_types,
                        actions,
                        host_actions,
                        host_action_types,
                        bindings,
                        components,
                        records,
                        collection_types,
                    ));
                }
            }
            _ => {}
        }
        for child in validation_children(widget) {
            nested.extend(self.collect_widget_diagnostics(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                records,
                collection_types,
            ));
            if nested.len() >= MAX_DIAGNOSTICS {
                nested.truncate(MAX_DIAGNOSTICS);
                break;
            }
        }

        // A container normally returns its first child's error. When that
        // same error is found below, report the leaf errors once; retain a
        // distinct container error (for example invalid dimensions) too.
        if nested.is_empty()
            || !nested
                .iter()
                .any(|diagnostic| diagnostic.message == message)
        {
            nested.insert(0, self.validation_error(message));
        }
        nested.truncate(MAX_DIAGNOSTICS);
        nested
    }
}

pub(super) fn diagnostics_into_primary(mut diagnostics: Vec<Diagnostic>) -> Option<Diagnostic> {
    if diagnostics.is_empty() {
        return None;
    }
    let mut primary = diagnostics.remove(0);
    primary.related.extend(diagnostics);
    Some(primary)
}

pub(crate) fn validation_children(widget: &Widget) -> Vec<&Widget> {
    match widget {
        Widget::Stack { children, .. }
        | Widget::AlignGroup(children)
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children)
        | Widget::Grid { children, .. }
        | Widget::Card(children)
        | Widget::CardStyled { children, .. }
        | Widget::MultiSplit { children, .. }
        | Widget::ScrollView { children, .. }
        | Widget::HorizontalScrollView { children, .. }
        | Widget::Overlay { children, .. } => children.iter().collect(),
        // REQ-473: the empty-slot child has its own bindings/actions and must
        // be validated just like the row body.
        Widget::VirtualList { body, empty, .. } => {
            let mut children = vec![body.as_ref()];
            if let Some(empty) = empty {
                children.push(empty.as_ref());
            }
            children
        }
        Widget::ForEach { body, .. }
        | Widget::HorizontalVirtualList { body, .. }
        | Widget::FormField { child: body, .. }
        | Widget::GridSpan { child: body, .. }
        | Widget::DragSource { child: body, .. }
        | Widget::DropTarget { child: body, .. }
        | Widget::ContextMenu { child: body, .. }
        | Widget::BackdropBlur { child: body, .. } => vec![body],
        Widget::Positioned { child: body, .. } => vec![body],
        Widget::SplitPane { first, second, .. } => vec![first, second],
        Widget::ZoomLod {
            detailed_child,
            simple_child,
            ..
        } => vec![detailed_child, simple_child],
        Widget::Opacity { child, .. }
        | Widget::Cursor { child, .. }
        | Widget::Scale { child, .. }
        | Widget::Magnify { child, .. }
        | Widget::Liquid { child, .. }
        | Widget::Pendulum { child, .. }
        | Widget::BorderTracer { child, .. }
        | Widget::Haze { child, .. }
        | Widget::Glow { child, .. }
        | Widget::Float { child, .. }
        | Widget::Tilt { child, .. }
        | Widget::Orbit { child, .. }
        | Widget::Radiate { child, .. }
        | Widget::Typewriter { child, .. }
        | Widget::MotionBlur { child, .. }
        | Widget::PageCurl { child, .. }
        | Widget::Chain { child, .. }
        | Widget::Collision { child, .. }
        | Widget::Flocking { child, .. }
        | Widget::HeightReveal { child, .. }
        | Widget::Minimize { child, .. }
        | Widget::RollingNumber { child, .. }
        | Widget::ChartLine { child, .. }
        | Widget::ProgressMorph { child, .. }
        | Widget::Reveal { child, .. }
        | Widget::Shimmer { child, .. } => {
            vec![child]
        }
        Widget::PaddingXY { child, .. }
        | Widget::Indent { child, .. }
        | Widget::MaxWidth { child, .. }
        | Widget::Frame { child, .. }
        | Widget::MinWidth { child, .. }
        | Widget::Grow { child, .. }
        | Widget::Align { child, .. }
        | Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. }
        | Widget::LineHeight { child, .. } | Widget::Decorate { child, .. } => vec![child],
        Widget::Dialog { base, content, .. } => vec![base, content],
        Widget::If {
            then_widget,
            else_widget,
            ..
        } => std::iter::once(then_widget.as_ref())
            .chain(else_widget.iter().map(Box::as_ref))
            .collect(),
        Widget::Responsive { narrow, wide, .. } => vec![narrow.as_ref(), wide.as_ref()],
        Widget::Button {
            content: Some(child),
            ..
        } => vec![child.as_ref()],
        Widget::Tooltip { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Material { child, .. }
        | Widget::PointerLighting { child, .. }
        | Widget::SyncScroll { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => vec![child.as_ref()],
        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::SettingsSection { children, .. }
            | WidgetMisc::SettingsCard { children, .. } => children.iter().collect(),
            WidgetMisc::AccessibleHitArea { child, .. }
            | WidgetMisc::AccessibilityLabel { child, .. } => vec![child.as_ref()],
            WidgetMisc::ManagedOverlay { base, overlay, .. } => {
                vec![base.as_ref(), overlay.as_ref()]
            }
            _ => vec![],
        },
        Widget::CompositeInput { children, .. } => children.iter().collect(),
        Widget::AttachedButton { child, .. } => vec![child.as_ref()],
        Widget::EmptyState {
            on_empty, content, ..
        } => vec![on_empty.as_ref(), content.as_ref()],
        Widget::AsyncBoundary {
            loading,
            error,
            cancelled,
            timeout,
            content,
            ..
        } => std::iter::once(loading.as_ref())
            .chain(error.iter().map(Box::as_ref))
            .chain(cancelled.iter().map(Box::as_ref))
            .chain(timeout.iter().map(Box::as_ref))
            .chain(std::iter::once(content.as_ref()))
            .collect(),
        Widget::Tabs { tabs, .. } => tabs.iter().map(|tab| &tab.content).collect(),
        Widget::ComponentCall { children, .. } => children.iter().map(Box::as_ref).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn count_slots(widget: &Widget) -> usize {
    usize::from(matches!(widget, Widget::Slot))
        + validation_children(widget)
            .into_iter()
            .map(count_slots)
            .sum::<usize>()
}

pub(crate) fn valid_locale_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !tag.starts_with('-')
        && !tag.ends_with('-')
}

pub(crate) fn localization_references(template: &str) -> Vec<&str> {
    let mut references = Vec::new();
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        let after_open = &remainder[start + 1..];
        if after_open.starts_with('{') {
            remainder = &after_open[1..];
            continue;
        }
        let Some(end) = after_open.find('}') else {
            break;
        };
        if let Some(body) = after_open[..end].trim().strip_prefix("t.") {
            let (name, _) = body.split_once(':').unwrap_or((body, ""));
            let (key, _) = name.split_once('[').unwrap_or((name, ""));
            references.push(key.trim());
        }
        remainder = &after_open[end + 1..];
    }
    references
}

pub(crate) fn widget_templates(widget: &Widget) -> Vec<&str> {
    let mut templates = Vec::new();
    match widget {
        Widget::Text(value)
        | Widget::Markdown(value)
        | Widget::SelectableText(value)
        | Widget::TextSecondary(value)
        | Widget::TextAccent(value)
        | Widget::Title(value)
        | Widget::Caption(value) => templates.push(value.as_str()),
        Widget::TextSecondarySized(value, _)
        | Widget::TextAccentSized(value, _)
        | Widget::TextSized {
            template: value, ..
        } => templates.push(value.as_str()),
        Widget::Button { label, .. } | Widget::Checkbox { label, .. } => {
            templates.push(label.as_str());
        }
        Widget::TextField { placeholder, .. } | Widget::TextArea { placeholder, .. } => {
            templates.push(placeholder.as_str());
        }
        Widget::Select { options, .. } => {
            templates.extend(options.iter().map(|option| option.label.as_str()));
        }
        Widget::Tabs { tabs, .. } => {
            templates.extend(tabs.iter().map(|tab| tab.label.as_str()));
        }
        Widget::Table { columns, .. } => {
            templates.extend(columns.iter().map(|column| column.label.as_str()));
        }
        Widget::ContextMenu { items, .. } => {
            templates.extend(items.iter().map(|(label, _)| label.as_str()));
        }
        _ => {}
    }
    for child in validation_children(widget) {
        templates.extend(widget_templates(child));
    }
    templates
}

impl Parser {
    pub(super) fn validate_actions_and_assignments(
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
                action_name,
                action_lines,
                state_types,
                &mut working_types,
                &mut local_names,
                &mut action_diagnostics,
            );
        }
        if !action_diagnostics.is_empty() {
            let mut primary = action_diagnostics.remove(0);
            primary.related = action_diagnostics;
            return Err(primary);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_action_block(
        &self,
        statements: &[ActionStatement],
        action_name: &str,
        action_lines: &HashMap<String, (usize, usize)>,
        state_types: &HashMap<String, AmeType>,
        working_types: &mut HashMap<String, AmeType>,
        local_names: &mut std::collections::HashSet<String>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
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
                ActionStatement::LocalBinding { name, value } => {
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
                        action_name,
                        action_lines,
                        state_types,
                        &mut then_types,
                        &mut then_locals,
                        diagnostics,
                    );
                    let mut else_types = working_types.clone();
                    let mut else_locals = local_names.clone();
                    self.check_action_block(
                        else_branch,
                        action_name,
                        action_lines,
                        state_types,
                        &mut else_types,
                        &mut else_locals,
                        diagnostics,
                    );
                }
            }
        }
    }
}

impl Parser {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn validate_view_and_components(
        &self,
        view: &Widget,
        components: &HashMap<String, Component>,
        state_types: &HashMap<String, AmeType>,
        actions: &HashMap<String, Vec<ActionStatement>>,
        host_actions: &HashSet<String>,
        host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
        bindings: &HashSet<String>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        collection_types: &HashMap<String, String>,
    ) -> Result<(), Diagnostic> {
        if let Err(message) = super::lower::validate_widget(
            view,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            components,
            &mut Vec::new(),
            records,
            collection_types,
        ) {
            let mut diagnostics = self.collect_widget_diagnostics(
                view,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                records,
                collection_types,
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
                    return Err(self.error_here(format!(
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
                &component_types,
                actions,
                host_actions,
                host_action_types,
                &component_bindings,
                components,
                &mut body_stack,
                records,
                &component_collection_types,
            ) {
                let mut diagnostics = self.collect_widget_diagnostics(
                    &component.body,
                    &component_types,
                    actions,
                    host_actions,
                    host_action_types,
                    &component_bindings,
                    components,
                    records,
                    &component_collection_types,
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

impl Parser {
    pub(super) fn validate_translations_and_menus(
        &self,
        translation_locale_binding: Option<&str>,
        translation_literal_locale: Option<&str>,
        translation_fallback_locale: Option<&str>,
        window_title: &str,
        translations: &HashMap<String, HashMap<String, super::TranslationEntry>>,
        state_types: &HashMap<String, AmeType>,
        view: &Widget,
        components: &HashMap<String, Component>,
        shortcuts: &[Shortcut],
        native_menus: &[NativeMenu],
        actions: &HashMap<String, Vec<ActionStatement>>,
    ) -> Result<(), Diagnostic> {
        if let Some(locale_binding) = translation_locale_binding
            && state_types.get(locale_binding) != Some(&AmeType::String)
        {
            return Err(self.error_here(format!(
                "translations locale `{locale_binding}` must name a String state or binding"
            )));
        }

        validate_template(window_title, state_types)
            .map_err(|error| self.validation_error(error.to_string()))?;

        for template in translations
            .values()
            .flat_map(|entries| entries.values())
            .flat_map(super::TranslationEntry::templates)
        {
            validate_template(template, state_types)
                .map_err(|error| self.validation_error(error.to_string()))?;
        }
        let fallback_locale = translation_fallback_locale;
        let templates = translations
            .values()
            .flat_map(|entries| {
                entries
                    .values()
                    .flat_map(super::TranslationEntry::templates)
            })
            .chain(std::iter::once(window_title))
            .chain(
                std::iter::once(view)
                    .chain(components.values().map(|component| &component.body))
                    .flat_map(widget_templates),
            );
        for template in templates {
            for key in localization_references(template) {
                if translation_locale_binding.is_none() && translation_literal_locale.is_none() {
                    return Err(self.error_here(format!(
                        "localized template `{key}` requires a `translations` block"
                    )));
                }
                if !fallback_locale
                    .and_then(|locale| translations.get(locale))
                    .is_some_and(|entries| entries.contains_key(key))
                {
                    return Err(self.error_here(format!(
                        "translation key `{key}` is missing from the fallback locale"
                    )));
                }
            }
        }

        for shortcut in shortcuts {
            if !actions.contains_key(&shortcut.action) {
                return Err(self.error_here(format!(
                    "shortcut refers to unknown action `{}`",
                    shortcut.action
                )));
            }
        }

        let mut native_menu_actions = HashSet::new();
        for menu in native_menus {
            for item in &menu.items {
                if !actions.contains_key(&item.id) {
                    return Err(self.error_here(format!(
                        "native menu item `{}` refers to unknown action `{}`",
                        item.label, item.id
                    )));
                }
                if !native_menu_actions.insert(item.id.clone()) {
                    return Err(self.error_here(format!(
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
    pub(super) fn validate_state_and_collection_types(
        &self,
        collection_types: &HashMap<String, String>,
        states: &HashMap<String, Value>,
        state_types: &HashMap<String, AmeType>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        enum_variants: &HashMap<u32, HashSet<String>>,
    ) -> Result<(), Diagnostic> {
        for (collection, record_name) in collection_types {
            let Some(fields) = records.get(record_name) else {
                return Err(self.error_here(format!(
                    "unknown record type `{record_name}` for `{collection}`"
                )));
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
                    crate::lang::list_binding::ListBindingValidationError::FieldMismatch(detail) => format!(
                        "initial value for `{collection}` does not match List<{record_name}> ({collection}{detail})"
                    ),
                    crate::lang::list_binding::ListBindingValidationError::Key(msg) => msg,
                };
                return Err(self.error_here(message));
            }
        }
        for (name, ty) in state_types {
            if let AmeType::Record(record_id) = ty
                && let Some(value) = states.get(name)
                && !value_matches_type(ty, None, value, records, enum_variants)
            {
                return Err(self.error_here(format!(
                    "initial value for `{name}` does not match record type #{record_id}"
                )));
            }
        }
        Ok(())
    }
}
