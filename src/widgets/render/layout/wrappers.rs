//! Positioning, overlay, and portal layout node construction.

use super::*;

impl WidgetRenderer {
    pub(super) fn create_wrapper_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        match &node.kind {
            ViewKind::Positioned {
                top,
                right,
                bottom,
                left,
                width,
                height,
                animation,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let position = self.sample_position(
                    &node.identity,
                    [
                        top.unwrap_or_default() as f32,
                        right.unwrap_or_default() as f32,
                        bottom.unwrap_or_default() as f32,
                        left.unwrap_or_default() as f32,
                        width.unwrap_or_default() as f32,
                        height.unwrap_or_default() as f32,
                    ],
                    *animation,
                );
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Absolute,
                    size: LayoutSize {
                        width: width
                            .map_or_else(taffy::style::Dimension::auto, |_| length(position[4])),
                        height: height
                            .map_or_else(taffy::style::Dimension::auto, |_| length(position[5])),
                    },
                    inset: taffy::geometry::Rect {
                        top: top.map_or_else(taffy::style::LengthPercentageAuto::auto, |_| {
                            taffy::style::LengthPercentageAuto::length(position[0])
                        }),
                        right: right.map_or_else(taffy::style::LengthPercentageAuto::auto, |_| {
                            taffy::style::LengthPercentageAuto::length(position[1])
                        }),
                        bottom: bottom
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |_| {
                                taffy::style::LengthPercentageAuto::length(position[2])
                            }),
                        left: left.map_or_else(taffy::style::LengthPercentageAuto::auto, |_| {
                            taffy::style::LengthPercentageAuto::length(position[3])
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
            ViewKind::Offset {
                x,
                y,
                initial_x,
                initial_y,
                animation,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let offset = self.sample_position_from(
                    &node.identity,
                    [0.0, 0.0, 0.0, 0.0, *x as f32, *y as f32],
                    (initial_x.is_some() || initial_y.is_some()).then_some([
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        initial_x.unwrap_or(*x) as f32,
                        initial_y.unwrap_or(*y) as f32,
                    ]),
                    *animation,
                );
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Relative,
                    inset: taffy::geometry::Rect {
                        top: taffy::style::LengthPercentageAuto::length(offset[5]),
                        right: taffy::style::LengthPercentageAuto::auto(),
                        bottom: taffy::style::LengthPercentageAuto::auto(),
                        left: taffy::style::LengthPercentageAuto::length(offset[4]),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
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
            ViewKind::PortalAnchor { .. } => {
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
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Portal { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Relative,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    align_items: taffy::AlignItems::FLEX_START,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                };
                let layer = self.upsert_layout_node(layout, node, style, &children, false)?;
                self.portal_layers.push((node.clone(), layer));
                let placeholder = layout.new_leaf(FlexStyle {
                    display: taffy::Display::None,
                    ..Default::default()
                })?;
                Ok(placeholder)
            }
            _ => Err("wrapper layout builder received a non-wrapper view".to_owned()),
        }
    }
}
