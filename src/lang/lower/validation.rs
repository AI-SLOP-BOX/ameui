//! Semantic validation of AST widgets prior to lowering.

use super::*;

pub(crate) fn validate_widget(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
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
        Widget::CardStyled { children, .. } => {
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
        } => {
            if *horizontal > 16_384 || *vertical > 16_384 {
                return Err("Padding must not exceed 16384 logical pixels".to_owned());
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
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            if !matches!(
                check_expression(height, state_types)?,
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
        Widget::MultiSplit {
            action,
            ratio_bindings,
            children,
            ..
        } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "MultiSplit requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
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
        | Widget::TextDecoration { child, .. } => validate_widget(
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
        Widget::SettingsSection { title, children } => {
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
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            if label.trim().is_empty() || label.chars().count() > 128 {
                return Err("AttachedButton label must contain 1–128 characters".to_owned());
            }
            if !actions.contains_key(action) {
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
        Widget::SettingsCard { title, children } => {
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
        Widget::Responsive { narrow, wide, .. } => {
            validate_widget(
                narrow,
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
                wide,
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
        Widget::ProgressBar(ProgressBarValue::Binding(name)) => {
            validate_control_value_path(name, AmeType::Int, "ProgressBar", state_types, bindings)?
        }
        Widget::ProgressBar(ProgressBarValue::Literal(_)) => {}
        Widget::DatePicker { binding, .. } => match state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "DatePicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown DatePicker binding `{binding}`"));
            }
        },
        Widget::Accordion { header, body, .. } => {
            if header.trim().is_empty() || header.chars().count() > 256 {
                return Err("accordion header must contain 1-256 characters".to_owned());
            }
            validate_widget(
                body,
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
        Widget::Pagination {
            page, total_pages, ..
        } => {
            for (role, name) in [("page", page), ("total", total_pages)] {
                match state_types.get(name) {
                    Some(AmeType::Int) => {}
                    Some(other) => {
                        return Err(format!(
                            "Pagination {role} binding `{name}` must be Int, got {other:?}"
                        ));
                    }
                    None if bindings.contains(name) => {}
                    None => {
                        return Err(format!("unknown Pagination {role} binding `{name}`"));
                    }
                }
            }
        }
        Widget::Timeline {
            binding,
            duration,
            height,
            ruler_height,
            header_indent,
            bpm,
            time_signature,
            beats_domain,
            zoom,
            offset,
            markers,
            loop_start,
            loop_end,
            selection_start,
            selection_end,
            ..
        } => {
            match state_types.get(binding) {
                Some(AmeType::Float) => {}
                Some(other) => {
                    return Err(format!(
                        "Timeline binding `{binding}` must be Float, got {other:?}"
                    ));
                }
                None if bindings.contains(binding) => {}
                None => return Err(format!("unknown Timeline binding `{binding}`")),
            }
            if !duration.is_finite() || *duration < 0.0 {
                return Err(format!(
                    "Timeline duration must be finite and >= 0, got {duration}"
                ));
            }
            if let Some(height) = height
                && (*height < 32 || *height > 4096)
            {
                return Err(format!(
                    "Timeline height must be within 32..=4096, got {height}"
                ));
            }
            if let Some(ruler_height) = ruler_height
                && (*ruler_height < 16 || *ruler_height > 96)
            {
                return Err(format!(
                    "Timeline ruler_height must be within 16..=96, got {ruler_height}"
                ));
            }
            if let Some(indent) = header_indent
                && *indent > 2048
            {
                return Err(format!(
                    "Timeline header_indent must be <= 2048, got {indent}"
                ));
            }
            if let Some(bpm_val) = bpm
                && (!bpm_val.is_finite() || *bpm_val < 1.0 || *bpm_val > 1000.0)
            {
                return Err(format!(
                    "Timeline bpm must be finite within 1.0..=1000.0, got {bpm_val}"
                ));
            }
            if let Some((num, denom)) = time_signature
                && (*num < 1 || *num > 64 || *denom < 1 || *denom > 64)
            {
                return Err(format!(
                    "Timeline time_signature must have numerator and denominator within 1..=64, got {num}/{denom}"
                ));
            }
            if let Some((num, denom)) = beats_domain {
                if *num < 1 || *num > 64 || *denom < 1 || *denom > 64 {
                    return Err(format!(
                        "Timeline beats_domain must have numerator and denominator within 1..=64, got {num}/{denom}"
                    ));
                }
                if bpm.is_some() || time_signature.is_some() {
                    return Err(
                        "Timeline beats_domain is mutually exclusive with bpm/time_signature"
                            .to_owned(),
                    );
                }
            }
            if let Some(zoom) = zoom
                && (!zoom.is_finite() || !(0.1..=20_000.0).contains(zoom))
            {
                return Err(format!(
                    "Timeline zoom must be within 0.1..=20000 px/s, got {zoom}"
                ));
            }
            if let Some(offset) = offset {
                match state_types.get(offset) {
                    Some(AmeType::Float) | Some(AmeType::Optional(ScalarType::Float)) => {}
                    Some(other) => {
                        return Err(format!(
                            "Timeline offset binding `{offset}` must be a Float or Optional<Float>, got {other:?}"
                        ));
                    }
                    None if bindings.contains(offset) => {}
                    None => return Err(format!("unknown Timeline offset binding `{offset}`")),
                }
            }
            if let Some(name) = markers {
                match collection_types.get(name) {
                    Some(record_name) => {
                        let Some(fields) = records.get(record_name) else {
                            return Err(format!(
                                "Timeline markers record `{record_name}` is not declared"
                            ));
                        };
                        let time_type = fields.get("time").ok_or_else(|| {
                            format!("Timeline markers record `{record_name}` has no `time` field")
                        })?;
                        if !matches!(time_type, AmeType::Int | AmeType::Float) {
                            return Err(format!(
                                "Timeline markers `time` field must be Int or Float, got {time_type:?}"
                            ));
                        }
                        let label_type = fields.get("label").ok_or_else(|| {
                            format!("Timeline markers record `{record_name}` has no `label` field")
                        })?;
                        if *label_type != AmeType::String {
                            return Err(format!(
                                "Timeline markers `label` field must be String, got {label_type:?}"
                            ));
                        }
                    }
                    None => return Err(format!("unknown Timeline markers binding `{name}`")),
                }
            }
            for (role, start_name, end_name) in [
                ("loop", loop_start, loop_end),
                ("selection", selection_start, selection_end),
            ] {
                for (edge, name) in [("start", start_name), ("end", end_name)] {
                    let Some(name) = name else { continue };
                    match state_types.get(name) {
                        Some(AmeType::Float | AmeType::Int) => {}
                        Some(AmeType::Optional(ScalarType::Float | ScalarType::Int)) => {}
                        Some(other) => {
                            return Err(format!(
                                "Timeline {role} {edge} binding `{name}` must be a number or an Optional number, got {other:?}"
                            ));
                        }
                        None if bindings.contains(name) => {}
                        None => {
                            return Err(format!("unknown Timeline {role} {edge} binding `{name}`"));
                        }
                    }
                }
            }
        }
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            ..
        } => {
            match state_types.get(binding) {
                Some(AmeType::Float) => {}
                Some(other) => {
                    return Err(format!(
                        "Stepper binding `{binding}` must be Float, got {other:?}"
                    ));
                }
                None if bindings.contains(binding) => {}
                None => return Err(format!("unknown Stepper binding `{binding}`")),
            }
            if *step <= 0.0 || !step.is_finite() {
                return Err("Stepper step must be a positive number".to_owned());
            }
            if !min.is_finite() || !max.is_finite() || min > max {
                return Err("Stepper bounds must be finite with min <= max".to_owned());
            }
        }
        Widget::ColorPicker { binding, .. } => match state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "ColorPicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown ColorPicker binding `{binding}`"));
            }
        },
        Widget::Slider {
            binding,
            min,
            max,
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
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Slider requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Float, host_action_types)?;
            }
        }
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "ValueSlider",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err(
                    "ValueSlider bounds must be finite f32 values with min < max".to_owned(),
                );
            }
            if unit.chars().count() > 16 || *precision > 3 {
                return Err("ValueSlider unit or precision is invalid".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "ValueSlider requires a declared host action `{action}`"
                ));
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
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            min,
            max,
            value_action,
            unit_action,
            options,
        } => {
            validate_control_value_path(
                value_binding,
                AmeType::Float,
                "UnitPicker value",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                unit_binding,
                AmeType::String,
                "UnitPicker unit",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("UnitPicker bounds must be finite f32 values with min < max".to_owned());
            }
            if !host_actions.contains(value_action) {
                return Err(format!(
                    "UnitPicker requires a declared value action `{value_action}`"
                ));
            }
            if !host_actions.contains(unit_action) {
                return Err(format!(
                    "UnitPicker requires a declared unit action `{unit_action}`"
                ));
            }
            register_host_action_type(value_action, AmeType::Float, host_action_types)?;
            register_host_action_type(unit_action, AmeType::String, host_action_types)?;
            if options.is_empty() || options.len() > 64 {
                return Err("UnitPicker must contain 1–64 unit options".to_owned());
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("UnitPicker labels must contain 1–1024 characters".to_owned());
            }
            for option in options {
                validate_template(&option.label, state_types)?;
            }
        }
        Widget::ColorSwatches { binding, colors } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "ColorSwatches",
                state_types,
                bindings,
            )?;
            if colors.is_empty() || colors.len() > 32 {
                return Err("ColorSwatches must contain 1–32 colors".to_owned());
            }
            let mut seen = HashSet::new();
            for color in colors {
                let Some(hex) = color.strip_prefix('#') else {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                };
                if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                }
                if !seen.insert(color.to_ascii_uppercase()) {
                    return Err("ColorSwatches cannot contain duplicate colors".to_owned());
                }
            }
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            reset_action,
            import_action,
            export_action,
            categories,
        } => {
            validate_control_value_path(
                category_binding,
                AmeType::String,
                "ShortcutEditor category",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                search_binding,
                AmeType::String,
                "ShortcutEditor search",
                state_types,
                bindings,
            )?;
            for action in [reset_action, import_action, export_action] {
                if !host_actions.contains(action) {
                    return Err(format!(
                        "ShortcutEditor requires declared action `{action}`"
                    ));
                }
            }
            if categories.is_empty() || categories.len() > 64 {
                return Err("ShortcutEditor must contain 1–64 categories".to_owned());
            }
            let mut category_ids = HashSet::new();
            let mut binding_ids = HashSet::new();
            for category in categories {
                if category.id == "all"
                    || category.label.trim().is_empty()
                    || !category_ids.insert(&category.id)
                    || category.groups.is_empty()
                {
                    return Err("ShortcutEditor category metadata is invalid".to_owned());
                }
                for group in &category.groups {
                    if group.title.trim().is_empty() || group.bindings.is_empty() {
                        return Err(
                            "ShortcutEditor groups need a title and at least one keybinding"
                                .to_owned(),
                        );
                    }
                    for item in &group.bindings {
                        if item.id.trim().is_empty()
                            || item.label.trim().is_empty()
                            || !binding_ids.insert(&item.id)
                        {
                            return Err("ShortcutEditor keybinding metadata is invalid".to_owned());
                        }
                        validate_control_value_path(
                            &item.binding,
                            AmeType::String,
                            "ShortcutEditor keybinding",
                            state_types,
                            bindings,
                        )?;
                        if !host_actions.contains(&item.record_action) {
                            return Err(format!(
                                "ShortcutEditor requires declared recording action `{}`",
                                item.record_action
                            ));
                        }
                    }
                }
            }
        }
        Widget::AdaptiveLabel {
            full_label,
            compact_label,
            breakpoint,
        } => {
            if full_label.trim().is_empty()
                || compact_label.trim().is_empty()
                || full_label.chars().count() > 256
                || compact_label.chars().count() > 256
            {
                return Err("AdaptiveLabel labels must contain 1–256 characters".to_owned());
            }
            if !(96..=2048).contains(breakpoint) {
                return Err("AdaptiveLabel breakpoint must be between 96 and 2048".to_owned());
            }
        }
        Widget::Tabs {
            binding,
            action,
            tabs,
        } => {
            validate_control_value_path(binding, AmeType::String, "Tabs", state_types, bindings)?;
            if !host_actions.contains(action) {
                return Err(format!("Tabs requires a declared host action `{action}`"));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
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
        Widget::Select {
            binding,
            action,
            options,
            searchable: _,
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
        Widget::CurveEditor { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "CurveEditor",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "CurveEditor requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::GradientPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "GradientPicker",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "GradientPicker requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::FontPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "FontPicker",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "FontPicker requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::Diff { old, new, mode: _ } => match (old, new) {
            (DiffSource::Template(old), DiffSource::Template(new)) => {
                validate_template(old, state_types)?;
                validate_template(new, state_types)?;
            }
            (DiffSource::Expression(old), DiffSource::Expression(new)) => {
                for expression in [old, new] {
                    if check_expression(expression, state_types)? == AmeType::ListRecord {
                        return Err("Diff expressions must produce scalar values".to_owned());
                    }
                }
            }
            _ => {
                return Err("Diff sides must both be templates or both be expressions".to_owned());
            }
        },
        Widget::CommandPalette {
            commands,
            action,
            placeholder,
        } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "CommandPalette requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            if commands.is_empty() || commands.len() > 1024 {
                return Err("CommandPalette must contain between 1 and 1024 commands".to_owned());
            }
            let mut ids = HashSet::new();
            for command in commands {
                if command.id.trim().is_empty() || command.id.chars().count() > 256 {
                    return Err(format!(
                        "Command `{}` IDs must contain 1–256 characters",
                        command.id
                    ));
                }
                if command.label.trim().is_empty() || command.label.chars().count() > 1024 {
                    return Err(format!(
                        "Command `{}` labels must contain 1–1024 characters",
                        command.id
                    ));
                }
                if command
                    .hint
                    .as_ref()
                    .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                {
                    return Err(format!(
                        "Command `{}` hints must contain 1–256 characters",
                        command.id
                    ));
                }
                if !ids.insert(command.id.clone()) {
                    return Err(format!(
                        "CommandPalette has a duplicate command ID `{}`",
                        command.id
                    ));
                }
            }
            if let Some(placeholder) = placeholder
                && placeholder.chars().count() > 256
            {
                return Err(
                    "CommandPalette placeholders must contain at most 256 characters".to_owned(),
                );
            }
        }
        Widget::Tree {
            collection,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            select_action,
            toggle_action,
            ..
        } => {
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Tree source `{collection}` must be a List<Record> binding"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Tree source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Tree record type `{record_name}`"))?;
            let require_field = |name: &str, expected: AmeType| -> Result<(), String> {
                match fields.get(name) {
                    Some(actual) if *actual == expected => Ok(()),
                    Some(actual) => Err(format!(
                        "Tree field `{name}` must be {expected:?}, got {actual:?}"
                    )),
                    None => Err(format!("Tree record `{record_name}` has no field `{name}`")),
                }
            };
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Tree record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Tree key field must be Int or String".to_owned());
            }
            require_field(depth_field, AmeType::Int)?;
            require_field(label_field, AmeType::String)?;
            require_field(has_children_field, AmeType::Bool)?;
            require_field(expanded_field, AmeType::Bool)?;
            require_field(selected_field, AmeType::Bool)?;
            for action in [select_action, toggle_action] {
                if !host_actions.contains(action) {
                    return Err(format!("Tree requires declared host action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
        }
        Widget::Table {
            collection,
            key_field,
            height,
            row_height,
            overscan,
            horizontal_scroll,
            sort_action,
            sort_field,
            sort_descending,
            filter,
            selected_field,
            select_action,
            columns,
            frozen_columns,
            ..
        } => {
            if columns.is_empty() || columns.len() > 64 {
                return Err("Table requires 1–64 columns".to_owned());
            }
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Table source `{collection}` must be a List<Record> binding"
                ));
            }
            if *height <= *row_height || *row_height == 0 || *overscan > 64 {
                return Err("Table height must exceed row_height; row_height must be positive and overscan 0–64".to_owned());
            }
            if horizontal_scroll.is_some() {
                if columns.iter().any(|column| column.width.is_none()) {
                    return Err(
                        "Table horizontal_scroll requires an explicit width on every Column"
                            .to_owned(),
                    );
                }
                let content_width = columns
                    .iter()
                    .filter_map(|column| column.width)
                    .try_fold(0_u32, u32::checked_add)
                    .ok_or_else(|| "Table total column width exceeds 4294967295".to_owned())?;
                if content_width == 0 || content_width > 32768 {
                    return Err("Table total column width must be between 1 and 32768".to_owned());
                }
                let frozen_width = columns
                    .iter()
                    .take(*frozen_columns)
                    .filter_map(|column| column.width)
                    .fold(0_u32, u32::saturating_add);
                if *frozen_columns >= columns.len()
                    || frozen_width >= horizontal_scroll.unwrap_or_default()
                {
                    return Err("Table frozen columns must leave at least one scrollable column and fit inside the horizontal viewport".to_owned());
                }
            } else if *frozen_columns != 0 {
                return Err("Table frozen_columns requires horizontal_scroll".to_owned());
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Table source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Table record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Table record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Table key field must be Int or String".to_owned());
            }
            if selected_field.is_some() != select_action.is_some() {
                return Err(
                    "Table selection requires both `selected: field` and `select_action: action`"
                        .to_owned(),
                );
            }
            if let Some(binding) = sort_field {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table sort field",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = sort_descending {
                if sort_field.is_none() {
                    return Err("Table `sort_descending` requires `sort_field`".to_owned());
                }
                validate_control_value_path(
                    binding,
                    AmeType::Bool,
                    "Table sort direction",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = filter {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table filter",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(field) = selected_field
                && fields.get(field) != Some(&AmeType::Bool)
            {
                return Err(format!("Table selected field `{field}` must be Bool"));
            }
            for column in columns {
                validate_template(&column.label, state_types)?;
                let ty = fields.get(&column.field).ok_or_else(|| {
                    format!(
                        "Table record `{record_name}` has no column field `{}`",
                        column.field
                    )
                })?;
                if !matches!(
                    ty,
                    AmeType::Int
                        | AmeType::Float
                        | AmeType::Bool
                        | AmeType::String
                        | AmeType::Optional(_)
                ) {
                    return Err(format!(
                        "Table column `{}` must be a scalar field",
                        column.field
                    ));
                }
            }
            if let Some(action) = sort_action {
                if !host_actions.contains(action) {
                    return Err(format!("Table requires a declared sort action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(action) = select_action {
                if !host_actions.contains(action) {
                    return Err(format!(
                        "Table requires a declared selection action `{action}`"
                    ));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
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
        Widget::DropTarget {
            action,
            accepts,
            preview,
            child,
            ..
        } => {
            const DROP_CATEGORIES: [&str; 7] = [
                "file",
                "image",
                "audio",
                "video",
                "text",
                "internal",
                "dock_panel",
            ];
            for name in accepts {
                if !DROP_CATEGORIES.contains(&name.to_ascii_lowercase().as_str()) {
                    return Err(format!(
                        "unknown DropTarget accept category `{name}`; expected file, image, audio, video, text, internal, or dock_panel"
                    ));
                }
            }
            if let Some(preview) = preview
                && ![
                    "insertion_marker",
                    "dock",
                    "outline",
                    "highlight",
                    "ghost",
                    "none",
                ]
                .contains(&preview.as_str())
            {
                return Err(format!(
                    "unknown DropTarget preview `{preview}`; expected insertion_marker, dock, outline, highlight, ghost, or none"
                ));
            }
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
            for (label, action) in items {
                validate_template(label, state_types)?;
                if !host_actions.contains(action) {
                    return Err(format!(
                        "ContextMenu requires declared host action `{action}`"
                    ));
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
        Widget::SyncScroll {
            views,
            proportional: _,
            child,
        } => {
            let unique = views.iter().collect::<HashSet<_>>();
            if views.len() < 2
                || unique.len() != views.len()
                || views
                    .iter()
                    .any(|id| id.trim().is_empty() || id.chars().count() > 128)
            {
                return Err(
                    "SyncScroll requires at least two distinct valid viewport IDs".to_owned(),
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
        Widget::HoverAction {
            enter_action,
            exit_action,
            hover_group,
            child,
            ..
        } => {
            if enter_action.is_none() && exit_action.is_none() {
                return Err("HoverAction requires an `enter` or `exit` action".to_owned());
            }
            for (role, action) in [("enter", enter_action), ("exit", exit_action)] {
                if let Some(action) = action
                    && !actions.contains_key(action)
                    && !host_actions.contains(action)
                {
                    return Err(format!("unknown HoverAction {role} action `{action}`"));
                }
            }
            if let Some(group) = hover_group
                && (group.is_empty() || group.len() > 128)
            {
                return Err("HoverAction group must be 1–128 characters".to_owned());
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
        Widget::Material { child, .. }
        | Widget::Offset { child, .. }
        | Widget::PointerLighting { child, .. } => {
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
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => {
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
            let is_bool_state = state_types.get(id) == Some(&AmeType::Bool)
                || state_types.get(&show_id) == Some(&AmeType::Bool);
            // A declared non-Bool state is always a mistake. An entirely
            // unknown overlay id stays valid: the overlay lowers to its base
            // until the host controls the Bool value at runtime.
            if !is_bool_state
                && (state_types.contains_key(id)
                    || state_types.contains_key(&show_id)
                    || bindings.contains(id)
                    || bindings.contains(&show_id))
            {
                return Err(format!(
                    "ManagedOverlay `{id}` requires a Bool state or binding"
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
            if let Some(canc_widget) = cancelled {
                validate_widget(
                    canc_widget,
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
            if let Some(tout_widget) = timeout {
                validate_widget(
                    tout_widget,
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
        | Widget::Title(template)
        | Widget::Caption(template) => {
            validate_template(template, state_types)?;
        }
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
            let component = components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if component_stack.contains(name) {
                return Err(format!("recursive component definition involving `{name}`"));
            }
            if component.has_children_slot != children.is_some() {
                return Err(if component.has_children_slot {
                    format!("component `{name}` requires child content for its `slot`")
                } else {
                    format!("component `{name}` does not declare a `slot`")
                });
            }
            if arguments.len() != component.parameters.len() {
                return Err(format!(
                    "component `{name}` expects {} arguments, got {}",
                    component.parameters.len(),
                    arguments.len()
                ));
            }
            let mut argument_values = HashMap::new();
            for (argument_name, expression) in arguments {
                if argument_values
                    .insert(argument_name.as_str(), expression)
                    .is_some()
                {
                    return Err(format!(
                        "duplicate argument `{argument_name}` for component `{name}`"
                    ));
                }
            }
            if let Some(children) = children {
                validate_widget(
                    children,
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
            let mut scoped_types = state_types.clone();
            for parameter in &component.parameters {
                let expression = argument_values
                    .get(parameter.name.as_str())
                    .ok_or_else(|| {
                        format!(
                            "component `{name}` is missing argument `{}`",
                            parameter.name
                        )
                    })?;
                let actual = check_expression(expression, state_types)?;
                let optional_promotion = matches!(
                    (parameter.ty, actual),
                    (AmeType::Optional(ScalarType::Int), AmeType::Int)
                        | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                        | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                        | (AmeType::Optional(ScalarType::String), AmeType::String)
                );
                if actual != parameter.ty
                    && !optional_promotion
                    && !(matches!(parameter.ty, AmeType::Optional(_))
                        && is_null_literal(expression))
                {
                    return Err(format!(
                        "component `{name}` argument `{}` expects {}, got {}",
                        parameter.name,
                        parameter.ty.name(),
                        actual.name()
                    ));
                }
                // A nested component's lexical parameters may shadow its
                // caller's parameters; only parameters colliding with app
                // state are rejected when the component is declared.
                scoped_types.insert(parameter.name.clone(), parameter.ty);
            }
            component_stack.push(name.clone());
            let result = validate_widget(
                &component.body,
                &scoped_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            );
            component_stack.pop();
            result?;
        }
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            body,
            ..
        }
        | Widget::VirtualList {
            collection,
            item_name,
            key_field,
            body,
            ..
        } => {
            let label = if matches!(widget, Widget::VirtualList { .. }) {
                "VirtualList"
            } else {
                "ForEach"
            };
            if let Widget::VirtualList {
                height,
                row_height,
                overscan,
                ..
            } = widget
                && (*height == 0
                    || *height > 16_384
                    || *row_height == 0
                    || *row_height > 4096
                    || *overscan > 64)
            {
                return Err("VirtualList height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
            }
            if let Widget::ForEach {
                height,
                row_height,
                overscan,
                ..
            } = widget
            {
                match (height, row_height, overscan) {
                    (None, None, None) => {}
                    (Some(height), Some(row_height), Some(overscan))
                        if (1..=16_384).contains(height)
                            && (1..=4096).contains(row_height)
                            && *overscan <= 64 => {}
                    (Some(_), Some(_), Some(_)) => {
                        return Err("ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
                    }
                    _ => {
                        return Err("ForEach window configuration requires height, row_height, and overscan together".to_owned());
                    }
                }
            }
            if !bindings.contains(collection) {
                return Err(format!(
                    "{label} requires an app-level list `bind`, got `{collection}`"
                ));
            }
            if state_types.get(collection) != Some(&AmeType::ListRecord) {
                return Err(format!(
                    "{label} source `{collection}` must have type List<Record>"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("{label} source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("record `{record_name}` has no stable key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err(format!("{label} key `{key_field}` must be Int or String"));
            }
            if state_types.contains_key(item_name) {
                return Err(format!("{label} item name `{item_name}` shadows app state"));
            }
            let mut item_types = state_types.clone();
            item_types.insert(item_name.clone(), AmeType::ListRecord);
            for (field, ty) in fields {
                let path = format!("{item_name}.{field}");
                item_types.insert(path.clone(), *ty);
                super::parser::insert_record_path_types(&path, *ty, records, &mut item_types);
            }
            if let Widget::ForEach {
                filter: Some(filter),
                ..
            } = widget
                && check_expression(filter, &item_types)? != AmeType::Bool
            {
                return Err("ForEach where condition must be Bool".to_owned());
            }
            if let Widget::ForEach {
                sort_by: Some(sort_by),
                ..
            } = widget
            {
                let Some(sort_type) = fields.get(sort_by) else {
                    return Err(format!(
                        "record `{record_name}` has no sort field `{sort_by}`"
                    ));
                };
                if !matches!(
                    sort_type,
                    AmeType::Int | AmeType::Float | AmeType::Bool | AmeType::String
                ) {
                    return Err(format!("ForEach sort field `{sort_by}` must be scalar"));
                }
            }
            validate_widget(
                body,
                &item_types,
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
            disabled,
            loading,
            content,
            ..
        } => {
            validate_template(label, state_types)?;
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
            if let Some(content) = content {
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
        }
        Widget::FormField {
            error_binding,
            child,
            ..
        } => {
            if let Some(binding) = error_binding {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "FormField error",
                    state_types,
                    bindings,
                )?;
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
        Widget::TextField {
            binding,
            action,
            submit_action,
            invalid,
            placeholder,
            password: _,
            allow_reveal: _,
        } => {
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextField",
                state_types,
                bindings,
            )?;
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "TextField requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(submit_action) = submit_action
                && !actions.contains_key(submit_action)
            {
                return Err(format!(
                    "TextField refers to unknown submit action `{submit_action}`"
                ));
            }
            if let Some(invalid) = invalid
                && check_expression(invalid, state_types)? != AmeType::Bool
            {
                return Err("TextField invalid expression must have type Bool".to_owned());
            }
        }
        Widget::TextArea {
            binding,
            action,
            submit_action,
            height,
            placeholder,
        } => {
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextArea",
                state_types,
                bindings,
            )?;
            if *height == 0 || *height > 16_384 {
                return Err("TextArea height must be between 1 and 16384 logical pixels".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "TextArea requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(submit_action) = submit_action
                && !actions.contains_key(submit_action)
            {
                return Err(format!(
                    "TextArea refers to unknown submit action `{submit_action}`"
                ));
            }
        }
        Widget::Checkbox {
            label,
            binding,
            mixed,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Bool, "Checkbox", state_types, bindings)?;
            validate_template(label, state_types)?;
            if let Some(expression) = mixed
                && check_expression(expression, state_types)? != AmeType::Bool
            {
                return Err("Checkbox `mixed` expression must be Bool".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "Checkbox requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Bool, host_action_types)?;
            }
        }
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
                // Rating is rendered as ordinary star buttons whose established
                // action payload is text; only the implicit binding bridge parses
                // that payload back into the Int state value.
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
        }
    }
    Ok(())
}

pub(super) fn is_implicit_binding_action(action: &str) -> bool {
    action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
}

pub(super) fn register_host_action_type(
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
