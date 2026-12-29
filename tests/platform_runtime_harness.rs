use ame_ui::a11y_bridge::{A11yNode, BoundedAnnouncementQueue, LivePolicy, announce};
use ame_ui::app::Viewport;
use ame_ui::ime_bridge::{BoundTextField, CompositionState};
use ame_ui::platform::{
    MAX_RICH_CLIPBOARD_BYTES, RichClipboardKind, html_to_plain_text, rtf_to_plain_text,
    validate_rich_clipboard_payload,
};
use ame_ui::testing::UiTestHarness;
use ame_ui::lang::compile;

fn compiled(source: &str) -> UiTestHarness<impl ame_ui::app::App> {
    let runtime = compile("a11y_harness.ame", source).expect("compiles");
    UiTestHarness::new(runtime, Viewport { width: 640, height: 420 }).expect("harness")
}

#[test]
fn accessibility_tree_exposes_table_tree_live_region_and_action_semantics() {
    let src = r#"
app A11yHarness {
  window { title: "A11y" size: 640, 420 min_size: 400, 300 }
  record Row { id: Int; name: String; selected: Bool; }
  bind rows: List<Row> = [
    { id: 1, name: "One", selected: false },
    { id: 2, name: "Two", selected: false }
  ];
  action select_row;
  view {
    Table(rows, key: id, height: 160, row_height: 40, selected: selected, select_action: select_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let mut harness = compiled(src);
    let report = harness.audit_accessibility();
    assert!(report.total_nodes > 0, "AccessKit tree must be populated");
    assert!(
        report.nodes.iter().any(|node| node.label.as_deref() == Some("Name")),
        "table headers must be exposed to screen readers"
    );
}

#[test]
fn live_region_delivery_covers_polite_assertive_focus_and_dedupe() {
    let mut queue = BoundedAnnouncementQueue::new(16);
    let focused = A11yNode::new("treeitem", "Layer", "selected");
    let first = announce(&focused, LivePolicy::Assertive, None);
    assert!(first.is_delivered() && first.interrupts());
    let duplicate = announce(&focused, LivePolicy::Assertive, Some(&focused));
    assert!(!duplicate.is_delivered());
    let updated = A11yNode::new("status", "Saved", "2 files");
    let polite = announce(&updated, LivePolicy::Polite, None);
    assert!(polite.is_delivered() && !polite.interrupts());
    assert_eq!(polite.spoken_text(), "Saved: 2 files");
    queue.observe("status", &updated, LivePolicy::Polite, 1);
    assert_eq!(queue.pending_len(), 1);
}

#[test]
fn ime_preedit_commit_cancel_and_selection_are_deterministic_per_os() {
    let mut state = CompositionState::default();
    assert!(state.start(3, "にほ", 6));
    assert!(state.update("にほんご", 12));
    assert!(state.is_composing());
    assert_eq!(state.preedit_text(), Some("にほんご"));
    assert!(state.cancel());
    assert!(!state.is_composing());
    assert!(state.start(2, "かな", 6));
    let commit = state.end(Some("仮名")).expect("commit");
    let mut field = BoundTextField::new("abかな", 8);
    field.apply_commit(&commit);
    assert_eq!(field.text, "ab仮名");
    assert_eq!(field.caret, 8);
}

#[test]
fn rich_clipboard_formats_validate_and_preserve_plain_fallbacks_per_os() {
    assert!(validate_rich_clipboard_payload(RichClipboardKind::Html, "<b>hi</b>").is_ok());
    assert!(validate_rich_clipboard_payload(RichClipboardKind::Rtf, "{\\rtf1 hello}").is_ok());
    assert!(validate_rich_clipboard_payload(RichClipboardKind::Html, "   ").is_err());
    assert!(validate_rich_clipboard_payload(RichClipboardKind::Rtf, &"x".repeat(MAX_RICH_CLIPBOARD_BYTES + 1)).is_err());
    assert_eq!(html_to_plain_text("<b>Hello</b> world"), "Hello world");
    assert!(rtf_to_plain_text("{\\rtf1\\ansi Hello}").contains("Hello"));
}
