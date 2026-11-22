//! REQ-560 — `.ame` declarations vs. runtime capabilities for the three
//! wrapper modifiers that used to be parse-only.
//!
//! This module is the **pure model** side of the slice: it names the three
//! declarations, the `ViewKind`/accessibility surface they lower into, and
//! exposes a read-only query over a built [`ViewTree`]. The lowering itself
//! lives in `lang::lower::widgets::modifiers` and uses the marker constants
//! exported here, so the two sides cannot drift silently.
//!
//! Why a marker: adding dedicated `ViewKind` variants would force a wire/schema
//! bump and renderer/hit-test changes across many crates. The reserved
//! `ViewKind::Cursor` marker is an existing single-child node that carries a
//! string identity without painting or changing layout; the declaration's
//! options ride on `ViewNode::accessibility.name`. Hosts can therefore answer
//! "was this declaration lowered, and with what arguments?" from
//! `AmeRuntime::view_tree()` alone. The marker is parity metadata — it is not
//! a claim that focus trapping or transform handles are fully implemented.

use std::fmt;

use crate::view::{AccessibilityRole, ViewKind, ViewNode, ViewTree};

/// Reserved `ViewKind::Cursor` names emitted by the lowering. Kept short and
/// `[a-zA-Z0-9_-]`-only so the view builder's cursor-name validation accepts
/// them (REQ-560).
pub const FOCUS_SCOPE_MARKER: &str = "ame_focus_scope";
pub const TRANSFORMABLE_MARKER: &str = "ame_transformable";
pub const TOOLTIP_MARKER: &str = "ame_tooltip";

/// The three `.ame` wrapper declarations covered by REQ-560.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclarationKind {
    FocusScope,
    Transformable,
    Tooltip,
}

impl DeclarationKind {
    pub const ALL: [Self; 3] = [Self::FocusScope, Self::Transformable, Self::Tooltip];

    /// The modifier spelling in `.ame` source.
    pub fn source_name(self) -> &'static str {
        match self {
            Self::FocusScope => ".focus_scope(...)",
            Self::Transformable => ".transformable(...)",
            Self::Tooltip => ".tooltip(...)",
        }
    }

    /// The reserved `ViewKind::Cursor` name the lowering must emit.
    pub const fn marker_name(self) -> &'static str {
        match self {
            Self::FocusScope => FOCUS_SCOPE_MARKER,
            Self::Transformable => TRANSFORMABLE_MARKER,
            Self::Tooltip => TOOLTIP_MARKER,
        }
    }

    /// Screen-reader role attached to the marker node. Group denotes a scope
    /// boundary (focus/transform); Status denotes a hover hint (tooltip).
    pub const fn role(self) -> AccessibilityRole {
        match self {
            Self::FocusScope | Self::Transformable => AccessibilityRole::Group,
            Self::Tooltip => AccessibilityRole::Status,
        }
    }
}

impl fmt::Display for DeclarationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.source_name())
    }
}

/// Immutable description of the declaration -> runtime mapping. The pin uses
/// this table to prove all three declarations are covered, while `query`
/// proves the corresponding nodes really exist in a built tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityMapping {
    pub declaration: DeclarationKind,
    pub view_kind: &'static str,
    pub marker: &'static str,
    pub role: AccessibilityRole,
}

impl CapabilityMapping {
    pub(crate) const fn new(declaration: DeclarationKind) -> Self {
        Self {
            view_kind: "ViewKind::Cursor",
            marker: declaration.marker_name(),
            role: declaration.role(),
            declaration,
        }
    }
}

/// Canonical mapping table — one row per REQ-560 declaration.
pub fn mappings() -> [CapabilityMapping; 3] {
    [
        CapabilityMapping::new(DeclarationKind::FocusScope),
        CapabilityMapping::new(DeclarationKind::Transformable),
        CapabilityMapping::new(DeclarationKind::Tooltip),
    ]
}

/// A declaration instance recovered from a runtime view tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeCapability {
    pub declaration: DeclarationKind,
    /// Lowered `ViewId` of the marker node.
    pub id: crate::view::ViewId,
    /// Marker name found on the `ViewKind::Cursor` node.
    pub marker: String,
    /// Role carried by the marker node.
    pub role: Option<AccessibilityRole>,
    /// Declaration options, carried in `ViewNode::accessibility.name`.
    pub detail: String,
}

impl RuntimeCapability {
    fn new(node: &ViewNode, declaration: DeclarationKind, name: &str) -> Self {
        let (role, detail) = node
            .accessibility
            .as_ref()
            .map(|a| (a.role, a.name.clone().unwrap_or_default()))
            .unwrap_or((None, String::new()));
        Self {
            declaration,
            id: node.id,
            marker: name.to_owned(),
            role,
            detail,
        }
    }
}

fn matches_marker(node: &ViewNode, marker: &str) -> Option<RuntimeCapability> {
    if let ViewKind::Cursor { name } = &node.kind
        && name == marker
    {
        let declaration = DeclarationKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.marker_name() == marker)?;
        return Some(RuntimeCapability::new(node, declaration, name));
    }
    node.children
        .iter()
        .find_map(|child| matches_marker(child, marker))
}

/// Query a built tree for one lowered declaration. `None` means the source
/// declaration was not lowered (or was lowered into a different surface).
pub fn query(tree: &ViewTree, declaration: DeclarationKind) -> Option<RuntimeCapability> {
    matches_marker(&tree.root, declaration.marker_name())
}

/// Query every lowered REQ-560 declaration, in source/preorder order.
pub fn query_all(tree: &ViewTree) -> Vec<RuntimeCapability> {
    fn visit(node: &ViewNode, out: &mut Vec<RuntimeCapability>) {
        if let ViewKind::Cursor { name } = &node.kind
            && let Some(declaration) = DeclarationKind::ALL
                .iter()
                .copied()
                .find(|kind| kind.marker_name() == name)
        {
            out.push(RuntimeCapability::new(node, declaration, name));
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(&tree.root, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_covers_each_declaration_once_with_distinct_markers() {
        assert_eq!(mappings().len(), DeclarationKind::ALL.len());
        let mut markers = std::collections::BTreeSet::new();
        for mapping in mappings() {
            assert!(DeclarationKind::ALL.contains(&mapping.declaration));
            assert_eq!(mapping.marker, mapping.declaration.marker_name());
            assert_eq!(mapping.role, mapping.declaration.role());
            assert_eq!(mapping.view_kind, "ViewKind::Cursor");
            assert!(
                mapping
                    .marker
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                && mapping.marker.len() <= 64,
                "marker must satisfy View::Cursor validation"
            );
            assert!(markers.insert(mapping.marker), "duplicate marker");
        }
    }
}
