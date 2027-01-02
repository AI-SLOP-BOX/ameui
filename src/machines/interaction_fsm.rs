//! Unified interaction event dispatch (REQ-384 phase 3).
//!
//! `step` routes one event to the relevant explicit state machine and returns
//! an [`Effects`] value describing what the caller must do next. Keeping the
//! effects explicit makes the previously scattered redraw/action decisions
//! testable headlessly.

use crate::drag_machine::DragMachine;
use crate::exit_retention_machine::ExitRetentionMachine;
use crate::hover_machine::HoverMachine;
use crate::ime_composition_machine::ImeCompositionMachine;
use crate::press_machine::{PressEvent, PressState};
use crate::selection_machine::SelectionMachine;
use crate::view::{NodePath, ViewId};

/// One interaction event routed to the machines.
#[allow(dead_code)] // dispatch_event is available for gradual adoption
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum InteractionEvent {
    PointerDown(NodePath),
    PointerUp(Option<NodePath>),
    PointerCancel,
    PointerMove { x: f64, y: f64 },
    KeyboardDown(NodePath),
    KeyboardUp,
    ImePreedit { text: String, cursor: usize },
    ImeCommit { text: String },
    SelectionBegin { x: f64, y: f64 },
    SelectionMove { x: f64, y: f64 },
    SelectionRelease { x: f64, y: f64 },
}

/// Work requested by the machines after one event.
#[allow(dead_code)] // dispatch_event is available for gradual adoption
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Effects {
    /// The view tree must be repainted.
    pub(crate) redraw: bool,
    /// A committed drag payload (source id, action id, payload).
    pub(crate) drag_release: Option<(ViewId, String, String)>,
    /// A committed IME composition string.
    pub(crate) ime_commit: Option<String>,
}

/// Bundle of machines owned by the renderer.
pub(crate) struct InteractionMachines {
    pub(crate) press: PressState,
    pub(crate) hover: HoverMachine,
    pub(crate) drag: DragMachine,
    pub(crate) selection: SelectionMachine,
    pub(crate) ime: ImeCompositionMachine,
    pub(crate) exit_retention: ExitRetentionMachine,
}

impl Default for InteractionMachines {
    fn default() -> Self {
        Self {
            press: PressState::default(),
            hover: HoverMachine::default(),
            drag: DragMachine::Idle,
            selection: SelectionMachine::default(),
            ime: ImeCompositionMachine::default(),
            exit_retention: ExitRetentionMachine::default(),
        }
    }
}

/// Route `event` to the relevant machine and collect its effects.
fn press_changed(state: &mut PressState, event: PressEvent) -> bool {
    !matches!(
        crate::press_machine::step(state, event),
        crate::press_machine::PressTransition::None
    )
}

pub(crate) fn step(machines: &mut InteractionMachines, event: InteractionEvent) -> Effects {
    let mut effects = Effects::default();
    match event {
        InteractionEvent::PointerDown(path) => {
            let changed = press_changed(&mut machines.press, PressEvent::PointerDown(path));
            effects.redraw = changed;
        }
        InteractionEvent::PointerUp(path) => {
            let changed = press_changed(&mut machines.press, PressEvent::PointerUp(path));
            effects.redraw = changed;
        }
        InteractionEvent::PointerCancel => {
            effects.redraw = press_changed(&mut machines.press, PressEvent::PointerCancel);
            effects.redraw |= machines.drag.cancel();
            effects.redraw |= machines.selection.abort();
            effects.redraw |= machines.ime.cancel();
            effects.redraw |= machines.hover.clear();
        }
        InteractionEvent::KeyboardDown(path) => {
            effects.redraw = press_changed(&mut machines.press, PressEvent::KeyboardDown(path));
        }
        InteractionEvent::KeyboardUp => {
            effects.redraw = press_changed(&mut machines.press, PressEvent::KeyboardUp);
        }
        InteractionEvent::PointerMove { x, y } => {
            effects.redraw = machines.hover.step(None, crate::wasm_time::Instant::now());
            effects.drag_release = machines.drag.update(x, y);
            effects.redraw |= effects.drag_release.is_some();
        }
        InteractionEvent::SelectionBegin { x, y } => {
            effects.redraw = machines.selection.begin_at([x, y]);
        }
        InteractionEvent::SelectionMove { x, y } => {
            if machines.selection.is_active() {
                machines.selection.extend([x, y]);
                effects.redraw = true;
            } else {
                effects.redraw = machines.selection.move_to([x, y]).is_some();
            }
        }
        InteractionEvent::SelectionRelease { x, y } => {
            effects.redraw = machines.selection.release([x, y]).is_some();
        }
        InteractionEvent::ImePreedit { text, cursor } => {
            effects.redraw = machines.ime.update_preedit(text, cursor);
        }
        InteractionEvent::ImeCommit { text } => {
            effects.ime_commit = machines.ime.commit(&text);
            effects.redraw = effects.ime_commit.is_some();
            machines.ime.finish();
        }
    }
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> NodePath {
        NodePath::default().child_key(crate::view::StableKey::from(name))
    }

    #[test]
    fn pointer_press_events_route_to_press_machine() {
        let mut machines = InteractionMachines::default();
        let e = step(&mut machines, InteractionEvent::PointerDown(path("btn")));
        assert!(e.redraw);
        let e = step(
            &mut machines,
            InteractionEvent::PointerUp(Some(path("btn"))),
        );
        assert!(e.redraw);
        assert!(e.drag_release.is_none());
    }

    #[test]
    fn ime_preedit_and_commit_produce_explicit_effects() {
        let mut machines = InteractionMachines::default();
        let e = step(
            &mut machines,
            InteractionEvent::ImePreedit {
                text: "予定".to_owned(),
                cursor: 2,
            },
        );
        assert!(e.redraw);
        assert!(e.ime_commit.is_none());
        let e = step(
            &mut machines,
            InteractionEvent::ImeCommit {
                text: String::new(),
            },
        );
        assert_eq!(e.ime_commit, Some("予定".to_owned()));
        assert!(e.redraw);
    }

    #[test]
    fn focus_loss_cancels_active_ime_preedit_without_commit() {
        let mut machines = InteractionMachines::default();
        let e = step(
            &mut machines,
            InteractionEvent::ImePreedit {
                text: "変換中".to_owned(),
                cursor: 9,
            },
        );
        assert!(e.redraw);
        assert!(machines.ime.is_composing());

        // Focus loss arrives as PointerCancel; it discards the preedit and
        // must not produce a commit effect.
        let e = step(&mut machines, InteractionEvent::PointerCancel);
        assert!(e.redraw);
        assert!(e.ime_commit.is_none());
        assert!(!machines.ime.is_composing());

        // An Escape/Enter commit after focus loss only commits explicit text.
        let e = step(
            &mut machines,
            InteractionEvent::ImeCommit {
                text: String::new(),
            },
        );
        assert!(e.ime_commit.is_none());
        assert!(!e.redraw);
    }

    #[test]
    fn pointer_cancel_aborts_drag_and_requests_redraw() {
        let mut machines = InteractionMachines::default();
        // Activate the drag by crossing the 5px threshold.
        machines.drag.begin(crate::drag_machine::DragStartSpec {
            source_id: ViewId(1),
            action_id: "move".to_owned(),
            payload: "payload".to_owned(),
            source_width: 10.0,
            source_height: 10.0,
            x: 0.0,
            y: 0.0,
        });
        let e = step(
            &mut machines,
            InteractionEvent::PointerMove { x: 10.0, y: 0.0 },
        );
        assert!(e.drag_release.is_some());
        let e = step(&mut machines, InteractionEvent::PointerCancel);
        assert!(e.redraw || e.drag_release.is_some());
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn selection_events_route_to_selection_machine() {
        let mut machines = InteractionMachines::default();
        let e = step(
            &mut machines,
            InteractionEvent::SelectionBegin { x: 0.0, y: 0.0 },
        );
        assert!(e.redraw);
        let e = step(
            &mut machines,
            InteractionEvent::SelectionMove { x: 10.0, y: 0.0 },
        );
        assert!(e.redraw);
        let e = step(
            &mut machines,
            InteractionEvent::SelectionRelease { x: 10.0, y: 0.0 },
        );
        assert!(e.redraw);
    }
}
