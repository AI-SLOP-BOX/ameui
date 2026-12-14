use serde::{Deserialize, Serialize};
use super::{AccessibilityProperties, NodePath, StateId, ViewKind};

/// A tree node with a transient event ID and a structural state identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewNode {
    /// Preorder ID used to route events in this particular built tree.
    pub id: ViewId,
    /// Structural identity used to retain view-local state across rebuilds.
    pub identity: NodePath,
    /// Runtime-local state reads performed while this node's declarative expression ran.
    #[serde(skip)]
    pub dependencies: Vec<StateId>,
    pub kind: ViewKind,
    /// Optional semantic role and spoken text for assistive technologies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility: Option<AccessibilityProperties>,
    pub children: Vec<ViewNode>,
}

/// Transient ID. Use `ViewNode::identity` for state associated with a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

/// Controls when a `ScrollView` or `HorizontalScrollView` paints its scrollbar (#113).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollbarVisibility {
    #[default]
    Auto,
    Always,
    Never,
}

pub(super) fn is_default_scrollbar(v: &ScrollbarVisibility) -> bool {
    *v == ScrollbarVisibility::Auto
}

pub(super) fn default_true() -> bool {
    true
}
