use super::widget_misc::WidgetMisc;
use super::*;

/// Clamp the value fed to a lowered `View::SplitPane` divider.
///
/// A corrupted config file or an animation mid-frame can hand a host-owned
/// `Float` binding a value outside the range the view tree accepts. Lowering
/// must sanitize that value instead of letting the whole tree fail validation;
/// the binding itself is intentionally left untouched so the host still sees
/// the value it wrote. Non-finite values fall back to the neutral midpoint.
pub(crate) fn clamp_split_pane_ratio(ratio: f64) -> f32 {
    let ratio = ratio as f32;
    if !ratio.is_finite() {
        return 0.5;
    }
    ratio.clamp(0.05, 0.95)
}

pub(super) fn validate_containers_effects(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    match widget {
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            children,
        } => {
            if *height == 0 || *height > 16_384 {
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
        Widget::HorizontalScrollView { width, children } => {
            if *width == 0 || *width > 32768 {
                return Err("HorizontalScrollView width must be between 1 and 32768".to_owned());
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
        Widget::Spacer => {}
        Widget::Skeleton {
            width,
            height,
            radius,
        } => {
            if *width == 0 || *height == 0 || *width > 4096 || *height > 4096 {
                return Err(
                    "Skeleton dimensions must be between 1 and 4096 logical pixels".to_owned(),
                );
            }
            if *radius > (*width).min(*height) / 2 {
                return Err("Skeleton radius must not exceed half the smaller dimension".to_owned());
            }
        }
        Widget::Svg { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 16_384 || *height > 16_384 {
                return Err("Svg dimensions must be between 1 and 16384 logical pixels".to_owned());
            }
        }
        Widget::Icon { name, size, .. } => {
            if !(8..=256).contains(size) || crate::icons::svg(name, *size).is_none() {
                return Err(format!("invalid Ame icon `{name}` or icon size `{size}`"));
            }
        }
        Widget::Image { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 4096 || *height > 4096 {
                return Err("Image dimensions must be between 1 and 4096 logical pixels".to_owned());
            }
        }
        Widget::AssetImage {
            asset_id,
            revision,
            width,
            height,
        } => {
            if asset_id.is_empty()
                || asset_id.chars().count() > 1024
                || *revision > crate::asset::MAX_SAFE_ASSET_REVISION
                || *width == 0
                || *height == 0
                || *width > 4096
                || *height > 4096
            {
                return Err(
                    "AssetImage ID, revision, or dimensions are outside the supported range"
                        .to_owned(),
                );
            }
        }
        Widget::Stack { children, .. }
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children) => {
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
            child,
        } => {
            if [top, right, bottom, left]
                .into_iter()
                .flatten()
                .any(|offset| *offset > 32768)
            {
                return Err("Positioned offsets must be at most 32768 logical pixels".to_owned());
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
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "SplitPane requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, "SplitPane", host_action_types, state_types, component_stack)?;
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
        Widget::MultiSplit {
            action,
            ratio_bindings,
            children,
            ..
        } => {
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "MultiSplit requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, "MultiSplit", host_action_types, state_types, component_stack)?;
            if children.len() < 2 || children.len() != ratio_bindings.len() + 1 {
                return Err(format!(
                    "MultiSplit requires at least two panes and one divider ratio per divider (got {} panes and {} ratios)",
                    children.len(),
                    ratio_bindings.len()
                ));
            }
            for binding in ratio_bindings {
                validate_control_value_path(
                    binding,
                    AmeType::Float,
                    "MultiSplit divider",
                    state_types,
                    bindings,
                )?;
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
        Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. }
        | Widget::LineHeight { child, .. }
        | Widget::Decorate { child, .. }
        | Widget::TextDecoration { child, .. }
        | Widget::Cursor { child, .. } => validate_widget(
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
        Widget::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !(0.02..=8.0).contains(frequency_hz) {
                return Err("Pendulum frequency must be in [0.02, 8] Hz".to_owned());
            }
            if !(0.0..=1.2).contains(amplitude_rad) {
                return Err("Pendulum amplitude must be in [0, 1.2] rad".to_owned());
            }
            if *damping_seconds <= 0.0 {
                return Err("Pendulum damping must be greater than zero".to_owned());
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
        Widget::Reveal { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Reveal duration must be in (0, 10000] milliseconds".to_owned());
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
        Widget::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !(0.0..=0.6).contains(amplitude_rad) {
                return Err("Haze amplitude must be in [0, 0.6] radians".to_owned());
            }
            if !(0.02..=4.0).contains(frequency_hz) {
                return Err("Haze frequency must be in [0.02, 4] Hz".to_owned());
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
        Widget::BackdropBlur { radius, child } => {
            if !(1..=128).contains(radius) {
                return Err("BackdropBlur radius must be in 1..=128 pixels".to_owned());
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
        Widget::Glow { child }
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
        | Widget::ProgressMorph { child, .. } => {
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
        Widget::BorderTracer { speed, child } => {
            if !(0.0..=16.0).contains(speed) {
                return Err("Border tracer speed must be in [0, 16] cycles per second".to_owned());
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
        Widget::Liquid { child } => {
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
        Widget::Shimmer { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("shimmer duration must be in (0, 10000] milliseconds".to_owned());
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
        Widget::Magnify {
            max_scale,
            radius,
            child,
        } => {
            if check_expression(max_scale, state_types)? != AmeType::Float {
                return Err("Magnify max_scale must have type Float".to_owned());
            }
            if check_expression(radius, state_types)? != AmeType::Float {
                return Err("Magnify radius must have type Float".to_owned());
            }
            if matches!(max_scale, Expr::Literal(Value::Float(value)) if !value.is_finite() || !(1.0..=8.0).contains(value))
            {
                return Err("Magnify max_scale must be between 1.0 and 8.0".to_owned());
            }
            if matches!(radius, Expr::Literal(Value::Float(value)) if !value.is_finite() || *value <= 0.0 || *value > 32_768.0)
            {
                return Err("Magnify radius must be in (0, 32768]".to_owned());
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

        Widget::AlignGroup(children) => {
            if children.is_empty() {
                return Err("AlignGroup requires at least one child".to_owned());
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
        Widget::SettingsRow {
            label,
            label_width,
            children,
        } => {
            if label.trim().is_empty() || label.chars().count() > 256 {
                return Err("SettingsRow label must contain 1–256 characters".to_owned());
            }
            if !(48..=640).contains(label_width) {
                return Err("SettingsRow label_width must be between 48 and 640".to_owned());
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
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            if label.trim().is_empty() || label.chars().count() > 128 {
                return Err("AttachedButton label must contain 1–128 characters".to_owned());
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "AttachedButton refers to unknown action `{action}`"
                ));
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
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            children,
            ..
        } => {
            let max_width_ok = max_item_width
                .as_ref()
                .is_none_or(|width| *width >= *min_item_width && *width <= 8192);
            if !(1..=8192).contains(min_item_width)
                || !max_width_ok
                || !(1..=32).contains(max_columns)
            {
                return Err("AdaptiveGrid parameters are outside the supported ranges".to_owned());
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
        Widget::Grid {
            columns,
            spacing,
            children,
        } => {
            if !(1..=16).contains(columns) || *spacing > 256 {
                return Err("Grid columns must be 1–16 and spacing at most 256".to_owned());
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

        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::SettingsSection { title, children } => {
                if title.trim().is_empty() || title.chars().count() > 256 {
                    return Err("SettingsSection title must contain 1–256 characters".to_owned());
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
            WidgetMisc::SettingsCard { title, children } => {
                if title.trim().is_empty() || title.chars().count() > 256 {
                    return Err("SettingsCard title must contain 1–256 characters".to_owned());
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
            WidgetMisc::AccessibilityLabel { name, child } => {
                if name.trim().is_empty() || name.chars().count() > 256 {
                    return Err("a11y_label must contain 1–256 characters".to_owned());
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
            _ => {}
        },
        _ => return Ok(false),
    }
    Ok(true)
}
