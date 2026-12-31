use ame_ui::a11y_bridge::{A11yNode, BoundedAnnouncementQueue, LivePolicy, announce};
use ame_ui::app::Viewport;
use ame_ui::ime_bridge::{BoundTextField, CompositionState};
use ame_ui::lang::compile;
use ame_ui::platform::{
    MAX_RICH_CLIPBOARD_BYTES, RichClipboardKind, html_to_plain_text, rtf_to_plain_text,
    validate_rich_clipboard_payload,
};
use ame_ui::semantic_export::semantic_tree;
use ame_ui::testing::UiTestHarness;
use ame_ui::view::{AccessibilityLive, AccessibilityRole, ButtonView, View, ViewKind};

fn compiled(source: &str) -> UiTestHarness<impl ame_ui::app::App> {
    let runtime = compile("a11y_harness.ame", source).expect("compiles");
    UiTestHarness::new(
        runtime,
        Viewport {
            width: 640,
            height: 420,
        },
    )
    .expect("harness")
}

fn find_node_by_label<'a>(
    node: &'a ame_ui::view::ViewNode,
    label: &str,
) -> Option<&'a ame_ui::view::ViewNode> {
    if let ViewKind::Button {
        label: button_label,
        ..
    } = &node.kind
        && button_label == label
    {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_node_by_label(child, label))
}

const TABLE_SOURCE: &str = r#"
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

const TREE_SOURCE: &str = r#"
app A11yTreeHarness {
  window { title: "A11y Tree" size: 640, 420 min_size: 400, 300 }
  record NodeRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; }
  bind nodes: List<NodeRow> = [
    { id: 1, label: "Root", depth: 0, has_children: true, expanded: true, selected: false },
    { id: 2, label: "Child", depth: 1, has_children: false, expanded: false, selected: true }
  ];
  action toggle_node;
  action select_node;
  view {
    Tree(
      nodes,
      height: 200, row_height: 36, overscan: 2,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_node, toggle_action: toggle_node
    )
  }
}
"#;

#[test]
fn accessibility_tree_exposes_table_tree_live_region_and_action_semantics() {
    let mut harness = compiled(TABLE_SOURCE);
    let report = harness.audit_accessibility();
    assert!(report.total_nodes > 0, "AccessKit tree must be populated");
    let table = report
        .nodes
        .iter()
        .find(|node| node.role == "Table")
        .expect("table node");
    assert_eq!(table.row_count, Some(3), "header row plus two data rows");
    assert_eq!(table.column_count, Some(1));
    let header = report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Name"))
        .expect("table header must be exposed to screen readers");
    assert_eq!(header.role, "ColumnHeader");
    assert_eq!(header.row_index, Some(0));
    assert_eq!(header.column_index, Some(0));
    let cell = report
        .nodes
        .iter()
        .find(|node| node.role == "Cell" && node.label.as_deref() == Some("One"))
        .expect("table cell node");
    assert_eq!(cell.row_index, Some(1));
    assert_eq!(cell.column_index, Some(0));
    let row = report
        .nodes
        .iter()
        .find(|node| node.role == "Row" && node.label.as_deref() == Some("Row 1 of 2"))
        .expect("table row node");
    assert_eq!(row.row_index, Some(1));
    assert!(row.actions.iter().any(|action| action == "click"));
    assert!(row.actions.iter().any(|action| action == "focus"));

    let tree = semantic_tree(harness.tree(), 1.0);
    let tree_nodes = tree.as_array().expect("semantic array");
    let table = tree_nodes
        .iter()
        .find(|node| node["role"] == "table")
        .expect("semantic table");
    assert_eq!(table["row_count"], 3);
    assert_eq!(table["column_count"], 1);
    let cell = tree_nodes
        .iter()
        .find(|node| node["role"] == "cell" && node["label"] == "One")
        .expect("semantic cell");
    assert_eq!(cell["row_index"], 1);
    assert_eq!(cell["column_index"], 0);
}

#[test]
fn accessibility_tree_exposes_tree_roles_levels_and_expansion() {
    let mut harness = compiled(TREE_SOURCE);
    let report = harness.audit_accessibility();
    assert!(
        report.nodes.iter().any(|node| node.role == "Tree"),
        "tree container must be exposed with Role::Tree"
    );
    let root = report
        .nodes
        .iter()
        .find(|node| node.role == "TreeItem" && node.label.as_deref() == Some("Root"))
        .expect("root tree item");
    assert_eq!(root.level, Some(0));
    assert_eq!(root.expanded, Some(true));
    assert!(root.actions.iter().any(|action| action == "expand"));
    assert!(root.actions.iter().any(|action| action == "collapse"));
    let child = report
        .nodes
        .iter()
        .find(|node| node.role == "TreeItem" && node.label.as_deref() == Some("Child"))
        .expect("child tree item");
    assert_eq!(child.level, Some(1));
    assert_eq!(child.expanded, None);
    assert_eq!(child.selected, Some(true));
    assert!(child.actions.iter().any(|action| action == "click"));
    assert!(child.actions.iter().any(|action| action == "focus"));

    let tree = semantic_tree(harness.tree(), 1.0);
    let tree_nodes = tree.as_array().expect("semantic array");
    let root = tree_nodes
        .iter()
        .find(|node| node["role"] == "tree_item" && node["label"] == "Root")
        .expect("semantic tree item");
    assert_eq!(root["level"], 0);
    assert_eq!(root["expanded"], true);
    assert!(
        root["actions"]
            .as_array()
            .expect("actions")
            .iter()
            .any(|action| action == "expand")
    );
}

#[test]
fn accessibility_tree_and_semantic_export_cover_live_regions_focus_and_actions() {
    let mut harness = UiTestHarness::from_view_factory(
        || {
            View::VStack(vec![
                View::accessible(
                    View::Text("Saved".to_owned()),
                    AccessibilityRole::Status,
                    "Status",
                )
                .with_live(AccessibilityLive::Polite),
                View::Button(ButtonView::new("Run").action_id("run"))
                    .with_custom_accessibility_action("Run again", "run_again"),
            ])
        },
        Viewport {
            width: 320,
            height: 200,
        },
        1.0,
    )
    .expect("harness");
    let report = harness.audit_accessibility();
    let status = report
        .nodes
        .iter()
        .find(|node| node.role == "Status")
        .expect("status node");
    assert_eq!(status.live.as_deref(), Some("polite"));
    let button = report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Run"))
        .expect("run button");
    assert!(button.focusable);
    assert!(button.actions.iter().any(|action| action == "click"));
    assert_eq!(button.custom_actions, vec!["Run again".to_owned()]);

    let clicked_id = find_node_by_label(&harness.tree().root, "Run")
        .expect("button node in view tree")
        .id;
    assert!(harness.click_interactive(clicked_id).expect("click"));
    let report = harness.audit_accessibility();
    assert_eq!(
        report.focus,
        Some(
            report
                .nodes
                .iter()
                .find(|node| node.label.as_deref() == Some("Run"))
                .expect("focused button node")
                .id
        )
    );

    let semantic = semantic_tree(harness.tree(), 1.0);
    let nodes = semantic.as_array().expect("semantic array");
    let status = nodes
        .iter()
        .find(|node| node["role"] == "status")
        .expect("semantic status");
    assert_eq!(status["live"], "polite");
    let button = nodes
        .iter()
        .find(|node| node["role"] == "button" && node["label"] == "Run")
        .expect("semantic button");
    assert_eq!(
        button["actions"],
        serde_json::json!(["click", "focus", "custom_action"])
    );
    assert_eq!(button["custom_actions"][0]["action_id"], "run_again");
}

#[test]
fn live_region_updates_flow_through_the_real_accesskit_tree() {
    let mut harness = UiTestHarness::from_view_factory(
        || {
            View::accessible(
                View::Text("Saved".to_owned()),
                AccessibilityRole::Status,
                "Status",
            )
            .with_live(AccessibilityLive::Polite)
        },
        Viewport {
            width: 320,
            height: 200,
        },
        1.0,
    )
    .expect("harness");
    let _ = harness.accessibility_tree_update();
    let announcements = harness.take_a11y_announcements();
    assert_eq!(announcements.len(), 1);
    assert!(announcements[0].1.is_delivered());
    assert_eq!(announcements[0].1.spoken_text(), "Status: Saved");

    let _ = harness.accessibility_tree_update();
    let duplicate = harness.take_a11y_announcements();
    assert!(
        duplicate.is_empty(),
        "unchanged live region must not re-announce"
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
    assert!(
        validate_rich_clipboard_payload(
            RichClipboardKind::Rtf,
            &"x".repeat(MAX_RICH_CLIPBOARD_BYTES + 1)
        )
        .is_err()
    );
    assert_eq!(html_to_plain_text("<b>Hello</b> world"), "Hello world");
    assert!(rtf_to_plain_text("{\\rtf1\\ansi Hello}").contains("Hello"));
}
