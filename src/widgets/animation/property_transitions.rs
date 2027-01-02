//! Renderer wiring for reusable design tokens and general property transitions.
//!
//! Tokens are resolved onto the [`Theme`] at the start of every live draw, so
//! widget paint paths keep reading ordinary theme fields while token updates
//! flow into the next frame. Property transitions are keyed by
//! `(NodePath, TransitionProperty)` and sampled from the renderer's animation
//! clock; an active transition keeps the renderer animating and blocks scene
//! cache reuse for its subtree so paint output is never stale.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::design_tokens::{PropertyTransitionState, PropertyValue, TokenSet, TransitionProperty};
use crate::transition::Ease;

#[derive(Clone, Copy, Debug)]
pub(crate) struct PropertyTransitionSlot {
    pub(crate) state: PropertyTransitionState,
    pub(crate) started: Instant,
    pub(crate) settled_notified: bool,
}

impl WidgetRenderer {
    /// Install (or clear) the shared design-token set resolved before paint.
    ///
    /// The renderer holds the same `Rc<RefCell<TokenSet>>` as the host, so a
    /// later mutation is observed on the next draw and invalidates the cached
    /// scene because the resolved theme changes.
    pub fn set_design_tokens(&mut self, tokens: Option<Rc<RefCell<TokenSet>>>) {
        let same = match (&self.design_tokens, &tokens) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.design_tokens = tokens;
        self.invalidate_paint_cache();
    }

    /// Resolve design tokens onto a base theme for the next paint pass.
    ///
    /// Precedence is local token > inherited parent token > base [`Theme`]
    /// field. An app theme override therefore wins for every field the token
    /// set does not bind.
    pub fn resolve_design_theme(&self, theme: &Theme) -> Theme {
        match &self.design_tokens {
            Some(tokens) => tokens.borrow().apply_to_theme(theme),
            None => *theme,
        }
    }

    /// Start or retarget a paint-property transition for one node.
    ///
    /// `from` seeds a fresh transition; when a transition for this node and
    /// property is already running, its currently sampled value becomes the
    /// new start so interruptions and reversals stay continuous. A target
    /// whose kind does not match `property` is ignored.
    pub fn transition_property(
        &mut self,
        identity: &crate::view::NodePath,
        property: TransitionProperty,
        from: PropertyValue,
        to: PropertyValue,
        duration_ms: u64,
        ease: Ease,
    ) {
        if from.kind() != property.expected_kind() || to.kind() != property.expected_kind() {
            return;
        }
        let now = self.animation_now();
        let key = (identity.clone(), property);
        if self.reduced_motion {
            self.property_transitions.insert(
                key,
                PropertyTransitionSlot {
                    state: PropertyTransitionState::new(to, to, 0, ease, 0),
                    started: now,
                    settled_notified: true,
                },
            );
            self.invalidate_paint_cache();
            return;
        }
        if let Some(slot) = self.property_transitions.get_mut(&key) {
            let elapsed = elapsed_ms(now, slot.started);
            let current = slot.state.sample_at(elapsed);
            slot.state = PropertyTransitionState::new(current, to, duration_ms, ease, 0);
            slot.started = now;
            slot.settled_notified = false;
        } else {
            self.property_transitions.insert(
                key,
                PropertyTransitionSlot {
                    state: PropertyTransitionState::new(from, to, duration_ms, ease, 0),
                    started: now,
                    settled_notified: false,
                },
            );
        }
        self.invalidate_paint_cache();
    }

    /// One-shot cache invalidation the first frame a transition completes, so
    /// the final interpolated value replaces any mid-flight cached scene.
    pub(crate) fn sync_property_transition_completion(&mut self) {
        let now = self.animation_now();
        let mut any_settled = false;
        for slot in self.property_transitions.values_mut() {
            let complete = slot.state.is_complete(elapsed_ms(now, slot.started));
            if complete && !slot.settled_notified {
                slot.settled_notified = true;
                any_settled = true;
            }
        }
        if any_settled {
            self.invalidate_paint_cache();
        }
    }

    /// Sample the current value of a rendered property transition.
    pub(crate) fn sample_property_transition(
        &mut self,
        identity: &crate::view::NodePath,
        property: TransitionProperty,
    ) -> Option<PropertyValue> {
        let now = self.animation_now();
        let slot = self
            .property_transitions
            .get_mut(&(identity.clone(), property))?;
        let value = slot.state.sample_at(elapsed_ms(now, slot.started));
        (value.kind() == property.expected_kind()).then_some(value)
    }

    /// Whether any retargetable property transition is still in flight.
    pub(crate) fn property_transitions_active(&self) -> bool {
        let now = self.animation_now();
        self.property_transitions
            .values()
            .any(|slot| !slot.state.is_complete(elapsed_ms(now, slot.started)))
    }

    /// Whether a node's cached scene must be rebuilt because a property
    /// transition is active on that node or an ancestor/descendant of it.
    pub(crate) fn property_transition_blocks_cache(
        &self,
        identity: &crate::view::NodePath,
    ) -> bool {
        let now = self.animation_now();
        self.property_transitions.iter().any(|((path, _), slot)| {
            !slot.state.is_complete(elapsed_ms(now, slot.started))
                && (path.is_ancestor_of(identity) || identity.is_ancestor_of(path))
        })
    }
}

fn elapsed_ms(now: Instant, started: Instant) -> u64 {
    u64::try_from(now.saturating_duration_since(started).as_millis()).unwrap_or(u64::MAX)
}
