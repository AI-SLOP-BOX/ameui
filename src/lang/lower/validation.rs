use super::*;

fn validate_context_menu_entries(
    items: &[ContextMenuEntry],
    state_types: &HashMap<String, AmeType>,
    host_actions: &HashSet<String>,
) -> Result<(), String> {
    for item in items {
        match item {
            ContextMenuEntry::Item { label, action } => {
                validate_template(label, state_types)?;
                if !host_actions.contains(action) {
                    return Err(format!(
                        "ContextMenu requires declared host action `{action}`"
                    ));
                }
            }
            ContextMenuEntry::Submenu { label, items } => {
                validate_template(label, state_types)?;
                validate_context_menu_entries(items, state_types, host_actions)?;
            }
            ContextMenuEntry::Separator => {}
        }
    }
    Ok(())
}

#[path = "validation/collections.rs"]
mod collections;
#[path = "validation/components.rs"]
mod components;
#[path = "validation/controls.rs"]
mod controls;
#[path = "validation/data.rs"]
mod data;

struct ValidationContext<'a> {
    state_types: &'a HashMap<String, AmeType>,
    actions: &'a HashMap<String, Vec<Assignment>>,
    host_actions: &'a HashSet<String>,
    host_action_types: &'a mut HashMap<String, AmeType>,
    bindings: &'a HashSet<String>,
    components: &'a HashMap<String, Component>,
    component_stack: &'a mut Vec<String>,
    records: &'a HashMap<String, HashMap<String, AmeType>>,
    collection_types: &'a HashMap<String, String>,
}

#[allow(clippy::too_many_arguments)]
pub(in crate::lang) fn validate_widget(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<Assignment>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, AmeType>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<(), String> {
    match widget {
        Widget::Canvas(_) | Widget::Slot => {}
        Widget::Center(children) | Widget::Card(children) => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::StyledCard { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::PortalAnchor { anchor_id, child }
        | Widget::Portal {
            anchor_id, child, ..
        } => {
            if anchor_id.trim().is_empty() || anchor_id.len() > 128 {
                return Err("portal anchor ID must contain 1–128 bytes".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ActionCard {
            action,
            label,
            children,
        } => {
            if !actions.contains_key(action) {
                return Err(format!("ActionCard refers to unknown action `{action}`"));
            }
            validate_template(label, state_types)?;
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::ActionArea {
            action,
            label,
            child,
        } => {
            if !actions.contains_key(action) {
                return Err(format!("ActionArea refers to unknown action `{action}`"));
            }
            validate_template(label, state_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            if let Some(action) = dismiss_action
                && !actions.contains_key(action)
                && !host_actions.contains(action)
            {
                return Err(format!(
                    "overlay refers to unknown dismissal action `{action}`"
                ));
            }
            if let Some(action) = dismiss_action
                && host_action_types.contains_key(action)
            {
                return Err(format!(
                    "overlay dismissal action `{action}` cannot require a value"
                ));
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Padding { amount, child, .. } => {
            if check_expression(amount, state_types)? != AmeType::Int {
                return Err("Padding amount must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Offset { x, y, child, .. } => {
            if check_expression(x, state_types)? != AmeType::Int
                || check_expression(y, state_types)? != AmeType::Int
            {
                return Err("Offset values must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::RelativeFrame {
            width,
            height,
            min_width,
            max_width,
            min_height,
            max_height,
            child,
            ..
        } => {
            if width.is_none() && height.is_none() {
                return Err("RelativeFrame requires width or height".to_owned());
            }
            for expression in width.iter().chain(height.iter()) {
                if !matches!(
                    check_expression(expression, state_types)?,
                    AmeType::Int | AmeType::Float
                ) {
                    return Err("RelativeFrame dimensions must have type Int or Float".to_owned());
                }
            }
            if min_width.is_some() != max_width.is_some()
                || (min_width.is_some() && width.is_none())
            {
                return Err(
                    "RelativeFrame width bounds require width, min_width, and max_width".to_owned(),
                );
            }
            if min_height.is_some() != max_height.is_some()
                || (min_height.is_some() && height.is_none())
            {
                return Err(
                    "RelativeFrame height bounds require height, min_height, and max_height"
                        .to_owned(),
                );
            }
            for expression in min_width
                .iter()
                .chain(max_width.iter())
                .chain(min_height.iter())
                .chain(max_height.iter())
            {
                if check_expression(expression, state_types)? != AmeType::Int {
                    return Err("RelativeFrame width bounds must have type Int".to_owned());
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Indent { depth, child } => {
            if check_expression(depth, state_types)? != AmeType::Int {
                return Err("Indent depth expression must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
            ..
        } => {
            if check_expression(horizontal, state_types)? != AmeType::Int
                || check_expression(vertical, state_types)? != AmeType::Int
            {
                return Err("Padding values must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::PaddingEdges {
            top,
            right,
            bottom,
            left,
            child,
            ..
        } => {
            for edge in [top, right, bottom, left] {
                if check_expression(edge, state_types)? != AmeType::Int {
                    return Err("Padding edge values must have type Int".to_owned());
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MaxWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MaxWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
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
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::DynamicFrame {
            width,
            height,
            child,
            ..
        } => {
            if width.is_none() && height.is_none() {
                return Err("Frame requires width or height".to_owned());
            }
            for expression in width.iter().chain(height.iter()) {
                if check_expression(expression, state_types)? != AmeType::Int {
                    return Err("Frame dimensions must have type Int".to_owned());
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Accessible { name, child, .. } => {
            if name.trim().is_empty() {
                return Err("accessible name cannot be empty".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::TabOrder { order, child } => {
            if *order > i32::MAX as u32 {
                return Err("tab_order must be between 0 and 2147483647".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::FocusPolicy { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::AspectRatio { ratio, child } => {
            if !matches!(
                check_expression(ratio, state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("AspectRatio ratio must have type Int or Float".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MinWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MinWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Grow { weight, child } => {
            if !(1..=64).contains(weight) {
                return Err("Grow weight must be between 1 and 64".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Align { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::HoverAction {
            enter_action,
            exit_action,
            exit_delay_ms,
            hover_group,
            child,
        } => {
            if *exit_delay_ms > 5_000 {
                return Err("hover exit delay must be between 0 and 5000 ms".to_owned());
            }
            if hover_group.as_ref().is_some_and(|group| {
                group.is_empty()
                    || group.len() > 128
                    || !group
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
            }) {
                return Err(
                    "hover group ID must contain 1–128 ASCII letters, digits, `_`, `-`, or `.`"
                        .to_owned(),
                );
            }
            for action in enter_action.iter().chain(exit_action.iter()) {
                if !actions.contains_key(action) && !host_actions.contains(action) {
                    return Err(format!("unknown hover action `{action}`"));
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::FocusAction {
            enter_action,
            exit_action,
            child,
        } => {
            for action in enter_action.iter().chain(exit_action.iter()) {
                if !actions.contains_key(action) && !host_actions.contains(action) {
                    return Err(format!("unknown focus action `{action}`"));
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            if check_expression(open, state_types)? != AmeType::Bool {
                return Err("Dialog open condition must be Bool".to_owned());
            }
            if !actions.contains_key(action) {
                return Err(format!(
                    "Dialog refers to unknown dismissal action `{action}`"
                ));
            }
            if host_action_types.contains_key(action) {
                return Err(format!(
                    "Dialog dismissal action `{action}` cannot require a value"
                ));
            }
            validate_widget(
                base,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            id,
            children,
        } => {
            if id
                .as_ref()
                .is_some_and(|id| id.trim().is_empty() || id.chars().count() > 128)
            {
                return Err("ScrollView ID must contain 1–128 characters".to_owned());
            }
            if check_expression(height, state_types)? != AmeType::Int {
                return Err("ScrollView height expression must have type Int".to_owned());
            }
            if matches!(height, Expr::Literal(Value::Int(value)) if !(1..=16_384).contains(value)) {
                return Err(
                    "ScrollView height must be between 1 and 16384 logical pixels".to_owned(),
                );
            }
            if let Some(binding) = follow_binding
                && state_types.get(binding) != Some(&AmeType::Bool)
            {
                return Err(format!(
                    "ScrollView follow binding `{binding}` must be Bool"
                ));
            }
            if let Some(binding) = scroll_binding
                && state_types.get(binding) != Some(&AmeType::Int)
            {
                return Err(format!(
                    "ScrollView scroll_to binding `{binding}` must be Int"
                ));
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::HorizontalScrollView { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Divider { .. } | Widget::Spacer | Widget::Spinner(_) => {}
        Widget::Svg { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 16_384 || *height > 16_384 {
                return Err("Svg dimensions must be between 1 and 16384 logical pixels".to_owned());
            }
        }
        Widget::Icon {
            name,
            size,
            stroke_width,
        } => {
            if !(8..=256).contains(size)
                || crate::icons::svg(name, *size).is_none()
                || stroke_width.is_some_and(|width| {
                    !width.is_finite()
                        || !(crate::icons::MIN_STROKE_WIDTH..=crate::icons::MAX_STROKE_WIDTH)
                            .contains(&width)
                })
            {
                return Err(format!("invalid Ame icon `{name}` or icon size `{size}`"));
            }
        }
        Widget::Image { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 4096 || *height > 4096 {
                return Err("Image dimensions must be between 1 and 4096 logical pixels".to_owned());
            }
        }
        Widget::AssetImage { width, height, .. } => {
            for expression in [width, height] {
                if check_expression(expression, state_types)? != AmeType::Int {
                    return Err("AssetImage dimensions must have type Int".to_owned());
                }
            }
        }
        Widget::Stack {
            spacing, children, ..
        } => {
            if check_expression(spacing, state_types)? != AmeType::Int {
                return Err("stack spacing must have type Int".to_owned());
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Wrap {
            item_spacing,
            line_spacing,
            children,
        } => {
            for spacing in [item_spacing, line_spacing] {
                if check_expression(spacing, state_types)? != AmeType::Int {
                    return Err("Wrap spacing must have type Int".to_owned());
                }
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::ZStack(children) => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Positioned {
            top,
            right,
            bottom,
            left,
            width,
            height,
            child,
            ..
        } => {
            for expression in [top, right, bottom, left].into_iter().flatten() {
                if check_expression(expression, state_types)? != AmeType::Int {
                    return Err("Positioned offsets must have type Int".to_owned());
                }
            }
            for expression in [width, height].into_iter().flatten() {
                if check_expression(expression, state_types)? != AmeType::Int {
                    return Err("Positioned width and height must have type Int".to_owned());
                }
            }
            if (width.is_some() && left.is_some() && right.is_some())
                || (height.is_some() && top.is_some() && bottom.is_some())
            {
                return Err(
                    "Positioned cannot specify a dimension and both opposing edges on the same axis"
                        .to_owned(),
                );
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::SplitPane {
            binding,
            action,
            first,
            second,
            ..
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "SplitPane",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "SplitPane requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
            for child in [first.as_ref(), second.as_ref()] {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Opacity { binding, child, .. } => {
            validate_control_value_path(binding, AmeType::Float, "Opacity", state_types, bindings)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::IgnorePointer { binding, child } => {
            validate_control_value_path(
                binding,
                AmeType::Bool,
                "IgnorePointer",
                state_types,
                bindings,
            )?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::AnimatedVisibility {
            binding,
            slide_x,
            slide_y,
            child,
            ..
        } => {
            validate_control_value_path(
                binding,
                AmeType::Bool,
                "AnimatedVisibility",
                state_types,
                bindings,
            )?;
            for (expression, axis) in [(slide_x, "slide_x"), (slide_y, "slide_y")] {
                if let Some(expression) = expression
                    && check_expression(expression, state_types)? != AmeType::Int
                {
                    return Err(format!("AnimatedVisibility {axis} must have type Int"));
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Scale { factor, child, .. } => {
            if check_expression(factor, state_types)? != AmeType::Float {
                return Err("Scale factor must have type Float".to_owned());
            }
            if matches!(factor, Expr::Literal(Value::Float(value)) if !value.is_finite() || !(0.01..=100.0).contains(value))
            {
                return Err("Scale factor must be between 0.01 and 100".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Grid {
            columns,
            spacing,
            children,
        } => {
            if !(1..=16).contains(columns) {
                return Err("Grid columns must be 1–16 and spacing at most 256".to_owned());
            }
            if check_expression(spacing, state_types)? != AmeType::Int {
                return Err("Grid spacing must have type Int".to_owned());
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
            children,
        } => {
            if !(1..=8192).contains(min_item_width)
                || max_item_width
                    .is_some_and(|width| width < *min_item_width || !(1..=8192).contains(&width))
                || !(1..=32).contains(max_columns)
            {
                return Err("AdaptiveGrid requires min_item_width 1–8192, max_item_width at least min_item_width and at most 8192, max_columns 1–32 and spacing at most 256".to_owned());
            }
            if check_expression(spacing, state_types)? != AmeType::Int {
                return Err("AdaptiveGrid spacing must have type Int".to_owned());
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => {
            if !(1..=16).contains(columns)
                || !(1..=256).contains(rows)
                || column.is_some_and(|value| !(1..=16).contains(&value))
                || row.is_some_and(|value| !(1..=256).contains(&value))
            {
                return Err("GridSpan columns must be 1–16 and rows 1–256".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            if check_expression(condition, state_types)? != AmeType::Bool {
                return Err("If condition must evaluate to Bool".to_owned());
            }
            validate_widget(
                then_widget,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            if let Some(widget) = else_widget {
                validate_widget(
                    widget,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Responsive {
            compact,
            regular,
            wide,
            ..
        } => {
            for branch in compact
                .iter()
                .chain(regular.iter())
                .chain(std::iter::once(wide))
            {
                validate_widget(
                    branch,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::AdaptiveNavigationRail { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::ProgressBar(ProgressBarValue::Binding(name)) => {
            validate_control_value_path(name, AmeType::Int, "ProgressBar", state_types, bindings)?
        }
        Widget::ProgressBar(ProgressBarValue::Literal(_)) => {}
        Widget::Rating {
            binding,
            max,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Int, "Rating", state_types, bindings)?;
            if !(1..=10).contains(max) {
                return Err("Rating max must be between 1 and 10".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Rating requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Int, host_action_types)?;
            }
        }
        Widget::Slider {
            binding,
            min,
            max,
            step,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Float, "Slider", state_types, bindings)?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("Slider bounds must be finite f32 values with min < max".to_owned());
            }
            if step.is_some_and(|step| !step.is_finite() || step <= 0.0 || step > f32::MAX as f64) {
                return Err(
                    "Slider step must be finite, positive, and representable as f32".to_owned(),
                );
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Slider requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Float, host_action_types)?;
            }
        }
        Widget::DragValue {
            binding,
            min,
            max,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "DragValue",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("DragValue bounds must be finite f32 values with min < max".to_owned());
            }
            if !host_actions.contains(action) {
                return Err(format!(
                    "DragValue requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
        }
        Widget::Tabs {
            binding,
            action,
            tabs,
        } => {
            validate_control_value_path(binding, AmeType::String, "Tabs", state_types, bindings)?;
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Tabs requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            for tab in tabs {
                validate_template(&tab.label, state_types)?;
                validate_widget(
                    &tab.content,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::DockSpace {
            layout_binding,
            action,
            panels,
            ..
        } => {
            if state_types.get(layout_binding) != Some(&AmeType::String) {
                return Err(format!(
                    "DockSpace layout `{layout_binding}` must refer to a declared String state or binding"
                ));
            }
            if !actions.contains_key(action) && !host_actions.contains(action) {
                return Err(format!("DockSpace requires a declared action `{action}`"));
            }
            if host_actions.contains(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            for panel in panels {
                validate_template(&panel.title, state_types)?;
                validate_widget(
                    &panel.content,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Select {
            binding,
            action,
            options,
            ..
        } => {
            validate_control_value_path(binding, AmeType::String, "Select", state_types, bindings)?;
            for option in options {
                validate_template(&option.label, state_types)?;
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Select requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("Select option labels must contain 1–1024 characters".to_owned());
            }
        }
        Widget::RadioGroup {
            binding,
            action,
            options,
        } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "RadioGroup",
                state_types,
                bindings,
            )?;
            for option in options {
                validate_template(&option.label, state_types)?;
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "RadioGroup requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("RadioGroup option labels must contain 1–1024 characters".to_owned());
            }
        }
        Widget::Tree { .. } | Widget::Table { .. } => {
            data::validate_data_widget(
                widget,
                &mut ValidationContext {
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                },
            )?;
        }
        Widget::DragSource {
            payload,
            action,
            child,
        } => {
            if !matches!(
                check_expression(payload, state_types)?,
                AmeType::String | AmeType::Int
            ) {
                return Err("DragSource payload expression must produce String or Int".to_owned());
            }
            if !host_actions.contains(action) {
                return Err(format!(
                    "DragSource requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::DropTarget { action, child, .. } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "DropTarget requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ContextMenu { items, child } => {
            validate_context_menu_entries(items, state_types, host_actions)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::SharedElement { .. } => {
            return Err("SharedElement is not implemented by the Ame runtime yet".into());
        }
        Widget::PointerLighting { .. } => {
            return Err("PointerLighting is not implemented by the Ame runtime yet".into());
        }
        Widget::Transformable { .. } => {
            return Err("Transformable is not implemented by the Ame runtime yet".into());
        }
        Widget::NotificationToast {
            status_binding,
            on_success,
            on_failure,
            duration_ms,
            child,
        } => {
            if !matches!(state_types.get(status_binding), Some(AmeType::String))
                || !bindings.contains(status_binding)
            {
                return Err(format!(
                    "toast status `{status_binding}` must be a String binding"
                ));
            }
            if on_success.is_none() && on_failure.is_none() {
                return Err("toast requires `on_success` or `on_failure`".into());
            }
            if !(1_000..=30_000).contains(duration_ms) {
                return Err("toast duration must be between 1000 and 30000 ms".into());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Tooltip { child, .. }
        | Widget::CursorRegion { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::Material { child, .. }
        | Widget::SyncScroll { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::CompositeInput { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::ManagedOverlay {
            id,
            dismiss_action,
            base,
            overlay,
            ..
        } => {
            let show_id = format!("show_{id}");
            let state_name =
                if state_types.get(id) == Some(&AmeType::Bool) && !bindings.contains(id) {
                    Some(id.as_str())
                } else if state_types.get(&show_id) == Some(&AmeType::Bool)
                    && !bindings.contains(&show_id)
                {
                    Some(show_id.as_str())
                } else {
                    None
                };
            if state_name.is_none() && dismiss_action.is_none() {
                return Err(format!(
                    "ManagedOverlay `{id}` requires a Bool state named `{id}` or `{show_id}`, or an explicit dismiss_action for a host binding"
                ));
            }
            if let Some(action) = dismiss_action
                && !actions.contains_key(action)
                && !host_actions.contains(action)
            {
                return Err(format!("unknown ManagedOverlay dismiss action `{action}`"));
            }
            validate_widget(
                base,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                overlay,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => {
            if !state_types.contains_key(collection) && !bindings.contains(collection) {
                return Err(format!("unknown collection `{collection}` in EmptyState"));
            }
            validate_widget(
                on_empty,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::EditableText {
            binding,
            action,
            cancel_action,
            ..
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown editable text binding `{binding}`"));
            }
            if !host_actions.contains(action) && !actions.contains_key(action) {
                return Err(format!("unknown editable text action `{action}`"));
            }
            if let Some(cancel) = cancel_action
                && !host_actions.contains(cancel)
                && !actions.contains_key(cancel)
            {
                return Err(format!("unknown editable text cancel action `{cancel}`"));
            }
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            cancelled,
            timeout,
            content,
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown async status binding `{binding}`"));
            }
            validate_widget(
                loading,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            if let Some(err_widget) = error {
                validate_widget(
                    err_widget,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
            for branch in [cancelled, timeout].into_iter().flatten() {
                validate_widget(
                    branch,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Text(template)
        | Widget::SelectableText(template)
        | Widget::Markdown(template)
        | Widget::CodeText(template)
        | Widget::Title(template)
        | Widget::Caption(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextBold(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextAlignment { child, .. } => validate_widget(
            child,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            components,
            component_stack,
            records,
            collection_types,
        )?,
        Widget::SelectableTextExpression(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("SelectableText expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpression(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextBoldExpression(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionSecondary(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionAccent(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextSecondary(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextAccent(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextSecondarySized(template, size) | Widget::TextAccentSized(template, size) => {
            validate_template(template, state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSecondarySized(expression, size)
        | Widget::TextExpressionAccentSized(expression, size) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSized { expression, size } => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextSized { template, size } => {
            validate_template(template, state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            components::validate_component_call(
                name,
                arguments,
                children.as_deref(),
                &mut ValidationContext {
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                },
            )?;
        }
        Widget::ForEach { .. } | Widget::VirtualList { .. } => {
            collections::validate_collection_widget(
                widget,
                &mut ValidationContext {
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                },
            )?;
        }
        Widget::Badge { label, child } => {
            validate_template(label, state_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Chip { label } => validate_template(label, state_types)?,
        Widget::Stepper {
            value,
            min,
            max,
            step,
            action,
        } => {
            if check_expression(value, state_types)? != AmeType::Int {
                return Err("Stepper value must have type Int".to_owned());
            }
            if min > max || *step <= 0 {
                return Err("Stepper requires min <= max and step > 0".to_owned());
            }
            validate_business_string_action(
                action,
                "Stepper",
                actions,
                host_actions,
                host_action_types,
            )?;
        }
        Widget::Breadcrumb { items, action } => {
            if items.is_empty()
                || items.len() > 64
                || items.iter().any(|(label, target)| {
                    label.trim().is_empty()
                        || target.trim().is_empty()
                        || label.chars().count() > 1024
                        || target.chars().count() > 2048
                })
            {
                return Err(
                    "Breadcrumb needs 1–64 items with non-empty bounded labels and targets"
                        .to_owned(),
                );
            }
            validate_business_string_action(
                action,
                "Breadcrumb",
                actions,
                host_actions,
                host_action_types,
            )?;
        }
        Widget::Pagination {
            current_page,
            page_count,
            action,
        } => {
            if check_expression(current_page, state_types)? != AmeType::Int
                || check_expression(page_count, state_types)? != AmeType::Int
            {
                return Err(
                    "Pagination current and pages expressions must have type Int".to_owned(),
                );
            }
            validate_business_string_action(
                action,
                "Pagination",
                actions,
                host_actions,
                host_action_types,
            )?;
        }
        Widget::CollapsibleSection {
            title,
            expanded,
            action,
            child,
        } => {
            validate_template(title, state_types)?;
            if check_expression(expanded, state_types)? != AmeType::Bool {
                return Err("CollapsibleSection expanded expression must have type Bool".to_owned());
            }
            validate_business_string_action(
                action,
                "CollapsibleSection",
                actions,
                host_actions,
                host_action_types,
            )?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Button {
            label,
            action,
            icon_name,
            icon_stroke_width,
            disabled,
            loading,
            ..
        } => {
            validate_template(label, state_types)?;
            if icon_stroke_width.is_some() && icon_name.is_none() {
                return Err("Button icon_stroke_width requires an icon".to_owned());
            }
            if icon_stroke_width.is_some_and(|width| {
                !width.is_finite()
                    || !(crate::icons::MIN_STROKE_WIDTH..=crate::icons::MAX_STROKE_WIDTH)
                        .contains(&width)
            }) {
                return Err("Button icon_stroke_width must be between 0.5 and 4.0".to_owned());
            }
            if !actions.contains_key(action) {
                return Err(format!("button refers to unknown action `{action}`"));
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Button disabled expression must have type Bool".to_owned());
            }
            if let Some(loading) = loading
                && check_expression(loading, state_types)? != AmeType::Bool
            {
                return Err("Button loading expression must have type Bool".to_owned());
            }
        }
        Widget::NavigationItem {
            label,
            width,
            selected,
            key,
            action,
            icon,
            ..
        } => {
            validate_template(label, state_types)?;
            if check_expression(width, state_types)? != AmeType::Int {
                return Err("NavigationItem width expression must have type Int".to_owned());
            }
            if check_expression(selected, state_types)? != AmeType::Bool {
                return Err("NavigationItem selected expression must have type Bool".to_owned());
            }
            if !matches!(
                check_expression(key, state_types)?,
                AmeType::String | AmeType::Int
            ) {
                return Err("NavigationItem key expression must have type String or Int".to_owned());
            }
            if !host_actions.contains(action) {
                return Err(format!(
                    "NavigationItem requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            validate_widget(
                icon,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::TextField { .. }
        | Widget::TextArea { .. }
        | Widget::Checkbox { .. }
        | Widget::Switch { .. } => {
            controls::validate_input_control(
                widget,
                &mut ValidationContext {
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                },
            )?;
        }
    }
    Ok(())
}

fn validate_business_string_action(
    action: &str,
    widget: &str,
    actions: &HashMap<String, Vec<Assignment>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, AmeType>,
) -> Result<(), String> {
    if !actions.contains_key(action) {
        return Err(format!("{widget} refers to unknown action `{action}`"));
    }
    if host_actions.contains(action) {
        register_host_action_type(action, AmeType::String, host_action_types)?;
    }
    Ok(())
}

fn is_implicit_binding_action(action: &str) -> bool {
    action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
}

fn register_host_action_type(
    action: &str,
    value_type: AmeType,
    action_types: &mut HashMap<String, AmeType>,
) -> Result<(), String> {
    if let Some(previous) = action_types.insert(action.to_owned(), value_type)
        && previous != value_type
    {
        return Err(format!(
            "host action `{action}` is used with incompatible value types {} and {}",
            previous.name(),
            value_type.name()
        ));
    }
    Ok(())
}
