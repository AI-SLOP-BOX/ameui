use super::*;

pub(super) fn diagnostics_into_primary(mut diagnostics: Vec<Diagnostic>) -> Option<Diagnostic> {
    if diagnostics.is_empty() {
        return None;
    }
    let mut primary = diagnostics.remove(0);
    primary.related.extend(diagnostics);
    Some(primary)
}

pub(in crate::lang) fn validation_children(widget: &Widget) -> Vec<&Widget> {
    match widget {
        Widget::Stack { children, .. }
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children)
        | Widget::Grid { children, .. }
        | Widget::AdaptiveGrid { children, .. }
        | Widget::Card(children)
        | Widget::StyledCard { children, .. }
        | Widget::ActionCard { children, .. }
        | Widget::ScrollView { children, .. }
        | Widget::HorizontalScrollView { children, .. }
        | Widget::Overlay { children, .. } => children.iter().collect(),
        Widget::AdaptiveNavigationRail { children, .. } => children.iter().collect(),
        Widget::ForEach { body, .. }
        | Widget::VirtualList { body, .. }
        | Widget::NavigationItem { icon: body, .. }
        | Widget::GridSpan { child: body, .. }
        | Widget::TabOrder { child: body, .. }
        | Widget::FocusPolicy { child: body, .. }
        | Widget::DragSource { child: body, .. }
        | Widget::DropTarget { child: body, .. }
        | Widget::ContextMenu { child: body, .. }
        | Widget::ActionArea { child: body, .. } => vec![body],
        Widget::TextAlignment { child: body, .. } => vec![body],
        Widget::PortalAnchor { child, .. } | Widget::Portal { child, .. } => vec![child],
        Widget::Positioned { child: body, .. } | Widget::Offset { child: body, .. } => vec![body],
        Widget::SplitPane { first, second, .. } => vec![first, second],
        Widget::Opacity { child, .. }
        | Widget::IgnorePointer { child, .. }
        | Widget::AnimatedVisibility { child, .. }
        | Widget::Scale { child, .. }
        | Widget::HoverAction { child, .. }
        | Widget::FocusAction { child, .. } => vec![child],
        Widget::Padding { child, .. }
        | Widget::PaddingXY { child, .. }
        | Widget::PaddingEdges { child, .. }
        | Widget::Indent { child, .. }
        | Widget::MaxWidth { child, .. }
        | Widget::Frame { child, .. }
        | Widget::DynamicFrame { child, .. }
        | Widget::RelativeFrame { child, .. }
        | Widget::AspectRatio { child, .. }
        | Widget::MinWidth { child, .. }
        | Widget::Grow { child, .. }
        | Widget::Align { child, .. } => vec![child],
        Widget::Dialog { base, content, .. } => vec![base, content],
        Widget::If {
            then_widget,
            else_widget,
            ..
        } => std::iter::once(then_widget.as_ref())
            .chain(else_widget.iter().map(Box::as_ref))
            .collect(),
        Widget::Responsive {
            compact,
            regular,
            wide,
            ..
        } => compact
            .iter()
            .map(Box::as_ref)
            .chain(regular.iter().map(Box::as_ref))
            .chain(std::iter::once(wide.as_ref()))
            .collect(),
        Widget::Tooltip { child, .. }
        | Widget::CursorRegion { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Material { child, .. }
        | Widget::PointerLighting { child, .. }
        | Widget::SyncScroll { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => vec![child.as_ref()],
        Widget::CompositeInput { children, .. } => children.iter().collect(),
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
        Widget::DockSpace { panels, .. } => panels.iter().map(|panel| &panel.content).collect(),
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

pub(super) fn widget_templates(widget: &Widget) -> Vec<&str> {
    fn context_menu_templates<'a>(items: &'a [ContextMenuEntry], templates: &mut Vec<&'a str>) {
        for item in items {
            match item {
                ContextMenuEntry::Item { label, .. } => templates.push(label),
                ContextMenuEntry::Submenu { label, items } => {
                    templates.push(label);
                    context_menu_templates(items, templates);
                }
                ContextMenuEntry::Separator => {}
            }
        }
    }

    let mut templates = Vec::new();
    match widget {
        Widget::Text(value)
        | Widget::Markdown(value)
        | Widget::SelectableText(value)
        | Widget::TextSecondary(value)
        | Widget::TextAccent(value)
        | Widget::TextBold(value)
        | Widget::Title(value)
        | Widget::Caption(value) => templates.push(value.as_str()),
        Widget::TextSecondarySized(value, _)
        | Widget::TextAccentSized(value, _)
        | Widget::TextSized {
            template: value, ..
        } => templates.push(value.as_str()),
        Widget::Button { label, .. }
        | Widget::NavigationItem { label, .. }
        | Widget::ActionArea { label, .. }
        | Widget::Checkbox { label, .. } => {
            templates.push(label.as_str());
        }
        Widget::TextField { placeholder, .. } | Widget::TextArea { placeholder, .. } => {
            templates.push(placeholder.as_str());
        }
        Widget::Select { options, .. } | Widget::RadioGroup { options, .. } => {
            templates.extend(options.iter().map(|option| option.label.as_str()));
        }
        Widget::Tabs { tabs, .. } => {
            templates.extend(tabs.iter().map(|tab| tab.label.as_str()));
        }
        Widget::Table { columns, .. } => {
            templates.extend(columns.iter().map(|column| column.label.as_str()));
        }
        Widget::ContextMenu { items, .. } => {
            context_menu_templates(items, &mut templates);
        }
        _ => {}
    }
    for child in validation_children(widget) {
        templates.extend(widget_templates(child));
    }
    templates
}
