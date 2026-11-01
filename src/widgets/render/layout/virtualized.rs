use super::*;

impl WidgetRenderer {
    pub(super) fn create_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        height: u32,
        row_height: u32,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        if let ViewKind::VirtualList {
            grid: Some(spec), ..
        } = node.kind
        {
            return self.create_virtual_grid_layout(
                layout,
                node,
                height,
                row_height,
                spec,
                parent_is_horizontal,
            );
        }
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let (total_count, start_index, row_heights) = match &node.kind {
            ViewKind::VirtualList {
                total_count,
                start_index,
                row_heights,
                ..
            } => (*total_count, *start_index, row_heights.as_deref()),
            _ => (node.children.len(), 0, None),
        };
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index.saturating_add(range.end).min(total_count);
        let metrics = self
            .active_virtual_list_metrics
            .get(&node.identity)
            .cloned()
            .or_else(|| {
                if let Some(row_heights) = row_heights {
                    crate::layout::VirtualListMetrics::new(row_heights)
                } else {
                    crate::layout::VirtualListMetrics::uniform(total_count, row_height)
                }
            })
            .ok_or_else(|| "virtual list row heights are outside the supported range".to_owned())?;
        let content_height = metrics.total_height() as f32;

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(metrics.offset_of(global_start) as f32),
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
        for (local_index, child) in node.children[range.clone()].iter().enumerate() {
            let child_layout = self.create_layout_node_in_parent(layout, child, false)?;
            let global_index = global_start + local_index;
            let child_height = row_heights
                .and_then(|heights| heights.get(global_index))
                .copied()
                .unwrap_or(row_height);
            layout.set_fixed_height(child_layout, child_height as f32)?;
            content_children.push(child_layout);
        }

        let trailing_height = (metrics.total_height() - metrics.offset_of(global_end)) as f32;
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

        let content_style = FlexStyle {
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

    fn create_virtual_grid_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        height: u32,
        row_height: u32,
        spec: crate::view::AdaptiveGridSpec,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let (total_count, start_index) = match node.kind {
            ViewKind::VirtualList {
                total_count,
                start_index,
                ..
            } => (total_count, start_index),
            _ => (node.children.len(), 0),
        };
        let width_hint = self
            .last_painted_viewport
            .map_or(spec.min_item_width as f32, |viewport| viewport.width as f32);
        let initial_columns = adaptive_grid_column_count(
            width_hint,
            spec.min_item_width,
            spec.max_columns,
            spec.spacing,
            total_count,
        );
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index.saturating_add(range.end).min(total_count);
        let total_rows = total_count.div_ceil(initial_columns);
        let first_row = global_start / initial_columns;
        let end_row = global_end.div_ceil(initial_columns).min(total_rows);
        let row_height_f = row_height as f32;
        let gap = spec.spacing as f32;
        let content_height = grid_content_height(total_rows, row_height_f, gap);
        let mut content_children = Vec::with_capacity(range.len().saturating_add(2));

        if first_row > 0 {
            let leading_height = grid_spacer_height(first_row, row_height_f, gap);
            let leading_style = FlexStyle {
                display: taffy::Display::Flex,
                size: LayoutSize {
                    width: taffy::style::Dimension::auto(),
                    height: length(leading_height),
                },
                grid_column: grid_item_placement(None, initial_columns as u32),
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
            content_children.push(leading);
        }

        for child in &node.children[range.clone()] {
            let child_layout = self.create_layout_node_in_parent(layout, child, true)?;
            layout.set_fixed_height(child_layout, row_height_f)?;
            content_children.push(child_layout);
        }

        let remaining_rows = total_rows.saturating_sub(end_row);
        if remaining_rows > 0 {
            let trailing_height = grid_spacer_height(remaining_rows, row_height_f, gap);
            let trailing_style = FlexStyle {
                display: taffy::Display::Flex,
                size: LayoutSize {
                    width: taffy::style::Dimension::auto(),
                    height: length(trailing_height),
                },
                grid_column: grid_item_placement(None, initial_columns as u32),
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
        }

        let content_style = FlexStyle {
            display: taffy::Display::Grid,
            align_items: taffy::AlignItems::STRETCH,
            justify_items: taffy::AlignItems::STRETCH,
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(content_height),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: taffy::style::LengthPercentageAuto::length(content_height),
            },
            grid_template_columns: vec![taffy::prelude::fr(1.0); initial_columns],
            grid_auto_rows: vec![taffy::prelude::FromLength::from_length(row_height_f)],
            grid_auto_flow: taffy::style::GridAutoFlow::Row,
            gap: LayoutSize {
                width: length(gap),
                height: length(gap),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let content = layout.upsert(
            self.virtual_content_nodes.get(&node.identity).copied(),
            content_style,
            &content_children,
        )?;
        self.virtual_content_nodes
            .insert(node.identity.clone(), content);

        let viewport_style = FlexStyle {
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
        self.upsert_layout_node(
            layout,
            node,
            viewport_style,
            &[content],
            parent_is_horizontal,
        )
    }
}
