use super::*;

impl WidgetRenderer {
    pub fn create_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<taffy::NodeId, String> {
        self.create_layout_node_in_parent(layout, node, false)
    }

    pub(super) fn create_layout_node_in_parent(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let layout_node = match &node.kind {
            ViewKind::ZStack => {
                if node.children.is_empty() {
                    return Err("ZStack requires at least one child".to_owned());
                }
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                for (child_view, child_node) in
                    node.children.iter().skip(1).zip(children.iter().skip(1))
                {
                    if !matches!(child_view.kind, ViewKind::Positioned { .. }) {
                        layout.set_absolute_fill(*child_node)?;
                    }
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Relative,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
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
            ViewKind::Overlay { .. } => {
                if node.children.len() != 2 {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                }
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let (Some(foreground), Some(content)) = (
                    node.children.get(1),
                    node.children
                        .get(1)
                        .and_then(|center| center.children.first()),
                ) && matches!(foreground.kind, ViewKind::Center)
                    && let Some(content_layout) = self.layout_nodes.get(&content.id)
                {
                    // Overlay constructors insert an auto-sized scroll viewport here.
                    // It stays compact for short dialogs and becomes scrollable at the cap.
                    layout.constrain_to_parent_fraction(*content_layout, 0.92, 0.88)?;
                }
                // The overlay viewport and Center wrapper fill the window;
                // the dialog nested inside Center keeps its intrinsic size.
                for child in &children {
                    layout.set_absolute_fill(*child)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Relative,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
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
                        } else if *height == crate::view::OVERLAY_AUTO_SCROLL_HEIGHT {
                            // Modal overlay scroll regions request the whole
                            // parent and are then clamped to 88% by the
                            // overlay layout pass.
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            length((*height).max(1) as f32)
                        },
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::length(1.0),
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
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Row,
                    align_items: taffy::AlignItems::STRETCH,
                    size: LayoutSize {
                        width: length((*width).max(1) as f32),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(1.0),
                        height: length(0.0),
                    },
                    overflow: taffy::geometry::Point {
                        x: taffy::style::Overflow::Hidden,
                        y: taffy::style::Overflow::Hidden,
                    },
                    flex_shrink: 0.0,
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
                layout,
                node,
                *height,
                *row_height,
                grid.as_ref(),
                *variable_height,
                parent_is_horizontal,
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
                        *animation,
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
            ViewKind::Padding { insets } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    padding: taffy::geometry::Rect {
                        left: taffy::style::LengthPercentage::length(insets.left as f32),
                        right: taffy::style::LengthPercentage::length(insets.right as f32),
                        top: taffy::style::LengthPercentage::length(insets.top as f32),
                        bottom: taffy::style::LengthPercentage::length(insets.bottom as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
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
            ViewKind::SplitPane {
                axis,
                ratio,
                animation,
                ..
            } => {
                let horizontal = *axis == StackAxis::Horizontal;
                let ratio = self.sample_split_pane_ratio(&node.identity, *ratio, *animation);
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, horizontal))
                    .collect::<Result<Vec<_>, _>>()?;
                layout.set_flex_basis_percent(children[0], ratio)?;
                layout.set_flex_basis_percent(children[1], 1.0 - ratio)?;
                let style = FlexStyle {
                    flex_direction: if horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Opacity { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Material { .. }
            | ViewKind::PointerLighting { .. }
            | ViewKind::HoverAction { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: if parent_is_horizontal {
                        0.0
                    } else {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    display: taffy::Display::Flex,
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    grid_column: grid_item_placement(*column, *columns),
                    grid_row: grid_item_placement(*row, *rows),
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Responsive { .. } => {
                if node.children.is_empty() {
                    return Err("Responsive requires a wide branch".to_owned());
                }
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                for (index, child_layout) in children.iter().enumerate() {
                    layout.set_display(
                        *child_layout,
                        if index + 1 == children.len() {
                            taffy::style::Display::Flex
                        } else {
                            taffy::style::Display::None
                        },
                    )?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    size: LayoutSize {
                        width: if parent_is_horizontal {
                            taffy::style::Dimension::auto()
                        } else {
                            taffy::style::Dimension::percent(1.0)
                        },
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    // A responsive child must see the width the parent offers,
                    // not just the intrinsic width of its widest branch.
                    flex_grow: if parent_is_horizontal {
                        1.0
                    } else {
                        vertical_flex_grow_weight(node)
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::AdaptiveGrid { spec } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let track = match spec.max_item_width {
                    Some(maximum) => taffy::prelude::minmax(
                        taffy::prelude::length(spec.min_item_width as f32),
                        taffy::prelude::length(maximum as f32),
                    ),
                    None => taffy::prelude::fr(1.0),
                };
                let style = FlexStyle {
                    display: taffy::Display::Grid,
                    grid_template_columns: vec![track; spec.max_columns as usize],
                    grid_auto_flow: taffy::style::GridAutoFlow::Row,
                    grid_auto_rows: vec![taffy::prelude::auto()],
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::auto(),
                    },
                    gap: taffy::geometry::Size {
                        width: taffy::style::LengthPercentage::length(spec.spacing as f32),
                        height: taffy::style::LengthPercentage::length(spec.spacing as f32),
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::Grid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => {
                let is_wrap = matches!(node.kind, ViewKind::Wrap { .. });
                let horizontal = matches!(&node.kind, ViewKind::HStack | ViewKind::Wrap { .. })
                    || matches!(
                        &node.kind,
                        ViewKind::Stack {
                            axis: StackAxis::Horizontal,
                            ..
                        } | ViewKind::AlignedStack {
                            axis: StackAxis::Horizontal,
                            ..
                        }
                    );
                let grid_columns = match &node.kind {
                    ViewKind::Grid { columns, .. } => Some(*columns as usize),
                    _ => None,
                };
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(
                            layout,
                            child,
                            horizontal || grid_columns.is_some(),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
                    && node
                        .children
                        .first()
                        .is_some_and(|child| matches!(child.kind, ViewKind::Overlay { .. }));
                if conditional_overlay && let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, true)?;
                }
                let centered = matches!(&node.kind, ViewKind::Center);
                let card = matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. });
                let vertical_grow_weight = if !parent_is_horizontal && !horizontal {
                    node.children.iter().map(vertical_flex_grow_weight).sum()
                } else {
                    0.0
                };
                let card_spacing = match &node.kind {
                    ViewKind::CardStyled { spacing, .. } => spacing.unwrap_or(8) as f32,
                    _ => 8.0,
                };
                let stack_spacing = match &node.kind {
                    ViewKind::Stack { spacing, .. } | ViewKind::AlignedStack { spacing, .. } => {
                        *spacing as f32
                    }
                    ViewKind::Grid { spacing, .. } => *spacing as f32,
                    ViewKind::Wrap { item_spacing, .. } => *item_spacing as f32,
                    _ if horizontal => 10.0,
                    _ => 12.0,
                };
                let style = FlexStyle {
                    display: if grid_columns.is_some() {
                        taffy::Display::Grid
                    } else {
                        taffy::Display::Flex
                    },
                    flex_direction: if horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    flex_wrap: if is_wrap {
                        taffy::FlexWrap::Wrap
                    } else {
                        taffy::FlexWrap::NoWrap
                    },
                    size: LayoutSize {
                        width: if is_wrap {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            taffy::style::Dimension::auto()
                        },
                        height: taffy::style::Dimension::auto(),
                    },
                    align_items: match &node.kind {
                        ViewKind::AlignedStack {
                            align_items: alignment,
                            ..
                        } => match alignment {
                            crate::view::CrossAlignment::Start => taffy::AlignItems::FLEX_START,
                            crate::view::CrossAlignment::Center => taffy::AlignItems::CENTER,
                            crate::view::CrossAlignment::End => taffy::AlignItems::FLEX_END,
                            crate::view::CrossAlignment::Stretch => taffy::AlignItems::STRETCH,
                            crate::view::CrossAlignment::Baseline => taffy::AlignItems::BASELINE,
                        },
                        _ if centered => taffy::AlignItems::CENTER,
                        _ if card => taffy::AlignItems::STRETCH,
                        // Match the primary container path: callers opt into
                        // centered mixed-height rows through align_items.
                        _ if horizontal => taffy::AlignItems::FLEX_START,
                        _ => taffy::AlignItems::STRETCH,
                    },
                    justify_content: if centered {
                        taffy::JustifyContent::CENTER
                    } else {
                        taffy::JustifyContent::FLEX_START
                    },
                    gap: LayoutSize {
                        width: length(if let ViewKind::Wrap { item_spacing, .. } = &node.kind {
                            *item_spacing as f32
                        } else if horizontal || grid_columns.is_some() {
                            stack_spacing
                        } else {
                            0.0
                        }),
                        height: length(if let ViewKind::Wrap { line_spacing, .. } = &node.kind {
                            *line_spacing as f32
                        } else if grid_columns.is_some() {
                            stack_spacing
                        } else if horizontal || centered {
                            0.0
                        } else if card {
                            card_spacing
                        } else {
                            stack_spacing
                        }),
                    },
                    // Containers must be allowed to honor a parent's available
                    // width. Intrinsic min-content widths on nested cards and
                    // stacks otherwise make desktop columns overflow when the
                    // window is resized smaller.
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_shrink: if is_wrap { 1.0 } else { 0.0 },
                    padding: if card {
                        let panel_padding_x = match &node.kind {
                            ViewKind::CardStyled {
                                padding: Some(padding),
                                ..
                            } => *padding as f32,
                            _ => self.theme.panel_padding_x as f32,
                        };
                        let panel_padding_y = match &node.kind {
                            ViewKind::CardStyled {
                                padding: Some(padding),
                                ..
                            } => *padding as f32,
                            _ => self.theme.panel_padding_y as f32,
                        };
                        taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(panel_padding_x),
                            right: taffy::style::LengthPercentage::length(panel_padding_x),
                            top: taffy::style::LengthPercentage::length(panel_padding_y),
                            bottom: taffy::style::LengthPercentage::length(panel_padding_y),
                        }
                    } else {
                        taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(0.0),
                            right: taffy::style::LengthPercentage::length(0.0),
                            top: taffy::style::LengthPercentage::length(0.0),
                            bottom: taffy::style::LengthPercentage::length(0.0),
                        }
                    },
                    // A vertical stack that contains Grow must itself receive
                    // its share of a vertical parent's free space; otherwise
                    // the inner Grow sees only the stack's intrinsic height.
                    flex_grow: if centered || conditional_overlay {
                        1.0
                    } else {
                        vertical_grow_weight
                    },
                    grid_template_columns: grid_columns
                        .map(|columns| vec![taffy::prelude::fr(1.0); columns])
                        .unwrap_or_default(),
                    grid_auto_rows: if grid_columns.is_some() {
                        vec![taffy::prelude::auto()]
                    } else {
                        Vec::new()
                    },
                    grid_auto_flow: taffy::style::GridAutoFlow::Row,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                let font_size = match &node.kind {
                    ViewKind::Title(_) => self.theme.title_font_size,
                    ViewKind::Caption(_) => self.theme.caption_font_size,
                    ViewKind::TextSized { size, .. } => *size as f32,
                    ViewKind::TextWeighted { size, .. } => *size as f32,
                    _ => self.theme.body_font_size,
                };
                let (width, height) = if matches!(node.kind, ViewKind::SelectableText(_)) {
                    self.measure_text(text, font_size)
                } else {
                    self.measure_text_wrapped_weighted(
                        text,
                        font_size,
                        self.text_wrap_width,
                        text_weight(&node.kind),
                    )
                };
                let flex_shrink = if parent_is_horizontal { 0.0 } else { 1.0 };
                let min_width = if parent_is_horizontal {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: min_width,
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                let spacing = spans
                    .iter()
                    .find_map(|span| span.letter_spacing)
                    .map(f32::from);
                let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
                let (width, height) = self.measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    Some(self.text_wrap_width),
                );
                let flex_shrink = if parent_is_horizontal { 0.0 } else { 1.0 };
                let min_width = if parent_is_horizontal {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: min_width,
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::ProgressBar { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(8.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Canvas { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
                    },
                    // Canvases have no intrinsic size: they take their slot
                    // from an explicit frame, flex grow, or the parent's
                    // definite height. A minimum height here would override
                    // smaller declared frames and distort host textures.
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Timeline { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(120.0),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::CurveEditor { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::CURVE_EDITOR_DEFAULT_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::CURVE_EDITOR_MIN_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::GradientPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::FontPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(
                            crate::widgets::FONT_PICKER_MAX_ROWS as f32
                                * crate::widgets::FONT_PICKER_ROW_HEIGHT,
                        ),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::FONT_PICKER_ROW_HEIGHT * 3.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Diff { rows, .. } => {
                let row_height = compact_control_height(self.theme.body_font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        min_size: LayoutSize {
                            width: length(320.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::DatePicker { .. } => {
                // Header row (nav buttons + label) plus a six-week day grid:
                // 7 columns of 30px cells with 4px insets.
                let width = 4.0 + 7.0 * 32.0 + 4.0;
                let height = 30.0 + 24.0 + 6.0 * 30.0 + 4.0;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Badge { text, tone: _ } => {
                let font_size = self.theme.caption_font_size;
                let (text_width, text_height) = self.measure_text(text, font_size);
                let height = 22.0f32.max(text_height + 8.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 16.0),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Pagination { .. } => {
                // ◀ page/total ▶ on a compact 32px row.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(32.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Accordion { expanded, .. } => {
                // The header row; the body (child slot 0) is hidden via
                // display when the node-scoped state says collapsed.
                let child_layout =
                    self.create_layout_node_in_parent(layout, &node.children[0], false)?;
                let expanded_now = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*expanded);
                layout.set_display(
                    child_layout,
                    if expanded_now {
                        taffy::style::Display::Flex
                    } else {
                        taffy::style::Display::None
                    },
                )?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Column,
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: taffy::style::Dimension::auto(),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[child_layout],
                    parent_is_horizontal,
                )
            }
            ViewKind::Stepper { .. } => {
                // [-] [value] [+] on one 28px row; the value segment flexes.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(28.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::ColorPicker { .. } => {
                // Fixed presentation: a 196x148 saturation/value field, a 12px
                // hue bar, and 8px gutters, plus 4px border padding.
                let width = 204.0;
                let height = 4.0 + 148.0 + 8.0 + 12.0;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Slider { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(96.0),
                        height: length(32.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Select { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(compact_control_height(self.theme.body_font_size)),
                    },
                    min_size: LayoutSize {
                        width: length(144.0),
                        height: length(compact_control_height(self.theme.body_font_size)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::CommandPalette { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(crate::widgets::palette_default_height()),
                    },
                    min_size: LayoutSize {
                        width: length(320.0),
                        height: length(crate::widgets::palette_min_height()),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Spacer => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Svg { width, height, .. }
            | ViewKind::Image { width, height, .. }
            | ViewKind::AssetImage { width, height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(*width as f32),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button {
                swatch_color: Some(_),
                ..
            } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::length(32.0),
                        height: taffy::style::LengthPercentageAuto::length(32.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button { label, size, .. } if !node.children.is_empty() => {
                let density = self.theme.density.scale() as f32;
                let (_, horizontal_padding, min_height, vertical_padding) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: taffy::style::Dimension::auto(),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(min_height),
                        },
                        align_items: taffy::AlignItems::CENTER,
                        justify_content: taffy::JustifyContent::CENTER,
                        padding: taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(horizontal_padding / 2.0),
                            right: taffy::style::LengthPercentage::length(horizontal_padding / 2.0),
                            top: taffy::style::LengthPercentage::length(vertical_padding / 2.0),
                            bottom: taffy::style::LengthPercentage::length(vertical_padding / 2.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &children,
                    parent_is_horizontal,
                )
            }
            ViewKind::Button {
                label,
                size,
                icon_name,
                ..
            } => {
                // These size ratios preserve the built-in scale at the default
                // 16px body token while letting custom themes scale button text.
                // Density scales control dimensions; typography stays put.
                let density = self.theme.density.scale() as f32;
                let (font_scale, horizontal_padding, min_height, vertical_padding): (
                    f32,
                    f32,
                    f32,
                    f32,
                ) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                let font_size = self.theme.body_font_size * font_scale;
                let height = min_height.max(font_size * 1.35 + vertical_padding);
                let has_visible_label =
                    !label.is_empty() && icon_name.as_deref() != Some(label.as_str());
                let icon_size = (height * 0.58).clamp(15.0, 24.0);
                let icon_gap = 8.0;
                let width = if icon_name.is_some() && !has_visible_label {
                    // Icon-only buttons square off around the glyph.
                    (icon_size + horizontal_padding * 0.75).max(height)
                } else if icon_name.is_some() {
                    let (text_width, _) = self.measure_text(label, font_size);
                    icon_size + icon_gap + text_width + horizontal_padding
                } else {
                    let (text_width, _) = self.measure_text(label, font_size);
                    text_width + horizontal_padding
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Checkbox { label, .. } => {
                let font_size = self.theme.body_font_size;
                let (text_width, _) = self.measure_text(label, font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 42.0),
                            height: length(compact_control_height(font_size)),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextField { .. } => {
                // Share Select and Checkbox's compact line-box height so a
                // settings row does not grow just because it contains an input.
                let min_height = compact_control_height(self.theme.body_font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: length(min_height),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(min_height),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextArea { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length((self.theme.body_font_size * 1.35 + 24.0).max(48.0)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
        }?;
        self.layout_nodes.insert(node.id, layout_node);
        Ok(layout_node)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        height: u32,
        row_height: u32,
        grid: Option<&crate::view::AdaptiveGridSpec>,
        variable_height: bool,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let row_height_f = row_height as f32;
        let (total_count, start_index) = match node.kind {
            ViewKind::VirtualList {
                total_count,
                start_index,
                ..
            } => (total_count, start_index),
            _ => (node.children.len(), 0),
        };
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index.saturating_add(range.end).min(total_count);
        // Grid virtualization wraps the window into resolved columns; the
        // scroll extent is rows-of-grid × estimated item height.
        let columns = grid.map_or(1, |spec| {
            crate::layout::AdaptiveGridMetrics::resolve(
                1200.0,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                1,
            )
            .map_or(1, |metrics| metrics.columns)
        });
        let (content_height, leading_height, trailing_height) = if variable_height && grid.is_none()
        {
            let mut content = 0.0_f32;
            let mut leading = 0.0_f32;
            let mut trailing = 0.0_f32;
            for index in 0..total_count {
                let row_height = self
                    .virtual_row_heights
                    .get(&(node.identity.clone(), index))
                    .copied()
                    .unwrap_or(row_height_f);
                content += row_height;
                if index < global_start {
                    leading += row_height;
                }
                if index >= global_end {
                    trailing += row_height;
                }
            }
            (content, leading, trailing)
        } else {
            (
                (total_count as f32 / columns.max(1) as f32).ceil() * row_height_f,
                global_start as f32 * row_height_f,
                total_count.saturating_sub(global_end) as f32 * row_height_f,
            )
        };

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(leading_height),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let leading = layout.upsert(
            self.virtual_leading_nodes.get(&node.identity).copied(),
            leading_style,
            &[],
        )?;
        self.virtual_leading_nodes
            .insert(node.identity.clone(), leading);

        let mut content_children = Vec::with_capacity(range.len() + 2);
        content_children.push(leading);
        for child in &node.children[range.clone()] {
            let child_layout = self.create_layout_node_in_parent(layout, child, false)?;
            if grid.is_none() && !variable_height {
                layout.set_fixed_height(child_layout, row_height_f)?;
            }
            content_children.push(child_layout);
        }

        let trailing_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(trailing_height),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let trailing = layout.upsert(
            self.virtual_trailing_nodes.get(&node.identity).copied(),
            trailing_style,
            &[],
        )?;
        self.virtual_trailing_nodes
            .insert(node.identity.clone(), trailing);
        content_children.push(trailing);

        let content_style = if grid.is_some() {
            let track = match grid.and_then(|spec| spec.max_item_width) {
                Some(maximum) => taffy::prelude::minmax(
                    taffy::prelude::length(grid.map_or(0.0, |spec| spec.min_item_width as f32)),
                    taffy::prelude::length(maximum as f32),
                ),
                None => taffy::prelude::fr(1.0),
            };
            FlexStyle {
                display: taffy::Display::Grid,
                grid_template_columns: vec![track; columns],
                grid_auto_flow: taffy::style::GridAutoFlow::Row,
                grid_auto_rows: vec![taffy::prelude::auto()],
                gap: taffy::geometry::Size {
                    width: taffy::style::LengthPercentage::length(
                        grid.map_or(0.0, |spec| spec.spacing as f32),
                    ),
                    height: taffy::style::LengthPercentage::length(
                        grid.map_or(0.0, |spec| spec.spacing as f32),
                    ),
                },
                align_items: taffy::AlignItems::STRETCH,
                size: LayoutSize {
                    width: taffy::style::Dimension::percent(1.0),
                    height: length(content_height),
                },
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::length(content_height),
                },
                flex_shrink: 0.0,
                ..Default::default()
            }
        } else {
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                align_items: taffy::AlignItems::STRETCH,
                size: LayoutSize {
                    width: taffy::style::Dimension::percent(1.0),
                    height: length(content_height),
                },
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::length(content_height),
                },
                flex_shrink: 0.0,
                ..Default::default()
            }
        };
        let content = layout.upsert(
            self.virtual_content_nodes.get(&node.identity).copied(),
            content_style,
            &content_children,
        )?;
        self.virtual_content_nodes
            .insert(node.identity.clone(), content);

        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            align_items: taffy::AlignItems::STRETCH,
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(height.max(1) as f32),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: taffy::style::LengthPercentageAuto::length(1.0),
            },
            overflow: taffy::geometry::Point {
                x: taffy::style::Overflow::Hidden,
                y: taffy::style::Overflow::Hidden,
            },
            flex_shrink: 1.0,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &[content], parent_is_horizontal)
    }

    pub(crate) fn upsert_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        style: FlexStyle,
        children: &[taffy::NodeId],
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let mut style = style;
        if parent_is_horizontal {
            style.flex_shrink = 1.0;
            if !matches!(
                node.kind,
                ViewKind::LayoutLimits {
                    min_width: Some(_),
                    ..
                }
            ) {
                style.min_size.width = length(0.0);
            }
        }
        let identity = node.identity.clone();
        let existing = self
            .retained_layout_nodes
            .get(&identity)
            .map(|(node, _)| *node);
        let layout_node = layout.upsert(existing, style, children)?;
        let generation = self.layout_walk_generation;
        self.retained_layout_nodes
            .insert(identity.clone(), (layout_node, generation));
        Ok(layout_node)
    }

}
