//! REQ-544 DSL lowering tests: multi-select bindings and reorder targets
//! must reach the real view tree, not disappear as lowering no-ops.

use crate::view::ViewKind;

fn compile_view(source: &str) -> crate::view::ViewTree {
    crate::lang::compile("reorder_repro.ame", source)
        .unwrap_or_else(|error| panic!("compiles: {error:?}"))
        .view_tree()
        .expect("view tree builds")
}

fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
    out.push(node);
    for child in &node.children {
        walk(child, out);
    }
}

fn nodes(tree: &crate::view::ViewTree) -> Vec<&crate::view::ViewNode> {
    let mut out = Vec::new();
    walk(&tree.root, &mut out);
    out
}

const REPRO: &str = r#"
app ReorderRepro {
  window { title: "Multi-Select & Reorder Tree Repro" size: 520, 320 min_size: 360, 220 }
  theme dark;
  record LayerRow { id: String; name: String; }
  record SelectionKey { id: String; }
  bind layers: List<LayerRow> = [
    { id: "l1", name: "Glow Beam" },
    { id: "l2", name: "3D Extrude" },
    { id: "l3", name: "Nebula BG" }
  ];
  bind selected_ids: List<SelectionKey> = [ { id: "l2" } ];
  action drag_started;
  action layer_dropped;
  action row_selected;
  view {
    ForEach(layers, item, key: id, selection: selected_ids, select_action: row_selected) {
      ReorderTarget(action: layer_dropped, key: item.id, group: layers, selected: false) {
        DragSource(item.id, action: drag_started) { Text(item.name) }
      }
    }
  }
}
"#;

#[test]
fn for_each_selection_and_reorder_target_lower_to_real_view_properties() {
    let tree = compile_view(REPRO);
    tree.validate().expect("tree validates");
    let nodes = nodes(&tree);

    // The bound selection list marks exactly the "l2" row as selected.
    let selected_rows: Vec<_> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            ViewKind::SelectionItem {
                key,
                action_id,
                selected,
                ..
            } if action_id == "row_selected" => Some((key.as_str(), *selected)),
            _ => None,
        })
        .collect();
    assert_eq!(selected_rows, [("l1", false), ("l2", true), ("l3", false)]);

    // ReorderTarget lowers to an insertion-marker DropTarget with a stable
    // keyed SelectionItem wrapper, so host / headless tests can find both.
    let drop = nodes
        .iter()
        .find(|node| matches!(&node.kind, ViewKind::DropTarget { .. }))
        .expect("ReorderTarget lowers to a DropTarget");
    let ViewKind::DropTarget {
        action_id,
        accepts,
        preview,
    } = &drop.kind
    else {
        unreachable!()
    };
    assert_eq!(action_id, "layer_dropped");
    assert!(accepts.contains(&crate::view::DropAccept::Internal));
    assert_eq!(*preview, crate::view::DropPreview::InsertionMarker);
    assert!(
        nodes.iter().any(
            |node| matches!(&node.kind, ViewKind::SelectionItem { key, group, .. }
                if key == "l2" && group == "layers")
        ),
        "keyed reorder target must carry its stable key and group"
    );
}

#[test]
fn reorderable_modifier_wraps_each_for_each_row() {
    let tree = compile_view(
        r#"
app ReorderModifierRepro {
  window { title: "Reorderable modifier" size: 400, 300 min_size: 320, 240 }
  theme dark;
  record LayerRow { id: String; name: String; }
  bind layers: List<LayerRow> = [
    { id: "a", name: "A" },
    { id: "b", name: "B" }
  ];
  action layer_dropped;
  view {
    ForEach(layers, item, key: id) {
      Card { Text(item.name) }
    }.reorderable(action: layer_dropped, key: item.id, group: layers)
  }
}
"#,
    );
    tree.validate().expect("tree validates");
    let nodes = nodes(&tree);
    assert_eq!(
        nodes
            .iter()
            .filter(|node| matches!(&node.kind, ViewKind::DropTarget { .. }))
            .count(),
        2,
        "one keyed drop target per materialized row"
    );
    assert!(
        nodes
            .iter()
            .any(|node| matches!(&node.kind, ViewKind::SelectionItem { key, .. } if key == "b"))
    );
}

#[test]
fn inside_insertion_hint_lowers_to_hierarchy_highlight() {
    let tree = compile_view(
        r#"
app InsideInsertionRepro {
  window { title: "Inside insertion" size: 400, 300 min_size: 320, 240 }
  theme dark;
  action layer_dropped;
  view {
    ReorderTarget(action: layer_dropped, key: "root", insertion: inside) {
      Text("Parent row")
    }
  }
}
"#,
    );
    tree.validate().expect("tree validates");
    assert!(nodes(&tree).iter().any(
        |node| matches!(&node.kind, ViewKind::DropTarget { preview, .. }
            if *preview == crate::view::DropPreview::Highlight)
    ));
}
