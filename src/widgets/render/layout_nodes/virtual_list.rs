use super::super::*;

impl WidgetRenderer {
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
}
