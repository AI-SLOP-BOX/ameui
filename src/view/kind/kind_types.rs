use super::{AccessibilityProperties, NodePath, StateId, ViewKind};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod serde_opt_arc {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S, T>(value: &Option<Arc<T>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        T: Serialize,
    {
        value.as_deref().serialize(serializer)
    }

    pub fn deserialize<'de, D, T>(deserializer: D) -> Result<Option<Arc<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(deserializer).map(|opt| opt.map(Arc::new))
    }
}

/// Typed extension modifiers attached to a [`ViewNode`] without overloading
/// `ViewKind::Cursor` or `accessibility.name`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModifierBag {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_scope: Option<crate::widget_markers::FocusScopeMarker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transformable: Option<crate::widget_markers::TransformableMarker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<crate::widget_markers::TooltipMarkerSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_element: Option<crate::widget_markers::SharedElementMarker>,
    /// Marks a subtree as non-interactive: it still paints (for exit/entry
    /// transitions) but registers no pointer hit targets or focus targets.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inert: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl ModifierBag {
    /// Merges non-`None` fields from `other` into `self` (`other` wins on conflict).
    pub fn merge_from(&mut self, other: Self) {
        if other.focus_scope.is_some() {
            self.focus_scope = other.focus_scope;
        }
        if other.transformable.is_some() {
            self.transformable = other.transformable;
        }
        if other.tooltip.is_some() {
            self.tooltip = other.tooltip;
        }
        if other.shared_element.is_some() {
            self.shared_element = other.shared_element;
        }
        self.inert |= other.inert;
    }
}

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
    /// Optional typed modifier bag (replaces string-encoded `ViewKind::Cursor` markers).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "serde_opt_arc"
    )]
    pub modifiers: Option<Arc<ModifierBag>>,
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

pub(super) mod arc_context_menu_items {
    use super::super::ContextMenuItem;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(
        items: &Arc<Vec<ContextMenuItem>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        items.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<Vec<ContextMenuItem>>, D::Error> {
        Vec::<ContextMenuItem>::deserialize(deserializer).map(Arc::new)
    }
}
