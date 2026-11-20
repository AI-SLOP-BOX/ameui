#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn debounce_ms_keyword_on_textfield_compiles_through_ame() {
    let source = include_str!("../../../examples/search_debounce.ame");
    let runtime = crate::lang::compile("search_debounce.ame", source).expect("compiles");
    use crate::app::Viewport;
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness builds");
    let tree = harness.tree();
    fn find_text_field(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
        if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
            return Some(&node.kind);
        }
        node.children.iter().find_map(find_text_field)
    }
    let kind = find_text_field(&tree.root).expect("text field present");
    let crate::view::ViewKind::TextField { debounce_ms, .. } = kind else {
        panic!("expected text_field kind");
    };
    assert_eq!(*debounce_ms, Some(200));
}
