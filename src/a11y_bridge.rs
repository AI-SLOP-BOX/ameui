//! REQ-567: OS screen-reader bridge — pure announcement core.
//!
//! A native host walks its accessibility tree and, for a node that changed,
//! asks this module whether (and how) the change should reach the OS
//! screen reader. The module deliberately stays **pure**: it does not touch
//! AccessKit, winit, the DOM, widgets or any OS API. A host translates the
//! rich [`A11yNode`] into its native role/name/value fields and applies the
//! [`LivePolicy`] returned inside the [`Announcement`] decision to its native
//! live region (queueing a polite update, interrupting for an assertive one,
//! or not posting anything at all).
//!
//! Two properties are pinned here because they are the whole point of the
//! request:
//!
//! * **Live delivery** — [`LivePolicy::Polite`] and [`LivePolicy::Assertive`]
//!   both produce a delivery carrying the untouched role/name/value node,
//!   differing only in interruption semantics; [`LivePolicy::Off`] produces
//!   no delivery.
//! * **No over-announcement (dedupe)** — an [`A11yNode`] identical to the
//!   previously announced one is *coalesced* away, whatever the policy. Only
//!   a real change (role, name or value) can produce a fresh delivery.
//!
//! HONEST SCOPE / RESIDUAL: this is the deterministic decision core only.
//! Mapping the decision onto each desktop OS's native accessibility API, and
//! real-device screen-reader verification (VoiceOver/NVDA/Orca), remain host
//! work. No I/O, threads, timers or OS calls happen in this module.

/// One semantic node exposed to (and announceable through) native a11y.
///
/// The three strings are the classic screen-reader triple: `role` selects the
/// native control type, `name` is the spoken label and `value` is the current
/// state (e.g. a slider percentage or a status message). Equality of the whole
/// struct defines "the same announcement", which is what the dedupe in
/// [`announce`] compares against.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct A11yNode {
    /// Native role name, e.g. `"button"`, `"slider"` or `"status"`.
    pub role: String,
    /// Spoken label/name of the node.
    pub name: String,
    /// Current value of the node (may be empty for stateless controls).
    pub value: String,
}

impl A11yNode {
    /// Builds a node from its role, name and value.
    pub fn new(role: impl Into<String>, name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            name: name.into(),
            value: value.into(),
        }
    }

    /// The text a screen reader would speak for this node.
    ///
    /// Name and value are joined with `": "` (skipping an empty part) so a
    /// status node with only a value still reads sensibly. The role is not
    /// spoken here: native a11y announces the role from the node's `role`
    /// field, not from its text.
    pub fn spoken_text(&self) -> String {
        match (self.name.is_empty(), self.value.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.name.clone(),
            (true, false) => self.value.clone(),
            (false, false) => format!("{}: {}", self.name, self.value),
        }
    }
}

/// How a dynamic a11y update is delivered to the OS live region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LivePolicy {
    /// Queue the announcement; do not interrupt current speech (the default
    /// for non-urgent status changes).
    #[default]
    Polite,
    /// Announce immediately, interrupting current speech (errors, alerts).
    Assertive,
    /// Do not post a live-region announcement at all.
    Off,
}

impl LivePolicy {
    /// `true` for policies that can produce a delivery.
    pub fn announces(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// `true` only for [`LivePolicy::Assertive`], which interrupts speech.
    pub fn interrupts(self) -> bool {
        matches!(self, Self::Assertive)
    }
}

/// The decision returned by [`announce`].
///
/// A delivered variant always carries the exact node that was handed in, so
/// a host can read role/name/value straight off the decision without keeping
/// a second copy. The two suppressed variants carry the node too, which makes
/// diagnostics and tests uniform across all four outcomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Announcement {
    /// Delivered to the live region without interrupting current speech.
    Polite { node: A11yNode },
    /// Delivered to the live region, interrupting current speech.
    Assertive { node: A11yNode },
    /// Dropped because the node is identical to `previous` (coalesced repeat).
    Coalesced { node: A11yNode },
    /// Dropped because the live policy is [`LivePolicy::Off`].
    Muted { node: A11yNode },
}

impl Announcement {
    /// The node this decision was computed for.
    pub fn node(&self) -> &A11yNode {
        match self {
            Self::Polite { node }
            | Self::Assertive { node }
            | Self::Coalesced { node }
            | Self::Muted { node } => node,
        }
    }

    /// `true` when the update reaches the native live region.
    pub fn is_delivered(&self) -> bool {
        matches!(self, Self::Polite { .. } | Self::Assertive { .. })
    }

    /// `true` when the update was dropped as an identical repeat.
    pub fn is_coalesced(&self) -> bool {
        matches!(self, Self::Coalesced { .. })
    }

    /// `true` when the update was dropped because live announcements are off.
    pub fn is_muted(&self) -> bool {
        matches!(self, Self::Muted { .. })
    }

    /// The live policy of a delivered announcement, `None` when suppressed.
    pub fn policy(&self) -> Option<LivePolicy> {
        match self {
            Self::Polite { .. } => Some(LivePolicy::Polite),
            Self::Assertive { .. } => Some(LivePolicy::Assertive),
            Self::Coalesced { .. } | Self::Muted { .. } => None,
        }
    }

    /// `true` for an assertive delivery (the only outcome that interrupts).
    pub fn interrupts(&self) -> bool {
        matches!(self, Self::Assertive { .. })
    }

    /// Spoken text of the carried node, convenient for host diagnostics.
    pub fn spoken_text(&self) -> String {
        self.node().spoken_text()
    }
}

/// Decides whether `node` should be announced under `policy`.
///
/// The rule order is deliberate and pinned below:
///
/// 1. Coalesce first. If `previous` is an identical node, the change carries
///    no new information and is never re-announced — not even under
///    [`LivePolicy::Assertive`]. This is the no-over-announcement guarantee.
/// 2. Honour the policy for a genuine change: [`LivePolicy::Off`] mutes it,
///    [`LivePolicy::Polite`] queues it, [`LivePolicy::Assertive`] interrupts.
///
/// `previous` is `None` for a node that has not been announced before (first
/// paint, focus entry, or a host that does not track prior state).
pub fn announce(node: &A11yNode, policy: LivePolicy, previous: Option<&A11yNode>) -> Announcement {
    announce_with_generation(node, policy, previous, Some(0), 0)
}

/// Generation-aware announcement.
///
/// `previous_generation` is the counter of the last announced node and
/// `generation` the counter for this event. A repeat of the same node is
/// coalesced only when both counters match: pressing the same failing button
/// twice is two user actions and must be spoken twice.
pub fn announce_with_generation(
    node: &A11yNode,
    policy: LivePolicy,
    previous: Option<&A11yNode>,
    previous_generation: Option<u64>,
    generation: u64,
) -> Announcement {
    if previous.is_some_and(|prior| prior == node) && previous_generation == Some(generation) {
        return Announcement::Coalesced { node: node.clone() };
    }
    match policy {
        LivePolicy::Polite => Announcement::Polite { node: node.clone() },
        LivePolicy::Assertive => Announcement::Assertive { node: node.clone() },
        LivePolicy::Off => Announcement::Muted { node: node.clone() },
    }
}

/// Default maximum pending announcements retained by [`BoundedAnnouncementQueue`].
pub const DEFAULT_ANNOUNCEMENT_QUEUE_CAP: usize = 32;

/// Bounded, deduplicating live-region announcement queue.
///
/// Hosts that do not drain every frame cannot accumulate unbounded memory:
/// when the queue reaches `max_len`, the oldest pending [`LivePolicy::Polite`]
/// entry is evicted before any [`LivePolicy::Assertive`] entry, falling back to
/// the oldest entry overall if every slot is assertive.
///
/// Last-announced state is tracked per string identity and pruned with
/// [`Self::retain_identities`] or reset with [`Self::clear`] on tree/reader
/// lifecycle transitions.
#[derive(Debug, Clone)]
pub struct BoundedAnnouncementQueue {
    max_len: usize,
    pending: std::collections::VecDeque<(String, Announcement)>,
    last_announced: std::collections::HashMap<String, (A11yNode, u64)>,
    dropped_count: u64,
}

impl Default for BoundedAnnouncementQueue {
    fn default() -> Self {
        Self::new(DEFAULT_ANNOUNCEMENT_QUEUE_CAP)
    }
}

impl BoundedAnnouncementQueue {
    /// Creates a queue retaining at most `max_len.max(1)` pending deliveries.
    pub fn new(max_len: usize) -> Self {
        Self {
            max_len: max_len.max(1),
            pending: std::collections::VecDeque::new(),
            last_announced: std::collections::HashMap::new(),
            dropped_count: 0,
        }
    }

    /// Evaluates `node` for `identity` and enqueues it only when delivered.
    pub fn observe(
        &mut self,
        identity: &str,
        node: &A11yNode,
        policy: LivePolicy,
        generation: u64,
    ) -> Announcement {
        let (previous, previous_generation) = match self.last_announced.get(identity) {
            Some((prior, prev_gen)) => (Some(prior), Some(*prev_gen)),
            None => (None, None),
        };
        let decision =
            announce_with_generation(node, policy, previous, previous_generation, generation);
        if decision.is_delivered() {
            self.last_announced
                .insert(identity.to_owned(), (node.clone(), generation));
            self.enqueue(identity.to_owned(), decision.clone());
        }
        decision
    }

    fn enqueue(&mut self, identity: String, announcement: Announcement) {
        if self.pending.len() >= self.max_len {
            let evict_index = self
                .pending
                .iter()
                .position(|(_, item)| !item.interrupts())
                .unwrap_or(0);
            if let Some((evicted_id, _)) = self.pending.remove(evict_index) {
                // `observe` has already stored this identity's new state, so
                // only forget an evicted identity when it is not the identity
                // being enqueued right now and has no other pending entry.
                if evicted_id != identity && !self.pending.iter().any(|(id, _)| id == &evicted_id) {
                    self.last_announced.remove(&evicted_id);
                }
            }
            self.dropped_count = self.dropped_count.saturating_add(1);
        }
        self.pending.push_back((identity, announcement));
    }

    /// Drains all queued announcements in FIFO order.
    pub fn drain(&mut self) -> Vec<Announcement> {
        self.pending.drain(..).map(|(_, a)| a).collect()
    }

    /// Number of currently queued (undrained) announcements.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Number of tracked identities in the deduplication table.
    pub fn tracked_identities(&self) -> usize {
        self.last_announced.len()
    }

    /// Total number of pending announcements evicted because the queue was full.
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count
    }

    /// Removes deduplication state for identities no longer present in the tree.
    pub fn retain_identities(&mut self, active: &std::collections::HashSet<String>) {
        self.last_announced.retain(|key, _| active.contains(key));
    }

    /// Resets queued announcements and deduplication history.
    pub fn clear(&mut self) {
        self.pending.clear();
        self.last_announced.clear();
        self.dropped_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(value: &str) -> A11yNode {
        A11yNode::new("slider", "Volume", value)
    }

    /// Discriminating pin for live delivery: both announcing policies produce
    /// a delivery that carries the untouched role/name/value node, and only
    /// the assertive one is interrupting. Deleting either delivery branch (or
    /// swapping their interruption semantics) fails this pin.
    #[test]
    fn pin_polite_and_assertive_deliver_with_distinct_interruption_semantics() {
        let node = slider("42");

        let polite = announce(&node, LivePolicy::Polite, None);
        assert_eq!(polite, Announcement::Polite { node: node.clone() });
        assert!(polite.is_delivered());
        assert!(!polite.is_coalesced());
        assert!(!polite.is_muted());
        assert_eq!(polite.policy(), Some(LivePolicy::Polite));
        assert!(!polite.interrupts(), "polite updates must not interrupt");
        assert_eq!(polite.node().role, "slider");
        assert_eq!(polite.node().name, "Volume");
        assert_eq!(polite.node().value, "42");
        assert_eq!(polite.spoken_text(), "Volume: 42");

        let assertive = announce(&node, LivePolicy::Assertive, None);
        assert_eq!(assertive, Announcement::Assertive { node: node.clone() });
        assert!(assertive.is_delivered());
        assert_eq!(assertive.policy(), Some(LivePolicy::Assertive));
        assert!(
            assertive.interrupts(),
            "assertive updates must interrupt speech"
        );
        assert_eq!(assertive.node(), &node);
    }

    /// Discriminating pin for the Off half of live delivery: a genuinely new
    /// value is still muteable. Removing the `LivePolicy::Off` arm (or making
    /// it deliver) fails this pin.
    #[test]
    fn pin_off_policy_never_delivers_even_for_a_new_value() {
        let previous = slider("41");
        let changed = slider("42");

        assert!(!LivePolicy::Off.announces());
        assert!(!LivePolicy::Off.interrupts());
        assert!(LivePolicy::Polite.announces());
        assert!(LivePolicy::Assertive.announces());

        let muted = announce(&changed, LivePolicy::Off, Some(&previous));
        assert_eq!(
            muted,
            Announcement::Muted {
                node: changed.clone()
            }
        );
        assert!(!muted.is_delivered());
        assert!(muted.is_muted());
        assert_eq!(muted.policy(), None);
        assert!(!muted.interrupts());
        assert_eq!(muted.node(), &changed);
    }

    /// Discriminating pin for dedupe: an identical repeat is coalesced under
    /// every policy (including Assertive, which would otherwise interrupt).
    /// Removing the coalesce-first branch fails this pin.
    #[test]
    fn pin_identical_repeated_node_is_coalesced_for_every_policy() {
        let node = A11yNode::new("status", "Save", "Saved");

        for policy in [LivePolicy::Polite, LivePolicy::Assertive, LivePolicy::Off] {
            let outcome = announce(&node, policy, Some(&node));
            assert_eq!(
                outcome,
                Announcement::Coalesced { node: node.clone() },
                "policy {policy:?} must coalesce an identical repeat"
            );
            assert!(!outcome.is_delivered());
            assert!(outcome.is_coalesced());
            assert!(!outcome.is_muted());
            assert_eq!(outcome.policy(), None);
            assert!(!outcome.interrupts());
            assert_eq!(outcome.node(), &node);
        }
    }

    /// Discriminating pin for the state transition across calls: a first value
    /// is delivered, its repeat is coalesced, a changed value is delivered
    /// again, and that new value's repeat is coalesced in turn. This proves
    /// dedupe compares against `previous` rather than a hardcoded value or a
    /// "seen once" flag.
    #[test]
    fn pin_changed_value_is_redelivered_after_a_coalesced_repeat() {
        let first = slider("10");
        assert!(announce(&first, LivePolicy::Polite, None).is_delivered());
        assert!(announce(&first, LivePolicy::Polite, Some(&first)).is_coalesced());

        let second = slider("11");
        let delivered = announce(&second, LivePolicy::Polite, Some(&first));
        assert_eq!(
            delivered,
            Announcement::Polite {
                node: second.clone()
            }
        );
        assert!(announce(&second, LivePolicy::Polite, Some(&second)).is_coalesced());

        let third = slider("10");
        assert!(announce(&third, LivePolicy::Assertive, Some(&second)).is_delivered());
    }

    /// Discriminating pin for the identity used by dedupe: the full node
    /// (role, name and value) counts, so a same-value node whose label or role
    /// changed is a fresh announcement rather than an over-announcement of the
    /// old one. Coalescing on `value` alone would fail this pin.
    #[test]
    fn pin_role_or_name_change_counts_as_a_new_announcement() {
        let old = A11yNode::new("button", "Play", "Ready");
        let renamed = A11yNode::new("button", "Resume", "Ready");
        let reroled = A11yNode::new("status", "Play", "Ready");

        assert_eq!(old.value, renamed.value);
        assert_eq!(old.value, reroled.value);
        assert!(announce(&renamed, LivePolicy::Polite, Some(&old)).is_delivered());
        assert!(announce(&reroled, LivePolicy::Polite, Some(&old)).is_delivered());
        assert!(announce(&old, LivePolicy::Polite, Some(&old)).is_coalesced());
    }

    /// The spoken-text helper keeps empty name/value parts from producing a
    /// dangling separator, so a host diagnostic never announces a stray `:`.
    #[test]
    fn pin_spoken_text_omits_empty_parts() {
        let name_only = A11yNode::new("status", "Saved", "");
        let value_only = A11yNode::new("status", "", "42");
        let empty = A11yNode::new("status", "", "");
        assert_eq!(name_only.spoken_text(), "Saved");
        assert_eq!(value_only.spoken_text(), "42");
        assert_eq!(empty.spoken_text(), "");
        assert_eq!(slider("7").spoken_text(), "Volume: 7");
    }
}

#[cfg(test)]
mod generation_tests {
    use super::*;

    #[test]
    fn same_error_on_a_second_activation_is_announced() {
        let node = A11yNode::new("status", "Error", "Save failed");
        // First activation.
        let first = announce_with_generation(&node, LivePolicy::Assertive, None, None, 1);
        assert_eq!(first, Announcement::Assertive { node: node.clone() });
        // Second activation of the same button: new generation, must speak.
        let second =
            announce_with_generation(&node, LivePolicy::Assertive, Some(&node), Some(1), 2);
        assert_eq!(second, Announcement::Assertive { node: node.clone() });
        // A redraw of the same generation stays coalesced.
        let redraw =
            announce_with_generation(&node, LivePolicy::Assertive, Some(&node), Some(2), 2);
        assert!(redraw.is_coalesced());
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn stress_updates_stay_bounded_prefer_assertive_and_prune_stale_ids() {
        let mut queue = BoundedAnnouncementQueue::new(4);

        // First push an assertive alert, then flood polite updates with no consumer.
        let alert = A11yNode::new("alert", "Network", "Offline");
        assert!(
            queue
                .observe("alert-1", &alert, LivePolicy::Assertive, 0)
                .is_delivered()
        );
        for i in 0..5_000_u64 {
            let status = A11yNode::new("status", "Sync", format!("Frame {i}"));
            let _ = queue.observe("status-1", &status, LivePolicy::Polite, 0);
        }

        assert_eq!(queue.pending_len(), 4);
        assert!(queue.dropped_count() > 4_900);
        assert_eq!(queue.tracked_identities(), 2);

        let drained = queue.drain();
        assert_eq!(drained.len(), 4);
        assert!(drained.iter().any(Announcement::interrupts));
        assert_eq!(queue.pending_len(), 0);

        // Prune removed identities and clear on lifecycle reset.
        let active: HashSet<String> = ["status-1".to_owned()].into_iter().collect();
        queue.retain_identities(&active);
        assert_eq!(queue.tracked_identities(), 1);
        queue.clear();
        assert_eq!(queue.tracked_identities(), 0);
        assert_eq!(queue.dropped_count(), 0);
    }

    #[test]
    fn eviction_of_the_same_identity_keeps_dedupe_state_for_the_new_value() {
        let mut queue = BoundedAnnouncementQueue::new(1);
        let first = A11yNode::new("status", "Sync", "1");
        let second = A11yNode::new("status", "Sync", "2");

        assert!(
            queue
                .observe("status", &first, LivePolicy::Polite, 1)
                .is_delivered()
        );
        // Evicting the only pending entry (same identity) must not forget the
        // generation we just recorded, or an identical redraw would speak twice.
        assert!(
            queue
                .observe("status", &second, LivePolicy::Polite, 2)
                .is_delivered()
        );
        assert_eq!(queue.pending_len(), 1);
        assert!(
            queue
                .observe("status", &second, LivePolicy::Polite, 2)
                .is_coalesced()
        );
        assert_eq!(queue.tracked_identities(), 1);
    }
}
