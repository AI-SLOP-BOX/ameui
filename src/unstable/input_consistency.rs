//! REQ-550: pure input-consistency policy — captured drag begin/update/commit/
//! cancel (Escape / outside-window cancel), typed cross-window D&D, modifier
//! fine-tune and one-undo-per-drag with selection/scroll preservation.
//!
//! No winit event loop, OS drag image or rendering is wired here: hosts feed OS
//! callbacks in and read decisions back. [`DragTransaction`] snapshots the
//! editor at `begin`, folds many `update` samples into one [`DragCommit`], and
//! restores on cancel; [`CrossWindowDrag`] routes a typed [`DragPayload`] only
//! to a target advertising the same [`PayloadType`]; [`Modifiers`] drive the
//! fine-tune step; [`UndoSnapshot`] / [`DragUndoManager`] make undo rewind only
//! the value, keeping the current selection and scroll.
//!
//! ```
//! use ame_ui::input_consistency::*;
//! let mut mgr = DragUndoManager::new(EditState::new(
//!     10.0f64, Selection::new([1, 2]), ScrollPos { x: 0.0, y: 40.0 },
//! ));
//! assert!(mgr.begin(WindowId(1)));
//! for value in [12.0, 18.0, 25.0] { assert!(mgr.update(value)); }
//! assert!(mgr.commit().is_some());
//! assert_eq!(mgr.undo_len(), 1, "a whole drag is one undo step");
//! assert!(mgr.undo().is_some());
//! assert_eq!(mgr.state().value, 10.0);
//! ```

/// Identifier of an OS window. Used for pointer-capture ownership and as the
/// source/target of a typed cross-window drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

// ---------------------------------------------------------------------------
// Modifier keys -> fine tuning / duplicate / snap suspension
// ---------------------------------------------------------------------------

/// Modifier-key state as carried by a click, drag or scroll event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(u8);

impl Modifiers {
    /// Shift: precision adjust and temporary snap suspension.
    pub const SHIFT: Self = Self(1);
    /// Control (Cmd on macOS): duplicate the dragged item.
    pub const CTRL: Self = Self(2);
    /// Alt/Option: fine adjustment.
    pub const ALT: Self = Self(4);
    /// Meta/Super: reserved for host accelerators; does not change the step.
    pub const META: Self = Self(8);

    /// Build from a raw bit mask, ignoring undefined bits.
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & 0x0f)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Step multiplier implied by a modifier set. Alt or Shift request precision;
/// both together are finer still. Ctrl (duplicate) and Meta do not change the
/// step. The values are part of the pinned input contract.
pub fn fine_tune_scale(modifiers: Modifiers) -> f64 {
    let alt = modifiers.contains(Modifiers::ALT);
    let shift = modifiers.contains(Modifiers::SHIFT);
    match (alt, shift) {
        (true, true) => 0.01,
        (true, false) | (false, true) => 0.1,
        (false, false) => 1.0,
    }
}

/// Apply modifier-driven fine tuning to a base delta (e.g. pixels -> value).
pub fn fine_tune_delta(base_delta: f64, modifiers: Modifiers) -> f64 {
    base_delta * fine_tune_scale(modifiers)
}

/// Whether the modifier set asks for the dragged item to be duplicated.
pub fn wants_duplicate(modifiers: Modifiers) -> bool {
    modifiers.contains(Modifiers::CTRL)
}

/// Whether snapping should be temporarily bypassed for this sample.
pub fn snap_suspended(modifiers: Modifiers) -> bool {
    modifiers.contains(Modifiers::SHIFT)
}

// ---------------------------------------------------------------------------
// Typed cross-window drag and drop
// ---------------------------------------------------------------------------

/// A typed key identifying the kind of data a drag carries. Two windows can
/// only exchange a payload when the target advertises the exact same key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

    pub fn key(&self) -> &str {
        &self.0
    }
}

/// A typed payload travelling between windows during a drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragPayload {
    pub kind: PayloadType,
    pub data: String,
    pub source: WindowId,
}

impl DragPayload {
    pub fn new(kind: PayloadType, data: impl Into<String>, source: WindowId) -> Self {
        Self {
            kind,
            data: data.into(),
            source,
        }
    }
}

/// A drop target's acceptance rule: a window plus the typed keys it accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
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

    /// True only when this target accepts the payload's exact typed key.
    pub fn accepts(&self, payload: &DragPayload) -> bool {
        self.accepts.contains(&payload.kind)
    }
}

/// How a cross-window drag ended. Reported so a host can run its own cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossWindowOutcome {
    /// The pointer was released over an accepting target; it now owns the data.
    Delivered { target: WindowId },
    /// Escape, pointer leaving the window, or a non-accepting drop.
    Cancelled,
}

/// A typed cross-window drag session: ghost visibility, the currently hovered
/// target (which may switch mid-drag) and pointer-vs-keyboard commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossWindowDrag {
    payload: DragPayload,
    ghost: bool,
    hovered: Option<WindowId>,
    accepted: bool,
    outcome: Option<CrossWindowOutcome>,
}

impl CrossWindowDrag {
    /// Begin a drag; the ghost is visible until commit or cancel.
    pub fn begin(payload: DragPayload) -> Self {
        Self {
            payload,
            ghost: true,
            hovered: None,
            accepted: false,
            outcome: None,
        }
    }

    /// Pointer moved over a (possibly different) target window. Passing `None`
    /// means the pointer is over no registered target (e.g. outside all windows).
    pub fn hover(&mut self, target: Option<&DropTarget>) {
        if self.outcome.is_some() {
            return;
        }
        match target {
            Some(target) => {
                self.hovered = Some(target.window);
                self.accepted = target.accepts(&self.payload);
            }
            None => {
                self.hovered = None;
                self.accepted = false;
            }
        }
    }

    /// Whether the currently hovered target would accept this payload.
    pub fn accepts_hovered(&self) -> bool {
        self.accepted
    }

    /// The window currently under the pointer, if any.
    pub fn hovered_window(&self) -> Option<WindowId> {
        self.hovered
    }

    pub fn ghost_visible(&self) -> bool {
        self.ghost
    }

    pub fn outcome(&self) -> Option<CrossWindowOutcome> {
        self.outcome
    }

    /// Release the pointer / press Enter over the hovered target. Delivers the
    /// typed payload only if the target accepts it; otherwise cancels.
    pub fn commit(&mut self) -> Option<(WindowId, DragPayload)> {
        if self.outcome.is_some() {
            return None;
        }
        self.ghost = false;
        if self.accepted {
            let target = self.hovered.expect("accepted implies a hovered target");
            self.outcome = Some(CrossWindowOutcome::Delivered { target });
            Some((target, self.payload.clone()))
        } else {
            self.outcome = Some(CrossWindowOutcome::Cancelled);
            None
        }
    }

    /// Keyboard commit to an explicit target, used by accessibility/ keyboard
    /// drag paths that do not have a hovered pointer position.
    pub fn commit_to(&mut self, target: &DropTarget) -> Option<(WindowId, DragPayload)> {
        if self.outcome.is_some() || !target.accepts(&self.payload) {
            return None;
        }
        self.hovered = Some(target.window);
        self.accepted = true;
        self.commit()
    }

    /// Cancel the drag (Escape or pointer left the window). No delivery occurs.
    pub fn cancel(&mut self) -> bool {
        if self.outcome.is_some() {
            return false;
        }
        self.ghost = false;
        self.accepted = false;
        self.outcome = Some(CrossWindowOutcome::Cancelled);
        true
    }
}

// ---------------------------------------------------------------------------
// Editor state and undo snapshot
// ---------------------------------------------------------------------------

/// A stable selection: ids in selection order plus the focus item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub ids: Vec<u64>,
    pub anchor: Option<u64>,
}

impl Selection {
    pub fn new(ids: impl IntoIterator<Item = u64>) -> Self {
        let ids: Vec<u64> = ids.into_iter().collect();
        let anchor = ids.last().copied();
        Self { ids, anchor }
    }
}

/// Scroll offset, kept as f64 so hosts can supply high-DPI fractional values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollPos {
    pub x: f64,
    pub y: f64,
}

/// The state a drag mutates. Only `value` changes per drag sample; `selection`
/// and `scroll` are independent view state that must survive undo.
#[derive(Clone, Debug, PartialEq)]
pub struct EditState<V> {
    pub value: V,
    pub selection: Selection,
    pub scroll: ScrollPos,
}

impl<V> EditState<V> {
    pub fn new(value: V, selection: Selection, scroll: ScrollPos) -> Self {
        Self {
            value,
            selection,
            scroll,
        }
    }
}

/// The pre-drag snapshot. Captures all three fields so a cancel can fully roll
/// back, while value-only undo preserves the live selection and scroll.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoSnapshot<V> {
    pub value: V,
    pub selection: Selection,
    pub scroll: ScrollPos,
}

impl<V: Clone> UndoSnapshot<V> {
    pub fn capture(state: &EditState<V>) -> Self {
        Self {
            value: state.value.clone(),
            selection: state.selection.clone(),
            scroll: state.scroll,
        }
    }

    /// Restore only the value. Undo/redo use this so the user's current
    /// selection and scroll position are preserved across the operation.
    pub fn restore_value(&self, state: &mut EditState<V>) {
        state.value = self.value.clone();
    }

    /// Restore all three fields — the full rollback used on cancel.
    pub fn restore_all(&self, state: &mut EditState<V>) {
        state.value = self.value.clone();
        state.selection = self.selection.clone();
        state.scroll = self.scroll;
    }
}

// ---------------------------------------------------------------------------
// Drag transaction: begin / update / commit / cancel
// ---------------------------------------------------------------------------

/// Why an in-flight drag was cancelled. Escape and leaving the window are the
/// two host events that must be funnelled through the same cancel path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelReason {
    /// Escape key pressed during the gesture.
    Escape,
    /// Pointer left the capturing window (or capture/focus was lost).
    PointerLeftWindow,
    /// Host requested cancellation for another reason.
    Explicit,
}

/// Lifecycle of a captured drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPhase {
    Active,
    Committed,
    Cancelled(CancelReason),
}

/// The single undo entry produced by one completed multi-sample drag.
#[derive(Clone, Debug, PartialEq)]
pub struct DragCommit<V> {
    /// Pre-drag state (value + selection + scroll) restored by one undo.
    pub before: UndoSnapshot<V>,
    /// Final value at release (reapplied by redo).
    pub after: V,
    /// Number of pointer samples folded into this entry.
    pub samples: usize,
}

/// One captured gesture. `begin` snapshots the editor, every `update` only
/// advances the latest value, and `commit` emits exactly one [`DragCommit`].
#[derive(Clone, Debug, PartialEq)]
pub struct DragTransaction<V> {
    source: WindowId,
    baseline: UndoSnapshot<V>,
    latest: V,
    samples: usize,
    phase: DragPhase,
}

impl<V: Clone> DragTransaction<V> {
    /// Open a drag on `source`, snapshotting the current editor state.
    pub fn begin(source: WindowId, state: &EditState<V>) -> Self {
        let baseline = UndoSnapshot::capture(state);
        Self {
            source,
            latest: baseline.value.clone(),
            baseline,
            samples: 0,
            phase: DragPhase::Active,
        }
    }

    /// The window that captured the pointer for this gesture.
    pub fn source(&self) -> WindowId {
        self.source
    }

    pub fn baseline(&self) -> &UndoSnapshot<V> {
        &self.baseline
    }

    pub fn latest(&self) -> &V {
        &self.latest
    }

    pub fn samples(&self) -> usize {
        self.samples
    }

    pub fn phase(&self) -> DragPhase {
        self.phase
    }

    pub fn is_active(&self) -> bool {
        self.phase == DragPhase::Active
    }

    /// Record another sample. Returns `false` once the gesture is finished.
    pub fn update(&mut self, value: V) -> bool {
        if !self.is_active() {
            return false;
        }
        self.latest = value;
        self.samples += 1;
        true
    }

    /// Finish the gesture as one undo entry. A drag with no samples commits
    /// nothing (a plain click is not an edit).
    pub fn commit(&mut self) -> Option<DragCommit<V>> {
        if !self.is_active() {
            return None;
        }
        self.phase = DragPhase::Committed;
        if self.samples == 0 {
            return None;
        }
        Some(DragCommit {
            before: self.baseline.clone(),
            after: self.latest.clone(),
            samples: self.samples,
        })
    }

    /// Cancel through the unified path. Restores the snapshot via
    /// [`Self::restore_after_cancel`] and never produces an undo entry.
    pub fn cancel(&mut self, reason: CancelReason) -> bool {
        if !self.is_active() {
            return false;
        }
        self.phase = DragPhase::Cancelled(reason);
        true
    }

    pub fn cancel_escape(&mut self) -> bool {
        self.cancel(CancelReason::Escape)
    }

    pub fn cancel_outside_window(&mut self) -> bool {
        self.cancel(CancelReason::PointerLeftWindow)
    }

    /// Fully roll the editor back after a cancel. Returns `false` unless the
    /// gesture actually ended in cancellation.
    pub fn restore_after_cancel(&self, state: &mut EditState<V>) -> bool {
        if matches!(self.phase, DragPhase::Cancelled(_)) {
            self.baseline.restore_all(state);
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Undo manager: one entry per drag, selection/scroll preserved by undo
// ---------------------------------------------------------------------------

/// Owns the live editor state plus the undo/redo stacks built from committed
/// drags. Each drag produces exactly one entry; undo/redo rewind only `value`.
#[derive(Clone, Debug, PartialEq)]
pub struct DragUndoManager<V> {
    state: EditState<V>,
    undo: Vec<DragCommit<V>>,
    redo: Vec<DragCommit<V>>,
    active: Option<DragTransaction<V>>,
}

impl<V: Clone> DragUndoManager<V> {
    pub fn new(state: EditState<V>) -> Self {
        Self {
            state,
            undo: Vec::new(),
            redo: Vec::new(),
            active: None,
        }
    }

    pub fn state(&self) -> &EditState<V> {
        &self.state
    }

    /// Mutable view, used by hosts to move selection/scroll while a drag runs.
    pub fn state_mut(&mut self) -> &mut EditState<V> {
        &mut self.state
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }

    /// Open a captured drag at the current editor state.
    pub fn begin(&mut self, source: WindowId) -> bool {
        if self.active.is_some() {
            return false;
        }
        let txn = DragTransaction::begin(source, &self.state);
        self.active = Some(txn);
        true
    }

    /// Feed a sample: advance the transaction and update the live value only.
    pub fn update(&mut self, value: V) -> bool {
        let Some(txn) = self.active.as_mut() else {
            return false;
        };
        if !txn.update(value.clone()) {
            return false;
        }
        self.state.value = value;
        true
    }

    /// Commit the drag as exactly one undo entry.
    pub fn commit(&mut self) -> Option<DragCommit<V>> {
        let mut txn = self.active.take()?;
        let commit = txn.commit()?;
        self.undo.push(commit.clone());
        self.redo.clear();
        Some(commit)
    }

    /// Cancel via a specific reason: restore the full pre-drag snapshot and
    /// leave no undo entry behind.
    pub fn cancel(&mut self, reason: CancelReason) -> bool {
        let Some(mut txn) = self.active.take() else {
            return false;
        };
        if !txn.cancel(reason) {
            return false;
        }
        txn.restore_after_cancel(&mut self.state);
        true
    }

    pub fn cancel_escape(&mut self) -> bool {
        self.cancel(CancelReason::Escape)
    }

    pub fn cancel_outside_window(&mut self) -> bool {
        self.cancel(CancelReason::PointerLeftWindow)
    }

    /// Undo one drag: restore the pre-drag *value* but keep the current
    /// selection and scroll position.
    pub fn undo(&mut self) -> Option<DragCommit<V>> {
        if let Some(txn) = self.active.take() {
            txn.baseline().restore_value(&mut self.state);
        }
        let commit = self.undo.pop()?;
        commit.before.restore_value(&mut self.state);
        self.redo.push(commit.clone());
        Some(commit)
    }

    /// Redo one drag: reapply the final value, again keeping selection/scroll.
    pub fn redo(&mut self) -> Option<DragCommit<V>> {
        self.active = None;
        let commit = self.redo.pop()?;
        self.state.value = commit.after.clone();
        self.undo.push(commit.clone());
        Some(commit)
    }

    /// Full-snapshot undo: restores value, selection and scroll to pre-drag.
    /// Provided for hosts that explicitly want view state rewound as well.
    pub fn undo_full_snapshot(&mut self) -> Option<DragCommit<V>> {
        self.active = None;
        let commit = self.undo.pop()?;
        commit.before.restore_all(&mut self.state);
        self.redo.push(commit.clone());
        Some(commit)
    }
}

#[cfg(test)]
#[path = "input_consistency/tests.rs"]
mod input_consistency_tests;

#[cfg(test)]
mod undo_during_drag_tests {
    use super::*;

    #[test]
    fn empty_undo_restores_active_drag_baseline() {
        let mut m = DragUndoManager::new(EditState::new(
            10.0f64,
            Selection::new([1]),
            ScrollPos { x: 0.0, y: 0.0 },
        ));
        m.begin(WindowId(1));
        m.update(25.0);
        assert!(m.undo().is_none());
        assert_eq!(m.state().value, 10.0);
        assert!(m.commit().is_none());
    }

    #[test]
    fn redo_during_active_drag_cancels_stale_transaction() {
        let mut m = DragUndoManager::new(EditState::new(
            0,
            Selection::new([]),
            ScrollPos { x: 0.0, y: 0.0 },
        ));
        m.begin(WindowId(1));
        m.update(10);
        m.commit();
        m.undo();
        m.begin(WindowId(1));
        m.update(5);
        assert!(m.redo().is_some());
        assert!(m.commit().is_none());
        assert_eq!(m.state().value, 10);
    }

    #[test]
    fn undo_during_active_drag_cancels_stale_transaction() {
        let mut m = DragUndoManager::new(EditState::new(
            0,
            Selection::new([]),
            ScrollPos { x: 0.0, y: 0.0 },
        ));
        m.begin(WindowId(1));
        m.update(10);
        m.commit();
        m.begin(WindowId(1));
        m.update(20);
        m.undo();
        assert!(m.commit().is_none());
        assert_eq!(m.state().value, 0);
    }
}
