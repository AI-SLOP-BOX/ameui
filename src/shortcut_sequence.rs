//! Two-stroke shortcut sequences (REQ-461).
//!
//! A chord such as `Cmd+K` followed by `Cmd+S` is modelled as a registered
//! pair of *strokes* plus an action. This module holds only the pure,
//! deterministic matcher: it knows nothing about key events or focus scope,
//! and its half-entered timeout is measured against caller-supplied instants,
//! so it is fully headless-testable.
//!
//! Behaviour of [`SequenceMatcher::feed`]:
//! - While idle, a stroke that is the `first` of some registered sequence
//!   becomes `pending`; any other stroke is ignored.
//! - While pending, a stroke matching that sequence's `second` fires the action
//!   and clears the pending state.
//! - A stroke that does not complete the pending sequence either *restarts*
//!   pending (when the stroke itself begins some registered sequence) or
//!   clears it (otherwise). This makes `Cmd+K, Cmd+K, Cmd+S` behave sensibly.
//! - After an action fires the matcher is idle again; strokes are never chained
//!   across two sequences.
//!
//! Determinism: rules are kept in registration order and the first registered
//! rule wins when several could match. The pending state is a single value, not
//! a set, so there is no hash-order dependence anywhere in the matcher.
//!
//! The matcher is fed from the live key path in `core/window/event_keys.rs`:
//! `AmeApplication::feed_key_sequences` routes every fresh, non-IME key press
//! to both this matcher and the scope-aware `key_sequence` sibling. A completed
//! chord is emitted as a reserved-target `ActionInvoked` event, distinguished
//! by [`SHORTCUT_SEQUENCE_TARGET`]. Bindings are installed with
//! `AmeApplication::register_shortcut_sequence`.
#![allow(dead_code)] // some introspection helpers are host-facing API only
//! The pending first stroke expires after [`DEFAULT_SEQUENCE_TIMEOUT`] (or the
//! host-configured timeout via `AmeApplication::set_shortcut_sequence_timeout`)
//! measured against caller-supplied instants; focus loss calls `reset()`.

use crate::wasm_time::Instant;
use std::time::Duration;

/// Default window in which the second stroke must arrive (#3185).
pub(crate) const DEFAULT_SEQUENCE_TIMEOUT: Duration = Duration::from_millis(1000);

/// Reserved `ActionInvoked` target for two-stroke shortcut-sequence actions.
///
/// Distinct from `key_sequence::KEY_SEQUENCE_TARGET` so hosts can tell the two
/// matchers' actions apart while both share the same live key stream.
pub(crate) const SHORTCUT_SEQUENCE_TARGET: u64 = u64::MAX - 14;

/// One registered two-stroke sequence.
#[derive(Debug, Clone, PartialEq)]
struct SequenceRule<S, A> {
    first: S,
    second: S,
    action: A,
}

/// Pure matcher for two-stroke shortcut sequences.
///
/// `S` is a comparable stroke (e.g. [`crate::Shortcut`]) and `A` is the action
/// returned on a completed sequence. Both are kept generic so the matcher
/// stays independent of the event and dispatch layers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SequenceMatcher<S, A> {
    rules: Vec<SequenceRule<S, A>>,
    pending: Option<(S, Instant)>,
    timeout: Duration,
}

impl<S, A> Default for SequenceMatcher<S, A> {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            pending: None,
            timeout: DEFAULT_SEQUENCE_TIMEOUT,
        }
    }
}

impl<S, A> SequenceMatcher<S, A> {
    /// Creates an empty matcher with no registered sequences and no pending
    /// stroke.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Creates an empty matcher with a custom half-entered timeout.
    pub(crate) fn with_timeout(timeout: Duration) -> Self {
        let mut matcher = Self::default();
        matcher.set_timeout(timeout);
        matcher
    }

    /// The stroke currently awaiting its second half, if any.
    pub(crate) fn pending(&self) -> Option<&S> {
        self.pending.as_ref().map(|(stroke, _)| stroke)
    }

    /// Number of registered sequences.
    pub(crate) fn len(&self) -> usize {
        self.rules.len()
    }

    /// Drops the pending stroke without firing anything (focus loss, scope
    /// change, or an explicit timeout sweep).
    pub(crate) fn reset(&mut self) {
        self.pending = None;
    }

    /// The half-entered window a pending first stroke may wait before it is
    /// discarded. Defaults to [`DEFAULT_SEQUENCE_TIMEOUT`].
    pub(crate) fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Sets the half-entered timeout (#3185). Non-zero values are clamped to
    /// at least 1ms so a misconfigured host cannot make sequences impossible.
    pub(crate) fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout.max(Duration::from_millis(1));
    }

    /// Drops a pending stroke that has exceeded `timeout` by `now`.
    pub(crate) fn expire_at(&mut self, now: Instant) -> bool {
        if self.pending.as_ref().is_some_and(|(_, started)| {
            now.checked_duration_since(*started)
                .is_some_and(|elapsed| elapsed > self.timeout)
        }) {
            self.pending = None;
            true
        } else {
            false
        }
    }

    /// True when `stroke` is the first half of at least one registered
    /// sequence. The dispatcher uses this to consume the stroke so it is not
    /// also handled as a plain single-stroke shortcut.
    pub(crate) fn begins_sequence(&self, stroke: &S) -> bool
    where
        S: PartialEq,
    {
        self.rules.iter().any(|r| r.first == *stroke)
    }
}

impl<S: PartialEq, A: Clone> SequenceMatcher<S, A> {
    /// Registers `first` → `second` → `action`.
    ///
    /// Returns `true` when a new rule was added. An identical `(first, second)`
    /// pair is ignored (`false`) so the first registration deterministically
    /// owns that sequence's action.
    pub(crate) fn register(&mut self, first: S, second: S, action: A) -> bool {
        if self
            .rules
            .iter()
            .any(|r| r.first == first && r.second == second)
        {
            return false;
        }
        self.rules.push(SequenceRule {
            first,
            second,
            action,
        });
        true
    }

    /// Feeds one stroke into the matcher.
    ///
    /// Returns the action only when a pending first stroke is immediately
    /// followed by its registered second stroke. See the module docs for the
    /// idle / pending / restart / clear rules.
    pub(crate) fn feed(&mut self, stroke: S) -> Option<A> {
        self.feed_at(stroke, Instant::now())
    }

    pub(crate) fn feed_at(&mut self, stroke: S, now: Instant) -> Option<A> {
        self.expire_at(now);
        match self.pending.take() {
            None => {
                if self.rules.iter().any(|r| r.first == stroke) {
                    self.pending = Some((stroke, now));
                }
                None
            }
            Some((first, _)) => {
                if let Some(rule) = self
                    .rules
                    .iter()
                    .find(|r| r.first == first && r.second == stroke)
                {
                    return Some(rule.action.clone());
                }
                if self.rules.iter().any(|r| r.first == stroke) {
                    self.pending = Some((stroke, now));
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shortcut;

    fn sc(pattern: &str) -> Shortcut {
        Shortcut::parse(pattern).expect("valid shortcut pattern")
    }

    fn cmd_k() -> Shortcut {
        sc("Cmd+K")
    }

    fn cmd_s() -> Shortcut {
        sc("Cmd+S")
    }

    /// PIN (REQ-461): the motivating chord — Cmd+K then Cmd+S — fires exactly
    /// its action, and the matcher returns to idle afterwards.
    #[test]
    fn cmd_k_then_cmd_s_fires() {
        let mut m = SequenceMatcher::new();
        assert!(m.register(cmd_k(), cmd_s(), "save"));

        assert_eq!(m.feed(cmd_k()), None, "first stroke only arms the sequence");
        assert_eq!(m.pending(), Some(&cmd_k()));
        assert_eq!(m.feed(cmd_s()), Some("save"), "completed chord fires");
        assert_eq!(m.pending(), None, "firing consumes the pending stroke");

        // A second, lone Cmd+S has nothing pending and must not fire again.
        assert_eq!(m.feed(cmd_s()), None);
        assert_eq!(m.pending(), None);
    }

    /// PIN (REQ-461): an unrelated stroke while pending clears the sequence so
    /// a later second stroke cannot fire it.
    #[test]
    fn unrelated_stroke_clears_pending() {
        let mut m = SequenceMatcher::new();
        m.register(cmd_k(), cmd_s(), "save");

        assert_eq!(m.feed(cmd_k()), None);
        assert_eq!(m.pending(), Some(&cmd_k()));

        assert_eq!(m.feed(sc("Cmd+Q")), None, "unrelated stroke fires nothing");
        assert_eq!(m.pending(), None, "unrelated stroke clears pending");

        assert_eq!(m.feed(cmd_s()), None, "stale second no longer fires");
    }

    /// PIN (REQ-461): an explicit `reset` (focus loss/scope change) cancels a
    /// half-entered sequence; the matcher can be reused after.
    #[test]
    fn reset_cancels_pending_then_rearms() {
        let mut m = SequenceMatcher::new();
        m.register(cmd_k(), cmd_s(), "save");

        assert_eq!(m.feed(cmd_k()), None);
        assert!(m.pending().is_some());

        m.reset();
        assert_eq!(m.pending(), None, "reset drops the pending stroke");
        assert_eq!(m.feed(cmd_s()), None, "reset second does not fire");

        // Fresh, uninterrupted input still works after a reset.
        assert_eq!(m.feed(cmd_k()), None);
        assert_eq!(m.feed(cmd_s()), Some("save"));
    }

    /// PIN (REQ-461): a stroke that is itself a valid first stroke restarts
    /// pending instead of clearing it (`Cmd+K, Cmd+K, Cmd+S` fires once).
    #[test]
    fn matching_first_stroke_restarts_pending() {
        let mut m = SequenceMatcher::new();
        m.register(cmd_k(), cmd_s(), "save");

        assert_eq!(m.feed(cmd_k()), None);
        assert_eq!(m.feed(cmd_k()), None);
        assert_eq!(m.pending(), Some(&cmd_k()), "pending restarted, not lost");
        assert_eq!(m.feed(cmd_s()), Some("save"));
    }

    /// PIN (REQ-461): first-registration-wins keeps multi-rule matching
    /// deterministic even when two rules share the same pair of strokes.
    #[test]
    fn duplicate_pair_keeps_first_action_deterministically() {
        let mut m = SequenceMatcher::new();
        assert!(m.register(cmd_k(), cmd_s(), "first"));
        assert!(!m.register(cmd_k(), cmd_s(), "second"), "duplicate ignored");
        assert_eq!(m.len(), 1);

        m.feed(cmd_k());
        assert_eq!(m.feed(cmd_s()), Some("first"));
    }

    /// PIN (REQ-461): a stroke unrelated to every sequence is ignored while
    /// idle — it neither fires nor arms anything.
    #[test]
    fn unrelated_stroke_while_idle_is_ignored() {
        let mut m = SequenceMatcher::new();
        m.register(cmd_k(), cmd_s(), "save");

        assert_eq!(m.feed(sc("Cmd+Q")), None);
        assert_eq!(m.pending(), None);
        assert_eq!(m.feed(cmd_k()), None);
        assert_eq!(m.feed(cmd_s()), Some("save"));
    }

    /// PIN (REQ-461 / wiring): the dispatcher's `begins_sequence` probe sees
    /// only registered first strokes, so an unrelated single-stroke chord can
    /// fall through to the normal shortcut handler.
    #[test]
    fn begins_sequence_reflects_registered_first_strokes() {
        let mut m = SequenceMatcher::new();
        assert!(!m.begins_sequence(&cmd_k()));
        assert!(m.register(cmd_k(), cmd_s(), "save"));
        assert!(m.begins_sequence(&cmd_k()));
        assert!(
            !m.begins_sequence(&cmd_s()),
            "second stroke is not a prefix"
        );
        assert!(!m.begins_sequence(&sc("Cmd+Q")));
    }
    #[test]
    fn custom_timeout_is_honoured_and_clamped() {
        let mut m = SequenceMatcher::with_timeout(Duration::from_millis(50));
        m.register(cmd_k(), cmd_s(), "save");
        assert_eq!(m.timeout(), Duration::from_millis(50));
        let start = Instant::now();
        assert_eq!(m.feed_at(cmd_k(), start), None);
        assert_eq!(
            m.feed_at(cmd_s(), start + Duration::from_millis(40)),
            Some("save")
        );

        assert_eq!(m.feed_at(cmd_k(), start), None);
        assert_eq!(m.feed_at(cmd_s(), start + Duration::from_millis(51)), None);
        assert_eq!(m.pending(), None);

        let mut clamped = SequenceMatcher::<Shortcut, &str>::new();
        clamped.set_timeout(Duration::ZERO);
        assert_eq!(clamped.timeout(), Duration::from_millis(1));
    }

    #[test]
    fn expired_pending_stroke_cannot_fire_late() {
        use crate::wasm_time::Instant;
        use std::time::Duration;
        let mut m = SequenceMatcher::new();
        m.register(cmd_k(), cmd_s(), "save");
        let start = Instant::now();
        assert_eq!(m.feed_at(cmd_k(), start), None);
        assert_eq!(
            m.feed_at(cmd_s(), start + Duration::from_millis(1001)),
            None
        );
        assert_eq!(m.pending(), None);
    }
}
