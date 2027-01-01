use super::*;

#[cfg(test)]
mod search_debouncer_tests {
    use super::SearchDebouncer;
    use crate::wasm_time::Instant;
    use std::time::Duration;

    #[test]
    fn accepts_only_after_full_quiet_window() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(100));
        debouncer.push_at("alpha", start);
        assert_eq!(debouncer.accept_at(start + Duration::from_millis(99)), None);
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(100)),
            Some("alpha")
        );
        // Consumed: a second accept does not re-emit.
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(200)),
            None
        );
        assert_eq!(debouncer.accepted(), 1);
    }

    #[test]
    fn new_input_cancels_pending_and_restarts_quiet_window() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(100));
        assert_eq!(debouncer.push_at("alpha", start), 1);
        debouncer.push_at("beta", start + Duration::from_millis(50));
        debouncer.push_at("gamma", start + Duration::from_millis(75));
        assert_eq!(debouncer.sequence(), 3);
        // The old candidate would now be due, but it was cancelled by newer
        // input; only the latest value may be accepted.
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(110)),
            None
        );
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(175)),
            Some("gamma")
        );
        assert_eq!(debouncer.peek(), None);
        assert!(!debouncer.is_pending());
    }

    #[test]
    fn cancel_drops_pending_without_accepting() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(10));
        debouncer.push_at(7u32, start);
        assert!(debouncer.cancel());
        assert_eq!(debouncer.accept_at(start + Duration::from_secs(1)), None);
        assert!(!debouncer.cancel());
        assert_eq!(debouncer.accepted(), 0);
    }

    #[test]
    fn flush_bypasses_quiet_window_and_zero_window_is_immediate() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_secs(60));
        debouncer.push_at("now", start);
        assert_eq!(debouncer.flush(), Some("now"));

        let mut immediate = SearchDebouncer::new(Duration::ZERO);
        immediate.push_at("live", start);
        assert_eq!(immediate.quiet(), Duration::ZERO);
        assert_eq!(immediate.accept_at(start), Some("live"));
    }

    #[test]
    fn peek_does_not_consume_the_candidate() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(20));
        debouncer.push_at("sticky", start);
        assert_eq!(debouncer.peek(), Some(&"sticky"));
        assert!(debouncer.is_pending());
        assert_eq!(debouncer.peek(), Some(&"sticky"));
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(20)),
            Some("sticky")
        );
    }
}

#[cfg(test)]
mod list_diff_tests {
    use super::{ListDiff, ListEdit};

    fn moves(diff: &ListDiff<&str>) -> usize {
        diff.edits()
            .iter()
            .filter(|edit| matches!(edit, ListEdit::Move { .. }))
            .count()
    }

    #[test]
    fn identical_lists_emit_only_retains() {
        let diff = ListDiff::compute(&["a", "b", "c"], &["a", "b", "c"]);
        assert!(diff.is_identity());
        assert_eq!(diff.structural_len(), 0);
        assert_eq!(diff.len(), 3);
        assert!(diff.verify(&["a", "b", "c"], &["a", "b", "c"]));
    }

    #[test]
    fn append_emits_only_one_insert() {
        let old = ["a", "b"];
        let new = ["a", "b", "c"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits(),
            &[
                ListEdit::Retain {
                    key: "a",
                    old_index: 0,
                    new_index: 0
                },
                ListEdit::Retain {
                    key: "b",
                    old_index: 1,
                    new_index: 1
                },
                ListEdit::Insert {
                    key: "c",
                    new_index: 2
                },
            ]
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn removal_emits_only_one_remove() {
        let old = ["a", "b", "c"];
        let new = ["a", "c"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits().first(),
            Some(&ListEdit::Remove {
                key: "b",
                old_index: 1
            })
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn rotation_emits_a_single_move_not_a_full_rebuild() {
        let old = ["a", "b", "c", "d"];
        let new = ["b", "c", "d", "a"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(moves(&diff), 1, "LCS keeps b/c/d, only a moves");
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits().last(),
            Some(&ListEdit::Move {
                key: "a",
                old_index: 0,
                new_index: 3
            })
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn filter_and_reorder_reuses_surviving_rows() {
        let old = ["a", "b", "c", "d"];
        let new = ["d", "b"];
        let diff = ListDiff::compute(&old, &new);
        // a and c are removed, d moves to the front, b is retained.
        assert_eq!(diff.structural_len(), 3);
        assert_eq!(moves(&diff), 1);
        assert!(diff.edits().iter().any(ListEdit::is_retain));
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn disjoint_lists_have_no_retained_rows() {
        let old = ["a", "b"];
        let new = ["c", "d"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 4);
        assert!(!diff.edits().iter().any(ListEdit::is_retain));
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn duplicate_keys_are_matched_by_occurrence() {
        let old = ["a", "a", "b"];
        let new = ["a", "b", "a"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1, "one move suffices");
        assert_eq!(moves(&diff), 1);
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn apply_to_keys_reproduces_the_new_order() {
        let old = ["田中", "佐藤", "鈴木"];
        let new = ["鈴木", "田中"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.apply_to_keys(&old), new);
        assert_eq!(diff.old_len(), 3);
        assert_eq!(diff.new_len(), 2);
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn empty_lists_are_identity() {
        let diff = ListDiff::<u32>::compute(&[], &[]);
        assert!(diff.is_identity());
        assert_eq!(diff.len(), 0);
        assert!(diff.verify(&[], &[]));
    }
}

#[cfg(test)]
mod affected_views_tests {
    use super::{affected_views, binding_dep_matches};

    #[test]
    fn only_dependent_views_are_marked() {
        let deps = vec![
            ("header", vec!["revenue".to_string()]),
            ("sidebar", vec!["nav".to_string()]),
            ("list", vec!["query".to_string()]),
            ("detail", vec!["query".to_string(), "selected".to_string()]),
        ];
        let affected = affected_views(&deps, &["query"]);
        assert_eq!(affected, ["list", "detail"].into_iter().collect());
    }

    #[test]
    fn nested_binding_matches_ancestors_and_descendants() {
        assert!(binding_dep_matches("user", "user.name"));
        assert!(binding_dep_matches("user.name", "user"));
        assert!(binding_dep_matches("user.name", "user.name.first"));
        assert!(!binding_dep_matches("username", "user.name"));
        assert!(!binding_dep_matches("user.age", "user.name"));
        assert!(!binding_dep_matches("order.total", "user.name"));

        let deps = vec![
            ("root_user", vec!["user".to_string()]),
            ("name", vec!["user.name".to_string()]),
            ("age", vec!["user.age".to_string()]),
            ("username", vec!["username".to_string()]),
            ("order", vec!["order.total".to_string()]),
        ];
        let affected = affected_views(&deps, &["user.name"]);
        assert_eq!(affected, ["root_user", "name"].into_iter().collect());
    }

    #[test]
    fn empty_changed_marks_nothing() {
        let deps = vec![("list", vec!["query".to_string()])];
        let names: [&str; 0] = [];
        assert!(affected_views(&deps, &names).is_empty());
    }

    #[test]
    fn multiple_changed_bindings_are_unioned_and_deduplicated() {
        let deps = vec![
            ("list", vec!["query".to_string()]),
            ("nav", vec!["route".to_string()]),
            ("both", vec!["query".to_string(), "route".to_string()]),
        ];
        let affected = affected_views(&deps, &["query".to_string(), "route".to_string()]);
        assert_eq!(affected, ["both", "list", "nav"].into_iter().collect());
    }
}
