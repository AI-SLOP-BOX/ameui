//! Semantic validation and diagnostic recovery helpers for the Ame parser.

use super::*;

impl Parser {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_widget_diagnostics(
        &self,
        widget: &Widget,
        state_types: &HashMap<String, AmeType>,
        actions: &HashMap<String, Vec<ActionStatement>>,
        host_actions: &HashSet<String>,
        host_action_types: &HashMap<String, AmeType>,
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
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children)
        | Widget::Grid { children, .. }
        | Widget::Card(children)
        | Widget::CardStyled { children, .. }
        | Widget::MultiSplit { children, .. }
        | Widget::ScrollView { children, .. }
        | Widget::HorizontalScrollView { children, .. }
        | Widget::Overlay { children, .. } => children.iter().collect(),
        Widget::ForEach { body, .. }
        | Widget::VirtualList { body, .. }
        | Widget::FormField { child: body, .. }
        | Widget::GridSpan { child: body, .. }
        | Widget::DragSource { child: body, .. }
        | Widget::DropTarget { child: body, .. }
        | Widget::ContextMenu { child: body, .. } => vec![body],
        Widget::Positioned { child: body, .. } => vec![body],
        Widget::SplitPane { first, second, .. } => vec![first, second],
        Widget::Opacity { child, .. } | Widget::Scale { child, .. } => vec![child],
        Widget::PaddingXY { child, .. }
        | Widget::Indent { child, .. }
        | Widget::MaxWidth { child, .. }
        | Widget::Frame { child, .. }
        | Widget::MinWidth { child, .. }
        | Widget::Grow { child, .. }
        | Widget::Align { child, .. }
        | Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. } => vec![child],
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
        Widget::CompositeInput { children, .. } => children.iter().collect(),
        Widget::SettingsSection { children, .. } => children.iter().collect(),
        Widget::SettingsCard { children, .. } => children.iter().collect(),
        Widget::AttachedButton { child, .. } => vec![child.as_ref()],
        Widget::ManagedOverlay { base, overlay, .. } => vec![base.as_ref(), overlay.as_ref()],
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

pub(super) fn valid_locale_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !tag.starts_with('-')
        && !tag.ends_with('-')
}

pub(super) fn localization_references(template: &str) -> Vec<&str> {
    let mut references = Vec::new();
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        remainder = &remainder[start + 1..];
        let Some(end) = remainder.find('}') else {
            break;
        };
        if let Some(key) = remainder[..end].trim().strip_prefix("t.") {
            references.push(key);
        }
        remainder = &remainder[end + 1..];
    }
    references
}

pub(super) fn collect_action_statements<'a>(
    statements: &'a [ActionStatement],
    assignments: &mut Vec<&'a Assignment>,
    conditions: &mut Vec<&'a Expr>,
) {
    for statement in statements {
        match statement {
            ActionStatement::Assignment(assignment) => assignments.push(assignment),
            ActionStatement::If {
                condition,
                then_branch,
                else_branch,
            } => {
                conditions.push(condition);
                collect_action_statements(then_branch, assignments, conditions);
                collect_action_statements(else_branch, assignments, conditions);
            }
        }
    }
}

pub(super) fn widget_templates(widget: &Widget) -> Vec<&str> {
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

