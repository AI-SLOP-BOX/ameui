//! Pins split from src/lsp_features.rs for the 800-line budget.

use super::*;

mod tests {
    use super::*;

    fn pos(line: usize, character: usize) -> Position {
        Position::new(line, character)
    }

    fn labels(candidates: &[CompletionCandidate]) -> Vec<&str> {
        candidates
            .iter()
            .map(|candidate| candidate.label.as_str())
            .collect()
    }

    // -- completion filtering pins -----------------------------------------

    #[test]
    fn root_context_offers_keywords_widgets_and_modifiers_only() {
        // PIN (REQ-572, completion filtering): at the root the pool is exactly
        // keywords + widgets + modifiers; types and members are NOT offered.
        let engine = CompletionEngine::for_source("app A { view {} }");
        let items = engine.complete("vst", pos(0, 0));
        let found = labels(&items);
        assert!(found.contains(&"state"), "{found:?}");
        assert!(found.contains(&"VStack"), "{found:?}");
        assert!(found.contains(&"padding"), "{found:?}");
        assert!(!found.contains(&"Int"), "types belong to `:` context");
        assert!(!found.contains(&"text"), "members belong to `.` context");
        assert!(
            !found.contains(&"count"),
            "document symbols are expressions"
        );
    }

    #[test]
    fn prefix_filters_by_immediate_identifier_and_is_case_insensitive() {
        // PIN (REQ-572, completion filtering): filtering is a prefix match on
        // the identifier directly before the cursor, not an earlier word and
        // not a substring. Case is ignored for the match.
        let engine = CompletionEngine::new();
        let source = "  VSt";
        let items = engine.complete(source, pos(0, 5));
        let found = labels(&items);
        assert_eq!(found, vec!["VStack"], "only the V-prefix widget survives");
        assert!(
            engine
                .complete("  vst", pos(0, 5))
                .iter()
                .any(|c| c.label == "VStack")
        );

        // The prefix is the word at the cursor: `state` earlier on the line does
        // not leak into filtering.
        let source = "state VSt";
        assert_eq!(labels(&engine.complete(source, pos(0, 9))), vec!["VStack"]);
    }

    #[test]
    fn type_context_offers_only_type_names() {
        // PIN (REQ-572, completion filtering): after `:` only types (and
        // declared record names) are candidates.
        let engine = CompletionEngine::for_source("record Point {}\nstate p: ");
        assert_eq!(context_at("state p: ", pos(0, 9)), CompletionContext::Type);
        let items = engine.complete("state p: ", pos(0, 9));
        let found = labels(&items);
        assert!(found.contains(&"Int"), "{found:?}");
        assert!(
            found.contains(&"Point"),
            "declared records are types: {found:?}"
        );
        assert!(!found.contains(&"VStack"), "{found:?}");
        assert!(!found.contains(&"state"), "{found:?}");
    }

    #[test]
    fn member_context_offers_fields_only() {
        // PIN (REQ-572, completion filtering): after `.` only member names are
        // offered, so `te` matches the field `text`, never the widget `Text`.
        let source = "  badge.te";
        assert_eq!(context_at(source, pos(0, 10)), CompletionContext::Member);
        let engine = CompletionEngine::new();
        let items = engine.complete(source, pos(0, 10));
        let found = labels(&items);
        assert_eq!(
            found,
            vec!["text"],
            "member `text`, not widget `Text`: {found:?}"
        );
    }

    #[test]
    fn expression_context_offers_document_symbols_and_widgets_but_no_keywords() {
        // PIN (REQ-572, completion filtering): in an expression the engine
        // offers learned symbols plus widgets; declaration keywords are absent
        // and unrelated symbols are excluded by the prefix.
        let source = "app A {\n  state count: Int = 0;\n  state current: Int = 0;\n  action bump() {}\n  Text(cou)\n}";
        let engine = CompletionEngine::for_source(source);
        let items = engine.complete(source, pos(4, 9));
        let found = labels(&items);
        assert!(found.contains(&"count"), "{found:?}");
        assert!(
            !found.contains(&"current"),
            "prefix `cou` excludes `current`: {found:?}"
        );
        assert!(
            !found.contains(&"state"),
            "keywords are not expression candidates: {found:?}"
        );
        assert!(
            items
                .iter()
                .any(|candidate| candidate.kind == CompletionKind::Widget)
        );
        // A shorter prefix admits both `count` and `current` again.
        let shorter = engine.complete(source, pos(4, 8));
        let shorter_found = labels(&shorter);
        assert!(shorter_found.contains(&"count") && shorter_found.contains(&"current"));

        let symbols = engine.symbols();
        assert_eq!(
            symbols.len(),
            4,
            "A/count/current/bump learned once: {symbols:?}"
        );
        assert_eq!(symbols[0].label, "A");
        assert_eq!(symbols[1].kind, CompletionKind::Variable);
        assert_eq!(symbols[3].kind, CompletionKind::Function);
    }

    #[test]
    fn string_literal_and_out_of_range_positions_yield_nothing() {
        // PIN (REQ-572, completion filtering): no candidates inside a string
        // literal or on a line that does not exist.
        assert_eq!(
            context_at("Text(\"{co", pos(0, 8)),
            CompletionContext::StringLiteral
        );
        let engine = CompletionEngine::new();
        assert!(engine.complete("Text(\"{co", pos(0, 8)).is_empty());
        assert!(engine.complete("VStack", pos(50, 0)).is_empty());
    }

    // -- complete rename pins ----------------------------------------------

    const RENAME_SOURCE: &str = "app Demo {\n  state count: Int = 0;\n  Text(\"{count}\")\n  action bump() { count = count + 1; }\n}";

    #[test]
    fn rename_edits_every_reference_of_the_symbol() {
        // PIN (REQ-572, complete rename): declaration, interpolation and both
        // expression references are rewritten, with exact UTF-16 ranges.
        let plan = RenamePlan::build(RENAME_SOURCE, pos(1, 10), "total").expect("plan");
        assert_eq!(plan.old_name(), "count");
        assert_eq!(plan.new_name(), "total");
        assert_eq!(plan.len(), 4, "one edit per reference: {:?}", plan.edits());
        assert!(
            plan.edits()
                .iter()
                .all(|(_, edit)| edit.new_text == "total")
        );
        let ranges: Vec<Range> = plan.edits().iter().map(|(_, edit)| edit.range).collect();
        assert_eq!(
            ranges,
            vec![
                Range::new(pos(1, 8), pos(1, 13)),
                Range::new(pos(2, 9), pos(2, 14)),
                Range::new(pos(3, 18), pos(3, 23)),
                Range::new(pos(3, 26), pos(3, 31)),
            ],
            "{ranges:?}"
        );
    }

    #[test]
    fn rename_never_touches_substrings_of_longer_identifiers() {
        // PIN (REQ-572, complete rename): `count` must not match `counter` or
        // `account`; two declarations after it stay untouched.
        let source = "state count: Int = 0;\nstate counter: Int = 1;\nstate account: Int = 2;";
        let plan = RenamePlan::build(source, pos(0, 8), "total").expect("plan");
        assert_eq!(plan.len(), 1, "{:?}", plan.edits());
        assert_eq!(plan.edits()[0].1.range, Range::new(pos(0, 6), pos(0, 11)));
    }

    #[test]
    fn rename_ranges_use_utf16_columns() {
        // PIN (REQ-572, complete rename): a multi-byte scalar before the symbol
        // does not shift its LSP (UTF-16) character columns.
        let source = "  state 😀count: Int = 0;";
        let plan = RenamePlan::build(source, pos(0, 12), "total").expect("plan");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan.edits()[0].1.range, Range::new(pos(0, 10), pos(0, 15)));
    }

    #[test]
    fn rename_rejects_invalid_names_and_non_identifier_positions() {
        // PIN (REQ-572, complete rename): invalid identifiers and positions
        // that are not on an identifier produce no plan.
        assert!(RenamePlan::build(RENAME_SOURCE, pos(1, 10), "2bad").is_none());
        assert!(RenamePlan::build(RENAME_SOURCE, pos(1, 10), "has space").is_none());
        assert!(RenamePlan::build(RENAME_SOURCE, pos(1, 0), "total").is_none());
        assert!(RenamePlan::build(RENAME_SOURCE, pos(50, 0), "total").is_none());
    }

    #[test]
    fn rename_across_documents_collects_every_reference() {
        // PIN (REQ-572, complete rename): a workspace rename includes other
        // documents while still respecting whole-identifier boundaries.
        let documents = [
            ("a.ame", "state count: Int = 0;"),
            ("b.ame", "Text(\"{count}\")"),
            ("c.ame", "state counter: Int = 0;"),
        ];
        let plan = RenamePlan::build_across(documents, "a.ame", pos(0, 8), "total").expect("plan");
        assert_eq!(plan.len(), 2, "{:?}", plan.edits());
        assert_eq!(plan.edits()[0].0, "a.ame");
        assert_eq!(plan.edits()[1].0, "b.ame");
        assert_eq!(plan.edits_for("c.ame").len(), 0);
        assert_eq!(
            plan.edits_for("b.ame")[0].range,
            Range::new(pos(0, 7), pos(0, 12))
        );
        assert_eq!(
            plan,
            RenamePlan::build_across(documents, "a.ame", pos(0, 8), "total").unwrap()
        );
    }

    #[test]
    fn rename_skips_plain_string_literals_and_comments_but_updates_interpolations() {
        let source =
            "bind count: Int = 0;\nText(\"count\")\n// count\n/* count */\nText(\"{count}\")";
        let plan = RenamePlan::build(source, pos(0, 6), "total").expect("plan");
        let ranges: Vec<Range> = plan.edits().iter().map(|(_, edit)| edit.range).collect();
        assert_eq!(
            ranges,
            vec![
                Range::new(pos(0, 5), pos(0, 10)),
                Range::new(pos(4, 7), pos(4, 12)),
            ],
            "{ranges:?}"
        );
    }

    // -- incremental sync pins ---------------------------------------------

    #[test]
    fn sequential_changes_are_applied_against_previous_results() {
        // PIN (REQ-572, incremental sync): within one version each change sees
        // the text produced by the earlier change, not the original text.
        let mut document = IncrementalDocument::new("hello world", 1);
        document
            .apply_changes(
                2,
                [
                    TextChange::range(Range::new(pos(0, 0), pos(0, 5)), "goodbye"),
                    TextChange::range(Range::new(pos(0, 8), pos(0, 13)), "earth"),
                ],
            )
            .expect("batch applies");
        assert_eq!(document.text(), "goodbye earth");
        assert_eq!(document.version(), 2);
    }

    #[test]
    fn versions_must_strictly_advance() {
        // PIN (REQ-572, incremental sync): a batch is one new version and a
        // repeated or older version is rejected.
        let mut document = IncrementalDocument::new("x", 1);
        document.apply(2, TextChange::full("y")).expect("version 2");
        assert_eq!(document.text(), "y");
        assert_eq!(
            document.apply(2, TextChange::full("z")),
            Err(ApplyError::VersionRegression {
                current: 2,
                attempted: 2
            })
        );
        assert!(document.apply(1, TextChange::full("z")).is_err());
        document
            .apply(9, TextChange::full("z"))
            .expect("version jump");
        assert_eq!(document.version(), 9);
        assert_eq!(document.text(), "z");
    }

    #[test]
    fn a_failing_batch_is_atomic() {
        // PIN (REQ-572, incremental sync): a later failing change rolls back
        // the whole batch -- text and version both stay unchanged.
        let mut document = IncrementalDocument::new("hello\nworld", 3);
        let result = document.apply_changes(
            4,
            [
                TextChange::full("changed"),
                TextChange::range(Range::new(pos(9, 0), pos(9, 1)), "!"),
            ],
        );
        assert!(result.is_err());
        assert_eq!(document.text(), "hello\nworld");
        assert_eq!(document.version(), 3);
    }

    #[test]
    fn utf16_columns_edit_non_ascii_text_and_reject_split_surrogates() {
        // PIN (REQ-572, incremental sync): columns count UTF-16 units; a
        // column inside a surrogate pair is rejected rather than panic.
        let mut document = IncrementalDocument::new("a😀b", 1);
        assert_eq!(
            document.apply(2, TextChange::range(Range::new(pos(0, 1), pos(0, 2)), "Y")),
            Err(ApplyError::InsideChar {
                line: 0,
                character: 2
            })
        );
        assert_eq!(document.text(), "a😀b");
        assert_eq!(document.version(), 1);
        document
            .apply(2, TextChange::range(Range::new(pos(0, 1), pos(0, 3)), "X"))
            .expect("emoji replaced");
        assert_eq!(document.text(), "aXb");
        assert_eq!(document.version(), 2);
    }

    #[test]
    fn multiline_ranges_and_full_sync_are_supported() {
        // PIN (REQ-572, incremental sync): a range spanning lines removes the
        // intervening terminators, and a full change replaces everything.
        let mut document = IncrementalDocument::new("one\ntwo\nthree", 1);
        document
            .apply(2, TextChange::range(Range::new(pos(0, 3), pos(2, 0)), "|"))
            .expect("multiline replacement");
        assert_eq!(document.text(), "one|three");
        document.replace_full(3, "brand new").expect("full sync");
        assert_eq!(document.text(), "brand new");
        assert_eq!(document.version(), 3);
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        // PIN (REQ-572, incremental sync): out-of-range lines/columns and
        // reversed ranges are errors, never silent clamps or panics.
        let mut document = IncrementalDocument::new("abc\ndef", 1);
        assert!(matches!(
            document.apply(2, TextChange::range(Range::new(pos(9, 0), pos(9, 1)), "!")),
            Err(ApplyError::LineOutOfRange { .. })
        ));
        assert!(matches!(
            document.apply(2, TextChange::range(Range::new(pos(0, 0), pos(0, 9)), "!")),
            Err(ApplyError::ColumnOutOfRange { .. })
        ));
        assert_eq!(
            document.apply(2, TextChange::range(Range::new(pos(1, 1), pos(0, 1)), "!")),
            Err(ApplyError::InvalidRange)
        );
        assert_eq!(document.text(), "abc\ndef");
        assert_eq!(document.version(), 1);
    }

    #[test]
    fn document_helpers_bridge_the_three_features() {
        // The document exposes the same word-position semantics rename uses,
        // so hosts can drive rename/completion off a synced document.
        let document = IncrementalDocument::new("state count: Int = 0;", 1);
        assert_eq!(document.line(0), Some("state count: Int = 0;"));
        assert_eq!(document.word_at(pos(0, 8)).as_deref(), Some("count"));
        assert_eq!(document.word_at(pos(0, 5)).as_deref(), Some("state"));
        assert_eq!(document.word_at(pos(0, 12)).as_deref(), None);
    }

    #[test]
    fn named_argument_colon_keeps_expression_context() {
        let source = "Button(action: ";
        assert_eq!(
            context_at(source, pos(0, source.len())),
            CompletionContext::Expression
        );
        let signature = "component Card(title: ";
        assert_eq!(
            context_at(signature, pos(0, signature.len())),
            CompletionContext::Type
        );
    }

    #[test]
    fn trailing_empty_line_still_completes_at_root() {
        let source = "app A {\n";
        let engine = CompletionEngine::new();
        assert!(!engine.complete(source, pos(1, 0)).is_empty());
        assert!(!engine.complete("", pos(0, 0)).is_empty());
    }
}
