use super::*;

use crate::view::{NodePathSegment, StableKey, ViewNode};

/// REQ-495: a stale/invalid Tabs selection must fall back to the first tab
/// instead of failing the whole layout. Before the fix, `view_tree()` returned
/// `Tabs selection `missing_tab` does not match any tab ID` and `amec measure`
/// aborted with `headless layout failed`.
const SOURCE: &str = r#"
app TabsUnknownKeyProbe {
  window { title: "TabsUnknownKeyProbe" size: 320, 200 min_size: 240, 160 }
  state tab: String = "missing_tab"
  action tc { tab = "t2"; }
  view {
    Tabs(tab, action: tc) {
      Tab("t1", "First") { Text("first page") }
      Tab("t2", "Second") { Text("second page") }
    }
  }
}
"#;

fn collect_foreach<'a>(node: &'a ViewNode, out: &mut Vec<&'a ViewNode>) {
    if matches!(node.kind, ViewKind::ForEach) {
        out.push(node);
    }
    for child in &node.children {
        collect_foreach(child, out);
    }
}

fn has_text(node: &ViewNode, text: &str) -> bool {
    if matches!(&node.kind, ViewKind::Text(value) if value == text) {
        return true;
    }
    node.children.iter().any(|child| has_text(child, text))
}

#[test]
fn tabs_unknown_key_lowers_to_first_tab() {
    let runtime = compile("req495_tabs_unknown.ame", SOURCE).expect("source compiles");
    let tree = runtime
        .view_tree()
        .expect("lowers without a layout failure");

    let mut foreach_nodes = Vec::new();
    collect_foreach(&tree.root, &mut foreach_nodes);
    let foreach = foreach_nodes[0];
    assert_eq!(
        foreach.children.len(),
        1,
        "only the active tab page is mounted"
    );

    let keyed = foreach.children[0].identity.segments.iter().any(
        |segment| matches!(segment, NodePathSegment::Key(StableKey::String(id)) if id == "t1"),
    );
    assert!(
        keyed,
        "an unknown selection must fall back to the first tab key"
    );
    assert!(
        has_text(&foreach.children[0], "first page"),
        "the first tab's content must be painted, not the second"
    );
}
