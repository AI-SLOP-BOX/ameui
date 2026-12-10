use super::*;

pub(super) fn lower_timeline(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::DatePicker { binding, action } => {
            let Some(Value::String(date)) = states.get(binding) else {
                return Err(format!("DatePicker binding `{binding}` must be String"));
            };
            if crate::view::parse_iso_date(date).is_none() {
                return Err(format!(
                    "DatePicker binding `{binding}` must use a valid YYYY-MM-DD date"
                ));
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            View::DatePicker(
                crate::view::DatePickerView::new(date.clone())
                    .action_id(resolve_action_id(states, &action)),
            )
        }
        Widget::Accordion {
            header,
            expanded,
            body,
        } => {
            let expanded = match expanded {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Accordion expanded must be Bool".to_owned()),
                },
                None => false,
            };
            View::Accordion(
                crate::view::AccordionView::new(
                    render_template(header, states)?,
                    lower_widget(body, states, components, component_stack)?,
                )
                .expanded(expanded),
            )
        }
        Widget::Pagination {
            page,
            total_pages,
            action,
        } => {
            let read_page = |name: &str| -> Result<i64, String> {
                match states.get(name) {
                    Some(Value::Int(value)) => Ok(*value),
                    _ => Err(format!("Pagination binding `{name}` must be Int")),
                }
            };
            let current = read_page(page)?;
            let total = read_page(total_pages)?;
            if current < 1 || current > total.max(1) || total < 1 {
                return Err(format!(
                    "Pagination page {current} must be within 1..={}",
                    total.max(1)
                ));
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{page}"));
            View::Pagination(
                crate::view::PaginationView::new(current, total.max(1))
                    .action_id(resolve_action_id(states, &action)),
            )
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
            action,
            keyframe_action,
            interaction_actions,
        } => {
            let Some(playhead) = numeric_value(states.get(binding)) else {
                return Err(format!("Timeline binding `{binding}` must be Float or Int"));
            };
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
            let zoom = match zoom {
                Some(zoom) => {
                    if !zoom.is_finite() || !(0.1..=20_000.0).contains(zoom) {
                        return Err(format!(
                            "Timeline zoom must be within 0.1..=20000 px/s, got {zoom}"
                        ));
                    }
                    Some(*zoom as f32)
                }
                None => None,
            };
            let offset_val = match offset {
                Some(name) => match states.get(name) {
                    Some(Value::Float(offset_f)) => {
                        if !offset_f.is_finite() || *offset_f < 0.0 {
                            return Err(format!(
                                "Timeline offset must be finite and >= 0, got {offset_f}"
                            ));
                        }
                        Some(*offset_f)
                    }
                    Some(Value::Optional(None)) => None,
                    Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                        Value::Float(offset_f) => {
                            if !offset_f.is_finite() || *offset_f < 0.0 {
                                return Err(format!(
                                    "Timeline offset must be finite and >= 0, got {offset_f}"
                                ));
                            }
                            Some(*offset_f)
                        }
                        other => {
                            return Err(format!(
                                "Timeline offset binding `{name}` must contain Float, got {other:?}"
                            ));
                        }
                    },
                    Some(other) => {
                        return Err(format!(
                            "Timeline offset binding `{name}` must be Float or Optional<Float>, got {other:?}"
                        ));
                    }
                    None => None,
                },
                None => None,
            };
            let timeline_markers = match markers {
                Some(name) => {
                    let Some(Value::List(items)) = states.get(name) else {
                        return Err(format!(
                            "Timeline markers source `{name}` is not a List<Record> binding"
                        ));
                    };
                    let mut resolved = Vec::with_capacity(items.len().min(1024));
                    for item in items {
                        let Value::Record(fields) = item else {
                            return Err(format!(
                                "Timeline markers source `{name}` contains a non-record item"
                            ));
                        };
                        let time = match fields.get("time") {
                            Some(Value::Int(value)) => *value as f64,
                            Some(Value::Float(value)) if value.is_finite() => *value,
                            other => {
                                return Err(format!(
                                    "Timeline marker time must be a finite number, got {other:?}"
                                ));
                            }
                        };
                        if !(0.0..=*duration).contains(&time) {
                            return Err(format!(
                                "Timeline marker time {time} must stay within 0..={duration}"
                            ));
                        }
                        let Some(Value::String(label)) = fields.get("label") else {
                            return Err(format!(
                                "Timeline marker label must be a String, got {:?}",
                                fields.get("label")
                            ));
                        };
                        if label.trim().is_empty() || label.chars().count() > 256 {
                            return Err(
                                "Timeline marker labels must contain 1–256 characters".to_owned()
                            );
                        }
                        let mut marker = crate::view::TimelineMarker::new(time, label.clone());
                        if let Some(end_val) = fields.get("end").or_else(|| fields.get("end_time"))
                        {
                            let end_t = match end_val {
                                Value::Int(value) => *value as f64,
                                Value::Float(value) if value.is_finite() => *value,
                                Value::Optional(None) => time,
                                other => {
                                    return Err(format!(
                                        "Timeline marker end must be a finite number, got {other:?}"
                                    ));
                                }
                            };
                            if end_t < time || end_t > *duration {
                                return Err(format!(
                                    "Timeline marker end {end_t} must stay within {time}..={duration}"
                                ));
                            }
                            if !matches!(end_val, Value::Optional(None)) {
                                marker = marker.with_end(end_t);
                            }
                        }
                        if let Some(Value::String(color)) = fields.get("color")
                            && !color.trim().is_empty()
                        {
                            marker = marker.with_color(color.clone());
                        }
                        resolved.push(marker);
                    }
                    resolved
                }
                None => Vec::new(),
            };
            let read_region = |start: &Option<String>,
                               end: &Option<String>|
             -> Result<Option<(f64, f64)>, String> {
                let read_bound = |name: &Option<String>| -> Result<Option<f64>, String> {
                    let Some(name) = name else { return Ok(None) };
                    match states.get(name) {
                        Some(Value::Float(value)) if value.is_finite() => Ok(Some(*value)),
                        Some(Value::Int(value)) if *value >= 0 => Ok(Some(*value as f64)),
                        Some(Value::Optional(None)) => Ok(None),
                        Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                            Value::Float(value) if value.is_finite() => Ok(Some(*value)),
                            Value::Int(value) if *value >= 0 => Ok(Some(*value as f64)),
                            _ => Err(format!(
                                "Timeline region bound `{name:?}` must be a finite number, got {boxed:?}"
                            )),
                        },
                        other => Err(format!(
                            "Timeline region bound `{name:?}` must be a finite number or an Optional number, got {other:?}"
                        )),
                    }
                };
                match (read_bound(start)?, read_bound(end)?) {
                    (Some(start), Some(end)) if start.is_finite() && end.is_finite() => {
                        let (lo, hi) = (start.min(end), start.max(end));
                        if lo < 0.0 || hi > *duration {
                            return Err(format!(
                                "Timeline region {lo}..{hi} must stay within 0..={duration}"
                            ));
                        }
                        Ok(Some((lo, hi)))
                    }
                    _ => Ok(None),
                }
            };
            let loop_region = read_region(loop_start, loop_end)?;
            let selection = read_region(selection_start, selection_end)?;
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            let mut timeline_view = crate::view::TimelineView::new(
                if playhead.is_finite() { playhead } else { 0.0 },
                *duration,
                height.unwrap_or(96),
            )
            .ruler_height(ruler_height.unwrap_or(crate::view::DEFAULT_TIMELINE_RULER_HEIGHT))
            .zoom_if(zoom)
            .offset_if(offset_val)
            .markers(timeline_markers)
            .loop_region_if(loop_region)
            .selection_if(selection)
            .action_id(resolve_action_id(
                states,
                keyframe_action.as_deref().unwrap_or(action.as_str()),
            ));
            timeline_view.interaction_actions = interaction_actions
                .iter()
                .map(|(interaction, action)| {
                    (*interaction, resolve_action_id(states, action).into_owned())
                })
                .collect();

            if let Some(indent) = header_indent {
                timeline_view = timeline_view.header_indent(*indent);
            }
            if let Some(bpm_val) = bpm {
                if let Some((num, denom)) = time_signature {
                    timeline_view = timeline_view.time_signature(*bpm_val, *num, *denom);
                } else {
                    timeline_view = timeline_view.beats(*bpm_val);
                }
            }
            if let Some((num, denom)) = beats_domain {
                timeline_view = timeline_view.beats_domain(*num, *denom);
            }
            View::Timeline(timeline_view)
        }

        _ => return Ok(None),
    };
    Ok(Some(view))
}
