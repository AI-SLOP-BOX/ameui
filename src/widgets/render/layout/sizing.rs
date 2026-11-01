//! Frame sizing, constraints, alignment, and padding layout construction.

use super::*;

impl WidgetRenderer {
    pub(super) fn create_sizing_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
        intrinsic_width_context: bool,
        parent_is_grid: bool,
    ) -> Result<taffy::NodeId, String> {
        match &node.kind {
            ViewKind::Frame {
                width,
                height,
                animation,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let status_label_width = self
                    .status_label_intrinsic_width(node)
                    .map(|width| width + 32.0);
                // An explicit frame size is an API contract; status-pill
                // intrinsic sizing is only a fallback for an auto-sized frame.
                let mut requested_width = width.map(|value| value as f32).or(status_label_width);
                if let Some((table, original_content_width)) =
                    self.table_content_frames.get(&node.id)
                {
                    let original_columns = self
                        .table_initial_column_widths
                        .get(table)
                        .map(|columns| columns.values().map(|width| *width as f32).sum::<f32>())
                        .unwrap_or(0.0);
                    let resized_columns = self
                        .table_initial_column_widths
                        .get(table)
                        .map(|columns| {
                            columns
                                .iter()
                                .map(|(index, initial)| {
                                    self.table_column_widths
                                        .get(table)
                                        .and_then(|widths| widths.get(index))
                                        .copied()
                                        .unwrap_or(*initial as f32)
                                })
                                .sum::<f32>()
                        })
                        .unwrap_or(original_columns);
                    requested_width = Some(
                        (*original_content_width as f32 + resized_columns - original_columns)
                            .max(1.0),
                    );
                }
                let dimensions = self.sample_frame(
                    &node.identity,
                    [requested_width, height.map(|value| value as f32)],
                    *animation,
                );
                if let Some(child) = children.first()
                    && (requested_width.is_some() || height.is_some())
                {
                    // A fixed-width Frame is commonly a desktop sidebar. When
                    // it sits in an HStack, propagate its stretched height to
                    // the wrapped Card instead of leaving a short floating panel.
                    layout.fill_frame_child(
                        *child,
                        requested_width.is_some(),
                        height.is_some() || (parent_is_horizontal && width.is_some()),
                        false,
                    )?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    size: LayoutSize {
                        width: dimensions[0].map_or_else(taffy::style::Dimension::auto, length),
                        height: dimensions[1].map_or_else(taffy::style::Dimension::auto, length),
                    },
                    // A width-fixed pane in an HStack should also occupy the
                    // available cross-axis height, as expected for sidebars.
                    align_self: (parent_is_horizontal && width.is_some())
                        .then_some(taffy::AlignSelf::STRETCH),
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::RelativeFrame {
                width,
                height,
                min_width,
                max_width,
                min_height,
                max_height,
                animation,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let dimensions = self.sample_frame(&node.identity, [*width, *height], *animation);
                if let Some(child) = children.first()
                    && (width.is_some() || height.is_some())
                {
                    layout.fill_frame_child(*child, width.is_some(), height.is_some(), false)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    min_size: LayoutSize {
                        width: min_width.map_or_else(|| length(0.0), |value| length(value as f32)),
                        height: min_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    max_size: LayoutSize {
                        width: max_width
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                        height: max_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    size: LayoutSize {
                        width: dimensions[0].map_or_else(
                            taffy::style::Dimension::auto,
                            taffy::style::Dimension::percent,
                        ),
                        height: dimensions[1].map_or_else(
                            taffy::style::Dimension::auto,
                            taffy::style::Dimension::percent,
                        ),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::AspectRatio { ratio } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_aspect_ratio_child(*child)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    aspect_ratio: Some(*ratio),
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
                    layout.fill_frame_child(
                        *child,
                        parent_is_horizontal,
                        !parent_is_horizontal,
                        parent_is_horizontal,
                    )?;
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
            ViewKind::TableColumnTrack { index, width, .. } => {
                let width = self
                    .table_column_tracks
                    .get(&node.id)
                    .and_then(|(table, column, _, _)| {
                        (*column == *index)
                            .then(|| self.table_column_widths.get(table))
                            .flatten()
                            .and_then(|widths| widths.get(index))
                            .copied()
                    })
                    .or_else(|| width.map(|value| value as f32));
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, false, false)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    flex_basis: if width.is_none() {
                        length(0.0)
                    } else {
                        taffy::style::Dimension::auto()
                    },
                    size: LayoutSize {
                        width: width.map_or_else(taffy::style::Dimension::auto, length),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_grow: if width.is_none() { 1.0 } else { 0.0 },
                    flex_shrink: if width.is_none() { 1.0 } else { 0.0 },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Aligned { alignment } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(layout, child, parent_is_horizontal)
                    })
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
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Padding { insets, animation } => {
                let children = node
                    .children
                    .iter()
                    // Padding changes the outer dimensions, not the child's
                    // intrinsic sizing. Preserve it through Card -> Padding -> Text.
                    .map(|child| {
                        self.create_layout_node_with_intrinsic_width(
                            layout,
                            child,
                            false,
                            intrinsic_width_context,
                            parent_is_grid,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let padding = self.sample_padding(
                    &node.identity,
                    [
                        insets.top as f32,
                        insets.right as f32,
                        insets.bottom as f32,
                        insets.left as f32,
                    ],
                    *animation,
                );
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    padding: taffy::geometry::Rect {
                        left: taffy::style::LengthPercentage::length(padding[3]),
                        right: taffy::style::LengthPercentage::length(padding[1]),
                        top: taffy::style::LengthPercentage::length(padding[0]),
                        bottom: taffy::style::LengthPercentage::length(padding[2]),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    // A padded pane in a horizontal shell is the usual main
                    // content column. Start from zero and share remaining
                    // width instead of imposing its children's min-content
                    // width on the entire window.
                    flex_basis: if parent_is_horizontal {
                        length(0.0)
                    } else {
                        taffy::style::Dimension::auto()
                    },
                    flex_grow: if parent_is_horizontal { 1.0 } else { 0.0 },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            _ => Err("sizing layout builder received a non-sizing view".to_owned()),
        }
    }
}
