use super::containers_effects::validate_containers_effects;
use super::*;

pub(super) fn validate_containers(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    if validate_containers_effects(widget, ctx)? {
        return Ok(true);
    }

    match widget {
        Widget::Canvas(_) | Widget::NativeSurface(_) | Widget::Slot { .. } => {}
        Widget::SlotContent { child, .. } => {
            validate_widget(child, ctx)?;
        }
        Widget::AutoHide { child } => {
            validate_widget(child, ctx)?;
        }
        Widget::BottomSheet {
            id,
            dismiss_action,
            base,
            content,
        } => {
            if !matches!(ctx.state_types.get(id), Some(AmeType::Bool))
                && !matches!(
                    ctx.state_types.get(&format!("show_{id}")),
                    Some(AmeType::Bool)
                )
            {
                return Err(format!(
                    "BottomSheet `{id}` requires a Bool state or binding"
                ));
            }
            if !known_action(
                dismiss_action,
                ctx.actions,
                ctx.host_actions,
                ctx.state_types,
            ) {
                return Err(format!(
                    "BottomSheet refers to unknown close action `{dismiss_action}`"
                ));
            }
            validate_widget(base, ctx)?;
            validate_widget(content, ctx)?;
        }
        Widget::Ledger { children, .. } => {
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::DeckSwitcher {
            dismiss_action,
            change_action,
            children,
            ..
        } => {
            if children.is_empty() {
                return Err("DeckSwitcher requires at least one card".to_owned());
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
            for action in [dismiss_action.as_ref(), change_action.as_ref()]
                .into_iter()
                .flatten()
            {
                if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!("DeckSwitcher refers to unknown action `{action}`"));
                }
                if ctx.host_action_types.contains_key(action) {
                    return Err(format!(
                        "DeckSwitcher action `{action}` cannot require a value"
                    ));
                }
            }
        }
        Widget::Center(children) | Widget::Card(children) => {
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::CardStyled {
            children,
            on_tap,
            on_swipe_down,
            background_color,
            border_color,
            ..
        } => {
            for action in [on_tap.as_ref(), on_swipe_down.as_ref()]
                .into_iter()
                .flatten()
            {
                if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!("Card refers to unknown action `{action}`"));
                }
            }
            for color in [background_color.as_ref(), border_color.as_ref()]
                .into_iter()
                .flatten()
            {
                if color.contains('{') && color.contains('}') {
                    validate_template(color, ctx.state_types)?;
                }
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            if let Some(action) = dismiss_action
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!(
                    "overlay refers to unknown dismissal action `{action}`"
                ));
            }
            if let Some(action) = dismiss_action
                && ctx.host_action_types.contains_key(action)
            {
                return Err(format!(
                    "overlay dismissal action `{action}` cannot require a value"
                ));
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::Indent { depth, child } => {
            if check_expression(depth, ctx.state_types)? != AmeType::Int {
                return Err("Indent depth expression must have type Int".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
        } => {
            if *horizontal > 16_384 || *vertical > 16_384 {
                return Err("Padding must not exceed 16384 logical pixels".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::SafeArea { child, .. } => validate_widget(child, ctx)?,
        Widget::Static { child } | Widget::AnimatedVisibility { child } => {
            validate_widget(child, ctx)?;
        }
        Widget::MaxWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MaxWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Frame {
            width,
            height,
            child,
            ..
        } => {
            if [width, height]
                .into_iter()
                .flatten()
                .any(|dimension| !(1..=16_384).contains(dimension))
            {
                return Err(
                    "Frame dimensions must be between 1 and 16384 logical pixels".to_owned(),
                );
            }
            validate_widget(child, ctx)?;
        }
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            if !matches!(
                check_expression(height, ctx.state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("RelativeFrame height must have type Int or Float".to_owned());
            }
            if min_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || max_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || matches!((min_height, max_height), (Some(min), Some(max)) if min > max)
            {
                return Err("RelativeFrame height bounds must be 1–32768 and ordered".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => {
            if !matches!(
                check_expression(width, ctx.state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("RelativeWidth width must have type Int or Float".to_owned());
            }
            if min_width.is_some_and(|value| !(1..=32_768).contains(&value))
                || max_width.is_some_and(|value| !(1..=32_768).contains(&value))
                || matches!((min_width, max_width), (Some(min), Some(max)) if min > max)
            {
                return Err("RelativeWidth bounds must be 1–32768 and ordered".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::MinWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MinWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Grow { weight, child } => {
            if !(1..=64).contains(weight) {
                return Err("Grow weight must be between 1 and 64".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::FillAvailable {
            min_width,
            max_width,
            min_height,
            max_height,
            priority,
            child,
        } => {
            let bounds_ok = |min: Option<u32>, max: Option<u32>| {
                !min.is_some_and(|value| !(1..=32_768).contains(&value))
                    && !max.is_some_and(|value| !(1..=32_768).contains(&value))
                    && !matches!((min, max), (Some(min), Some(max)) if min > max)
            };
            if !bounds_ok(*min_width, *max_width) || !bounds_ok(*min_height, *max_height) {
                return Err("FillAvailable bounds must be 1–32768 and ordered".to_owned());
            }
            if !(1..=64).contains(priority) {
                return Err("FillAvailable priority must be between 1 and 64".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Align { child, .. } => {
            validate_widget(child, ctx)?;
        }
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            if check_expression(open, ctx.state_types)? != AmeType::Bool {
                return Err("Dialog open condition must be Bool".to_owned());
            }
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "Dialog refers to unknown dismissal action `{action}`"
                ));
            }
            if ctx.host_action_types.contains_key(action) {
                return Err(format!(
                    "Dialog dismissal action `{action}` cannot require a value"
                ));
            }
            validate_widget(base, ctx)?;
            validate_widget(content, ctx)?;
        }
        Widget::NavigationItem {
            label,
            width,
            selected_expr,
            group,
            key,
            action,
            compact_expr,
            child,
        } => {
            if label.chars().count() == 0 || label.chars().count() > 128 {
                return Err("NavigationItem label must be 1-128 characters".to_owned());
            }
            if *width == 0 || *width > 32_768 {
                return Err(
                    "NavigationItem width must be between 1 and 32768 logical pixels".to_owned(),
                );
            }
            if group.chars().count() == 0 || group.chars().count() > 128 {
                return Err("NavigationItem group must be 1-128 characters".to_owned());
            }
            if key.chars().count() == 0 || key.chars().count() > 1024 {
                return Err("NavigationItem key must be 1-1024 characters".to_owned());
            }
            if check_expression(selected_expr, ctx.state_types)? != AmeType::Bool {
                return Err("NavigationItem selected condition must be Bool".to_owned());
            }
            if let Some(compact) = compact_expr
                && check_expression(compact, ctx.state_types)? != AmeType::Bool
            {
                return Err("NavigationItem compact condition must be Bool".to_owned());
            }
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "NavigationItem refers to unknown action `{action}`"
                ));
            }
            validate_widget(child, ctx)?;
        }
        Widget::ZoomLod {
            min_scale,
            max_scale,
            detailed_child,
            simple_child,
        } => {
            if !min_scale.is_finite()
                || !max_scale.is_finite()
                || *min_scale < 0.0
                || *min_scale >= *max_scale
            {
                return Err(
                    "ZoomLod bounds must be finite with 0 <= min_scale < max_scale".to_owned(),
                );
            }
            validate_widget(detailed_child, ctx)?;
            validate_widget(simple_child, ctx)?;
        }
        Widget::DockSpace {
            binding,
            action,
            children,
        } => {
            match ctx.state_types.get(binding) {
                Some(AmeType::String) => {}
                Some(other) => {
                    return Err(format!(
                        "DockSpace layout binding `{binding}` must be String, got {other:?}"
                    ));
                }
                None if ctx.bindings.contains(binding) => {}
                None => return Err(format!("unknown DockSpace layout binding `{binding}`")),
            }
            if let Some(action) = action
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!("DockSpace refers to unknown action `{action}`"));
            }
            for child in children {
                match child {
                    Widget::DockPanel { title, child, .. } => {
                        validate_template(title, ctx.state_types)?;
                        validate_widget(child, ctx)?;
                    }
                    other => {
                        return Err(format!(
                            "DockSpace only accepts DockPanel children; got {other:?}"
                        ));
                    }
                }
            }
        }
        Widget::DockPanel { .. } => {
            return Err("DockPanel can only appear as a direct child of DockSpace".to_owned());
        }
        Widget::DockWorkspace(decl) => {
            if !known_action(&decl.action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "DockWorkspace refers to unknown action `{}`",
                    decl.action
                ));
            }
            if let Some(binding) = &decl.layout_binding {
                match ctx.state_types.get(binding) {
                    Some(AmeType::String) => {}
                    Some(other) => {
                        return Err(format!(
                            "DockWorkspace layout binding `{binding}` must be String, got {other:?}"
                        ));
                    }
                    None if ctx.bindings.contains(binding) => {}
                    None => {
                        return Err(format!("unknown DockWorkspace layout binding `{binding}`"));
                    }
                }
            }
            validate_dock_node(&decl.root, ctx)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn validate_dock_node(
    node: &crate::lang::widget::DockNodeDecl,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<(), String> {
    match node {
        crate::lang::widget::DockNodeDecl::Pane(pane) => {
            validate_template(&pane.title, ctx.state_types)?;
            validate_widget(&pane.content, ctx)
        }
        crate::lang::widget::DockNodeDecl::Tabs { panes, .. } => {
            for pane in panes {
                validate_template(&pane.title, ctx.state_types)?;
                validate_widget(&pane.content, ctx)?;
            }
            Ok(())
        }
        crate::lang::widget::DockNodeDecl::Split { first, second, .. } => {
            validate_dock_node(first, ctx)?;
            validate_dock_node(second, ctx)
        }
    }
}
