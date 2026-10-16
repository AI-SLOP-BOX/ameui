//! Flexbox layout tree backed by Taffy.

use taffy::{
    AvailableSpace, NodeId, Style, TaffyTree,
    geometry::{Point, Size},
};

/// A node's computed position and size in the layout coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutBox {
    pub location: Point<f32>,
    pub size: Size<f32>,
}

/// Builds and computes a Flexbox tree for one frame or retained view tree.
#[derive(Default)]
pub struct LayoutTree {
    tree: TaffyTree<()>,
}

impl LayoutTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_leaf(&mut self, style: Style) -> Result<NodeId, String> {
        self.tree.new_leaf(style).map_err(|error| format!("{error:?}"))
    }

    pub fn new_with_children(
        &mut self,
        style: Style,
        children: &[NodeId],
    ) -> Result<NodeId, String> {
        self.tree
            .new_with_children(style, children)
            .map_err(|error| format!("{error:?}"))
    }

    /// Computes a root layout constrained to the given viewport dimensions.
    pub fn compute(
        &mut self,
        root: NodeId,
        width: f32,
        height: f32,
    ) -> Result<(), String> {
        self.tree
            .compute_layout(
                root,
                Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::Definite(height),
                },
            )
            .map_err(|error| format!("{error:?}"))
    }

    pub fn layout(&self, node: NodeId) -> Result<LayoutBox, String> {
        let layout = self
            .tree
            .layout(node)
            .map_err(|error| format!("{error:?}"))?;
        Ok(LayoutBox {
            location: layout.location,
            size: layout.size,
        })
    }
}

/// Re-export Taffy's style vocabulary for constructing layout nodes.
pub use taffy::{AlignItems, FlexDirection, JustifyContent, Style as FlexStyle, prelude::length};
pub use taffy::NodeId as LayoutNode;
pub use taffy::geometry::Size as LayoutSize;

