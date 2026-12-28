//! Explicit state machine for the button pointer-press lifecycle (REQ-384 phase 1).
//!
//! Three distinct event sources — pointer down/move/up, keyboard press/release,
//! and cancel — all feed one `step()` so the harness and the native window observe
//! identical transitions from a keyed, pure state transition function.
//!
//! Transitions:
//! - `Idle ─PointerDown→ Pointer { target }` — pointer held on a button.
//! - `Idle ─KeyboardDown→ Keyboard { target }` — focus + Space/Enter held.
//! - `Pointer ─PointerUp(inside target)→ Idle` — release activates the button.
//! - `Pointer ─PointerUp(elsewhere/cancel)→ Idle` — press cancels.
//! - `Keyboard ─KeyboardUp→ Idle` — release activates.
//!
//! Any other event in a given state is a no-op.
//!
//! The machine is self-contained — it does not know about hover, bounds or
//! actions. Hit testing and activation dispatch stay with the callers, which
//! only consume the `PressTransition` effects.

use crate::view::NodePath;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum PressState {
    #[default]
    Idle,
    Pointer {
        target: NodePath,
    },
    Keyboard {
        target: NodePath,
    },
}

impl PressState {
    pub(crate) fn pointer_target(&self) -> Option<&NodePath> {
        match self {
            PressState::Pointer { target } => Some(target),
            _ => None,
        }
    }

    pub(crate) fn keyboard_target(&self) -> Option<&NodePath> {
        match self {
            PressState::Keyboard { target } => Some(target),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PressEvent {
    PointerDown(NodePath),
    /// `inside` is the node under the pointer at release time, if any.
    PointerUp(Option<NodePath>),
    PointerCancel,
    KeyboardDown(NodePath),
    KeyboardUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PressTransition {
    None,
    Pressed(NodePath),
    Activated(NodePath),
    Cancelled(NodePath),
}

pub(crate) fn step(state: &mut PressState, event: PressEvent) -> PressTransition {
    match event {
        PressEvent::PointerDown(target) => {
            if !matches!(state, PressState::Idle) {
                return PressTransition::None;
            }
            *state = PressState::Pointer {
                target: target.clone(),
            };
            PressTransition::Pressed(target)
        }
        PressEvent::PointerUp(inside) => match std::mem::take(state) {
            PressState::Pointer { target } => {
                if inside.as_ref().is_some_and(|current| current == &target) {
                    PressTransition::Activated(target)
                } else {
                    PressTransition::Cancelled(target)
                }
            }
            other => {
                *state = other;
                PressTransition::None
            }
        },
        PressEvent::PointerCancel => match std::mem::take(state) {
            PressState::Pointer { target } => PressTransition::Cancelled(target),
            other => {
                *state = other;
                PressTransition::None
            }
        },
        PressEvent::KeyboardDown(target) => {
            if !matches!(state, PressState::Idle) {
                return PressTransition::None;
            }
            *state = PressState::Keyboard {
                target: target.clone(),
            };
            PressTransition::Pressed(target)
        }
        PressEvent::KeyboardUp => match std::mem::take(state) {
            PressState::Keyboard { target } => PressTransition::Activated(target),
            other => {
                *state = other;
                PressTransition::None
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_down_events_are_no_ops_while_pressed() {
        let first = NodePath::root();
        let second = NodePath::root().child(0);
        let mut state = PressState::default();
        assert!(matches!(
            step(&mut state, PressEvent::PointerDown(first.clone())),
            PressTransition::Pressed(_)
        ));
        assert_eq!(
            step(&mut state, PressEvent::PointerDown(second.clone())),
            PressTransition::None
        );
        assert_eq!(state.pointer_target(), Some(&first));
        assert_eq!(
            step(&mut state, PressEvent::KeyboardDown(second.clone())),
            PressTransition::None
        );
        assert_eq!(state.pointer_target(), Some(&first));

        let mut state = PressState::default();
        assert!(matches!(
            step(&mut state, PressEvent::KeyboardDown(first.clone())),
            PressTransition::Pressed(_)
        ));
        assert_eq!(
            step(&mut state, PressEvent::KeyboardDown(second)),
            PressTransition::None
        );
        assert_eq!(state.keyboard_target(), Some(&first));
    }
}
