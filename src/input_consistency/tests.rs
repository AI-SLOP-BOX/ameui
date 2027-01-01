//! REQ-550: input-consistency pins (split for the 800-line budget).

use super::*;

mod tests {
    use super::*;

    fn state() -> EditState<f64> {
        EditState::new(
            10.0,
            Selection::new([1, 2, 3]),
            ScrollPos { x: 0.0, y: 120.0 },
        )
    }

    // PIN (completion condition): a five-sample drag is ONE undo entry; undo
    // restores the value while keeping the current selection and scroll. This
    // fails if any sample records its own step or undo clobbers view state.
    #[test]
    fn multi_sample_drag_is_one_undo_and_undo_keeps_selection_and_scroll() {
        let mut mgr = DragUndoManager::new(state());
        assert!(mgr.begin(WindowId(7)));
        for value in [12.0, 24.0, 36.0, 48.0, 60.0] {
            assert!(mgr.update(value));
        }
        // Selection/scroll changed by the user mid-drag must survive undo.
        mgr.state_mut().selection = Selection::new([9, 10]);
        mgr.state_mut().scroll = ScrollPos { x: 15.0, y: 480.0 };
        let commit = mgr.commit().expect("release commits");
        assert_eq!(
            (commit.samples, commit.before.value, commit.after),
            (5, 10.0, 60.0)
        );
        assert_eq!(mgr.undo_len(), 1, "five samples -> one entry");
        let kept_selection = mgr.state().selection.clone();
        let kept_scroll = mgr.state().scroll;
        assert!(mgr.undo().is_some());
        assert_eq!(mgr.state().value, 10.0, "one undo restores the value");
        assert_eq!(mgr.state().selection, kept_selection, "selection kept");
        assert_eq!(mgr.state().scroll, kept_scroll, "scroll kept");
        assert_eq!((mgr.undo_len(), mgr.redo_len()), (0, 1));
        mgr.redo();
        assert_eq!(mgr.state().value, 60.0);
        assert_eq!(mgr.state().selection, kept_selection);
        assert_eq!(mgr.state().scroll, kept_scroll);
    }

    // PIN: full-snapshot undo additionally rewinds selection and scroll.
    #[test]
    fn undo_full_snapshot_restores_selection_and_scroll() {
        let mut mgr = DragUndoManager::new(state());
        mgr.begin(WindowId(1));
        mgr.update(42.0);
        mgr.state_mut().selection = Selection::new([77]);
        mgr.state_mut().scroll = ScrollPos { x: 3.0, y: 999.0 };
        mgr.commit();
        assert!(mgr.undo_full_snapshot().is_some());
        assert_eq!(mgr.state().value, 10.0);
        assert_eq!(mgr.state().selection, Selection::new([1, 2, 3]));
        assert_eq!(mgr.state().scroll, ScrollPos { x: 0.0, y: 120.0 });
    }

    // PIN: several drags yield several entries; back-to-back undo walks values.
    #[test]
    fn separate_drags_produce_separate_undo_entries() {
        let mut mgr = DragUndoManager::new(state());
        for target in [20.0, 30.0, 40.0] {
            assert!(mgr.begin(WindowId(2)));
            for value in [target - 2.0, target] {
                assert!(mgr.update(value));
            }
            assert!(mgr.commit().is_some());
        }
        assert_eq!(mgr.undo_len(), 3);
        for expected in [30.0, 20.0, 10.0] {
            mgr.undo();
            assert_eq!(mgr.state().value, expected);
        }
        assert_eq!(mgr.undo_len(), 0);
    }

    // PIN: Escape and pointer-left cancel restore the pre-drag state, emit no
    // entry; a click with no samples commits nothing.
    #[test]
    fn cancel_paths_restore_and_never_commit() {
        let mut mgr = DragUndoManager::new(state());
        assert!(mgr.begin(WindowId(3)));
        mgr.update(11.0);
        mgr.update(99.0);
        mgr.state_mut().scroll = ScrollPos { x: 50.0, y: 50.0 };
        assert!(mgr.cancel_escape());
        assert_eq!(mgr.state().value, 10.0);
        assert_eq!(mgr.state().scroll, ScrollPos { x: 0.0, y: 120.0 });
        assert_eq!(mgr.undo_len(), 0);
        assert!(!mgr.is_dragging());
        assert!(!mgr.cancel_escape(), "cancelling twice is a no-op");
        assert!(mgr.begin(WindowId(3)));
        mgr.update(88.0);
        assert!(mgr.cancel_outside_window());
        assert_eq!(mgr.state().value, 10.0);
        assert_eq!(mgr.undo_len(), 0);
        assert!(mgr.begin(WindowId(3)));
        assert!(mgr.commit().is_none(), "a no-sample click is not an edit");
        assert_eq!(mgr.undo_len(), 0);
    }

    // PIN: Escape and leaving the window share one cancel path with a reason.
    #[test]
    fn transaction_phase_and_cancel_reason_are_distinct() {
        let mut txn = DragTransaction::begin(WindowId(4), &state());
        assert_eq!(txn.phase(), DragPhase::Active);
        assert!(txn.update(1.0) && txn.update(2.0));
        assert_eq!(txn.samples(), 2);
        assert!(txn.cancel_outside_window());
        assert_eq!(
            txn.phase(),
            DragPhase::Cancelled(CancelReason::PointerLeftWindow)
        );
        assert!(!txn.update(3.0), "no updates after cancel");
        assert!(txn.commit().is_none(), "no commit after cancel");
        let mut other = DragTransaction::begin(WindowId(4), &state());
        other.cancel_escape();
        assert_eq!(other.phase(), DragPhase::Cancelled(CancelReason::Escape));
    }

    // PIN: pointer capture is exclusive and a finished transaction is inert.
    #[test]
    fn capture_is_exclusive_and_finished_transactions_reject_input() {
        let mut mgr = DragUndoManager::new(state());
        assert!(mgr.begin(WindowId(5)));
        assert!(!mgr.begin(WindowId(6)), "one capture at a time");
        assert!(mgr.update(15.0));
        let commit = mgr.commit().expect("commit");
        assert_eq!(commit.before.selection, Selection::new([1, 2, 3]));
        assert!(!mgr.update(123.0), "late sample ignored");
        assert!(mgr.commit().is_none(), "double commit ignored");
    }

    // PIN: a typed payload reaches only a target advertising the same key.
    #[test]
    fn typed_payload_is_only_delivered_to_accepting_target() {
        let payload = DragPayload::new(PayloadType::uri_list(), "file:///a.wav", WindowId(1));
        let mut drag = CrossWindowDrag::begin(payload.clone());
        assert!(drag.ghost_visible());
        let rejecting = DropTarget::new(WindowId(2), vec![PayloadType::text()]);
        drag.hover(Some(&rejecting));
        assert_eq!(drag.hovered_window(), Some(WindowId(2)));
        assert!(!drag.accepts_hovered());
        assert!(drag.commit().is_none(), "wrong type is not delivered");
        assert_eq!(drag.outcome(), Some(CrossWindowOutcome::Cancelled));
        assert!(!drag.ghost_visible());
        let accepting = DropTarget::new(WindowId(3), vec![PayloadType::uri_list()]);
        let mut drag = CrossWindowDrag::begin(payload);
        drag.hover(Some(&accepting));
        assert!(drag.accepts_hovered());
        let (target, delivered) = drag.commit().expect("matching type delivered");
        assert_eq!(target, WindowId(3));
        assert_eq!(delivered.kind, PayloadType::uri_list());
        assert_eq!(delivered.data, "file:///a.wav");
        assert_eq!(delivered.source, WindowId(1));
        assert_eq!(
            drag.outcome(),
            Some(CrossWindowOutcome::Delivered {
                target: WindowId(3)
            })
        );
        assert!(drag.commit().is_none(), "commit is terminal");
    }

    // PIN: the hovered target can switch mid-drag; delivery goes to the last one.
    #[test]
    fn target_window_can_switch_during_drag() {
        let payload = DragPayload::new(PayloadType::text(), "hello", WindowId(9));
        let a = DropTarget::new(WindowId(10), vec![PayloadType::text()]);
        let b = DropTarget::new(
            WindowId(11),
            vec![PayloadType::text(), PayloadType::uri_list()],
        );
        let mut drag = CrossWindowDrag::begin(payload);
        drag.hover(Some(&a));
        assert_eq!(drag.hovered_window(), Some(WindowId(10)));
        drag.hover(Some(&b));
        assert_eq!(drag.hovered_window(), Some(WindowId(11)));
        let (target, _) = drag.commit().expect("delivered to last hovered target");
        assert_eq!(target, WindowId(11), "target switched mid-drag");
    }

    // PIN: keyboard commit to an explicit target works; Escape cancels without delivery.
    #[test]
    fn keyboard_commit_and_escape_cancel() {
        let payload = DragPayload::new(PayloadType::text(), "copy me", WindowId(1));
        let target = DropTarget::new(WindowId(2), vec![PayloadType::text()]);
        let mut drag = CrossWindowDrag::begin(payload.clone());
        let (to, _) = drag.commit_to(&target).expect("keyboard commit");
        assert_eq!(to, WindowId(2));
        let mut drag = CrossWindowDrag::begin(payload);
        assert!(drag.cancel());
        assert_eq!(drag.outcome(), Some(CrossWindowOutcome::Cancelled));
        assert!(!drag.ghost_visible());
        assert!(
            drag.commit_to(&target).is_none(),
            "cancelled drag cannot commit"
        );
    }

    // PIN: modifiers map to fine-tune steps, duplicate intent, snap suspension.
    #[test]
    fn modifiers_drive_fine_tune_duplicate_and_snap() {
        assert_eq!(fine_tune_scale(Modifiers::default()), 1.0);
        assert_eq!(fine_tune_scale(Modifiers::SHIFT), 0.1);
        assert_eq!(fine_tune_scale(Modifiers::ALT), 0.1);
        assert_eq!(
            fine_tune_scale(Modifiers::ALT.union(Modifiers::SHIFT)),
            0.01
        );
        assert_eq!(fine_tune_delta(100.0, Modifiers::ALT), 10.0);
        assert_eq!(fine_tune_delta(100.0, Modifiers::default()), 100.0);
        assert!(wants_duplicate(Modifiers::CTRL));
        assert!(!wants_duplicate(Modifiers::SHIFT));
        assert!(snap_suspended(Modifiers::SHIFT));
        assert!(!snap_suspended(Modifiers::ALT));
        let all = Modifiers::from_bits(0xff);
        assert_eq!(
            all,
            Modifiers::SHIFT
                .union(Modifiers::CTRL)
                .union(Modifiers::ALT)
                .union(Modifiers::META)
        );
    }
}
