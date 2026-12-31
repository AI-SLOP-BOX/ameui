use super::*;

pub(crate) struct VirtualListLayoutArgs<'a> {
    pub(crate) layout: &'a mut LayoutTree,
    pub(crate) node: &'a ViewNode,
    pub(crate) height: u32,
    pub(crate) row_height: u32,
    pub(crate) grid: Option<&'a crate::view::AdaptiveGridSpec>,
    pub(crate) variable_height: bool,
    pub(crate) parent_is_horizontal: bool,
}

pub(crate) struct HorizontalVirtualListLayoutArgs {
    pub(crate) total_count: usize,
    pub(crate) start_index: usize,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) item_width: Option<u32>,
    pub(crate) _overscan: u32,
    pub(crate) parent_is_horizontal: bool,
}

impl WidgetRenderer {
    pub(crate) fn create_horizontal_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        args: HorizontalVirtualListLayoutArgs,
    ) -> Result<taffy::NodeId, String> {
        let HorizontalVirtualListLayoutArgs {
            total_count,
            start_index,
            width,
            height,
            item_width,
            _overscan,
            parent_is_horizontal,
        } = args;
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let default_item_width = item_width.unwrap_or(128) as f32;
        let item_width = default_item_width;
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index
            .saturating_add(range.end)
            .min(total_count)
            .max(global_start);
        // Variable item widths (REQ-354 Phase 2): the scroll extent is the
        // sum of each mounted row's measured width (nodes whose width was
        // never measured fall back to the default). Until the first measure
        // pass lands, the fallback estimate drives the layout.
        let variable_width = matches!(
            &node.kind,
            ViewKind::HorizontalVirtualList {
                variable_width: true,
                ..
            }
        );
        let (leading_width, trailing_width) =
            if variable_width && !self.virtual_item_widths.is_empty() {
                let mut leading = 0.0_f32;
                let mut trailing = 0.0_f32;
                let mut lookup_key = (node.identity.clone(), 0);
                for index in 0..global_start {
                    lookup_key.1 = index;
                    let measured = self
                        .virtual_item_widths
                        .get(&lookup_key)
                        .copied()
                        .unwrap_or(default_item_width);
                    leading += measured;
                }
                for index in global_end..total_count {
                    lookup_key.1 = index;
                    let measured = self
                        .virtual_item_widths
                        .get(&lookup_key)
                        .copied()
                        .unwrap_or(default_item_width);
                    trailing += measured;
                }
                (leading, trailing)
            } else if variable_width {
                (
                    global_start as f32 * default_item_width,
                    total_count.saturating_sub(global_end) as f32 * default_item_width,
                )
            } else {
                (
                    global_start as f32 * item_width,
                    total_count.saturating_sub(global_end) as f32 * item_width,
                )
            };

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: length(leading_width),
                height: taffy::style::Dimension::percent(1.0),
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

        let trailing_style = FlexStyle {
            size: LayoutSize {
                width: length(trailing_width),
                height: taffy::style::Dimension::percent(1.0),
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

        // Horizontal virtual list rows scroll outward instead of shrinking to
        // fit the viewport, so children keep their natural or declared width.
        let body_children = node
            .children
            .iter()
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .map(|child| {
                let child_layout = self.create_layout_node_in_parent(layout, child, false)?;
                if variable_width {
                    layout.set_flex_shrink_zero(child_layout)?;
                } else {
                    layout.set_fixed_width(child_layout, item_width)?;
                }
                Ok(child_layout)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut children = Vec::with_capacity(body_children.len() + 2);
        if leading_width > 0.0 {
            children.push(leading);
        }
        children.extend(body_children);
        if trailing_width > 0.0 {
            children.push(trailing);
        }

        let container_width = if parent_is_horizontal {
            length(width as f32)
        } else {
            taffy::style::Dimension::percent(1.0)
        };
        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Row,
            size: LayoutSize {
                width: container_width,
                height: length(height as f32),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: length(height as f32),
            },
            max_size: LayoutSize {
                width: length(width as f32),
                height: length(height as f32),
            },
            flex_shrink: 1.0,
            align_items: taffy::AlignItems::STRETCH,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(crate) fn create_virtual_list_layout(
        &mut self,
        args: VirtualListLayoutArgs<'_>,
    ) -> Result<taffy::NodeId, String> {
        let VirtualListLayoutArgs {
            layout,
            node,
            height,
            row_height,
            grid,
            variable_height,
            parent_is_horizontal,
        } = args;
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
            let measured_width = self
                .layout_nodes
                .get(&node.id)
                .and_then(|ln| layout.layout(*ln).ok())
                .map(|b| b.size.width)
                .filter(|w| w.is_finite() && *w > 0.0)
                .unwrap_or(1200.0);
            crate::layout::AdaptiveGridMetrics::resolve(
                measured_width,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                total_count.max(1),
            )
            .map_or(1, |metrics| metrics.columns)
        });
        let (content_height, leading_height, trailing_height) = if variable_height && grid.is_none()
        {
            if self.virtual_row_heights.is_empty() {
                (
                    total_count as f32 * row_height_f,
                    global_start as f32 * row_height_f,
                    total_count.saturating_sub(global_end) as f32 * row_height_f,
                )
            } else {
                let mut content = 0.0_f32;
                let mut leading = 0.0_f32;
                let mut trailing = 0.0_f32;
                let mut lookup_key = (node.identity.clone(), 0);
                for index in 0..total_count {
                    lookup_key.1 = index;
                    let row_height = self
                        .virtual_row_heights
                        .get(&lookup_key)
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
            }
        } else if let Some(spec) = grid {
            let cols = columns.max(1);
            let rows = total_count.div_ceil(cols);
            let spacing = spec.spacing as f32;
            let content = if rows == 0 {
                0.0
            } else {
                rows as f32 * row_height_f + (rows - 1) as f32 * spacing
            };
            let lead_rows = global_start.div_ceil(cols);
            let trail_rows = total_count.saturating_sub(global_end).div_ceil(cols);
            (
                content,
                lead_rows as f32 * (row_height_f + spacing),
                trail_rows as f32 * (row_height_f + spacing),
            )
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

        let mut item_children = Vec::with_capacity(range.len());
        for child in &node.children[range.clone()] {
            let child_layout = self.create_layout_node_in_parent(layout, child, false)?;
            if grid.is_none() && !variable_height {
                layout.set_fixed_height(child_layout, row_height_f)?;
            }
            item_children.push(child_layout);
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

        let content_children = if let Some(spec) = grid {
            let track = match spec.max_item_width {
                Some(maximum) => taffy::prelude::minmax(
                    taffy::prelude::length(spec.min_item_width as f32),
                    taffy::prelude::length(maximum as f32),
                ),
                None => taffy::prelude::fr(1.0),
            };
            let grid_style = FlexStyle {
                display: taffy::Display::Grid,
                grid_template_columns: vec![track; columns],
                grid_auto_flow: taffy::style::GridAutoFlow::Row,
                grid_auto_rows: vec![taffy::prelude::length(row_height_f)],
                gap: taffy::geometry::Size {
                    width: taffy::style::LengthPercentage::length(spec.spacing as f32),
                    height: taffy::style::LengthPercentage::length(spec.spacing as f32),
                },
                align_items: taffy::AlignItems::STRETCH,
                size: LayoutSize {
                    width: taffy::style::Dimension::percent(1.0),
                    height: taffy::style::Dimension::auto(),
                },
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::auto(),
                },
                flex_shrink: 0.0,
                ..Default::default()
            };
            let grid_node = layout.upsert(
                self.virtual_grid_nodes.get(&node.identity).copied(),
                grid_style,
                &item_children,
            )?;
            self.virtual_grid_nodes
                .insert(node.identity.clone(), grid_node);
            vec![leading, grid_node, trailing]
        } else {
            if let Some(old_grid) = self.virtual_grid_nodes.remove(&node.identity) {
                layout.remove(old_grid)?;
            }
            let mut combined = Vec::with_capacity(item_children.len() + 2);
            combined.push(leading);
            combined.extend(item_children);
            combined.push(trailing);
            combined
        };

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
}
