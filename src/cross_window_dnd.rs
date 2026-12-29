//! REQ-569: pure cross-window Ame-to-Ame drag-and-drop core.
//!
//! A drag carries a [`TypedPayload`] out of one Ame window and can only be
//! delivered to a *different* window whose [`DropTarget`] advertises the exact
//! same typed key. [`DndSession`] owns the whole gesture: the drag ghost's
//! visibility, the currently hovered target (which may switch mid-drag), and a
//! single cancel/commit path. Source state is snapshotted at [`DndSession::begin`]
//! and restored on every non-delivery, so Escape, leaving the window and
//! dropping on a rejecting target all leave the source exactly as it was.
//!
//! This is a pure policy module: no winit event loop, native drag image, OS
//! clipboard or paint wiring lives here. Hosts feed window events in and read
//! the delivery / source state back out.
//!
//! ```
//! use ame_ui::cross_window_dnd::*;
//!
//! let source = SourceState::new(["a", "b"]);
//! let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source);
//! assert!(dnd.ghost_visible());
//!
//! let target = DropTarget::new(WindowId(2), [PayloadType::text()]);
//! dnd.hover(Some(&target));
//! assert!(dnd.accepts_hovered());
//!
//! let delivery = dnd.commit().expect("matching typed target accepts");
//! assert_eq!(delivery.target, WindowId(2));
//! assert_eq!(delivery.payload.data, "b");
//! ```
//!
//! # Platform broker and IPC
//!
//! [`DndBroker`] is the host-side state machine: it registers windows with
//! their bounds and accepted typed keys, resolves the window under a desktop
//! pointer position, and drives one [`DndSession`] through accept/reject
//! negotiation and cancellation. [`DndIpcServer`] / [`DndIpcClient`] expose the
//! same broker over a real local IPC socket (a Unix domain socket on Unix, a
//! loopback TCP stream elsewhere) using newline-delimited JSON messages, so
//! separate window processes can negotiate an Ame-to-Ame drag.

mod broker;
mod ipc;

pub use broker::{
    BrokerError, DndBroker, DropResult, PointerUpdate, RegisteredWindow, WindowGeometry,
};
pub use ipc::{
    DndIpcClient, DndIpcEndpoint, DndIpcReply, DndIpcRequest, DndIpcServer, IpcError,
};

use serde::{Deserialize, Serialize};

/// Identifier of an Ame window. A drag is cross-window only when the target
/// window differs from the payload's source window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub u64);

/// Typed key identifying a payload kind. Two windows can only exchange data
/// when the target advertises the exact same key — a near-miss such as
/// `"text/plain;charset=utf-8"` does not match `"text/plain"`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PayloadType(String);

impl PayloadType {
    /// Build a custom typed key (e.g. `"application/x-amui-clip-id"`).
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// Plain text.
    pub fn text() -> Self {
        Self::new("text/plain")
    }

    /// File/URI list, matching the native `text/uri-list` convention.
    pub fn uri_list() -> Self {
        Self::new("text/uri-list")
    }

    /// Internal Ame drag payload (same-window `DragSource` payload strings).
    pub fn internal() -> Self {
        Self::new("ame.internal")
    }

    pub fn key(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PayloadType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A typed payload travelling between two Ame windows during a drag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedPayload {
    pub kind: PayloadType,
    pub data: String,
    pub source: WindowId,
}

impl TypedPayload {
    pub fn new(kind: PayloadType, data: impl Into<String>, source: WindowId) -> Self {
        Self {
            kind,
            data: data.into(),
            source,
        }
    }

    /// A plain-text payload originating in `source`.
    pub fn text(data: impl Into<String>, source: WindowId) -> Self {
        Self::new(PayloadType::text(), data, source)
    }
}

/// A registered drop target in some window, with the typed keys it accepts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropTarget {
    pub window: WindowId,
    pub accepts: Vec<PayloadType>,
}

impl DropTarget {
    pub fn new(window: WindowId, accepts: impl IntoIterator<Item = PayloadType>) -> Self {
        Self {
            window,
            accepts: accepts.into_iter().collect(),
        }
    }

    /// Whether this target advertises `kind`, ignoring the cross-window rule.
    pub fn accepts_type(&self, kind: &PayloadType) -> bool {
        self.accepts.contains(kind)
    }

    /// True only for a cross-window delivery of an exactly matching typed key:
    /// the payload must have come from a *different* window and this target
    /// must advertise that exact key.
    pub fn accepts(&self, payload: &TypedPayload) -> bool {
        self.window != payload.source && self.accepts_type(&payload.kind)
    }
}

/// The source-side state a drag lifts from. `items` are the drag-able entries
/// in document order; `selection` holds the identities (the same strings) of
/// the currently selected entries. Both are restored from the pre-drag
/// snapshot whenever the drag does not deliver.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceState {
    pub items: Vec<String>,
    pub selection: Vec<String>,
}

impl SourceState {
    pub fn new(items: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            selection: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The result of a successful cross-window delivery. The host applies it to
/// the target window's document; the session has already dropped its ghost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub target: WindowId,
    pub payload: TypedPayload,
}

/// How a drag ended. Reported so the host can run its own cleanup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DndOutcome {
    /// Released over an accepting target window; the typed payload was handed
    /// over and the source keeps the lifted item removed.
    Delivered { target: WindowId, kind: PayloadType },
    /// Escape, pointer left all windows, or a non-accepting drop. No delivery;
    /// the source state was restored to its pre-drag snapshot.
    Cancelled,
}

/// One cross-window drag gesture.
///
/// `begin` snapshots the source and lifts the dragged item out of it (the ghost
/// now carries it). Every `hover`/`switch` re-checks the *current* target against
/// the typed payload, so acceptance follows target switching. `commit` delivers
/// only on acceptance; `cancel` and a rejected commit both restore the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DndSession {
    payload: TypedPayload,
    ghost: bool,
    hovered: Option<DropTarget>,
    outcome: Option<DndOutcome>,
    snapshot: SourceState,
    state: SourceState,
}

impl DndSession {
    /// Start a drag from `source`, snapshotting it and lifting the item whose
    /// text equals `payload.data` (if present) into the ghost.
    pub fn begin(payload: TypedPayload, source: SourceState) -> Self {
        let mut state = source.clone();
        if let Some(pos) = state.items.iter().position(|item| item == &payload.data) {
            state.items.remove(pos);
        }
        state.selection.retain(|item| item != &payload.data);
        Self {
            payload,
            ghost: true,
            hovered: None,
            outcome: None,
            snapshot: source,
            state,
        }
    }

    /// The typed payload this drag is carrying.
    pub fn payload(&self) -> &TypedPayload {
        &self.payload
    }

    /// Current (possibly lifted) source state.
    pub fn source_state(&self) -> &SourceState {
        &self.state
    }

    /// The pre-drag source state, restored on cancel / rejected commit.
    pub fn snapshot(&self) -> &SourceState {
        &self.snapshot
    }

    /// Pointer moved over `target` (`None` means over no registered target
    /// window). Acceptance is recomputed for the new target on every call.
    pub fn hover(&mut self, target: Option<&DropTarget>) {
        if self.outcome.is_some() {
            return;
        }
        self.hovered = target.cloned();
    }

    /// Pointer crossed from `from` into `to`. Returns false (and changes
    /// nothing) if `from` is not the currently hovered target or the gesture is
    /// already over. Like `hover`, acceptance is derived from `to` afresh.
    pub fn switch(&mut self, from: &DropTarget, to: &DropTarget) -> bool {
        if self.outcome.is_some() || self.hovered.as_ref() != Some(from) {
            return false;
        }
        self.hovered = Some(to.clone());
        true
    }

    /// Whether the currently hovered target would accept this typed payload.
    pub fn accepts_hovered(&self) -> bool {
        self.hovered
            .as_ref()
            .is_some_and(|target| target.accepts(&self.payload))
    }

    /// Window under the pointer, if any.
    pub fn hovered_window(&self) -> Option<WindowId> {
        self.hovered.as_ref().map(|target| target.window)
    }

    /// The drag ghost is visible until commit or cancel.
    pub fn ghost_visible(&self) -> bool {
        self.ghost
    }

    /// A short label a host can render on the ghost, carrying the typed key.
    pub fn ghost_label(&self) -> String {
        format!("{}: {}", self.payload.kind.key(), self.payload.data)
    }

    /// Whether the gesture is still live (no terminal outcome yet).
    pub fn is_active(&self) -> bool {
        self.outcome.is_none()
    }

    pub fn outcome(&self) -> Option<&DndOutcome> {
        self.outcome.as_ref()
    }

    /// Release the pointer over the hovered target. Delivers the typed payload
    /// only when that target accepts it; a rejecting/no-target drop is a cancel
    /// and restores the source snapshot. Calling again after an outcome is a
    /// no-op.
    pub fn commit(&mut self) -> Option<Delivery> {
        if self.outcome.is_some() {
            return None;
        }
        self.ghost = false;
        if self.accepts_hovered() {
            let target = self
                .hovered
                .as_ref()
                .expect("accepts_hovered implies a hovered target");
            let delivery = Delivery {
                target: target.window,
                payload: self.payload.clone(),
            };
            self.outcome = Some(DndOutcome::Delivered {
                target: target.window,
                kind: self.payload.kind.clone(),
            });
            Some(delivery)
        } else {
            self.state = self.snapshot.clone();
            self.hovered = None;
            self.outcome = Some(DndOutcome::Cancelled);
            None
        }
    }

    /// Keyboard/accessibility commit to an explicit target. A rejecting target
    /// leaves the gesture active so another target can be tried; an accepting
    /// target goes through the same path as [`Self::commit`].
    pub fn commit_to(&mut self, target: &DropTarget) -> Option<Delivery> {
        if self.outcome.is_some() || !target.accepts(&self.payload) {
            return None;
        }
        self.hovered = Some(target.clone());
        self.commit()
    }

    /// Cancel the drag (Escape, pointer left all windows). No delivery occurs
    /// and the source snapshot is restored. Returns false if already finished.
    pub fn cancel(&mut self) -> bool {
        if self.outcome.is_some() {
            return false;
        }
        self.ghost = false;
        self.hovered = None;
        self.state = self.snapshot.clone();
        self.outcome = Some(DndOutcome::Cancelled);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> SourceState {
        SourceState {
            items: vec!["a".into(), "b".into(), "c".into()],
            selection: vec!["b".into()],
        }
    }

    // Pin: a matching typed key on a *different* window delivers the exact
    // payload, ghost hides, and the lifted item stays removed from the source.
    #[test]
    fn typed_delivery_reaches_matching_cross_window_target() {
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        let before = source();
        assert_ne!(dnd.source_state(), &before, "begin lifts the dragged item");
        assert_eq!(dnd.source_state().items, vec!["a", "c"]);
        assert!(dnd.ghost_visible());
        assert!(dnd.ghost_label().contains("text/plain"));

        let target = DropTarget::new(WindowId(2), [PayloadType::text()]);
        dnd.hover(Some(&target));
        assert_eq!(dnd.hovered_window(), Some(WindowId(2)));
        assert!(dnd.accepts_hovered());

        let delivery = dnd.commit().expect("matching typed target accepts");
        assert_eq!(delivery.target, WindowId(2));
        assert_eq!(delivery.payload.kind, PayloadType::text());
        assert_eq!(delivery.payload.data, "b");
        assert_eq!(delivery.payload.source, WindowId(1));
        assert!(!dnd.ghost_visible());
        assert_eq!(
            dnd.outcome(),
            Some(&DndOutcome::Delivered {
                target: WindowId(2),
                kind: PayloadType::text(),
            })
        );
        // A delivered drag keeps the source detached: it is a move, not a cancel.
        assert_eq!(dnd.source_state().items, vec!["a", "c"]);
    }

    // Pin: delivery is gated on the *exact* typed key. A near-miss key and a
    // target advertising only the other kind must not receive anything.
    #[test]
    fn typed_delivery_rejects_wrong_or_near_miss_key() {
        let near_miss =
            DropTarget::new(WindowId(2), [PayloadType::new("text/plain;charset=utf-8")]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&near_miss));
        assert!(!dnd.accepts_hovered());
        // A rejected commit is a cancel: no delivery and the source is restored.
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.outcome(), Some(&DndOutcome::Cancelled));
        assert_eq!(dnd.source_state(), dnd.snapshot());
        assert_eq!(dnd.source_state(), &source());

        let uri_only = DropTarget::new(WindowId(3), [PayloadType::uri_list()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&uri_only));
        assert!(dnd.commit().is_none());
    }

    // Pin: this module is cross-window only — dropping back on the source
    // window is rejected even with a perfectly matching typed key.
    #[test]
    fn same_window_target_is_rejected() {
        let target = DropTarget::new(WindowId(1), [PayloadType::text()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&target));
        assert!(!dnd.accepts_hovered());
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.outcome(), Some(&DndOutcome::Cancelled));
    }

    // Pin: acceptance follows the *current* hovered target. Switching from an
    // accepting window to a rejecting one flips acceptance and blocks the drop —
    // a session that cached acceptance at hover time would fail this.
    #[test]
    fn target_switch_updates_acceptance() {
        let accepting = DropTarget::new(WindowId(2), [PayloadType::text()]);
        let rejecting = DropTarget::new(WindowId(3), [PayloadType::uri_list()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&accepting));
        assert!(dnd.accepts_hovered());
        assert!(dnd.ghost_visible(), "switching keeps the ghost alive");

        assert!(dnd.switch(&accepting, &rejecting));
        assert_eq!(dnd.hovered_window(), Some(WindowId(3)));
        assert!(!dnd.accepts_hovered(), "switch recomputed acceptance");
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.outcome(), Some(&DndOutcome::Cancelled));
        assert_eq!(dnd.source_state(), dnd.snapshot());

        // Stale `from` cannot drive a switch.
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        assert!(!dnd.switch(&accepting, &rejecting));
        assert_eq!(dnd.hovered_window(), None);
    }

    // Pin: hovering no target clears acceptance and a drop there cancels.
    #[test]
    fn hover_none_clears_acceptance() {
        let accepting = DropTarget::new(WindowId(2), [PayloadType::text()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&accepting));
        assert!(dnd.accepts_hovered());
        dnd.hover(None);
        assert!(!dnd.accepts_hovered());
        assert_eq!(dnd.hovered_window(), None);
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.source_state(), dnd.snapshot());
    }

    // Pin: cancel is the single restore path — it puts the lifted item and the
    // selection back, hides the ghost, and records Cancelled.
    #[test]
    fn cancel_restores_source_state() {
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        let expected = source();
        assert_ne!(dnd.source_state(), &expected, "state changed during drag");
        assert!(dnd.source_state().selection.is_empty());

        let target = DropTarget::new(WindowId(2), [PayloadType::text()]);
        dnd.hover(Some(&target));
        assert!(dnd.cancel());
        assert_eq!(
            dnd.source_state(),
            &expected,
            "cancel restored the snapshot"
        );
        assert_eq!(dnd.source_state().selection, vec!["b"]);
        assert!(!dnd.ghost_visible());
        assert_eq!(dnd.outcome(), Some(&DndOutcome::Cancelled));
        assert_eq!(dnd.hovered_window(), None);
        assert!(!dnd.is_active());
    }

    // Pin: cancel after a completed delivery cannot undo the drop, and a
    // second cancel / commit is a no-op (terminal outcome is sticky).
    #[test]
    fn terminal_outcome_is_sticky() {
        let target = DropTarget::new(WindowId(2), [PayloadType::text()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        dnd.hover(Some(&target));
        assert!(dnd.commit().is_some());
        assert!(!dnd.cancel(), "cannot cancel a delivered drag");
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.source_state().items, vec!["a", "c"]);
        assert_eq!(
            dnd.outcome().unwrap(),
            &DndOutcome::Delivered {
                target: WindowId(2),
                kind: PayloadType::text(),
            }
        );

        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        assert!(dnd.cancel());
        assert!(!dnd.cancel());
        assert!(dnd.commit().is_none());
        assert_eq!(dnd.source_state(), &source());
    }

    // Pin: keyboard/accessibility commit uses the same typed gate and is
    // non-consuming when the explicit target rejects.
    #[test]
    fn commit_to_uses_the_same_typed_gate() {
        let accepting = DropTarget::new(WindowId(2), [PayloadType::text()]);
        let rejecting = DropTarget::new(WindowId(3), [PayloadType::uri_list()]);
        let mut dnd = DndSession::begin(TypedPayload::text("b", WindowId(1)), source());
        assert!(dnd.commit_to(&rejecting).is_none());
        assert!(dnd.is_active(), "rejected explicit target leaves drag live");
        let delivery = dnd
            .commit_to(&accepting)
            .expect("accepting target delivers");
        assert_eq!(delivery.target, WindowId(2));
        assert_eq!(delivery.payload.kind, PayloadType::text());
        assert!(!dnd.ghost_visible());
    }
}
