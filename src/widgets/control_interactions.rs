use super::*;

#[path = "control_interactions/knob_dispatch.rs"]
mod knob_dispatch;
#[path = "control_interactions/transform_dispatch.rs"]
mod transform_dispatch;
#[path = "control_interactions/picker_interactions.rs"]
mod picker_interactions;
#[path = "control_interactions/split_and_table_drag.rs"]
mod split_and_table_drag;
#[path = "control_interactions/part01.rs"]
mod part01;
#[path = "control_interactions/part02.rs"]
mod part02;

/// REQ-542: per-gesture state for a compact DragValue scrub box.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CompactScrubState {
    pub(crate) start_x: f64,
    pub(crate) alt: bool,
    pub(crate) changed: bool,
}
