use super::super::*;

impl WidgetRenderer {
    pub(super) fn create_stack_or_flow_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<Option<taffy::NodeId>, String> {
        let layout_node = match &node.kind {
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
                    || matches!(&node.kind, ViewKind::Stack { direction, .. } if *direction == crate::view::FlexDirection::Horizontal);
                let grid_columns = match &node.kind {
                    ViewKind::Stack {
                        direction: crate::view::FlexDirection::Grid { columns },
                        ..
                    } | ViewKind::AlignedStack {
                        direction: crate::view::FlexDirection::Grid { columns },
                        ..
                    } => Some(*columns as usize),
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
                            horizontal && grid_columns.is_none(),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
                    && node
                        .children
                        .first()
                        .is_some_and(|child| matches!(child.kind, ViewKind::Overlay { .. }));
                let centered = matches!(&node.kind, ViewKind::Center);
                let card = matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. });
                let spacing = match &node.kind {
                    ViewKind::VStack | ViewKind::HStack => {
                        if node.children.len() > 1 {
                            self.theme.body_font_size * 0.75
                        } else {
                            0.0
                        }
                    }
                    ViewKind::CardStyled { spacing, .. } => spacing.unwrap_or(8) as f32,
                    ViewKind::Card => {
                        if node.children.len() > 1 {
                            8.0
                        } else {
                            0.0
                        }
                    }
                    ViewKind::Stack { spacing, .. } | ViewKind::AlignedStack { spacing, .. } => {
                        *spacing as f32
                    }
                    ViewKind::Grid { spacing, .. } => *spacing as f32,
                    ViewKind::Wrap { item_spacing, .. } => *item_spacing as f32,
                    _ => 0.0,
                };
                let card_padding = self.theme.card_padding;
                let vertical_grow_weight = if !horizontal
                    && node.children.iter().any(|child| {
                        matches!(
                            child.kind,
                            ViewKind::ScrollView { .. }
                                | ViewKind::SyncScroll { .. }
                                | ViewKind::HorizontalScrollView { .. }
                                | ViewKind::VirtualList { .. }
                        )
                    }) {
                    1.0
                } else {
                    0.0
                };
                let align_items = match &node.kind {
                    ViewKind::Center => taffy::AlignItems::Center,
                    ViewKind::AlignedStack { cross_axis, .. } => match cross_axis {
                        crate::view::CrossAxisAlignment::Start => taffy::AlignItems::FlexStart,
                        crate::view::CrossAxisAlignment::Center => taffy::AlignItems::Center,
                        crate::view::CrossAxisAlignment::End => taffy::AlignItems::FlexEnd,
                        crate::view::CrossAxisAlignment::Stretch => taffy::AlignItems::STRETCH,
                    },
                    _ => taffy::AlignItems::STRETCH,
                };
                let flex_direction = if grid_columns.is_some() {
                    taffy::FlexDirection::Row
                } else if horizontal {
                    taffy::FlexDirection::Row
                } else {
                    taffy::FlexDirection::Column
                };
                let style = FlexStyle {
                    display: if grid_columns.is_some() {
                        taffy::Display::Grid
                    } else {
                        taffy::Display::Flex
                    },
                    flex_direction,
                    flex_wrap: if is_wrap {
                        taffy::FlexWrap::Wrap
                    } else {
                        taffy::FlexWrap::NoWrap
                    },
                    gap: taffy::geometry::Size {
                        width: length(if let ViewKind::Wrap { item_spacing, .. } = &node.kind {
                            *item_spacing as f32
                        } else {
                            spacing
                        }),
                        height: length(if let ViewKind::Wrap { line_spacing, .. } = &node.kind {
                            *line_spacing as f32
                        } else {
                            spacing
                        }),
                    },
                    align_items,
                    justify_content: if centered {
                        Some(taffy::JustifyContent::Center)
                    } else {
                        None
                    },
                    padding: if card {
                        let (padding_top, padding_right, padding_bottom, padding_left) =
                            match &node.kind {
                                ViewKind::CardStyled {
                                    padding_top,
                                    padding_right,
                                    padding_bottom,
                                    padding_left,
                                    ..
                                } => (
                                    padding_top.unwrap_or(card_padding as u32) as f32,
                                    padding_right.unwrap_or(card_padding as u32) as f32,
                                    padding_bottom.unwrap_or(card_padding as u32) as f32,
                                    padding_left.unwrap_or(card_padding as u32) as f32,
                                ),
                                _ => (card_padding, card_padding, card_padding, card_padding),
                            };
                        taffy::geometry::Rect {
                            left: length(padding_left),
                            right: length(padding_right),
                            top: length(padding_top),
                            bottom: length(padding_bottom),
                        }
                    } else {
                        taffy::geometry::Rect::zero()
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    size: LayoutSize {
                        width: if centered || grid_columns.is_some() {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            taffy::style::Dimension::auto()
                        },
                        height: if centered {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            taffy::style::Dimension::auto()
                        },
                    },
                    flex_shrink: if horizontal && !is_wrap && grid_columns.is_none() {
                        0.0
                    } else {
                        1.0
                    },
                    flex_grow: if conditional_overlay {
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
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)?
            }
            _ => return Ok(None),
        };
        Ok(Some(layout_node))
    }
}
