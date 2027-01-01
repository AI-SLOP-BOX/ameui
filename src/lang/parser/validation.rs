//! Semantic validation and diagnostic recovery helpers for the Ame parser.

use super::widget_misc::WidgetMisc;
use super::*;

pub(super) struct WidgetDiagnosticsCtx<'a> {
    pub(super) state_types: &'a HashMap<String, AmeType>,
    pub(super) actions: &'a HashMap<String, Vec<ActionStatement>>,
    pub(super) host_actions: &'a HashSet<String>,
    pub(super) host_action_types: &'a HashMap<String, Vec<AmeType>>,
    pub(super) bindings: &'a HashSet<String>,
    pub(super) components: &'a HashMap<String, Component>,
    pub(super) records: &'a HashMap<String, HashMap<String, AmeType>>,
    pub(super) record_ids: &'a HashMap<String, u32>,
    pub(super) collection_types: &'a HashMap<String, String>,
}

impl Parser {
    pub(super) fn collect_widget_diagnostics(
        &self,
        widget: &Widget,
        ctx: &WidgetDiagnosticsCtx<'_>,
    ) -> Vec<Diagnostic> {
        let WidgetDiagnosticsCtx {
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            components,
            records,
            record_ids,
            collection_types,
        } = *ctx;
        const MAX_DIAGNOSTICS: usize = 32;
        let mut local_host_types = host_action_types.clone();
        let mut component_stack = Vec::new();
        let result = super::lower::validate_widget(
            widget,
            &mut super::lower::WidgetValidationCtx {
                state_types,
                actions,
                host_actions,
                host_action_types: &mut local_host_types,
                bindings,
                components,
                component_stack: &mut component_stack,
                records,
                record_ids,
                collection_types,
            },
        );
        let Err(message) = result else {
            return Vec::new();
        };

        let mut nested = Vec::new();
        let handled_children = match widget {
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
                if let Some(record_name) = collection_types.get(collection)
                    && let Some(fields) = records.get(record_name)
                {
                    let mut item_types = state_types.clone();
                    let item_type = record_ids
                        .get(record_name)
                        .copied()
                        .map(AmeType::Record)
                        .unwrap_or(AmeType::ListRecord);
                    item_types.insert(item_name.clone(), item_type);
                    for (field, ty) in fields {
                        let path = format!("{item_name}.{field}");
                        item_types.insert(path.clone(), *ty);
                        crate::lang::parser::insert_record_path_types(
                            &path,
                            *ty,
                            records,
                            &mut item_types,
                        );
                    }
                    nested.extend(self.collect_widget_diagnostics(
                        body,
                        &WidgetDiagnosticsCtx {
                            state_types: &item_types,
                            actions,
                            host_actions,
                            host_action_types,
                            bindings,
                            components,
                            records,
                            record_ids,
                            collection_types,
                        },
                    ));
                } else {
                    nested.extend(self.collect_widget_diagnostics(body, ctx));
                }
                if let Widget::VirtualList {
                    empty: Some(empty), ..
                } = widget
                {
                    nested.extend(self.collect_widget_diagnostics(empty, ctx));
                }
                true
            }
            _ => false,
        };
        if !handled_children {
            for child in validation_children(widget) {
                nested.extend(self.collect_widget_diagnostics(child, ctx));
                if nested.len() >= MAX_DIAGNOSTICS {
                    nested.truncate(MAX_DIAGNOSTICS);
                    break;
                }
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
        | Widget::AdaptiveGrid { children, .. }
        | Widget::Card(children)
        | Widget::Center(children)
        | Widget::CardStyled { children, .. }
        | Widget::MultiSplit { children, .. }
        | Widget::ScrollView { children, .. }
        | Widget::HorizontalScrollView { children, .. }
        | Widget::Overlay { children, .. }
        | Widget::Ledger { children, .. }
        | Widget::DeckSwitcher { children, .. }
        | Widget::DockSpace { children, .. } => children.iter().collect(),
        Widget::SettingsRow { children, .. } => children.iter().collect(),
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
        | Widget::GestureSurface { child: body, .. }
        | Widget::BackdropBlur { child: body, .. } => vec![body],
        Widget::BottomSheet { base, content, .. } => vec![base.as_ref(), content.as_ref()],
        Widget::DockWorkspace(decl) => {
            let mut children = Vec::new();
            collect_dock_node_widgets(&decl.root, &mut children);
            children
        }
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
        | Widget::Frosted { child, .. }
        | Widget::AutoHide { child, .. }
        | Widget::Static { child, .. }
        | Widget::AnimatedVisibility { child, .. }
        | Widget::Pendulum { child, .. }
        | Widget::PressScale { child, .. }
        | Widget::Feel { child, .. }
        | Widget::Ripple { child, .. }
        | Widget::DragInertia { child, .. }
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
        | Widget::Shimmer { child, .. }
        | Widget::Shadow { child, .. } => {
            vec![child]
        }
        Widget::PaddingXY { child, .. }
        | Widget::SafeArea { child, .. }
        | Widget::Indent { child, .. }
        | Widget::MaxWidth { child, .. }
        | Widget::Frame { child, .. }
        | Widget::MinWidth { child, .. }
        | Widget::Grow { child, .. }
        | Widget::FillAvailable { child, .. }
        | Widget::Align { child, .. }
        | Widget::Offset { child, .. }
        | Widget::HoverAction { child, .. }
        | Widget::RelativeFrame { child, .. }
        | Widget::RelativeWidth { child, .. }
        | Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. }
        | Widget::TextColor { child, .. }
        | Widget::LineHeight { child, .. }
        | Widget::Decorate { child, .. }
        | Widget::TextDecoration { child, .. } => vec![child],
        Widget::Dialog { base, content, .. } => vec![base, content],
        Widget::If {
            then_widget,
            else_widget,
            ..
        } => std::iter::once(then_widget.as_ref())
            .chain(else_widget.iter().map(Box::as_ref))
            .collect(),
        Widget::Responsive {
            narrow,
            regular,
            wide,
            ..
        } => std::iter::once(narrow.as_ref())
            .chain(regular.as_deref())
            .chain(std::iter::once(wide.as_ref()))
            .collect(),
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
        | Widget::NotificationToast { child, .. }
        | Widget::CanvasCursor { child, .. }
        | Widget::CanvasPointerLock { child, .. }
        | Widget::NavigationItem { child, .. }
        | Widget::DockPanel { child, .. } => vec![child.as_ref()],
        Widget::Accordion { body, .. } => vec![body.as_ref()],
        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::SettingsSection { children, .. }
            | WidgetMisc::SettingsCard { children, .. }
            | WidgetMisc::NamedGrid { children, .. } => children.iter().collect(),
            WidgetMisc::AccessibleHitArea { child, .. }
            | WidgetMisc::AccessibilityLabel { child, .. }
            | WidgetMisc::GridArea { child, .. }
            | WidgetMisc::DynamicMaterial { child, .. } => vec![child.as_ref()],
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
        Widget::SlotContent { child, .. } => vec![child.as_ref()],
        _ => Vec::new(),
    }
}

fn collect_dock_node_widgets<'a>(
    node: &'a crate::lang::widget::DockNodeDecl,
    children: &mut Vec<&'a Widget>,
) {
    match node {
        crate::lang::widget::DockNodeDecl::Pane(pane) => children.push(&pane.content),
        crate::lang::widget::DockNodeDecl::Tabs { panes, .. } => {
            children.extend(panes.iter().map(|pane| &pane.content));
        }
        crate::lang::widget::DockNodeDecl::Split { first, second, .. } => {
            collect_dock_node_widgets(first, children);
            collect_dock_node_widgets(second, children);
        }
    }
}

pub(super) fn collect_component_slots(
    widget: &Widget,
    slots: &mut Vec<ComponentSlot>,
) -> Result<(), String> {
    if let Widget::Slot { name, required } = widget {
        if slots.iter().any(|slot| slot.name == *name) {
            return Err(if name == "children" {
                "a component may declare only one default `slot`".to_owned()
            } else {
                format!("duplicate slot name `{name}`")
            });
        }
        slots.push(ComponentSlot {
            name: name.clone(),
            required: *required,
        });
    }
    for child in validation_children(widget) {
        collect_component_slots(child, slots)?;
    }
    Ok(())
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
        if let Some(stripped) = after_open.strip_prefix('{') {
            remainder = stripped;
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

pub(crate) use super::reader::widget_templates;

#[path = "validation_checks.rs"]
mod validation_checks;
pub(super) use validation_checks::TranslationMenuValidationSpec;
pub(crate) use validation_checks::ViewValidationCtx;
