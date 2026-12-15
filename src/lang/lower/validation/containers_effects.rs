use super::*;
#[path = "containers_effects_tail.rs"]
mod containers_effects_tail;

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
    host_action_types: &mut HashMap<String, Vec<AmeType>>,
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
            scrollbar: _,
            children,
        } => {
            if *height > 16_384 {
                return Err(
                    "ScrollView height must be between 1 and 16384 logical pixels (or 0/fill)"
                        .to_owned(),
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
        Widget::HorizontalScrollView {
            width,
            scroll_binding,
            scrollbar: _,
            children,
        } => {
            if *width > 32768 {
                return Err(
                    "HorizontalScrollView width must be between 1 and 32768 (or 0/fill)".to_owned(),
                );
            }
            if let Some(binding) = scroll_binding
                && state_types.get(binding) != Some(&AmeType::Int)
            {
                return Err(format!(
                    "HorizontalScrollView scroll_to binding `{binding}` must be Int"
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
        Widget::Svg {
            source,
            width,
            height,
            ..
        } => {
            if *width == 0 || *height == 0 || *width > 16_384 || *height > 16_384 {
                return Err("Svg dimensions must be between 1 and 16384 logical pixels".to_owned());
            }
            crate::cap_policy::validate_svg_source_len(source.len())?;
            #[cfg(feature = "svg")]
            if !source.contains('{') {
                let options = resvg::usvg::Options::default();
                let resolvers = resvg::usvg::Resolvers::default();
                let tree = resvg::usvg::Tree::from_str(source, &options, &resolvers)
                    .map_err(|error| format!("invalid SVG: {error:?}"))?;
                let size = tree.size();
                if !size.width().is_finite()
                    || !size.height().is_finite()
                    || size.width() <= 0.0
                    || size.height() <= 0.0
                {
                    return Err(
                        "SVG logical dimensions must be finite and greater than zero".to_owned(),
                    );
                }
            }
        }
        Widget::Icon { name, size, .. } => {
            if !(8..=256).contains(size) {
                return Err(format!("invalid Ame icon size `{size}`"));
            }
            if check_expression(name, state_types)? != AmeType::String {
                return Err("Icon name expression must have type String".to_owned());
            }
            if let Expr::Literal(Value::String(static_name)) = name
                && crate::icons::svg(static_name, *size).is_none()
            {
                return Err(format!(
                    "invalid Ame icon `{static_name}` or icon size `{size}`"
                ));
            }
        }
        Widget::Image {
            source,
            width,
            height,
        } => {
            if *width == 0 || *height == 0 || *width > 4096 || *height > 4096 {
                return Err("Image dimensions must be between 1 and 4096 logical pixels".to_owned());
            }
            if source.starts_with("data:") && !source.contains('{') {
                let Some((_, payload)) = source.split_once(";base64,") else {
                    return Err("image data URI must use base64 encoding".to_owned());
                };
                use base64::Engine as _;
                base64::engine::general_purpose::STANDARD
                    .decode(payload.trim())
                    .map_err(|error| format!("invalid base64 image data: {error}"))?;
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
        Widget::Stack {
            spacing, children, ..
        } => {
            if *spacing > 16_384 {
                return Err("Stack spacing must not exceed 16384 logical pixels".to_owned());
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
            if *item_spacing > 16_384 || *line_spacing > 16_384 {
                return Err("Wrap spacing must not exceed 16384 logical pixels".to_owned());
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
            validate_numeric_control_value_path(binding, "SplitPane", state_types, bindings)?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "SplitPane requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(
                action,
                AmeType::Float,
                "SplitPane",
                host_action_types,
                state_types,
                component_stack,
            )?;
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
            register_host_action_type(
                action,
                AmeType::Float,
                "MultiSplit",
                host_action_types,
                state_types,
                component_stack,
            )?;
            if children.len() < 2 || children.len() != ratio_bindings.len() + 1 {
                return Err(format!(
                    "MultiSplit requires at least two panes and one divider ratio per divider (got {} panes and {} ratios)",
                    children.len(),
                    ratio_bindings.len()
                ));
            }
            for binding in ratio_bindings {
                validate_numeric_control_value_path(
                    binding,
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
        _ => {
            return containers_effects_tail::validate_containers_effects_tail(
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
            );
        }
    }
    Ok(true)
}
