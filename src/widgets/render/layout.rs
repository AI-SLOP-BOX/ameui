//! Layout-tree construction, responsive sizing, and text measurement.

use super::*;

#[path = "layout/sizing.rs"]
mod sizing;

#[path = "layout/containers.rs"]
mod containers;

#[path = "layout/wrappers.rs"]
mod wrappers;

#[path = "layout/leaves.rs"]
mod leaves;

#[path = "layout/minimum.rs"]
mod minimum;
pub(super) use minimum::split_pane_minimum;

#[path = "layout/virtualized.rs"]
mod virtualized;

impl WidgetRenderer {
    fn collect_table_column_tracks(
        &mut self,
        node: &ViewNode,
        table: Option<&crate::view::NodePath>,
        active_tables: &mut HashSet<crate::view::NodePath>,
    ) {
        let is_table = node
            .accessibility
            .as_ref()
            .and_then(|properties| properties.role)
            == Some(crate::view::AccessibilityRole::Table);
        let table = if is_table {
            Some(&node.identity)
        } else {
            table
        };
        if let Some(table) = table {
            active_tables.insert(table.clone());
            if let ViewKind::Frame {
                width: Some(width), ..
            } = node.kind
                && node
                    .children
                    .first()
                    .is_some_and(|child| matches!(child.kind, ViewKind::VirtualList { .. }))
            {
                self.table_content_frames
                    .insert(node.id, (table.clone(), width));
            }
            if let ViewKind::TableColumnTrack {
                index,
                width,
                header,
            } = node.kind
            {
                self.table_column_tracks
                    .insert(node.id, (table.clone(), index, width, header));
                if let Some(width) = width {
                    self.table_initial_column_widths
                        .entry(table.clone())
                        .or_default()
                        .insert(index, width);
                }
                if header {
                    let label = node
                        .children
                        .first()
                        .and_then(|child| {
                            child
                                .accessibility
                                .as_ref()
                                .and_then(|properties| properties.name.clone())
                                .or_else(|| match &child.kind {
                                    ViewKind::Caption(text)
                                    | ViewKind::Text(text)
                                    | ViewKind::Title(text)
                                    | ViewKind::TextSized { text, .. }
                                    | ViewKind::StyledText { text, .. } => Some(text.clone()),
                                    _ => None,
                                })
                        })
                        .unwrap_or_else(|| format!("column-{index}"));
                    self.active_table_column_signatures
                        .entry(table.clone())
                        .or_default()
                        .push((index, label));
                }
            }
        }
        for child in &node.children {
            self.collect_table_column_tracks(child, table, active_tables);
        }
    }

    fn collect_table_subtree_nodes(&mut self, node: &ViewNode) -> bool {
        let mut contains_table = node
            .accessibility
            .as_ref()
            .and_then(|properties| properties.role)
            == Some(crate::view::AccessibilityRole::Table);
        for child in &node.children {
            contains_table |= self.collect_table_subtree_nodes(child);
        }
        if contains_table {
            self.table_subtree_nodes.insert(node.id);
        }
        contains_table
    }

    pub(in crate::widgets) fn create_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<taffy::NodeId, String> {
        self.table_subtree_nodes.clear();
        self.collect_table_subtree_nodes(node);
        self.table_column_tracks.clear();
        self.table_initial_column_widths.clear();
        self.table_content_frames.clear();
        self.active_table_column_signatures.clear();
        let mut active_tables = HashSet::new();
        self.collect_table_column_tracks(node, None, &mut active_tables);
        // Retain widths while a table is temporarily unmounted (for example,
        // when switching tabs), but reset them if the same identity now names
        // a different set of columns. The LRU cap below bounds retained state.
        self.table_column_usage_clock = self.table_column_usage_clock.saturating_add(1);
        for table in &active_tables {
            let mut signature = self
                .active_table_column_signatures
                .remove(table)
                .unwrap_or_default();
            signature.sort_by_key(|(index, _)| *index);
            if self.table_column_signatures.get(table) != Some(&signature) {
                self.table_column_widths.remove(table);
                self.table_column_signatures
                    .insert(table.clone(), signature);
            }
            self.table_column_last_used
                .insert(table.clone(), self.table_column_usage_clock);
        }
        while self.table_column_signatures.len() > 64 {
            let Some(oldest) = self
                .table_column_signatures
                .keys()
                .min_by_key(|table| {
                    self.table_column_last_used
                        .get(*table)
                        .copied()
                        .unwrap_or(0)
                })
                .cloned()
            else {
                break;
            };
            self.table_column_widths.remove(&oldest);
            self.table_column_signatures.remove(&oldest);
            self.table_column_last_used.remove(&oldest);
        }
        self.create_layout_node_in_parent(layout, node, false)
    }

    pub(super) fn create_layout_node_in_parent(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        self.create_layout_node_with_intrinsic_width(
            layout,
            node,
            parent_is_horizontal,
            false,
            false,
        )
    }

    fn create_layout_node_with_intrinsic_width(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
        intrinsic_width_context: bool,
        parent_is_grid: bool,
    ) -> Result<taffy::NodeId, String> {
        let density_scale = self.theme.density.scale() as f32;
        let layout_node = match &node.kind {
            ViewKind::ZStack => {
                if node.children.is_empty() {
                    return Err("ZStack requires at least one child".to_owned());
                }
                let mut children = Vec::with_capacity(node.children.len());
                for (index, child) in node.children.iter().enumerate() {
                    // The first ZStack child defines the stack's natural size.
                    // When a ZStack sits in a horizontal layout, preserve that
                    // child's intrinsic text width; otherwise flex auto sizing
                    // can collapse the wrapped content to a one-pixel column.
                    let preserve_intrinsic_width =
                        index == 0 && (parent_is_horizontal || intrinsic_width_context);
                    children.push(self.create_layout_node_with_intrinsic_width(
                        layout,
                        child,
                        false,
                        preserve_intrinsic_width,
                        false,
                    )?);
                }
                for (child_view, child_node) in
                    node.children.iter().skip(1).zip(children.iter().skip(1))
                {
                    match child_view.kind {
                        ViewKind::Positioned { .. } => {}
                        ViewKind::Offset { .. } => {
                            layout.set_absolute_position(*child_node)?;
                        }
                        _ => layout.set_absolute_fill(*child_node)?,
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
            ViewKind::Positioned { .. }
            | ViewKind::Offset { .. }
            | ViewKind::Overlay { .. }
            | ViewKind::PortalAnchor { .. }
            | ViewKind::Portal { .. } => {
                self.create_wrapper_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::ScrollView { height, .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    size: LayoutSize {
                        // A vertical scroll region occupies its parent's width;
                        // leaving this intrinsic makes long descendants widen
                        // the scroll content and get clipped instead of wrap.
                        width: taffy::style::Dimension::percent(1.0),
                        height: length((*height).max(1) as f32),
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
                height, row_height, ..
            } => self.create_virtual_list_layout(
                layout,
                node,
                *height,
                *row_height,
                parent_is_horizontal,
            ),
            ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::AspectRatio { .. }
            | ViewKind::Grow { .. }
            | ViewKind::TableColumnTrack { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. } => self.create_sizing_layout_node(
                layout,
                node,
                parent_is_horizontal,
                intrinsic_width_context,
                parent_is_grid,
            ),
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
            | ViewKind::IgnorePointer { .. }
            | ViewKind::Scale { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::FocusAction { .. }
            | ViewKind::SyncScroll { .. } => {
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
                    // A transparent interaction wrapper must preserve its
                    // child's intrinsic size inside a constrained ScrollView;
                    // otherwise Taffy can shrink the wrapper to zero and its
                    // hover/focus hit bounds no longer match the visible child.
                    flex_shrink: 0.0,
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
                let wide_index = children.len() - 1;
                for (index, child) in node.children.iter().enumerate() {
                    let display = if index == wide_index {
                        responsive_branch_display(child)
                    } else {
                        taffy::style::Display::None
                    };
                    layout.set_display(children[index], display)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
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
                    flex_shrink: if parent_is_horizontal { 0.0 } else { 1.0 },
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
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::TextAlignment { .. }
            | ViewKind::ActionCard { .. }
            | ViewKind::ActionArea { .. }
            | ViewKind::Material { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::NotificationToast { .. }
            | ViewKind::FocusScope { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => self.create_container_layout_node(
                layout,
                node,
                parent_is_horizontal,
                intrinsic_width_context,
                parent_is_grid,
            ),
            _ => self.create_leaf_layout_node(
                layout,
                node,
                parent_is_horizontal || intrinsic_width_context,
                density_scale,
            ),
        }?;
        let exposed_layout = if matches!(node.kind, ViewKind::Portal { .. }) {
            self.portal_layers
                .iter()
                .rev()
                .find(|(portal, _)| portal.id == node.id)
                .map_or(layout_node, |(_, layer)| *layer)
        } else {
            layout_node
        };
        self.layout_nodes.insert(node.id, exposed_layout);
        Ok(layout_node)
    }

    /// Replaces the provisional auto-fit tracks with an explicit track count
    /// derived from the measured available width. Fractional tracks then use
    /// the full width even after the grid reaches its maximum column count.
    pub(in crate::widgets) fn finalize_adaptive_grid_columns(
        &mut self,
        node: &ViewNode,
        layout: &mut LayoutTree,
    ) -> Result<bool, String> {
        let mut changed = false;
        if let ViewKind::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
        } = node.kind
        {
            // Virtualized lists intentionally omit off-screen descendants
            // from the active layout tree. Those grids will be finalized
            // once their rows enter the visible range.
            let Some(layout_node) = self.layout_nodes.get(&node.id).copied() else {
                return Ok(false);
            };
            let width = layout.layout(layout_node)?.size.width.max(1.0);
            let item_count = node
                .children
                .iter()
                .map(|child| {
                    if matches!(child.kind, ViewKind::ForEach) {
                        child.children.len()
                    } else {
                        1
                    }
                })
                .sum::<usize>()
                .max(1);
            let metrics = crate::layout::AdaptiveGridMetrics::resolve(
                width,
                min_item_width,
                max_item_width,
                max_columns,
                spacing,
                item_count,
            )
            .ok_or_else(|| "invalid adaptive grid constraints".to_owned())?;
            let columns = metrics.columns;
            layout.set_grid_columns(layout_node, columns, min_item_width, max_item_width)?;
            changed = true;
        }
        if let ViewKind::VirtualList {
            row_height,
            grid: Some(spec),
            total_count,
            start_index,
            ..
        } = node.kind
        {
            let Some(viewport_node) = self.layout_nodes.get(&node.id).copied() else {
                return Ok(false);
            };
            let Some(content_node) = self.virtual_content_nodes.get(&node.identity).copied() else {
                return Ok(false);
            };
            let width = layout.layout(viewport_node)?.size.width.max(1.0);
            let columns = adaptive_grid_column_count(
                width,
                spec.min_item_width,
                spec.max_columns,
                spec.spacing,
                total_count,
            );
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..node.children.len());
            let global_start = start_index.saturating_add(range.start).min(total_count);
            let global_end = start_index.saturating_add(range.end).min(total_count);
            let total_rows = total_count.div_ceil(columns);
            let first_row = global_start / columns;
            let end_row = global_end.div_ceil(columns).min(total_rows);
            let row_height = row_height as f32;
            let spacing = spec.spacing as f32;
            layout.set_grid_columns_and_row_height(
                content_node,
                columns,
                row_height,
                spec.min_item_width,
                spec.max_item_width,
            )?;
            layout.set_fixed_height(
                content_node,
                grid_content_height(total_rows, row_height, spacing),
            )?;
            if let Some(leading) = self.virtual_leading_nodes.get(&node.identity).copied()
                && first_row > 0
            {
                layout.set_grid_column_span(leading, columns)?;
                layout.set_fixed_height(
                    leading,
                    grid_spacer_height(first_row, row_height, spacing),
                )?;
            }
            if let Some(trailing) = self.virtual_trailing_nodes.get(&node.identity).copied()
                && total_rows > end_row
            {
                layout.set_grid_column_span(trailing, columns)?;
                layout.set_fixed_height(
                    trailing,
                    grid_spacer_height(total_rows - end_row, row_height, spacing),
                )?;
            }
            changed = true;
        }
        for child in &node.children {
            changed |= self.finalize_adaptive_grid_columns(child, layout)?;
        }
        Ok(changed)
    }

    pub(in crate::widgets) fn finalize_responsive_branches(
        &mut self,
        node: &ViewNode,
        layout: &mut LayoutTree,
    ) -> Result<bool, String> {
        fn mark_hidden(node: &ViewNode, hidden: &mut std::collections::HashSet<ViewId>) {
            hidden.insert(node.id);
            for child in &node.children {
                mark_hidden(child, hidden);
            }
        }

        let mut changed = false;
        if let ViewKind::Responsive {
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
        } = node.kind
        {
            let responsive_layout = *self
                .layout_nodes
                .get(&node.id)
                .ok_or("missing Responsive layout node")?;
            let width = layout.layout(responsive_layout)?.size.width.max(0.0);
            let selected = crate::view::responsive_selected_child_index(
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
                node.children.len(),
                width,
            );
            for (index, child) in node.children.iter().enumerate() {
                let child_layout = *self
                    .layout_nodes
                    .get(&child.id)
                    .ok_or("missing Responsive branch layout node")?;
                let display = if index == selected {
                    responsive_branch_display(child)
                } else {
                    mark_hidden(child, &mut self.responsive_hidden_nodes);
                    taffy::style::Display::None
                };
                changed |= layout.set_display(child_layout, display)?;
            }
        }
        for child in &node.children {
            changed |= self.finalize_responsive_branches(child, layout)?;
        }
        Ok(changed)
    }
}
