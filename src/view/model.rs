//! Shared serialized tree nodes, accessibility metadata, and diff records.

use super::*;
use crate::state::StateId;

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

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AccessibilityRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// Optional explicit position in keyboard Tab traversal. Equal values keep
    /// their declarative tree order; views without a value follow explicit ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_order: Option<i32>,
    /// Controls whether a view may receive pointer and/or Tab keyboard focus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_policy: Option<FocusPolicy>,
}

/// Determines how an interactive view participates in keyboard and pointer focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FocusPolicy {
    /// Receives focus from pointer interaction and Tab traversal.
    #[default]
    Strong,
    /// Receives focus from Tab traversal, but not pointer interaction.
    TabOnly,
    /// Receives focus from pointer interaction, but not Tab traversal.
    ClickOnly,
    /// Never receives keyboard or pointer focus.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityRole {
    Group,
    Heading,
    Button,
    Table,
    RowGroup,
    Row,
    ColumnHeader,
    Cell,
    Tree,
    TreeItem,
    Checkbox,
    RadioButton,
    TextField,
    TextArea,
    Slider,
    Select,
    Image,
    /// A non-interruptive live region for dynamic status updates.
    Status,
}

/// Preferred position of a portal relative to its anchor. Placement flips and
/// clamps to the visible client area when the preferred location does not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortalPlacement {
    Below,
    Above,
    Start,
    End,
}

/// Transient ID. Use `ViewNode::identity` for state associated with a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewTree {
    pub version: u32,
    pub root: ViewNode,
}

/// A conservative snapshot diff. Event callbacks are runtime-local and deliberately
/// excluded; the new snapshot's action registry must still replace the old one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDiff {
    pub from_version: u32,
    pub to_version: u32,
    pub requires_full_rebuild: bool,
    pub changes: Vec<NodeChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeChange {
    pub identity: NodePath,
    pub kind: NodeChangeKind,
    pub layout_dirty: bool,
    pub paint_dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeChangeKind {
    Inserted,
    Removed,
    Moved,
    Updated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedViewTreeVersion {
    pub found: u32,
    pub supported: u32,
}

impl std::fmt::Display for UnsupportedViewTreeVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported Ame UI tree version {}; this runtime supports version {}",
            self.found, self.supported
        )
    }
}

impl std::error::Error for UnsupportedViewTreeVersion {}
