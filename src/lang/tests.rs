use super::*;
use std::sync::Arc;

use crate::view::ViewKind;

const COUNTER: &str = r#"
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
  }
  state count: Int = 0;
  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      Button("Add", action: increment)
    }
  }
  action increment {
    count = count + 1;
  }
}
"#;

fn find_button_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.button_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

fn find_button_path_for_key(tree: &ViewTree, action: &str, key: i64) -> NodePath {
    fn walk(
        tree: &ViewTree,
        node: &crate::view::ViewNode,
        action: &str,
        key: i64,
    ) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some(action)
            && node
                .identity
                .segments
                .iter()
                .any(|segment| *segment == crate::view::NodePathSegment::Key(StableKey::from(key)))
        {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action, key))
    }
    walk(tree, &tree.root, action, key).unwrap()
}

fn find_checkbox_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.checkbox_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

#[path = "tests/async_guard.rs"]
mod async_guard;
#[path = "tests/form_validation.rs"]
mod form_validation;
#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp02.rs"]
mod grp02;
#[path = "tests/grp03.rs"]
mod grp03;
#[path = "tests/grp03_extra.rs"]
mod grp03_extra;
#[path = "tests/grp03b.rs"]
mod grp03b;
#[path = "tests/grp04.rs"]
mod grp04;
#[path = "tests/grp05.rs"]
mod grp05;
#[path = "tests/grp06.rs"]
mod grp06;
#[path = "tests/grp07.rs"]
mod grp07;
#[path = "tests/grp08.rs"]
mod grp08;
#[path = "tests/grp09.rs"]
mod grp09;
#[path = "tests/grp10.rs"]
mod grp10;
#[path = "tests/grp11.rs"]
mod grp11;
#[path = "tests/grp12.rs"]
mod grp12;
#[path = "tests/grp13.rs"]
mod grp13;
#[path = "tests/grp14.rs"]
mod grp14;
#[path = "tests/grp15.rs"]
mod grp15;
#[path = "tests/grp16.rs"]
mod grp16;
#[path = "tests/grp17.rs"]
mod grp17;
#[path = "tests/grp18.rs"]
mod grp18;
#[path = "tests/grp19.rs"]
mod grp19;
#[path = "tests/grp19b.rs"]
mod grp19b;
#[path = "tests/grp20.rs"]
mod grp20;
#[path = "tests/import_sandbox.rs"]
mod import_sandbox;
#[path = "tests/slider_style.rs"]
mod slider_style;
#[path = "tests/tabs_fallback.rs"]
mod tabs_fallback;
#[path = "tests/surface_shadow.rs"]
mod surface_shadow;
#[path = "tests/theme_tokens.rs"]
mod theme_tokens;
#[path = "tests/timeline.rs"]
mod timeline;
#[path = "tests/zstack_align.rs"]
mod zstack_align;
#[path = "tests/remaining_features.rs"]
mod remaining_features;
#[path = "tests/audit_regressions.rs"]
mod audit_regressions;


