use super::*;

impl WidgetRenderer {
    pub(super) fn create_ledger_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            align_items: taffy::AlignItems::STRETCH,
            padding: taffy::geometry::Rect {
                left: taffy::style::LengthPercentage::length(12.0),
                right: taffy::style::LengthPercentage::length(12.0),
                top: taffy::style::LengthPercentage::length(34.0),
                bottom: taffy::style::LengthPercentage::length(8.0),
            },
            gap: taffy::geometry::Size {
                width: taffy::style::LengthPercentage::length(10.0),
                height: taffy::style::LengthPercentage::length(10.0),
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

    pub(super) fn create_padding_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        insets: &crate::view::EdgeInsets,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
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
                height: if node
                    .children
                    .first()
                    .is_some_and(|child| horizontal_child_vertical_fill_weight(child) > 0.0)
                {
                    length(0.0)
                } else {
                    taffy::style::LengthPercentageAuto::auto()
                },
            },
            flex_shrink: if (!parent_is_horizontal
                && node.children.first().map_or(0.0, vertical_flex_grow_weight) > 0.0)
                || node
                    .children
                    .first()
                    .is_some_and(|child| horizontal_child_vertical_fill_weight(child) > 0.0)
            {
                1.0
            } else {
                0.0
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

    pub(super) fn create_split_pane_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        axis: StackAxis,
        ratio: f32,
        animation: Option<crate::view::AnimationSpec>,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let horizontal = axis == StackAxis::Horizontal;
        let ratio = self.sample_split_pane_ratio(&node.identity, ratio, animation);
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
            // REQ-405: never let a tall scroll/frame descendant
            // inflate the split past the parent's constraints.
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::percent(1.0),
                height: taffy::style::LengthPercentageAuto::percent(1.0),
            },
            flex_grow: 1.0,
            flex_shrink: 1.0,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_passthrough_wrapper_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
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

    pub(super) fn create_grid_span_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        origin: [Option<u32>; 2],
        size: [u32; 2],
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let [column, row] = origin;
        let [columns, rows] = size;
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
            grid_column: grid_item_placement(column, columns),
            grid_row: grid_item_placement(row, rows),
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_text_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        text: &str,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let font_size = match &node.kind {
            ViewKind::Title(_) => self.theme.title_font_size,
            ViewKind::Caption(_) => self.theme.caption_font_size,
            ViewKind::TextSized { size, .. } => *size as f32,
            ViewKind::TextWeighted { size, .. } => *size as f32,
            _ => self.theme.body_font_size,
        };
        // REQ-478: a Table cell is a grid item whose track is sized by
        // the available panel width. Measure it as a single line instead
        // of the wrapped height that would push the row past its fixed height.
        let line_height = match &node.kind {
            ViewKind::TextSized { line_height, .. }
            | ViewKind::TextWeighted { line_height, .. } => line_height.map(|lh| lh as f32),
            _ => None,
        };
        let max_lines = match &node.kind {
            ViewKind::TextSized { max_lines, .. } | ViewKind::TextWeighted { max_lines, .. } => {
                *max_lines
            }
            _ => None,
        };
        let table_cell = self.table_cell_paths.contains(&node.identity);
        let (width, mut height) = if table_cell || matches!(node.kind, ViewKind::SelectableText(_))
        {
            self.measure_text(text, font_size)
        } else if max_lines == Some(1) {
            self.measure_text_wrapped_weighted_with_line_height(
                text,
                font_size,
                f32::MAX,
                text_weight(&node.kind),
                line_height,
            )
        } else {
            self.measure_text_wrapped_weighted_with_line_height(
                text,
                font_size,
                self.text_wrap_width,
                text_weight(&node.kind),
                line_height,
            )
        };
        let width = width.ceil();
        if let Some(lines) = max_lines {
            let line_h = line_height.unwrap_or(font_size * 1.35);
            height = height.min(lines as f32 * line_h);
        }
        let flex_shrink = if table_cell || !parent_is_horizontal {
            1.0
        } else {
            0.0
        };
        let min_width = if parent_is_horizontal && !table_cell {
            length(width)
        } else {
            length(0.0)
        };
        self.upsert_layout_node(
            layout,
            node,
            FlexStyle {
                size: LayoutSize {
                    width: if table_cell {
                        taffy::style::Dimension::auto()
                    } else {
                        length(width)
                    },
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
}
