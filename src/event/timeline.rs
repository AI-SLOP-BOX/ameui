use super::*;
use crate::view::{TimelineInteraction, ViewId, ViewKind, ViewTree};

pub(crate) enum TimelineInput {
    Scrub(f64),
    Navigate { zoom: f32, offset: f64 },
    MarkerAdd(f64),
    MarkerMove { index: usize, time: f64 },
    MarkerRangeChange { index: usize, start: f64, end: f64 },
    MarkerDelete(usize),
    LoopChange { start: f64, end: f64 },
    SelectionChange { start: f64, end: f64 },
}

pub(crate) fn timeline_action_invoked(
    tree: &ViewTree,
    target: ViewId,
    input: TimelineInput,
) -> Option<AmeEvent> {
    use TimelineInput::*;
    let ViewKind::Timeline {
        action_id,
        interaction_actions,
        duration,
        ..
    } = &tree.node(target)?.kind
    else {
        return None;
    };
    let interaction = match input {
        Scrub(_) => TimelineInteraction::Scrub,
        Navigate { .. } => TimelineInteraction::Navigate,
        MarkerAdd(_) => TimelineInteraction::MarkerAdd,
        MarkerMove { .. } => TimelineInteraction::MarkerMove,
        MarkerRangeChange { .. } => TimelineInteraction::MarkerRangeChange,
        MarkerDelete(_) => TimelineInteraction::MarkerDelete,
        LoopChange { .. } => TimelineInteraction::LoopChange,
        SelectionChange { .. } => TimelineInteraction::SelectionChange,
    };
    let (action_id, value) = match interaction_actions.get(&interaction) {
        Some(action_id) => {
            let value = match input {
                Scrub(time) | MarkerAdd(time) => ActionValue::Number(time),
                MarkerDelete(index) => ActionValue::Number(index as f64),
                Navigate { zoom, offset } => ActionValue::Text(
                    serde_json::json!({ "zoom": zoom, "offset": offset }).to_string(),
                ),
                MarkerMove { index, time } => ActionValue::Text(
                    serde_json::json!({ "index": index, "time": time }).to_string(),
                ),
                MarkerRangeChange { index, start, end } => ActionValue::Text(
                    serde_json::json!({ "index": index, "start": start, "end": end }).to_string(),
                ),
                LoopChange { start, end } | SelectionChange { start, end } => {
                    let (start, end) = (
                        start.min(end).clamp(0.0, *duration),
                        start.max(end).clamp(0.0, *duration),
                    );
                    ActionValue::Text(serde_json::json!({ "start": start, "end": end }).to_string())
                }
            };
            (action_id, value)
        }
        None => match input {
            Scrub(time) | MarkerMove { time, .. } => {
                (action_id.as_ref()?, ActionValue::Number(time))
            }
            _ => return None,
        },
    };
    Some(AmeEvent::ActionInvoked {
        target,
        action_id: action_id.clone(),
        value: Some(value),
    })
}
