//! Pure bridge from `.ame` component children to `crate::slotted_component`.
//!
//! When a component declares `slot`, its call-site children are real
//! [`Widget`]s. This module turns such a child subtree into a
//! [`SlotBindings`] value, validates and resolves it with the shared
//! [`resolve`](crate::slotted_component::resolve) model, and returns the
//! exposed slot so lowering can attach its accessible name to the built
//! `View` node. No view subtree is owned here; the model stays deterministic
//! and `std`-only on its side of the boundary.

use super::*;
use crate::slotted_component::{ComponentDef, ResolvedSlots, SlotBindings, SlotContent, SlotDef};

/// Name of the implicit children slot declared by every component with `slot`.
pub(crate) const CHILDREN_SLOT: &str = "children";

const MAX_LABEL_DEPTH: usize = 32;

/// Find the caller's first explicit label in a child subtree, in document
/// order. Used as the slot's accessible name; pure and bounded.
fn first_label(widget: &Widget, depth: usize) -> Option<String> {
    if depth > MAX_LABEL_DEPTH {
        return None;
    }
    let next = depth + 1;
    match widget {
        Widget::Text(text) | Widget::Title(text) | Widget::Caption(text) => Some(text.clone()),
        Widget::Button { label, content, .. } => content
            .as_deref()
            .and_then(|child| first_label(child, next))
            .or_else(|| Some(label.clone())),
        Widget::Checkbox { label, .. } | Widget::Switch { label, .. } => Some(label.clone()),
        Widget::Stack { children, .. }
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children)
        | Widget::AlignGroup(children)
        | Widget::MultiSplit { children, .. }
        | Widget::ScrollView { children, .. } => {
            children.iter().find_map(|child| first_label(child, next))
        }
        Widget::If {
            then_widget,
            else_widget,
            ..
        } => first_label(then_widget, next).or_else(|| {
            else_widget
                .as_deref()
                .and_then(|child| first_label(child, next))
        }),
        Widget::ComponentCall { children, .. } => children
            .as_deref()
            .and_then(|child| first_label(child, next)),
        Widget::ForEach { body, .. } => first_label(body, next),
        Widget::Positioned { child, .. }
        | Widget::Opacity { child, .. }
        | Widget::Cursor { child, .. }
        | Widget::Scale { child, .. }
        | Widget::Liquid { child, .. }
        | Widget::Grow { child, .. }
        | Widget::Offset { child, .. }
        | Widget::Frame { child, .. }
        | Widget::Material { child, .. }
        | Widget::DragSource { child, .. } => first_label(child, next),
        Widget::Responsive {
            narrow,
            regular,
            wide,
            ..
        } => first_label(narrow, next)
            .or_else(|| regular.as_deref().and_then(|r| first_label(r, next)))
            .or_else(|| first_label(wide, next)),
        _ => None,
    }
}

/// Resolve one real component call's children through the slot model.
///
/// The component declares exactly the implicit required `children` slot that
/// `.ame`'s `slot` keyword represents; the caller's content is the child
/// subtree and its accessible name is the first explicit label in that
/// subtree. A missing child is rejected by `resolve()` with a real diagnostic.
pub(crate) fn resolve_slot_use(
    component: &str,
    child: Option<&Widget>,
) -> Result<ResolvedSlots, String> {
    let def = ComponentDef::new(component).with_slot(SlotDef::required(CHILDREN_SLOT));
    let mut bindings = SlotBindings::new();
    if let Some(child) = child {
        let label = first_label(child, 0).unwrap_or_else(|| CHILDREN_SLOT.to_owned());
        bindings = bindings.supply(
            CHILDREN_SLOT,
            SlotContent::new(label.clone(), label.clone()),
        );
    }
    def.resolve(&bindings).map_err(|errors| {
        errors
            .iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }

    #[test]
    fn slot_model_exposes_caller_content() {
        let child = Widget::Stack {
            axis: crate::view::StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children: vec![Widget::Text("Header from caller".to_owned())],
        };
        let resolved = resolve_slot_use("Frame", Some(&child)).expect("slot resolves");
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved.content(CHILDREN_SLOT), Some("Header from caller"));
        assert_eq!(
            resolved.a11y_name(CHILDREN_SLOT),
            Some("Header from caller")
        );
        assert!(resolve_slot_use("Frame", None).is_err());
    }

    /// A real `.ame` compile lowers the component's `slot` through the shared
    /// model; the resolved accessible name and the caller's text are both
    /// observable in the built view tree.
    #[test]
    fn component_slot_resolves_into_view_tree() {
        let source = r#"
app SlotProbe {
  window { title: "Slots" size: 640, 480 min_size: 400, 300 }
  component Frame() {
    Card {
      Text("frame")
      slot
    }
  }
  view {
    Frame() {
      Text("Resolved slot content")
    }
  }
}
"#;
        let runtime = crate::lang::compile("slot_probe.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("view tree");
        assert!(contains_text(&tree.root, "Resolved slot content"));
        fn has_label(node: &crate::view::ViewNode, expected: &str) -> bool {
            node.accessibility
                .as_ref()
                .and_then(|properties| properties.name.as_deref())
                == Some(expected)
                || node.children.iter().any(|child| has_label(child, expected))
        }
        assert!(
            has_label(&tree.root, "Resolved slot content"),
            "resolved slot a11y name missing from view tree: {:#?}",
            tree.root
        );
    }
}
