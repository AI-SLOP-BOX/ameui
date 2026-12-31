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
use crate::lang::ast::ComponentSlot;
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
        Widget::SlotContent { child, .. } => first_label(child, next),
        Widget::ForEach { body, .. } => first_label(body, next),
        Widget::Positioned { child, .. }
        | Widget::Opacity { child, .. }
        | Widget::Cursor { child, .. }
        | Widget::Scale { child, .. }
        | Widget::Liquid { child, .. }
        | Widget::Grow { child, .. }
        | Widget::FillAvailable { child, .. }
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

/// Extract the caller-supplied slot content from a component call's children.
///
/// A plain child block supplies the default `children` slot; `slot name { ... }`
/// blocks supply named slots in call-site order.
pub(crate) fn slot_supplies<'a>(
    call_children: Option<&'a Widget>,
) -> Result<Vec<(String, &'a Widget)>, String> {
    let Some(widget) = call_children else {
        return Ok(Vec::new());
    };
    if let Widget::SlotContent { name, child } = widget {
        return Ok(vec![(name.clone(), child.as_ref())]);
    }
    if let Widget::Stack { children, .. } = widget
        && children
            .iter()
            .any(|child| matches!(child, Widget::SlotContent { .. }))
    {
        let mut supplies = Vec::with_capacity(children.len());
        for child in children {
            match child {
                Widget::SlotContent { name, child } => {
                    supplies.push((name.clone(), child.as_ref()))
                }
                _ => {
                    return Err(
                        "named slot content blocks cannot be mixed with plain children".to_owned(),
                    );
                }
            }
        }
        return Ok(supplies);
    }
    Ok(vec![(CHILDREN_SLOT.to_owned(), widget)])
}

fn join_slot_errors(errors: Vec<crate::slotted_component::SlotDiagnostic>) -> String {
    errors
        .iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Validate one real component call's slot content against the component's
/// declaration and return the resolved slots in declaration order.
pub(crate) fn resolve_component_call(
    component: &str,
    slots: &[ComponentSlot],
    call_children: Option<&Widget>,
) -> Result<ResolvedSlots, String> {
    let mut def = ComponentDef::new(component);
    for slot in slots {
        def = def.with_slot(if slot.required {
            SlotDef::required(&slot.name)
        } else {
            SlotDef::optional(&slot.name)
        });
    }
    let mut bindings = SlotBindings::new();
    for (name, child) in slot_supplies(call_children)? {
        let label = first_label(child, 0).unwrap_or_else(|| name.clone());
        bindings = bindings.supply(name, SlotContent::new(label.clone(), label));
    }
    def.resolve(&bindings).map_err(join_slot_errors)
}

/// Resolve one supplied slot's content through the slot model so lowering can
/// use its exposed accessible name.
pub(crate) fn resolve_slot_use(
    slot_name: &str,
    child: Option<&Widget>,
) -> Result<ResolvedSlots, String> {
    let def = ComponentDef::new("slot").with_slot(SlotDef::required(slot_name));
    let mut bindings = SlotBindings::new();
    if let Some(child) = child {
        let label = first_label(child, 0).unwrap_or_else(|| slot_name.to_owned());
        bindings = bindings.supply(slot_name, SlotContent::new(label.clone(), label));
    }
    def.resolve(&bindings).map_err(join_slot_errors)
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
        let resolved = resolve_slot_use(CHILDREN_SLOT, Some(&child)).expect("slot resolves");
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved.content(CHILDREN_SLOT), Some("Header from caller"));
        assert_eq!(
            resolved.a11y_name(CHILDREN_SLOT),
            Some("Header from caller")
        );
        assert!(resolve_slot_use(CHILDREN_SLOT, None).is_err());
    }

    fn texts_in_order(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            texts_in_order(child, out);
        }
    }

    const NAMED_SLOTS_SOURCE: &str = r#"
app NamedSlotsProbe {
  window { title: "Named slots" size: 640, 480 min_size: 400, 300 }
  component Panel(title: String) {
    Card {
      Text(title)
      slot header
      slot body
      slot footer optional
    }
  }
  view {
    Panel(title: "Named panel") {
      slot header { Text("Header text") }
      slot body { Text("Body text") }
    }
  }
}
"#;

    /// Parser + lowering lower named slots in declaration order and expose
    /// the caller's accessible names in the rendered tree.
    #[test]
    fn named_slots_lower_in_declaration_order_with_a11y_names() {
        let runtime = crate::lang::compile("named_slots.ame", NAMED_SLOTS_SOURCE)
            .expect("named slots compile");
        let tree = runtime.view_tree().expect("view tree");
        let mut texts = Vec::new();
        texts_in_order(&tree.root, &mut texts);
        let header = texts
            .iter()
            .position(|t| t == "Header text")
            .expect("header");
        let body = texts.iter().position(|t| t == "Body text").expect("body");
        assert!(header < body, "header must precede body: {texts:?}");
        fn has_label(node: &crate::view::ViewNode, expected: &str) -> bool {
            node.accessibility
                .as_ref()
                .and_then(|properties| properties.name.as_deref())
                == Some(expected)
                || node.children.iter().any(|child| has_label(child, expected))
        }
        assert!(has_label(&tree.root, "Header text"));
        assert!(has_label(&tree.root, "Body text"));
    }

    #[test]
    fn optional_named_slot_may_be_supplied_too() {
        let source = r#"
app OptionalSlotProbe {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) {
      slot header
      slot footer optional
    }
  }
  view {
    Panel() {
      slot header { Text("Header") }
      slot footer { Text("Footer") }
    }
  }
}
"#;
        let runtime = crate::lang::compile("optional_slot.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("view tree");
        assert!(contains_text(&tree.root, "Header"));
        assert!(contains_text(&tree.root, "Footer"));
    }

    #[test]
    fn duplicate_slot_declaration_is_a_parser_error() {
        let source = r#"
app DuplicateSlotDecl {
  window { title: "Dup" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) {
      slot header
      slot header
    }
  }
  view { Panel() { slot header { Text("x") } } }
}
"#;
        let error = crate::lang::compile("dup_slot_decl.ame", source).unwrap_err();
        assert!(
            error.to_string().contains("duplicate slot name `header`"),
            "{error}"
        );
    }

    #[test]
    fn missing_required_named_slot_is_rejected() {
        let source = r#"
app MissingSlot {
  window { title: "Missing" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) {
      slot header
      slot body optional
    }
  }
  view { Panel() { slot body { Text("Body") } } }
}
"#;
        let error = crate::lang::compile("missing_slot.ame", source).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("required slot 'header' was not supplied"),
            "{error}"
        );
    }

    #[test]
    fn unknown_and_duplicate_slot_supplies_are_rejected() {
        let unknown = r#"
app UnknownSlot {
  window { title: "Unknown" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) { slot header }
  }
  view { Panel() { slot extra { Text("Extra") } } }
}
"#;
        let error = crate::lang::compile("unknown_slot.ame", unknown).unwrap_err();
        assert!(
            error.to_string().contains("unknown slot 'extra'"),
            "{error}"
        );

        let duplicate = r#"
app DuplicateSlotSupply {
  window { title: "Dup" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) { slot header }
  }
  view {
    Panel() {
      slot header { Text("One") }
      slot header { Text("Two") }
    }
  }
}
"#;
        let error = crate::lang::compile("dup_slot_supply.ame", duplicate).unwrap_err();
        assert!(
            error.to_string().contains("slot 'header' supplied twice"),
            "{error}"
        );
    }

    #[test]
    fn default_and_named_slots_cannot_be_mixed() {
        let source = r#"
app MixedSlots {
  window { title: "Mixed" size: 640, 480 min_size: 400, 300 }
  component Panel() {
    VStack(spacing: 0) {
      slot
      slot header
    }
  }
  view { Panel() { Text("x") } }
}
"#;
        let error = crate::lang::compile("mixed_slots.ame", source).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("cannot mix the default `slot` with named slots"),
            "{error}"
        );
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
