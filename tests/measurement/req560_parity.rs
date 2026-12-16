//! REQ-560 measurement pin: every `.ame` wrapper declaration in the source
//! must lower into a node that `AmeRuntime::view_tree()` exposes, and the pure
//! parity model must recover it with the declared options intact.
use super::*;

use ame_ui::dsl_runtime_parity as parity;

const SOURCE: &str = r#"
app Req560Parity {
  window { title: "REQ-560" size: 480, 320 min_size: 320, 200 }
  view {
    VStack(spacing: 8) {
      Text("Parity probe")
        .tooltip("Help text", shortcut: "Ctrl+H", delay: 250)
        .focus_scope(trap: true)
        .transformable(handles: [nw, se], preserve_aspect: preserve, snap_grid: 8)
    }
  }
}
"#;

fn contains_text(node: &ViewNode, text: &str) -> bool {
    if matches!(&node.kind, ViewKind::Text(value) if value == text) {
        return true;
    }
    node.children.iter().any(|child| contains_text(child, text))
}

#[test]
fn req560_all_three_declarations_lower_and_are_queryable() {
    // Compile proves the parser + type checker accept all three declarations.
    let runtime = compile("req560_parity.ame", SOURCE).expect(".ame source compiles");
    // Lowering used to reject these wrappers outright; view_tree must now build.
    let tree = runtime.view_tree().expect("all three declarations lower");

    let focus = parity::query(&tree, parity::DeclarationKind::FocusScope)
        .expect("FocusScope lowered into a queryable node");
    assert_eq!(focus.declaration, parity::DeclarationKind::FocusScope);
    assert_eq!(focus.marker, parity::FOCUS_SCOPE_MARKER);
    assert_eq!(focus.role, Some(parity::DeclarationKind::FocusScope.role()));
    assert!(ame_ui::dsl_runtime_parity::focus_scope_trap_enabled(
        &focus.detail
    ));

    let transformable = parity::query(&tree, parity::DeclarationKind::Transformable)
        .expect("Transformable lowered into a queryable node");
    assert_eq!(transformable.marker, parity::TRANSFORMABLE_MARKER);
    assert_eq!(
        transformable.role,
        Some(parity::DeclarationKind::Transformable.role())
    );
    let transform = ame_ui::dsl_runtime_parity::parse_transformable_detail(&transformable.detail)
        .expect("typed transformable marker");
    assert_eq!(transform.handles.len(), 2);
    assert!(transform.preserve_aspect);
    assert_eq!(transform.snap_grid, Some(8));

    let tooltip = parity::query(&tree, parity::DeclarationKind::Tooltip)
        .expect("Tooltip lowered into a queryable node");
    assert_eq!(tooltip.marker, parity::TOOLTIP_MARKER);
    assert_eq!(tooltip.role, Some(parity::DeclarationKind::Tooltip.role()));
    let tip = ame_ui::widget_markers::decode::<ame_ui::widget_markers::TooltipMarkerSpec>(
        &tooltip.detail,
    )
    .expect("typed tooltip marker");
    assert_eq!(tip.text, "Help text");

    // All three declarations are recovered, and the wrapped content is
    // still present (lowering did not swallow the child subtree).
    let all = parity::query_all(&tree);
    assert_eq!(all.len(), parity::DeclarationKind::ALL.len());
    assert!(
        all.iter()
            .all(|capability| tree.node(capability.id).is_some())
    );
    assert!(contains_text(&tree.root, "Parity probe"));
}

#[test]
fn req560_mapping_table_matches_lowered_nodes() {
    let runtime = compile("req560_mapping.ame", SOURCE).expect(".ame source compiles");
    let tree = runtime.view_tree().expect("tree builds");
    for mapping in parity::mappings() {
        let capability = parity::query(&tree, mapping.declaration)
            .unwrap_or_else(|| panic!("{} must be queryable", mapping.declaration));
        let node = tree
            .node(capability.id)
            .expect("capability points at a view-tree node");
        let has_modifier_slot = match mapping.declaration {
            parity::DeclarationKind::FocusScope => node
                .modifiers
                .as_deref()
                .and_then(|m| m.focus_scope.as_ref())
                .is_some(),
            parity::DeclarationKind::Transformable => node
                .modifiers
                .as_deref()
                .and_then(|m| m.transformable.as_ref())
                .is_some(),
            parity::DeclarationKind::Tooltip => {
                matches!(node.kind, ViewKind::Tooltip { .. })
                    && node
                        .modifiers
                        .as_deref()
                        .and_then(|m| m.tooltip.as_ref())
                        .is_some()
            }
        };
        assert!(
            has_modifier_slot
                || (node.kind
                    == ViewKind::Cursor {
                        name: mapping.marker.to_owned()
                    }
                    && node.accessibility.as_ref().and_then(|access| access.role)
                        == Some(mapping.role)),
            "{} must lower to typed ModifierBag/Tooltip or legacy Cursor marker",
            mapping.declaration,
        );
    }
}
