use super::super::*;

impl WidgetRenderer {
    pub(super) fn create_scroll_or_frame_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<Option<taffy::NodeId>, String> {
        let node_id = match &node.kind {
            ViewKind::Positioned {
                top,
                right,
                bottom,
                left,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Absolute,
                    inset: taffy::geometry::Rect {
                        top: top.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        right: right.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        bottom: bottom.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        left: left.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Offset { x, y } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    // Relative positioning shifts the painted and hit-test
                    // box without reflowing siblings or changing the slot
                    // the node occupies in flow.
                    position: taffy::style::Position::Relative,
                    inset: taffy::geometry::Rect {
                        top: taffy::style::LengthPercentageAuto::length(*y as f32),
                        left: taffy::style::LengthPercentageAuto::length(*x as f32),
                        right: taffy::style::LengthPercentageAuto::auto(),
                        bottom: taffy::style::LengthPercentageAuto::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::ScrollView {
                height,
                auto_height,
                ..
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let fill_available = *height == 0 && !*auto_height;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    size: LayoutSize {
                        // A vertical scroll region occupies its parent's width;
                        // leaving this intrinsic makes long descendants widen
                        // the scroll content and get clipped instead of wrap.
                        width: taffy::style::Dimension::percent(1.0),
                        height: if *auto_height {
                            taffy::style::Dimension::auto()
                        } else if *height == crate::view::OVERLAY_AUTO_SCROLL_HEIGHT
                            || fill_available
                        {
                            // Modal overlay and `fill` scroll regions request
                            // the parent's height and shrink to available space.
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            length((*height).max(1) as f32)
                        },
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::length(1.0),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::auto(),
                        height: if fill_available {
                            taffy::style::LengthPercentageAuto::percent(1.0)
                        } else {
                            taffy::style::LengthPercentageAuto::auto()
                        },
                    },
                    overflow: taffy::geometry::Point {
                        x: taffy::style::Overflow::Hidden,
                        y: taffy::style::Overflow::Hidden,
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::SyncScroll { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(layout, child, parent_is_horizontal)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::HorizontalScrollView { width, .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                for child in &children {
                    layout.set_flex_shrink(*child, 0.0)?;
                }
                let fill_available = *width == 0;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Row,
                    align_items: taffy::AlignItems::STRETCH,
                    size: LayoutSize {
                        width: if fill_available {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            length((*width).max(1) as f32)
                        },
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(1.0),
                        height: length(0.0),
                    },
                    overflow: taffy::geometry::Point {
                        x: taffy::style::Overflow::Hidden,
                        y: taffy::style::Overflow::Hidden,
                    },
                    // Clamp the declared viewport width to the parent's
                    // available cross-axis track instead of overflowing
                    // siblings (REQ-375). Cross-axis sizes take no notice of
                    // flex_shrink, so a percent max-size does the clamping;
                    // the scroll viewport keeps a 1px minimum.
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: if fill_available { 1.0 } else { 0.0 },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::VirtualList {
                height,
                row_height,
                grid,
                variable_height,
                ..
            } => self.create_virtual_list_layout(
                crate::widgets::render::layout_nodes::part03::VirtualListLayoutArgs {
                    layout,
                    node,
                    height: *height,
                    row_height: *row_height,
                    grid: grid.as_ref(),
                    variable_height: *variable_height,
                    parent_is_horizontal,
                },
            ),
            ViewKind::HorizontalVirtualList {
                width,
                height,
                item_width,
                overscan,
                total_count,
                start_index,
                ..
            } => self.create_horizontal_virtual_list_layout(
                layout,
                node,
                super::part03::HorizontalVirtualListLayoutArgs {
                    total_count: *total_count,
                    start_index: *start_index,
                    width: *width,
                    height: *height,
                    item_width: *item_width,
                    _overscan: *overscan,
                    parent_is_horizontal,
                },
            ),
            ViewKind::Frame {
                width,
                height,
                animation,
                ..
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first()
                    && (width.is_some() || height.is_some())
                {
                    layout.fill_frame_child(*child, width.is_some(), height.is_some())?;
                    if height.is_some()
                        && node
                            .children
                            .first()
                            .is_some_and(|c| matches!(c.kind, ViewKind::ScrollView { .. }))
                    {
                        layout.fill_scroll_view_height(*child)?;
                    }
                }
                // Animated frames tween their declared size toward the target
                // while siblings keep the slot the target would occupy.
                let (width, height) = {
                    let sampled = self.sample_frame(
                        &node.identity,
                        [
                            width.map(|value| value as f32),
                            height.map(|value| value as f32),
                        ],
                        animation.clone(),
                    );
                    (
                        sampled[0].map(|value| value.round().max(0.0) as u32),
                        sampled[1].map(|value| value.round().max(0.0) as u32),
                    )
                };
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    size: LayoutSize {
                        width: width.map_or_else(taffy::style::Dimension::auto, |value| {
                            length(value as f32)
                        }),
                        height: height.map_or_else(taffy::style::Dimension::auto, |value| {
                            length(value as f32)
                        }),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    flex_shrink: 0.0,
                    flex_grow: if !parent_is_horizontal && height.is_none() {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    } else {
                        0.0
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::TableColumnTrack { width, .. } => {
                let width = width.map(|value| value as f32);
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, false)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    flex_basis: if width.is_none() {
                        length(0.0)
                    } else {
                        length(width.unwrap_or(0.0))
                    },
                    flex_grow: if width.is_none() { 1.0 } else { 0.0 },
                    min_size: LayoutSize {
                        width: width.map_or_else(|| length(0.0), length),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::RelativeFrame {
                height,
                min_height,
                max_height,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, false, true)?;
                    if node
                        .children
                        .first()
                        .is_some_and(|c| matches!(c.kind, ViewKind::ScrollView { .. }))
                    {
                        layout.fill_scroll_view_height(*child)?;
                    }
                }
                // Taffy resolves the fraction from a definite parent height;
                // min/max then clamp the computed logical-pixel size.
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::percent(*height),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: min_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::auto(),
                        height: max_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::RelativeWidth {
                width,
                min_width,
                max_width,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, false)?;
                }
                // The fraction resolves against a definite parent width;
                // min/max then clamp the computed logical-pixel width.
                let fills_parent_height = node
                    .children
                    .first()
                    .is_some_and(|child| matches!(child.kind, ViewKind::RelativeFrame { .. }));
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(*width),
                        // Only fill parent height when wrapping a nested
                        // RelativeFrame so its percentage height resolves
                        // against a definite height without inflating leaves.
                        height: if fills_parent_height {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            taffy::style::Dimension::auto()
                        },
                    },
                    min_size: LayoutSize {
                        width: min_width
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                        height: length(0.0),
                    },
                    max_size: LayoutSize {
                        width: max_width
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Grow { weight } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(layout, child, parent_is_horizontal)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.set_grow_item(*child, 1.0, parent_is_horizontal)?;
                    layout.fill_frame_child(*child, parent_is_horizontal, !parent_is_horizontal)?;
                    if !parent_is_horizontal
                        && node
                            .children
                            .first()
                            .is_some_and(|c| matches!(c.kind, ViewKind::ScrollView { .. }))
                    {
                        layout.fill_scroll_view_height(*child)?;
                    }
                }
                let style = FlexStyle {
                    flex_direction: if parent_is_horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    flex_basis: length(0.0),
                    flex_grow: *weight as f32,
                    flex_shrink: 1.0,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Aligned { alignment } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let align_self = match alignment {
                    crate::view::CrossAlignment::Start => taffy::AlignSelf::START,
                    crate::view::CrossAlignment::Center => taffy::AlignSelf::CENTER,
                    crate::view::CrossAlignment::End => taffy::AlignSelf::END,
                    crate::view::CrossAlignment::Stretch => taffy::AlignSelf::STRETCH,
                    crate::view::CrossAlignment::Baseline => taffy::AlignSelf::BASELINE,
                };
                // REQ-712: content alignment is applied by the parent that
                // edge-fills this box (see `ViewKind::ZStack`). Setting it here
                // as well would stop wrapped text from stretching to its card
                // in ordinary flow, so the two cases must stay separate.
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_self: Some(align_self),
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::MaxWidth { width } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                // REQ-415/419/420: cap descendants too — fixed-width leaf
                // controls (Checkbox/Button/Badge/Tabs) otherwise overflow the
                // MaxWidth box. Absolute cap is safe in indefinite-width
                // ancestors such as ScrollView content.
                let mut hscroll_nodes = Vec::new();
                let mut stack: Vec<&ViewNode> = node.children.iter().collect();
                while let Some(current) = stack.pop() {
                    if matches!(
                        current.kind,
                        ViewKind::HorizontalScrollView { .. }
                            | ViewKind::HorizontalVirtualList { .. }
                    ) {
                        if let Some(&layout_node) = self.layout_nodes.get(&current.id) {
                            hscroll_nodes.push(layout_node);
                        }
                        continue;
                    }
                    stack.extend(current.children.iter());
                }
                for child in &children {
                    layout.constrain_subtree_max_width(*child, *width as f32, &hscroll_nodes)?;
                }
                let style = FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::auto(),
                    },
                    max_size: LayoutSize {
                        width: length((*width).max(1) as f32),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::LayoutLimits {
                min_width,
                max_width,
                min_height,
                max_height,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let dimension = |value: Option<u32>| {
                    value.map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                        taffy::style::LengthPercentageAuto::length(value as f32)
                    })
                };
                let style = FlexStyle {
                    min_size: LayoutSize {
                        width: min_width.map_or(length(0.0), |value| length(value as f32)),
                        height: dimension(*min_height),
                    },
                    max_size: LayoutSize {
                        width: dimension(*max_width),
                        height: dimension(*max_height),
                    },
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    flex_shrink: 0.0,
                    flex_grow: if parent_is_horizontal {
                        0.0
                    } else {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            _ => return Ok(None),
        }?;
        self.layout_nodes.insert(node.id, node_id);
        Ok(Some(node_id))
    }
}
