//! Lowering from parsed widget declarations into the shared ViewTree model.

use super::*;

mod controls;
mod dynamic;
mod layout;

fn lower_conditional_branch(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    parent_axis: Option<StackAxis>,
) -> Result<View, String> {
    if let Widget::Stack {
        axis: StackAxis::Vertical,
        spacing,
        children,
        ..
    } = widget
    {
        // If bodies are parsed as a vertical stack. A single collection is
        // already transparent in horizontal layouts; multiple sibling views
        // inherit their enclosing stack's direction unless the author added
        // an explicit nested stack inside the branch.
        if let [child @ Widget::ForEach { .. }] = children.as_slice() {
            return lower_widget(child, states, components, component_stack);
        }
        if let Some(axis) = parent_axis {
            return Ok(View::Stack {
                axis,
                spacing: evaluate_stack_spacing(spacing, states)?,
                children: children
                    .iter()
                    .map(|child| {
                        lower_widget_in_stack(child, axis, states, components, component_stack)
                    })
                    .collect::<Result<_, _>>()?,
            });
        }
    }
    lower_widget(widget, states, components, component_stack)
}

fn lower_if(
    condition: &Expr,
    then_widget: &Widget,
    else_widget: Option<&Widget>,
    parent_axis: Option<StackAxis>,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    let value = evaluate(condition, states)?;
    let Value::Bool(condition_value) = value else {
        return Err("If condition must evaluate to Bool".to_owned());
    };
    Ok(View::If {
        condition: condition_value,
        then_view: Box::new(lower_conditional_branch(
            then_widget,
            states,
            components,
            component_stack,
            parent_axis,
        )?),
        else_view: else_widget
            .map(|widget| {
                lower_conditional_branch(widget, states, components, component_stack, parent_axis)
                    .map(Box::new)
            })
            .transpose()?,
    })
}

fn lower_widget_in_stack(
    widget: &Widget,
    parent_axis: StackAxis,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    if let Widget::If {
        condition,
        then_widget,
        else_widget,
    } = widget
    {
        lower_if(
            condition,
            then_widget,
            else_widget.as_deref(),
            Some(parent_axis),
            states,
            components,
            component_stack,
        )
    } else {
        lower_widget(widget, states, components, component_stack)
    }
}

pub(in crate::lang) fn lower_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    stacker::maybe_grow(2 * 1024 * 1024, 16 * 1024 * 1024, || {
        lower_widget_inner(widget, states, components, component_stack)
    })
}

#[derive(Clone, Copy)]
enum WidgetLoweringGroup {
    Layout,
    Controls,
    Dynamic,
}

fn widget_lowering_group(widget: &Widget) -> WidgetLoweringGroup {
    match widget {
        Widget::Canvas(..)
        | Widget::Stack { .. }
        | Widget::Wrap { .. }
        | Widget::ZStack(..)
        | Widget::Positioned { .. }
        | Widget::Offset { .. }
        | Widget::SplitPane { .. }
        | Widget::Opacity { .. }
        | Widget::IgnorePointer { .. }
        | Widget::AnimatedVisibility { .. }
        | Widget::Scale { .. }
        | Widget::Grid { .. }
        | Widget::AdaptiveGrid { .. }
        | Widget::GridSpan { .. }
        | Widget::Center(..)
        | Widget::PortalAnchor { .. }
        | Widget::Portal { .. }
        | Widget::Card(..)
        | Widget::StyledCard { .. }
        | Widget::ActionCard { .. }
        | Widget::ActionArea { .. }
        | Widget::Overlay { .. }
        | Widget::Padding { .. }
        | Widget::PaddingXY { .. }
        | Widget::PaddingEdges { .. }
        | Widget::Indent { .. }
        | Widget::MaxWidth { .. }
        | Widget::Frame { .. }
        | Widget::DynamicFrame { .. }
        | Widget::RelativeFrame { .. }
        | Widget::Accessible { .. }
        | Widget::TabOrder { .. }
        | Widget::FocusPolicy { .. }
        | Widget::AspectRatio { .. }
        | Widget::MinWidth { .. }
        | Widget::Grow { .. }
        | Widget::Align { .. }
        | Widget::HoverAction { .. }
        | Widget::FocusAction { .. }
        | Widget::Dialog { .. }
        | Widget::ScrollView { .. }
        | Widget::HorizontalScrollView { .. }
        | Widget::AdaptiveNavigationRail { .. }
        | Widget::TextAlignment { .. }
        | Widget::Slot => WidgetLoweringGroup::Layout,
        Widget::Divider { .. }
        | Widget::Spacer
        | Widget::Text(..)
        | Widget::TextBold(..)
        | Widget::TextBoldExpression(..)
        | Widget::Markdown(..)
        | Widget::CodeText(..)
        | Widget::SelectableText(..)
        | Widget::SelectableTextExpression(..)
        | Widget::TextExpression(..)
        | Widget::TextExpressionSized { .. }
        | Widget::TextSecondary(..)
        | Widget::TextExpressionSecondary(..)
        | Widget::TextAccent(..)
        | Widget::TextExpressionAccent(..)
        | Widget::TextSecondarySized(..)
        | Widget::TextExpressionSecondarySized(..)
        | Widget::TextAccentSized(..)
        | Widget::TextExpressionAccentSized(..)
        | Widget::TextSized { .. }
        | Widget::Title(..)
        | Widget::Caption(..)
        | Widget::ProgressBar(..)
        | Widget::Spinner(..)
        | Widget::Rating { .. }
        | Widget::Slider { .. }
        | Widget::DragValue { .. }
        | Widget::Select { .. }
        | Widget::RadioGroup { .. }
        | Widget::Tabs { .. }
        | Widget::DockSpace { .. }
        | Widget::Button { .. }
        | Widget::NavigationItem { .. }
        | Widget::TextField { .. }
        | Widget::TextArea { .. }
        | Widget::Svg { .. }
        | Widget::Icon { .. }
        | Widget::Image { .. }
        | Widget::AssetImage { .. }
        | Widget::Checkbox { .. }
        | Widget::Switch { .. }
        | Widget::Badge { .. }
        | Widget::Chip { .. }
        | Widget::Stepper { .. }
        | Widget::Breadcrumb { .. }
        | Widget::Pagination { .. }
        | Widget::CollapsibleSection { .. } => WidgetLoweringGroup::Controls,
        Widget::If { .. }
        | Widget::Responsive { .. }
        | Widget::ComponentCall { .. }
        | Widget::ForEach { .. }
        | Widget::Tree { .. }
        | Widget::Table { .. }
        | Widget::DragSource { .. }
        | Widget::DropTarget { .. }
        | Widget::ContextMenu { .. }
        | Widget::Tooltip { .. }
        | Widget::CursorRegion { .. }
        | Widget::FocusScope { .. }
        | Widget::AsyncBoundary { .. }
        | Widget::SharedElement { .. }
        | Widget::Material { .. }
        | Widget::PointerLighting { .. }
        | Widget::EditableText { .. }
        | Widget::SyncScroll { .. }
        | Widget::ManagedOverlay { .. }
        | Widget::EmptyState { .. }
        | Widget::Transformable { .. }
        | Widget::NotificationToast { .. }
        | Widget::CompositeInput { .. }
        | Widget::VirtualList { .. } => WidgetLoweringGroup::Dynamic,
    }
}
fn lower_widget_inner(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    match widget_lowering_group(widget) {
        WidgetLoweringGroup::Layout => {
            layout::lower_layout_widget(widget, states, components, component_stack)?
        }
        WidgetLoweringGroup::Controls => {
            controls::lower_control_widget(widget, states, components, component_stack)?
        }
        WidgetLoweringGroup::Dynamic => {
            dynamic::lower_dynamic_widget(widget, states, components, component_stack)?
        }
    }
    .ok_or_else(|| "widget variant has no lowering implementation".to_owned())
}
