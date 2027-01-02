// Standalone interaction state machines grouped out of the crate root.
// Re-exported from `lib.rs` so existing `crate::<machine>` paths are unchanged.

pub(crate) mod drag_machine;
pub(crate) mod exit_retention_machine;
pub(crate) mod hover_machine;
pub(crate) mod ime_composition_machine;
pub(crate) mod interaction_fsm;
pub(crate) mod press_machine;
pub(crate) mod selection_machine;
