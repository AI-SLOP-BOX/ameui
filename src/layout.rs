//! Flexbox layout tree backed by Taffy.

pub mod named_grid;

use taffy::{
    AvailableSpace, NodeId, Style, TaffyTree,
    geometry::{Point, Size},
};

/// A failure while creating, mutating, or querying a Taffy layout tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// Taffy rejected a node operation, usually because a retained node ID is stale.
    Taffy(taffy::TaffyError),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Taffy(error) => write!(formatter, "layout tree operation failed: {error}"),
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Taffy(error) => Some(error),
        }
    }
}

impl From<taffy::TaffyError> for LayoutError {
    fn from(error: taffy::TaffyError) -> Self {
        Self::Taffy(error)
    }
}

// Keep the renderer's current string-based error boundary source-compatible.
impl From<LayoutError> for String {
    fn from(error: LayoutError) -> Self {
        error.to_string()
    }
}

/// A node's computed position and size in the layout coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutBox {
    pub location: Point<f32>,
    pub size: Size<f32>,
}

fn non_negative_finite(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn unit_finite(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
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

    /// Read a node's style (used by layout regression tests).
    #[cfg(test)]
    pub(crate) fn style_of(&self, node: taffy::NodeId) -> Option<&taffy::style::Style> {
        self.tree.style(node).ok()
    }

    /// Clone a node's existing style so callers can update measured fields
    /// without dropping constraints the parent already attached to the node.
    pub(crate) fn style_clone(&self, node: taffy::NodeId) -> Option<Style> {
        self.tree.style(node).ok().cloned()
    }

    pub fn new_leaf(&mut self, style: Style) -> Result<NodeId, LayoutError> {
        self.tree.new_leaf(style).map_err(Into::into)
    }

    pub fn new_with_children(
        &mut self,
        style: Style,
        children: &[NodeId],
    ) -> Result<NodeId, LayoutError> {
        self.tree
            .new_with_children(style, children)
            .map_err(Into::into)
    }

    /// Reuses a retained Taffy node, invalidating its cached layout only when
    /// its style or child list actually changed.
    pub fn upsert(
        &mut self,
        existing: Option<NodeId>,
        style: Style,
        children: &[NodeId],
    ) -> Result<NodeId, LayoutError> {
        let Some(node) = existing else {
            return self.new_with_children(style, children);
        };
        if self.tree.style(node).map_err(LayoutError::from)? != &style {
            self.tree
                .set_style(node, style)
                .map_err(LayoutError::from)?;
        }
        if self.tree.children(node).map_err(LayoutError::from)? != children {
            self.tree
                .set_children(node, children)
                .map_err(LayoutError::from)?;
        }
        Ok(node)
    }

    /// Makes a child consume the explicit axes of its enclosing frame.
    pub fn fill_frame_child(
        &mut self,
        node: NodeId,
        fill_width: bool,
        fill_height: bool,
    ) -> Result<(), LayoutError> {
        let mut current = Some(node);
        let mut fill_width = fill_width;
        let mut fill_height = fill_height;
        while let Some(child) = current {
            let mut style = self.tree.style(child).map_err(LayoutError::from)?.clone();
            // A descendant with an explicit size keeps it; the fill stops at
            // that boundary instead of erasing nested `.frame(w, h)` calls.
            if fill_width && !style.size.width.is_auto() {
                fill_width = false;
            }
            if fill_height && !style.size.height.is_auto() {
                fill_height = false;
            }
            if fill_width {
                style.size.width = taffy::style::Dimension::auto();
            }
            if fill_height {
                style.size.height = taffy::style::Dimension::auto();
                style.flex_grow = 1.0;
            }
            self.tree
                .set_style(child, style)
                .map_err(LayoutError::from)?;

            // Frame and component macros introduce single-child layout wrappers.
            // Carry the constraint through those wrappers to the actual component.
            if !fill_width && !fill_height {
                break;
            }
            let children = self.tree.children(child).map_err(LayoutError::from)?;
            current = (children.len() == 1).then(|| children[0]);
        }
        Ok(())
    }

    /// Expands a direct `ScrollView` child to fill its enclosing definite-height
    /// frame, relative frame, or `Grow` slot (`#673`).
    pub fn fill_scroll_view_height(&mut self, node: NodeId) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.size.height = taffy::style::Dimension::percent(1.0);
        style.max_size.height = taffy::style::LengthPercentageAuto::percent(1.0);
        style.flex_grow = 1.0;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(())
    }

    /// Pins a retained node to an absolute pixel rectangle inside its parent.
    ///
    /// This is the bridge used by [`named_grid`]: a named area resolves to a
    /// viewport-relative rectangle, and applying it to a real Taffy node makes
    /// [`Self::layout`] report exactly those pixel bounds. Unlike
    /// [`Self::set_absolute_fill`], the rectangle is explicit on every axis.
    pub fn set_absolute_rect(
        &mut self,
        node: NodeId,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.position = taffy::style::Position::Absolute;
        style.inset = taffy::geometry::Rect {
            left: taffy::style::LengthPercentageAuto::length(non_negative_finite(x)),
            top: taffy::style::LengthPercentageAuto::length(non_negative_finite(y)),
            right: taffy::style::LengthPercentageAuto::auto(),
            bottom: taffy::style::LengthPercentageAuto::auto(),
        };
        style.size = LayoutSize {
            width: taffy::style::Dimension::length(non_negative_finite(width)),
            height: taffy::style::Dimension::length(non_negative_finite(height)),
        };
        style.min_size = LayoutSize {
            width: length(0.0),
            height: length(0.0),
        };
        style.max_size = LayoutSize {
            width: taffy::style::LengthPercentageAuto::auto(),
            height: taffy::style::LengthPercentageAuto::auto(),
        };
        style.flex_grow = 0.0;
        style.flex_shrink = 0.0;
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Assigns a proportional flex basis to a retained child node.
    pub fn set_flex_basis_percent(
        &mut self,
        node: NodeId,
        fraction: f32,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.flex_basis = taffy::style::Dimension::percent(unit_finite(fraction));
        style.flex_grow = 0.0;
        style.flex_shrink = 1.0;
        self.tree.set_style(node, style).map_err(Into::into)
    }

    pub fn set_flex_shrink(&mut self, node: NodeId, shrink: f32) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.flex_shrink = if shrink.is_finite() {
            shrink.max(0.0)
        } else {
            0.0
        };
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Pins a root node to an exact width/height so its internals lay out
    /// identically to the frame it was retained from — used for exit-presence
    /// ghosts, whose own `size: auto` would otherwise resolve against
    /// fit-content instead of the recorded bounds.
    pub fn set_definite_size(
        &mut self,
        node: NodeId,
        width: f32,
        height: f32,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.size.width = taffy::style::Dimension::length(non_negative_finite(width));
        style.size.height = taffy::style::Dimension::length(non_negative_finite(height));
        style.min_size = LayoutSize {
            width: length(0.0),
            height: length(0.0),
        };
        style.max_size = LayoutSize {
            width: taffy::style::LengthPercentageAuto::auto(),
            height: taffy::style::LengthPercentageAuto::auto(),
        };
        if style.flex_grow > 0.0 {
            style.flex_grow = 0.0;
        }
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Caps a subtree's width at an absolute value (used by MaxWidth). Unlike
    /// a percentage cap, an absolute length is safe even when an ancestor has
    /// an indefinite cross-axis size (e.g. ScrollView content).
    pub(crate) fn constrain_subtree_max_width(
        &mut self,
        node: NodeId,
        width: f32,
        stop_at: &[NodeId],
    ) -> Result<(), LayoutError> {
        let mut stack = vec![node];
        while let Some(current) = stack.pop() {
            let mut style = self.tree.style(current).map_err(LayoutError::from)?.clone();
            let raw = style.max_size.width.into_raw();
            let effective = if raw.tag() == taffy::CompactLength::LENGTH_TAG {
                raw.value().min(width)
            } else {
                width
            };
            style.max_size.width = taffy::style::LengthPercentageAuto::length(effective);
            let min_raw = style.min_size.width.into_raw();
            if min_raw.tag() == taffy::CompactLength::LENGTH_TAG && min_raw.value() > effective {
                style.min_size.width = taffy::style::LengthPercentageAuto::length(effective);
            }
            self.tree
                .set_style(current, style)
                .map_err(LayoutError::from)?;
            if !stop_at.contains(&current) {
                stack.extend(self.tree.children(current).map_err(LayoutError::from)?);
            }
        }
        Ok(())
    }

    /// Caps an overlay's content against its full-viewport centering parent.
    /// Percentage constraints let the same retained tree adapt after resize.
    pub fn constrain_to_parent_fraction(
        &mut self,
        node: NodeId,
        width: f32,
        height: f32,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.max_size.width =
            taffy::style::LengthPercentageAuto::percent(unit_finite(width));
        style.max_size.height =
            taffy::style::LengthPercentageAuto::percent(unit_finite(height));
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Constrains an overlay's base child to the overlay's height when bounded
    /// while preserving intrinsic height measurement in auto-sized parents.
    pub fn constrain_overlay_base(&mut self, node: NodeId) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.flex_shrink = 1.0;
        style.min_size.height = taffy::style::LengthPercentageAuto::length(0.0);
        style.max_size.height = taffy::style::LengthPercentageAuto::percent(1.0);
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Returns whether the layout node is currently hidden via `Display::None`.
    pub fn is_display_none(&self, node: NodeId) -> bool {
        self.tree
            .style(node)
            .is_ok_and(|style| style.display == taffy::style::Display::None)
    }

    /// Shows or hides a retained branch without rebuilding its node identity.
    pub fn set_display(
        &mut self,
        node: NodeId,
        display: taffy::style::Display,
    ) -> Result<bool, LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        if style.display != display {
            style.display = display;
            self.tree
                .set_style(node, style)
                .map_err(LayoutError::from)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Places a view as an edge-to-edge layer inside its positioned parent.
    pub fn set_absolute_fill(&mut self, node: NodeId) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.position = taffy::style::Position::Absolute;
        style.inset = taffy::geometry::Rect {
            top: taffy::style::LengthPercentageAuto::length(0.0),
            right: taffy::style::LengthPercentageAuto::length(0.0),
            bottom: taffy::style::LengthPercentageAuto::length(0.0),
            left: taffy::style::LengthPercentageAuto::length(0.0),
        };
        style.size = LayoutSize {
            width: taffy::style::Dimension::percent(1.0),
            height: taffy::style::Dimension::percent(1.0),
        };
        style.min_size = LayoutSize {
            width: length(0.0),
            height: length(0.0),
        };
        style.max_size = LayoutSize {
            width: taffy::style::LengthPercentageAuto::auto(),
            height: taffy::style::LengthPercentageAuto::auto(),
        };
        style.flex_grow = 0.0;
        style.flex_shrink = 0.0;
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Positions the content of a box the parent has just absolute-filled.
    ///
    /// Deliberately a separate step from building the box: `.align(...)` in
    /// normal flow must keep the default stretch behaviour so wrapped text
    /// still fills its card. Only a parent that edge-fills the box (a `ZStack`)
    /// needs the content moved inside it.
    pub fn set_content_alignment(
        &mut self,
        node: NodeId,
        justify_content: taffy::JustifyContent,
        align_items: taffy::AlignItems,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.justify_content = justify_content;
        style.align_items = align_items;
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Replaces the node's column tracks and marks the grid dirty when they
    /// changed. Each track is `minmax(min_item_width, max)`; without a
    /// maximum the track grows to an equal fraction of the free width, and
    /// capped tracks leave the documented trailing space.
    pub fn set_grid_columns(
        &mut self,
        node: NodeId,
        count: usize,
        min_item_width: f32,
        max_item_width: Option<f32>,
    ) -> Result<bool, LayoutError> {
        let min_item_width = non_negative_finite(min_item_width);
        let track = match max_item_width {
            Some(maximum) => taffy::prelude::minmax(
                taffy::prelude::length(min_item_width),
                taffy::prelude::length(non_negative_finite(maximum)),
            ),
            None => taffy::prelude::minmax(
                taffy::prelude::length(min_item_width),
                taffy::prelude::fr(1.0),
            ),
        };
        let tracks = vec![track; count];
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        if style.grid_template_columns == tracks {
            return Ok(false);
        }
        style.grid_template_columns = tracks;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(true)
    }

    /// Pins a node to a measured height without allowing flex shrink.
    pub fn set_height_and_min_height(
        &mut self,
        node: NodeId,
        height: f32,
    ) -> Result<bool, LayoutError> {
        let height = non_negative_finite(height);
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        let min_h = taffy::style::LengthPercentageAuto::length(height);
        if style.size.height == taffy::style::Dimension::length(height)
            && style.min_size.height == min_h
            && style.flex_shrink == 0.0
        {
            return Ok(false);
        }
        style.size.height = taffy::style::Dimension::length(height);
        style.min_size.height = min_h;
        style.flex_shrink = 0.0;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(true)
    }

    pub fn set_fixed_width(&mut self, node: NodeId, width: f32) -> Result<bool, LayoutError> {
        let width = non_negative_finite(width);
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        let fixed = taffy::style::LengthPercentageAuto::length(width);
        if style.size.width == taffy::style::Dimension::length(width)
            && style.min_size.width == fixed
            && style.max_size.width == fixed
            && style.flex_shrink == 0.0
        {
            return Ok(false);
        }
        style.size.width = taffy::style::Dimension::length(width);
        style.min_size.width = fixed;
        style.max_size.width = fixed;
        style.flex_shrink = 0.0;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(true)
    }

    pub fn set_flex_shrink_zero(&mut self, node: NodeId) -> Result<bool, LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        if style.flex_shrink == 0.0 {
            return Ok(false);
        }
        style.flex_shrink = 0.0;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(true)
    }

    pub fn set_fixed_height(&mut self, node: NodeId, height: f32) -> Result<bool, LayoutError> {
        let height = non_negative_finite(height);
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        let fixed = taffy::style::LengthPercentageAuto::length(height);
        if style.size.height == taffy::style::Dimension::length(height)
            && style.min_size.height == fixed
            && style.max_size.height == fixed
            && style.flex_shrink == 0.0
        {
            return Ok(false);
        }
        style.size.height = taffy::style::Dimension::length(height);
        style.min_size.height = fixed;
        style.max_size.height = fixed;
        style.flex_shrink = 0.0;
        self.tree
            .set_style(node, style)
            .map_err(LayoutError::from)?;
        Ok(true)
    }

    /// Makes a node consume its weighted share of the parent's main axis.
    pub fn set_grow_item(
        &mut self,
        node: NodeId,
        weight: f32,
        horizontal: bool,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.flex_grow = non_negative_finite(weight);
        style.flex_shrink = 1.0;
        style.flex_basis = taffy::style::Dimension::length(0.0);
        if horizontal {
            style.size.width = taffy::style::Dimension::auto();
            style.min_size.width = taffy::style::LengthPercentageAuto::length(0.0);
        } else {
            style.size.height = taffy::style::Dimension::auto();
            style.min_size.height = taffy::style::LengthPercentageAuto::length(0.0);
        }
        self.tree.set_style(node, style).map_err(Into::into)
    }

    /// Makes a bounded node consume its weighted share without erasing the
    /// explicit minimum that `LayoutLimits` contributes to the size pass.
    pub fn set_grow_item_preserving_min(
        &mut self,
        node: NodeId,
        weight: f32,
        horizontal: bool,
    ) -> Result<(), LayoutError> {
        let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
        style.flex_grow = non_negative_finite(weight);
        style.flex_shrink = 1.0;
        style.flex_basis = taffy::style::Dimension::length(0.0);
        if horizontal {
            style.size.width = taffy::style::Dimension::auto();
        } else {
            style.size.height = taffy::style::Dimension::auto();
        }
        self.tree.set_style(node, style).map_err(Into::into)
    }

    pub fn remove(&mut self, node: NodeId) -> Result<(), LayoutError> {
        self.tree.remove(node).map(|_| ()).map_err(Into::into)
    }

    /// Gives horizontal flex-grow items a content-based flex basis.
    ///
    /// A `Grow` wrapper is built with `flex_basis: 0` and `min_size.width: 0`.
    /// That is correct for distributing a *definite* parent width, but when the
    /// row is measured intrinsically (shrink-to-fit: a `Center`, a `Button`
    /// payload, a card with an auto-width child) Taffy sees a zero basis and a
    /// zero minimum, so the item contributes 0px to the row's max-content
    /// width. The row then keeps that 0px slot and the growing column is
    /// invisible even though a wider frame exists further up the tree.
    ///
    /// `flex-basis: auto` keeps the same settled size whenever free space is
    /// available (`content + free_share` == `free_share` with a zero basis),
    /// but it lets the intrinsic pass see the column's real content width.
    /// Only the exact `Grow` signature is rewritten; vertical grow, table
    /// tracks, split panes and percent-basis items are left untouched.
    fn promote_intrinsic_grow_basis(&mut self, root: NodeId) -> Result<(), LayoutError> {
        let mut stack = vec![root];
        let mut candidates = Vec::new();
        let mut skip_multi_grow = std::collections::HashSet::new();
        while let Some(node) = stack.pop() {
            let style = self.tree.style(node).map_err(LayoutError::from)?;
            let children = self.tree.children(node).map_err(LayoutError::from)?;
            let wraps_children = style.flex_wrap == taffy::FlexWrap::Wrap
                || children.iter().any(|child| {
                    self.tree
                        .style(*child)
                        .is_ok_and(|child_style| child_style.flex_wrap == taffy::FlexWrap::Wrap)
                });
            let is_horizontal_grow = !wraps_children
                && style.flex_grow > 0.0
                && style.flex_direction == taffy::FlexDirection::Row
                && style.flex_basis == length(0.0)
                && style.min_size.width == taffy::style::LengthPercentageAuto::length(0.0);
            if is_horizontal_grow {
                candidates.push(node);
            }
            if style.flex_direction == taffy::FlexDirection::Row {
                let mut grow_siblings = Vec::new();
                for &child in &children {
                    if let Ok(cs) = self.tree.style(child)
                        && cs.flex_grow > 0.0
                        && cs.flex_direction == taffy::FlexDirection::Row
                        && cs.flex_basis == length(0.0)
                        && cs.min_size.width == taffy::style::LengthPercentageAuto::length(0.0)
                    {
                        grow_siblings.push(child);
                    }
                }
                if grow_siblings.len() >= 2 {
                    skip_multi_grow.extend(grow_siblings);
                }
            }
            stack.extend(children);
        }
        candidates.retain(|node| !skip_multi_grow.contains(node));
        for node in candidates {
            let mut style = self.tree.style(node).map_err(LayoutError::from)?.clone();
            style.flex_basis = taffy::style::Dimension::auto();
            self.tree
                .set_style(node, style)
                .map_err(LayoutError::from)?;
        }
        Ok(())
    }

    /// Computes a root layout constrained to the given viewport dimensions.
    pub fn compute(&mut self, root: NodeId, width: f32, height: f32) -> Result<(), LayoutError> {
        self.promote_intrinsic_grow_basis(root)?;
        self.tree
            .compute_layout(
                root,
                Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::Definite(height),
                },
            )
            .map_err(Into::into)
    }

    pub fn layout(&self, node: NodeId) -> Result<LayoutBox, LayoutError> {
        let layout = self.tree.layout(node).map_err(LayoutError::from)?;
        Ok(LayoutBox {
            location: layout.location,
            size: layout.size,
        })
    }
}

pub use taffy::NodeId as LayoutNode;
pub use taffy::geometry::Size as LayoutSize;
/// Re-export Taffy's style vocabulary for constructing layout nodes.
pub use taffy::{AlignItems, FlexDirection, JustifyContent, Style as FlexStyle, prelude::length};

/// Runtime sizing decisions made by a parent-width adaptive grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveGridMetrics {
    /// Number of columns that satisfy the minimum item width.
    pub columns: usize,
    /// Width assigned to each item after applying the optional maximum.
    pub item_width: f32,
    /// Width occupied by the tracks and inter-item spacing.
    pub used_width: f32,
    /// Unused width after the final track, useful for intentional alignment.
    pub trailing_space: f32,
    /// True when even one minimum-width item cannot fit in the parent.
    pub exceeds_available_width: bool,
}

impl AdaptiveGridMetrics {
    /// Resolves columns and item widths from a measured parent width.
    ///
    /// Non-finite available widths fall back to one minimum-width column.
    /// Invalid item bounds, column limits, or spacing return `None`.
    pub fn resolve(
        available_width: f32,
        min_item_width: u32,
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: u32,
        item_count: usize,
    ) -> Option<Self> {
        if !(1..=8192).contains(&min_item_width)
            || max_item_width.is_some_and(|width| width < min_item_width || width > 8192)
            || !(1..=32).contains(&max_columns)
            || spacing > 256
        {
            return None;
        }

        let min_width = f64::from(min_item_width);
        let gap = f64::from(spacing);
        let width = if available_width.is_finite() {
            f64::from(available_width.max(0.0))
        } else {
            min_width
        };
        let fitting_columns = ((width + gap) / (min_width + gap).max(1.0))
            .floor()
            .max(1.0) as usize;
        let columns = fitting_columns
            .min(max_columns as usize)
            .min(item_count.max(1));
        let width_per_item =
            ((width - gap * columns.saturating_sub(1) as f64) / columns as f64).max(min_width);
        let item_width = max_item_width.map_or(width_per_item, |maximum| {
            width_per_item.min(f64::from(maximum))
        });
        let used_width = item_width * columns as f64 + gap * columns.saturating_sub(1) as f64;

        Some(Self {
            columns,
            item_width: item_width as f32,
            used_width: used_width as f32,
            trailing_space: (width - used_width).max(0.0) as f32,
            exceeds_available_width: used_width > width,
        })
    }
}

#[test]
fn multi_grow_row_preserves_proportional_weights_in_definite_width() {
    let mut tree = LayoutTree::new();
    let grow2_child = tree
        .upsert(
            None,
            FlexStyle {
                size: LayoutSize {
                    width: length(10.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[],
        )
        .unwrap();
    let grow1_child = tree
        .upsert(
            None,
            FlexStyle {
                size: LayoutSize {
                    width: length(100.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[],
        )
        .unwrap();
    let grow2 = tree
        .upsert(
            None,
            FlexStyle {
                flex_grow: 2.0,
                flex_basis: length(0.0),
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::auto(),
                },
                flex_direction: taffy::FlexDirection::Row,
                ..Default::default()
            },
            &[grow2_child],
        )
        .unwrap();
    let grow1 = tree
        .upsert(
            None,
            FlexStyle {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::auto(),
                },
                flex_direction: taffy::FlexDirection::Row,
                ..Default::default()
            },
            &[grow1_child],
        )
        .unwrap();
    let row = tree
        .upsert(
            None,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Row,
                size: LayoutSize {
                    width: length(300.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[grow2, grow1],
        )
        .unwrap();
    tree.compute(row, 300.0, 20.0).unwrap();
    let w2 = tree.layout(grow2).unwrap().size.width;
    let w1 = tree.layout(grow1).unwrap().size.width;
    assert!((w2 - 200.0).abs() < 0.5, "expected 200.0, got {w2}");
    assert!((w1 - 100.0).abs() < 0.5, "expected 100.0, got {w1}");
}

#[test]
fn grid_min_track_width_survives_without_max_item_width() {
    let mut tree = LayoutTree::new();
    let child = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::auto(),
                height: length(20.0),
            },
            ..FlexStyle::default()
        })
        .unwrap();
    let grid = tree
        .new_with_children(
            FlexStyle {
                display: taffy::Display::Grid,
                size: LayoutSize {
                    width: length(100.0),
                    height: length(100.0),
                },
                ..FlexStyle::default()
            },
            &[child],
        )
        .unwrap();
    assert!(tree.set_grid_columns(grid, 1, 120.0, None).unwrap());
    tree.compute(grid, 100.0, 100.0).unwrap();
    let width = tree.layout(child).unwrap().size.width;
    assert!(
        (width - 120.0).abs() < 0.5,
        "min_item_width is a hard floor, got {width}"
    );
}

#[test]
fn absolute_rect_clears_stale_max_size_constraints() {
    let mut tree = LayoutTree::new();
    let child = tree
        .new_leaf(FlexStyle {
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(40.0),
                height: taffy::style::LengthPercentageAuto::length(40.0),
            },
            ..FlexStyle::default()
        })
        .unwrap();
    let root = tree
        .new_with_children(
            FlexStyle {
                size: LayoutSize {
                    width: length(300.0),
                    height: length(300.0),
                },
                ..FlexStyle::default()
            },
            &[child],
        )
        .unwrap();
    tree.set_absolute_rect(child, 10.0, 20.0, 150.0, 90.0)
        .unwrap();
    tree.compute(root, 300.0, 300.0).unwrap();
    let bounds = tree.layout(child).unwrap();
    assert_eq!(bounds.location.x, 10.0);
    assert_eq!(bounds.location.y, 20.0);
    assert_eq!(bounds.size.width, 150.0);
    assert_eq!(bounds.size.height, 90.0);
}

#[test]
fn fixed_size_helpers_sanitize_and_clear_flex_shrink() {
    let mut tree = LayoutTree::new();
    let node = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            min_size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(80.0),
                height: taffy::style::LengthPercentageAuto::length(50.0),
            },
            flex_shrink: 1.0,
            ..FlexStyle::default()
        })
        .unwrap();
    assert!(tree.set_fixed_width(node, f32::NAN).unwrap());
    let style = tree.style_of(node).unwrap();
    assert_eq!(style.size.width, length(0.0));
    assert_eq!(style.min_size.width, length(0.0));
    assert_eq!(style.max_size.width, length(0.0));
    assert_eq!(style.flex_shrink, 0.0);
    assert_eq!(tree.style_of(node).unwrap().size.height, length(50.0));
    let height_only = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            min_size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(80.0),
                height: taffy::style::LengthPercentageAuto::length(50.0),
            },
            flex_shrink: 1.0,
            ..FlexStyle::default()
        })
        .unwrap();
    assert!(tree.set_fixed_height(height_only, 50.0).unwrap());
    assert_eq!(tree.style_of(height_only).unwrap().flex_shrink, 0.0);
    assert!(tree.set_fixed_height(height_only, f32::INFINITY).unwrap());
    assert_eq!(tree.style_of(height_only).unwrap().size.height, length(0.0));
    assert!(!tree.set_fixed_width(node, 0.0).unwrap());
    assert!(!tree.set_fixed_height(node, 50.0).unwrap());
}
