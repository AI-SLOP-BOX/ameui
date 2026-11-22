//! REQ-431 — context-preserving page/modal transition container.
//!
//! `PageTransition` is the pure, deterministic state machine behind a
//! `PageTransition(key:, kind:, duration_ms:)` container. When the current page
//! changes, the outgoing ("from") and incoming ("to") pages coexist for the
//! whole transition: both report an active state while progress is below
//! `1.0`, and only the target remains once the timeline completes.
//!
//! Page state is kept in a per-page retained map so returning to a page
//! restores its context (`Tabs(keep_alive)` / `AnimatedVisibility` semantics)
//! instead of rebuilding it from scratch.
//!
//! There is no clock access, no widget tree and no renderer dependency: the
//! caller supplies explicit millisecond deltas. The `.ame` `PageTransition(...)`
//! DSL node, view mounting and paint binding that will consume
//! [`PageTransition::snapshot`] are still pending; today the pure API and its
//! unit tests are the only consumer.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;

/// Visual cross-animation style (matches the `.ame` `kind:` field).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionKind {
    /// Old page slides out as the new page slides in from the opposite edge.
    SlideHorizontal,
    /// Old page shrinks and fades while the new page grows and fades in.
    ZoomFade,
    /// Both pages travel along a shared spatial axis.
    SharedAxis,
}

impl TransitionKind {
    /// Stable lowercase name, useful for diagnostics / paint dispatch.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SlideHorizontal => "slide_horizontal",
            Self::ZoomFade => "zoom_fade",
            Self::SharedAxis => "shared_axis",
        }
    }
}

/// Direction of travel between pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Moving forward (e.g. Home -> Editor -> Export).
    Forward,
    /// Moving backward (e.g. returning to a previous page).
    Backward,
}

impl Direction {
    /// Direction implied by two numeric page indices. Equal indices are
    /// treated as `Forward`.
    pub fn from_indices(from: usize, to: usize) -> Self {
        if to < from {
            Self::Backward
        } else {
            Self::Forward
        }
    }

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Backward => "backward",
        }
    }
}

/// Whether the container is settled or mid-transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionPhase {
    /// Only the target page is mounted.
    Idle,
    /// Outgoing and incoming pages are both mounted.
    InProgress,
}

/// A page's presence in the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveState {
    /// The page is not part of the container right now.
    Absent,
    /// Outgoing page, still mounted while the transition runs.
    Leaving,
    /// Incoming page, mounted while the transition runs.
    Entering,
    /// The sole mounted page once the container has settled.
    Settled,
}

impl ActiveState {
    /// True while the page is mounted (and therefore rendered / interactive).
    /// Both `Leaving` and `Entering` report active, which is the property the
    /// context-preserving transition relies on.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Leaving | Self::Entering | Self::Settled)
    }
}

/// Immutable view of the machine at one instant.
///
/// This is the hand-off point for a future view/paint binding and the shape the
/// pins assert against: it exposes the from/to ids, progress, direction and the
/// two active flags directly.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionSnapshot<K> {
    /// Outgoing page id, present only while transitioning.
    pub from: Option<K>,
    /// Target (and, when idle, current) page id.
    pub to: K,
    /// Normalized timeline position in `[0, 1]`.
    pub progress: f32,
    /// Direction of travel.
    pub direction: Direction,
    /// Configured cross-animation style.
    pub kind: TransitionKind,
    /// Settled or mid-transition.
    pub phase: TransitionPhase,
    /// Whether the outgoing page is currently mounted.
    pub from_active: bool,
    /// Whether the incoming page is currently mounted.
    pub to_active: bool,
}

/// Context-preserving page transition state machine.
///
/// Generic over the page-id type `K` so hosts can key pages by index, string or
/// enum. Retained values are type-erased (`Box<dyn Any>`) and recovered with a
/// downcasting accessor.
pub struct PageTransition<K>
where
    K: Eq + Hash + Clone,
{
    from: Option<K>,
    to: K,
    progress: f32,
    direction: Direction,
    kind: TransitionKind,
    duration_ms: u64,
    phase: TransitionPhase,
    retained: HashMap<K, Box<dyn Any>>,
}

impl<K: Eq + Hash + Clone + fmt::Debug> fmt::Debug for PageTransition<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageTransition")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("progress", &self.progress)
            .field("direction", &self.direction)
            .field("kind", &self.kind)
            .field("phase", &self.phase)
            .field("duration_ms", &self.duration_ms)
            .field("retained_pages", &self.retained.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl<K: Eq + Hash + Clone> PageTransition<K> {
    /// Create a container settled on `page`, with no transition running.
    pub fn new(page: K, kind: TransitionKind, duration_ms: u64) -> Self {
        Self {
            from: None,
            to: page,
            progress: 1.0,
            direction: Direction::Forward,
            kind,
            duration_ms,
            phase: TransitionPhase::Idle,
            retained: HashMap::new(),
        }
    }

    /// Configured cross-animation style.
    pub const fn kind(&self) -> TransitionKind {
        self.kind
    }

    /// Total transition duration in milliseconds.
    pub const fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// Current phase.
    pub const fn phase(&self) -> TransitionPhase {
        self.phase
    }

    /// Current travel direction.
    pub const fn direction(&self) -> Direction {
        self.direction
    }

    /// Normalized timeline position in `[0, 1]`.
    pub const fn progress(&self) -> f32 {
        self.progress
    }

    /// Outgoing page id, or `None` once the container is settled.
    pub fn from(&self) -> Option<&K> {
        self.from.as_ref()
    }

    /// Target page id (also the current page when idle).
    pub fn to(&self) -> &K {
        &self.to
    }

    /// True while both pages are mounted.
    pub const fn is_transitioning(&self) -> bool {
        matches!(self.phase, TransitionPhase::InProgress)
    }

    /// Begin a transition toward `to`.
    ///
    /// If a transition is already running it is committed first, so `from`
    /// becomes the page that was previously arriving (an interruption settles
    /// the current target before starting the new leg). Navigating to the
    /// current target while idle is a no-op.
    pub fn navigate(&mut self, to: K, direction: Direction) {
        if self.is_transitioning() {
            self.commit();
        }
        if to == self.to {
            return;
        }
        let from = self.to.clone();
        self.from = Some(from);
        self.to = to;
        self.progress = 0.0;
        self.direction = direction;
        self.phase = TransitionPhase::InProgress;
    }

    /// Advance the timeline by `dt_ms`.
    ///
    /// Returns `true` when the transition completed on this step (only the
    /// target remains active afterwards). Idle containers are unaffected.
    pub fn advance(&mut self, dt_ms: u64) -> bool {
        if !self.is_transitioning() {
            return false;
        }
        if self.duration_ms == 0 {
            self.commit();
            return true;
        }
        let step = dt_ms as f32 / self.duration_ms as f32;
        self.progress = (self.progress + step).min(1.0);
        if self.progress >= 1.0 {
            self.commit();
            true
        } else {
            false
        }
    }

    /// Set an absolute progress, e.g. for a scrubbed/driven timeline.
    ///
    /// Non-finite input fails closed to `0.0`. Reaching `1.0` settles the
    /// container; the return value reports that completion.
    pub fn set_progress(&mut self, progress: f32) -> bool {
        if !self.is_transitioning() {
            return false;
        }
        let p = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.progress = p;
        if p >= 1.0 {
            self.commit();
            true
        } else {
            false
        }
    }

    /// Finish the current transition: drop the outgoing page and leave only
    /// the target mounted.
    fn commit(&mut self) {
        self.from = None;
        self.progress = 1.0;
        self.phase = TransitionPhase::Idle;
    }

    /// Presence of `id` in the container right now.
    pub fn active_state(&self, id: &K) -> ActiveState {
        if self.is_transitioning() {
            if self.from.as_ref() == Some(id) {
                return ActiveState::Leaving;
            }
            if &self.to == id {
                return ActiveState::Entering;
            }
            ActiveState::Absent
        } else if &self.to == id {
            ActiveState::Settled
        } else {
            ActiveState::Absent
        }
    }

    /// Whether `id` is currently mounted (active).
    pub fn is_active(&self, id: &K) -> bool {
        self.active_state(id).is_active()
    }

    /// Mounted pages in stable order: outgoing first while transitioning, then
    /// the incoming page; only the target once settled.
    pub fn active_pages(&self) -> Vec<&K> {
        if self.is_transitioning() {
            if let Some(from) = self.from.as_ref() {
                return vec![from, &self.to];
            }
        }
        vec![&self.to]
    }

    /// Active flag for the outgoing page (`false` when idle).
    pub fn from_active(&self) -> bool {
        self.from.as_ref().is_some_and(|id| self.is_active(id))
    }

    /// Active flag for the target page (always `true`).
    pub fn to_active(&self) -> bool {
        self.is_active(&self.to)
    }

    /// Capture the full machine state for a paint/view binding or a pin.
    pub fn snapshot(&self) -> TransitionSnapshot<K> {
        TransitionSnapshot {
            from: self.from.clone(),
            to: self.to.clone(),
            progress: self.progress,
            direction: self.direction,
            kind: self.kind,
            phase: self.phase,
            from_active: self.from_active(),
            to_active: self.to_active(),
        }
    }

    /// Retain arbitrary state under `id`, surviving any number of transitions.
    pub fn retain(&mut self, id: K, value: impl Any) {
        self.retained.insert(id, Box::new(value));
    }

    /// Borrow retained state for `id` as `T`.
    pub fn retained<T: Any>(&self, id: &K) -> Option<&T> {
        self.retained.get(id)?.downcast_ref::<T>()
    }

    /// Mutably borrow retained state for `id` as `T`.
    pub fn retained_mut<T: Any>(&mut self, id: &K) -> Option<&mut T> {
        self.retained.get_mut(id)?.downcast_mut::<T>()
    }

    /// Remove and return retained state for `id` as `T`. A type mismatch leaves
    /// the stored value untouched.
    pub fn take_retained<T: Any>(&mut self, id: &K) -> Option<T> {
        if !self.retained.get(id)?.is::<T>() {
            return None;
        }
        let raw = self.retained.remove(id)?;
        raw.downcast::<T>().ok().map(|value| *value)
    }

    /// Whether any state is retained for `id`.
    pub fn has_retained(&self, id: &K) -> bool {
        self.retained.contains_key(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container() -> PageTransition<&'static str> {
        PageTransition::new("home", TransitionKind::SlideHorizontal, 240)
    }

    /// Completion condition: both pages active mid-transition, target only
    /// after completion.
    #[test]
    fn both_pages_active_mid_transition_then_only_target() {
        let mut pt = container();
        assert_eq!(pt.active_pages(), vec![&"home"]);
        assert_eq!(pt.active_state(&"home"), ActiveState::Settled);
        assert_eq!(pt.phase(), TransitionPhase::Idle);

        pt.navigate("editor", Direction::Forward);
        assert!(pt.is_transitioning());
        assert_eq!(pt.from(), Some(&"home"));
        assert_eq!(pt.to(), &"editor");

        // Mid-transition frame (120ms / 240ms): both pages report active.
        assert!(!pt.advance(120));
        assert!((pt.progress() - 0.5).abs() < f32::EPSILON);
        assert_eq!(pt.active_state(&"home"), ActiveState::Leaving);
        assert_eq!(pt.active_state(&"editor"), ActiveState::Entering);
        assert!(pt.is_active(&"home"));
        assert!(pt.is_active(&"editor"));
        assert_eq!(pt.active_pages(), vec![&"home", &"editor"]);
        let snap = pt.snapshot();
        assert!(snap.from_active && snap.to_active);
        assert_eq!(snap.from, Some("home"));
        assert_eq!(snap.to, "editor");
        assert_eq!(snap.direction, Direction::Forward);

        // Completion: the outgoing page drops out, only the target remains.
        assert!(pt.advance(120));
        assert!(!pt.is_transitioning());
        assert_eq!(pt.phase(), TransitionPhase::Idle);
        assert_eq!(pt.from(), None);
        assert_eq!(pt.active_pages(), vec![&"editor"]);
        assert!(!pt.is_active(&"home"));
        assert!(pt.is_active(&"editor"));
        assert_eq!(pt.active_state(&"home"), ActiveState::Absent);
        assert_eq!(pt.active_state(&"editor"), ActiveState::Settled);
        let snap = pt.snapshot();
        assert!(!snap.from_active);
        assert!(snap.to_active);
        assert_eq!(snap.from, None);
    }

    /// Direction and kind travel with the transition and survive a snapshot.
    #[test]
    fn direction_and_roll_back_are_tracked() {
        let mut pt = PageTransition::new("editor", TransitionKind::SharedAxis, 200);
        pt.navigate("home", Direction::Backward);
        let snap = pt.snapshot();
        assert_eq!(snap.direction, Direction::Backward);
        assert_eq!(snap.kind, TransitionKind::SharedAxis);
        assert_eq!(snap.kind.as_str(), "shared_axis");
        assert_eq!(Direction::from_indices(3, 1), Direction::Backward);
        assert_eq!(Direction::from_indices(1, 3), Direction::Forward);

        pt.set_progress(1.0);
        assert_eq!(pt.active_pages(), vec![&"home"]);
        assert_eq!(pt.direction(), Direction::Backward);
    }

    /// Retained state survives leaving and returning to a page.
    #[test]
    fn retained_state_survives_round_trip() {
        let mut pt = container();
        pt.retain("home", 42_i32);
        assert_eq!(pt.retained::<i32>(&"home"), Some(&42));
        // A wrong-type downcast fails closed without disturbing the value.
        assert!(pt.retained::<String>(&"home").is_none());

        pt.navigate("editor", Direction::Forward);
        pt.advance(240);
        assert!(pt.has_retained(&"home"));
        assert_eq!(pt.retained::<i32>(&"home"), Some(&42));

        pt.navigate("home", Direction::Backward);
        pt.advance(120);
        // Even mid-transition, state for the outgoing page is still retained.
        assert_eq!(pt.retained::<i32>(&"editor"), None);
        pt.advance(120);
        assert_eq!(pt.retained::<i32>(&"home"), Some(&42));
        if let Some(n) = pt.retained_mut::<i32>(&"home") {
            *n += 1;
        }
        assert_eq!(pt.retained::<i32>(&"home"), Some(&43));

        assert_eq!(pt.take_retained::<i32>(&"home"), Some(43));
        assert_eq!(pt.take_retained::<i32>(&"home"), None);
        assert!(!pt.has_retained(&"home"));

        // A type-mismatched take leaves the stored value untouched.
        pt.retain("editor", String::from("draft"));
        assert_eq!(pt.take_retained::<i32>(&"editor"), None);
        assert_eq!(
            pt.retained::<String>(&"editor").map(String::as_str),
            Some("draft")
        );
        assert!(pt.has_retained(&"editor"));
    }

    /// Interrupting a transition commits the previous target before beginning
    /// the new leg, so from/to remain well defined.
    #[test]
    fn interruption_commits_previous_target() {
        let mut pt = container();
        pt.navigate("editor", Direction::Forward);
        pt.advance(120);
        pt.navigate("export", Direction::Forward);
        assert_eq!(pt.from(), Some(&"editor"));
        assert_eq!(pt.to(), &"export");
        assert!((pt.progress() - 0.0).abs() < f32::EPSILON);
        assert!(pt.is_active(&"editor"));
        assert!(pt.is_active(&"export"));
        assert!(!pt.is_active(&"home"));

        // Navigating to the current target is a no-op.
        pt.advance(240);
        pt.navigate("export", Direction::Forward);
        assert_eq!(pt.phase(), TransitionPhase::Idle);
        assert_eq!(pt.active_pages(), vec![&"export"]);
    }

    /// Degenerate but valid timelines settle immediately or fail closed.
    #[test]
    fn zero_duration_and_non_finite_progress_fail_closed() {
        let mut immediate = PageTransition::new("a", TransitionKind::ZoomFade, 0);
        immediate.navigate("b", Direction::Forward);
        assert!(immediate.advance(0));
        assert_eq!(immediate.active_pages(), vec![&"b"]);

        let mut pt = container();
        pt.navigate("editor", Direction::Forward);
        assert!(!pt.set_progress(f32::NAN));
        assert!((pt.progress() - 0.0).abs() < f32::EPSILON);
        assert!(pt.set_progress(5.0));
        assert!((pt.progress() - 1.0).abs() < f32::EPSILON);
        assert_eq!(pt.active_pages(), vec![&"editor"]);

        // Kind string mapping is complete.
        assert_eq!(TransitionKind::SlideHorizontal.as_str(), "slide_horizontal");
        assert_eq!(TransitionKind::ZoomFade.as_str(), "zoom_fade");
    }

    /// Active-state predicates never report an absent page as active.
    #[test]
    fn active_state_predicates() {
        assert!(!ActiveState::Absent.is_active());
        assert!(ActiveState::Leaving.is_active());
        assert!(ActiveState::Entering.is_active());
        assert!(ActiveState::Settled.is_active());

        let pt = container();
        assert!(!pt.from_active());
        assert!(pt.to_active());
        assert!(!pt.is_active(&"never-mounted"));
    }
}
