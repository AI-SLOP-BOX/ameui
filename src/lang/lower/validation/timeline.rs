// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

pub(super) fn validate_timeline(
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
            interaction_actions,
            ..
        } => {
            use crate::view::TimelineInteraction::*;
            for (interaction, action) in interaction_actions {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!("Timeline refers to unknown action `{action}`"));
                }
                if host_actions.contains(action)
                    || state_types.get(action) == Some(&AmeType::Action)
                {
                    let value_type = match interaction {
                        Scrub | MarkerAdd | MarkerDelete => AmeType::Float,
                        Navigate | MarkerMove | MarkerRangeChange | LoopChange
                        | SelectionChange => AmeType::String,
                    };
                    register_host_action_type(
                        action,
                        value_type,
                        "Timeline",
                        host_action_types,
                        state_types,
                        component_stack,
                    )?;
                }
            }
            match state_types.get(binding) {
                Some(AmeType::Float | AmeType::Int) => {}
                Some(other) => {
                    return Err(format!(
                        "Timeline binding `{binding}` must be Float or Int, got {other:?}"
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

        _ => return Ok(false),
    }
    Ok(true)
}
