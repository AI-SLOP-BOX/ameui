//! REQ-461 — focus-scope-specific two-stroke key sequences.
//!
//! A chord such as `Cmd+K` → `Cmd+S` is a registered pair of *strokes* plus a
//! bound action, active only in a particular focus scope and only while the
//! gap between the two strokes stays inside a timeout window.
//!
//! This module is the pure, deterministic core: it knows about strokes,
//! scopes, actions and an explicit `Instant` clock, but it never reads the OS
//! clock, never touches widgets and never dispatches events. That keeps the
//! timeout / scope / cancellation rules headless-testable with synthetic
//! instants (no sleeps, no wall-clock flakiness).
//!
//! A binding registered for the currently focused scope wins over a `Global`
//! binding with the same strokes; within one specificity the first registered
//! rule wins. Runtime state is fed from the key dispatcher in `event_keys.rs`;
//! a completed sequence is reported back as a `ViewId(KEY_SEQUENCE_TARGET)`
//! `ActionInvoked` event whose `action_id` is the bound action string.

use crate::wasm_time::Instant;
use std::time::Duration;

use crate::event::{KeyModifiers, Shortcut};

/// Default maximum gap between the two strokes of a sequence.
pub(crate) const DEFAULT_SEQUENCE_TIMEOUT: Duration = Duration::from_millis(800);

/// Reserved `ActionInvoked` target for framework-level key-sequence actions.
///
/// Chosen outside the normal view-id allocation range so it cannot collide
/// with a real view node. Hosts can distinguish a sequence action by checking
/// `target == ViewId(KEY_SEQUENCE_TARGET)`.
pub(crate) const KEY_SEQUENCE_TARGET: u64 = u64::MAX - 15;

/// Focus scope in which a key-sequence binding is active.
///
/// `Global` bindings are active in every scope; every other variant is active
/// only while that part of the UI owns keyboard focus. A scope change between
/// the two strokes cancels the half-entered sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SequenceScope {
    Global,
    Text,
    Palette,
    Selection,
    Canvas,
}

impl SequenceScope {
    /// True when a rule registered for `self` is active in `current`.
    pub(crate) fn active_in(self, current: Self) -> bool {
        self == Self::Global || self == current
    }
}

/// One registered two-stroke binding.
#[derive(Debug, Clone, PartialEq)]
struct SequenceRule<A> {
    first: Shortcut,
    second: Shortcut,
    scope: SequenceScope,
    action: A,
}

/// A half-entered sequence: its first stroke, the scope it started in and the
/// instant it started. Matching is a single value, never a set, so there is no
/// hash-order dependence.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    first: Shortcut,
    scope: SequenceScope,
    started: Instant,
}

/// Pure matcher for two-stroke, scope-filtered, time-bounded shortcuts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeySequenceMatcher<A> {
    rules: Vec<SequenceRule<A>>,
    pending: Option<Pending>,
    timeout: Duration,
}

impl<A> Default for KeySequenceMatcher<A> {
    fn default() -> Self {
        Self::with_timeout(DEFAULT_SEQUENCE_TIMEOUT)
    }
}

impl<A> KeySequenceMatcher<A> {
    /// Creates an empty matcher with the given timeout window.
    pub(crate) fn with_timeout(timeout: Duration) -> Self {
        Self {
            rules: Vec::new(),
            pending: None,
            timeout,
        }
    }

    /// Number of registered bindings.
    #[allow(dead_code)] // host-facing matcher API
    pub(crate) fn len(&self) -> usize {
        self.rules.len()
    }

    /// The stroke awaiting its second half, together with the scope it started
    /// in and its start instant.
    #[allow(dead_code)] // host-facing matcher API
    pub(crate) fn pending(&self) -> Option<(&Shortcut, SequenceScope, Instant)> {
        self.pending
            .as_ref()
            .map(|p| (&p.first, p.scope, p.started))
    }

    /// Drops any half-entered sequence without firing an action.
    pub(crate) fn reset(&mut self) {
        self.pending = None;
    }

    /// Drops the pending sequence when its timeout window has elapsed.
    /// Returns `true` when something expired.
    ///
    /// The dispatcher calls this on every fresh key press (so a stale sequence
    /// cannot be completed by an unrelated key) and the window layer calls it
    /// on redraw ticks so expiry does not depend on further input.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let expired = self
            .pending
            .as_ref()
            .is_some_and(|p| Self::is_expired(p.started, now, self.timeout));
        if expired {
            self.pending = None;
        }
        expired
    }

    /// True when `stroke` is the first stroke of at least one binding active in
    /// `scope`. The dispatcher uses this to consume a first stroke so it is not
    /// also handled as a plain single-key shortcut.
    pub(crate) fn begins_sequence(&self, stroke: &Shortcut, scope: SequenceScope) -> bool {
        self.rules
            .iter()
            .any(|r| stroke_matches(&r.first, stroke) && r.scope.active_in(scope))
    }

    fn is_expired(started: Instant, now: Instant, timeout: Duration) -> bool {
        // `checked_duration_since` keeps a backwards-moving synthetic clock
        // from panicking; such a clock simply means "not expired yet".
        now.checked_duration_since(started)
            .is_some_and(|elapsed| elapsed > timeout)
    }
}

impl<A: Clone> KeySequenceMatcher<A> {
    /// Registers `first` → `second` → `action` for `scope`.
    ///
    /// Returns `false` (and keeps the first action) when an identical
    /// `(first, second, scope)` triple is already registered, so matching stays
    /// deterministic regardless of registration order.
    #[allow(dead_code)] // host-facing matcher API
    pub(crate) fn register(
        &mut self,
        first: Shortcut,
        second: Shortcut,
        scope: SequenceScope,
        action: A,
    ) -> bool {
        if self.rules.iter().any(|r| {
            stroke_matches(&r.first, &first)
                && stroke_matches(&r.second, &second)
                && r.scope == scope
        }) {
            return false;
        }
        self.rules.push(SequenceRule {
            first,
            second,
            scope,
            action,
        });
        true
    }

    /// Feeds one stroke observed in `scope` at time `now`.
    ///
    /// Returns the bound action only when a still-live pending first stroke is
    /// followed by its registered second stroke in the same scope. A stroke in
    /// a different scope, a wrong second key, or an expired window all cancel
    /// the pending sequence without firing.
    pub(crate) fn feed(
        &mut self,
        stroke: &Shortcut,
        scope: SequenceScope,
        now: Instant,
    ) -> Option<A> {
        // Expire first so a late second stroke can never complete the chord.
        self.expire(now);

        let Some(first) = self.pending.take() else {
            if self.begins_sequence(stroke, scope) {
                self.pending = Some(Pending {
                    first: stroke.clone(),
                    scope,
                    started: now,
                });
            }
            return None;
        };

        // A focus-scope change between strokes invalidates the chord. The
        // current stroke may still arm a fresh sequence in the new scope.
        if first.scope != scope {
            if self.begins_sequence(stroke, scope) {
                self.pending = Some(Pending {
                    first: stroke.clone(),
                    scope,
                    started: now,
                });
            }
            return None;
        }

        // A scope-specific binding takes precedence over a `Global` one so a
        // focus owner can override the global chord with its own action. Within
        // the same specificity the first registered rule still wins.
        let rule = self
            .rules
            .iter()
            .find(|r| {
                stroke_matches(&r.first, &first.first)
                    && stroke_matches(&r.second, stroke)
                    && r.scope == scope
            })
            .or_else(|| {
                self.rules.iter().find(|r| {
                    stroke_matches(&r.first, &first.first)
                        && stroke_matches(&r.second, stroke)
                        && r.scope.active_in(scope)
                })
            });
        if let Some(rule) = rule {
            return Some(rule.action.clone());
        }

        // Wrong second key: cancel. If the key itself starts a sequence, arm
        // that new one instead (Cmd+K, Cmd+K, Cmd+S behaves sensibly).
        if self.begins_sequence(stroke, scope) {
            self.pending = Some(Pending {
                first: stroke.clone(),
                scope,
                started: now,
            });
        }
        None
    }
}

/// Convenience for building a stroke from the dispatcher's key/modifier pair.
pub(crate) fn stroke(key: &str, modifiers: KeyModifiers) -> Shortcut {
    Shortcut::new(key, modifiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(pattern: &str) -> Shortcut {
        Shortcut::parse(pattern).expect("valid shortcut pattern")
    }

    fn cmd_k() -> Shortcut {
        sc("Cmd+K")
    }

    fn cmd_s() -> Shortcut {
        sc("Cmd+S")
    }

    fn matcher() -> KeySequenceMatcher<&'static str> {
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_secs(10));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "save"));
        m
    }

    /// PIN (REQ-461 / completion): Cmd+K then Cmd+S fires exactly the bound
    /// action, and the matcher returns to idle so a lone second stroke cannot
    /// fire it twice.
    #[test]
    fn two_stroke_sequence_fires_bound_action() {
        let t = Instant::now();
        let mut m = matcher();

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert_eq!(m.pending().map(|(s, _, _)| s), Some(&cmd_k()));
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(50)
            ),
            Some("save")
        );
        assert_eq!(m.pending(), None, "firing consumes the pending stroke");
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(60)
            ),
            None
        );
    }

    /// PIN (REQ-461 / timeout): the second stroke only completes the sequence
    /// while it arrives inside the window. Past the window the chord is
    /// cancelled and a fresh first stroke is required.
    #[test]
    fn sequence_expires_when_second_stroke_arrives_too_late() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_millis(500));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        // Just inside the window fires.
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(500)
            ),
            Some("save")
        );

        // Now outside the window: no action, and the matcher is idle.
        assert_eq!(
            m.feed(&cmd_k(), SequenceScope::Global, t + Duration::from_secs(2)),
            None
        );
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_secs(2) + Duration::from_millis(600)
            ),
            None,
            "late second stroke must not fire"
        );
        assert_eq!(m.pending(), None);
    }

    /// PIN (REQ-461 / timeout boundary): completion exactly at the timeout is
    /// valid; one tick later it is not. This discriminates `>` from `>=`.
    #[test]
    fn timeout_boundary_is_inclusive() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_millis(100));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(101)
            ),
            None,
            "one millisecond past the window cancels"
        );

        assert_eq!(
            m.feed(&cmd_k(), SequenceScope::Global, t + Duration::from_secs(5)),
            None
        );
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_secs(5) + Duration::from_millis(100)
            ),
            Some("save"),
            "exactly at the window still completes"
        );
    }

    /// PIN (REQ-461 / cancellation): a wrong second key cancels the pending
    /// sequence, so the correct key arriving afterwards does nothing.
    #[test]
    fn wrong_second_key_cancels() {
        let t = Instant::now();
        let mut m = matcher();

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert_eq!(
            m.feed(
                &sc("Cmd+Q"),
                SequenceScope::Global,
                t + Duration::from_millis(10)
            ),
            None,
            "wrong key fires nothing"
        );
        assert_eq!(m.pending(), None, "wrong key clears pending");
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(20)
            ),
            None,
            "original second stroke is now stale"
        );
    }

    /// PIN (REQ-461 / scope filter): a binding registered for one focus scope
    /// never arms or fires in a different scope.
    #[test]
    fn scope_filter_blocks_binding_in_wrong_scope() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_secs(10));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Text, "save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Canvas, t), None);
        assert_eq!(m.pending(), None, "no pending stroke in the wrong scope");
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Canvas,
                t + Duration::from_millis(10)
            ),
            None
        );
    }

    /// PIN (REQ-461 / scope filter): changing focus between the two strokes
    /// cancels a half-entered sequence even though the keys are correct.
    #[test]
    fn scope_change_between_strokes_cancels() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_secs(10));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Text, "save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Text, t), None);
        assert_eq!(m.pending().map(|(_, s, _)| s), Some(SequenceScope::Text));
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Palette,
                t + Duration::from_millis(10)
            ),
            None,
            "focus moved away: chord cancelled"
        );
    }

    /// PIN (REQ-461 / scope filter): a `Global` binding works in every scope,
    /// including scopes that have their own separate bindings.
    #[test]
    fn global_binding_fires_in_any_scope() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_secs(10));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "save"));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Text, "text-save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Canvas, t), None);
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Canvas,
                t + Duration::from_millis(10)
            ),
            Some("save")
        );

        // In Text the specific binding wins over the global one.
        assert_eq!(
            m.feed(&cmd_k(), SequenceScope::Text, t + Duration::from_secs(1)),
            None
        );
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Text,
                t + Duration::from_secs(1) + Duration::from_millis(10)
            ),
            Some("text-save")
        );
    }

    /// PIN (REQ-461 / timeout without input): `expire` cancels a half-entered
    /// sequence on a timer tick, with no second key event required.
    #[test]
    fn expire_on_tick_cancels_pending() {
        let t = Instant::now();
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_millis(200));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "save"));

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert!(!m.expire(t + Duration::from_millis(199)));
        assert!(m.pending().is_some());
        assert!(m.expire(t + Duration::from_millis(250)));
        assert_eq!(m.pending(), None);
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(260)
            ),
            None
        );
    }

    /// PIN (REQ-461): a stroke that is itself a valid first stroke restarts the
    /// pending sequence instead of clearing it (`Cmd+K, Cmd+K, Cmd+S` fires).
    #[test]
    fn matching_first_stroke_restarts_pending() {
        let t = Instant::now();
        let mut m = matcher();

        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert_eq!(
            m.feed(
                &cmd_k(),
                SequenceScope::Global,
                t + Duration::from_millis(1)
            ),
            None
        );
        assert_eq!(m.pending().map(|(s, _, _)| s), Some(&cmd_k()));
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(2)
            ),
            Some("save")
        );
    }

    /// PIN (REQ-461): duplicate registrations keep the first action, so
    /// multi-rule matching is deterministic.
    #[test]
    fn duplicate_binding_keeps_first_action() {
        let mut m = KeySequenceMatcher::with_timeout(Duration::from_secs(10));
        assert!(m.register(cmd_k(), cmd_s(), SequenceScope::Global, "first"));
        assert!(!m.register(cmd_k(), cmd_s(), SequenceScope::Global, "second"));
        assert_eq!(m.len(), 1);

        let t = Instant::now();
        assert_eq!(m.feed(&cmd_k(), SequenceScope::Global, t), None);
        assert_eq!(
            m.feed(
                &cmd_s(),
                SequenceScope::Global,
                t + Duration::from_millis(1)
            ),
            Some("first")
        );
    }

    /// PIN (REQ-461): an unrelated stroke while idle arms nothing and fires
    /// nothing.
    #[test]
    fn unrelated_stroke_while_idle_is_ignored() {
        let t = Instant::now();
        let mut m = matcher();

        assert_eq!(m.feed(&sc("Cmd+Q"), SequenceScope::Global, t), None);
        assert_eq!(m.pending(), None);
        assert!(!m.begins_sequence(&sc("Cmd+Q"), SequenceScope::Global));
        assert!(m.begins_sequence(&cmd_k(), SequenceScope::Global));
    }
}

fn normalize_stroke_key(key: &str) -> &str {
    key.strip_prefix("Named(")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(key)
}

fn stroke_matches(rule: &Shortcut, input: &Shortcut) -> bool {
    rule.modifiers == input.modifiers
        && normalize_stroke_key(&rule.key).eq_ignore_ascii_case(normalize_stroke_key(&input.key))
}
