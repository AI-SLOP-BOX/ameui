use super::*;
use vello::Scene;
use vello::kurbo::{Affine, RoundedRect};
use vello::peniko::{Color, Fill};

impl WidgetRenderer {
    pub(crate) fn finalize_responsive_branches(
        &mut self,
        node: &ViewNode,
        layout: &mut LayoutTree,
    ) -> Result<bool, String> {
        let mut changed = false;

        // REQ-480: a Breadcrumb lowers to an accessible HStack whose first child
        // is a leading ellipsis and whose remaining children alternate item /
        // separator. Elide the leading and middle items when the parent gives
        // the trail less width than its content needs, using the same
        // post-layout width the Responsive branches already read.
        if node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some("Breadcrumb")
            && matches!(node.kind, ViewKind::HStack)
            && let Some(breadcrumb_layout) = self.layout_nodes.get(&node.id).copied()
        {
            let available = layout.layout(breadcrumb_layout)?.size.width;
            let is_ellipsis = |child: &ViewNode| {
                matches!(&child.kind, ViewKind::Caption(text)
                    if text == crate::view::BREADCRUMB_ELLIPSIS)
            };
            let is_separator = |child: &ViewNode| {
                matches!(&child.kind, ViewKind::Caption(text)
                    if text == crate::view::BREADCRUMB_SEPARATOR)
            };

            // Child positions of the real items (everything except the leading
            // ellipsis and the "/" separators), in trail order.
            let item_children: Vec<usize> = node
                .children
                .iter()
                .enumerate()
                .filter(|(_, child)| !is_ellipsis(child) && !is_separator(child))
                .map(|(index, _)| index)
                .collect();
            let item_widths: Vec<f32> = item_children
                .iter()
                .map(|&index| {
                    self.layout_nodes
                        .get(&node.children[index].id)
                        .copied()
                        .and_then(|n| layout.layout(n).ok())
                        .map_or(0.0, |box_| box_.size.width)
                })
                .collect();

            let visible = crate::view::breadcrumb_visible_indices(&item_widths, available);
            let eliding = visible.len() < item_children.len();
            let mut visible_items = vec![false; item_children.len()];
            for &item in &visible {
                visible_items[item] = true;
            }
            let last_item = item_children.len().saturating_sub(1);

            for (child_index, child) in node.children.iter().enumerate() {
                let show = if is_ellipsis(child) {
                    eliding
                } else if is_separator(child) {
                    // Keep a separator only between two consecutive visible
                    // items, or (while eliding) directly before the retained
                    // current page so the trail reads "… / Settings".
                    let left = item_children.iter().position(|&i| i + 1 == child_index);
                    let right = item_children.iter().position(|&i| child_index == i + 1);
                    let between_visible = matches!((left, right), (Some(l), Some(r))
                        if visible_items[l] && visible_items[r]);
                    let before_last = eliding && right == Some(last_item);
                    between_visible || before_last
                } else {
                    item_children
                        .iter()
                        .position(|&i| i == child_index)
                        .is_some_and(|i| visible_items[i])
                };
                let Some(child_layout) = self.layout_nodes.get(&child.id).copied() else {
                    continue;
                };
                let display = if show {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                };
                changed |= layout.set_display(child_layout, display)?;
            }
        }

        if let ViewKind::AdaptiveGrid { spec } = &node.kind
            && let Some(grid_layout) = self.layout_nodes.get(&node.id).copied()
        {
            let width = layout.layout(grid_layout)?.size.width;
            let columns = crate::layout::AdaptiveGridMetrics::resolve(
                width,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                node.children.len(),
            )
            .map_or(1, |metrics| metrics.columns);
            changed |= layout.set_grid_columns(
                grid_layout,
                columns,
                spec.min_item_width as f32,
                spec.max_item_width.map(|value| value as f32),
            )?;
        }
        if let ViewKind::HorizontalVirtualList {
            variable_width: true,
            start_index,
            ..
        } = &node.kind
        {
            // Record each mounted row's measured width (REQ-354 Phase 2) so
            // the scroll extent and window placement refine as rows become
            // visible, mirroring the variable_height path above.
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for (window_offset, child) in node.children[range.clone()].iter().enumerate() {
                let global_index = start_index.saturating_add(range.start + window_offset);
                let Some(child_layout) = self.layout_nodes.get(&child.id).copied() else {
                    continue;
                };
                let measured = layout.layout(child_layout)?.size.width;
                if measured <= 0.0 {
                    continue;
                }
                let key = (node.identity.clone(), global_index);
                if self.virtual_item_widths.get(&key).copied() != Some(measured) {
                    self.virtual_item_widths.insert(key, measured);
                    changed = true;
                }
            }
        }
        if let ViewKind::VirtualList {
            variable_height: true,
            start_index,
            ..
        } = &node.kind
        {
            // Record each mounted row's measured height so the scroll extent
            // and window placement refine as rows become visible.
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for (window_offset, child) in node.children[range.clone()].iter().enumerate() {
                let global_index = start_index.saturating_add(range.start + window_offset);
                let Some(child_layout) = self.layout_nodes.get(&child.id).copied() else {
                    continue;
                };
                let measured = layout.layout(child_layout)?.size.height;
                if measured <= 0.0 {
                    continue;
                }
                let key = (node.identity.clone(), global_index);
                if self.virtual_row_heights.get(&key).copied() != Some(measured) {
                    self.virtual_row_heights.insert(key, measured);
                    changed = true;
                }
            }
        }
        if let ViewKind::VirtualList {
            grid: Some(spec),
            total_count,
            row_height,
            start_index,
            ..
        } = &node.kind
            && let Some(content_layout) = self.virtual_content_nodes.get(&node.identity).copied()
        {
            let width = layout.layout(content_layout)?.size.width;
            let columns = crate::layout::AdaptiveGridMetrics::resolve(
                width,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                (*total_count).max(1),
            )
            .map_or(1, |metrics| metrics.columns);
            let grid_layout = self
                .virtual_grid_nodes
                .get(&node.identity)
                .copied()
                .unwrap_or(content_layout);
            let cols_changed = layout.set_grid_columns(
                grid_layout,
                columns,
                spec.min_item_width as f32,
                spec.max_item_width.map(|value| value as f32),
            )?;
            let cols = columns.max(1);
            let rows = (*total_count).div_ceil(cols);
            let row_h = *row_height as f32;
            let spacing = spec.spacing as f32;
            let content_height = if rows == 0 {
                0.0
            } else {
                rows as f32 * row_h + (rows - 1) as f32 * spacing
            };
            changed |= cols_changed;
            changed |= layout.set_height_and_min_height(content_layout, content_height)?;
            if cols_changed {
                let range = self
                    .virtual_ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                let global_start = start_index.saturating_add(range.start).min(*total_count);
                let global_end = start_index.saturating_add(range.end).min(*total_count);
                if let Some(leading) = self.virtual_leading_nodes.get(&node.identity).copied() {
                    let lead_rows = global_start.div_ceil(cols);
                    changed |= layout
                        .set_height_and_min_height(leading, lead_rows as f32 * (row_h + spacing))?;
                }
                if let Some(trailing) = self.virtual_trailing_nodes.get(&node.identity).copied() {
                    let trail_rows = total_count.saturating_sub(global_end).div_ceil(cols);
                    changed |= layout.set_height_and_min_height(
                        trailing,
                        trail_rows as f32 * (row_h + spacing),
                    )?;
                }
            }
        }
        if let ViewKind::KeepAlive { selected } = node.kind {
            let keep_layout = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing KeepAlive layout node".to_owned())?;
            let mut display_changed = false;
            for (index, child) in node.children.iter().enumerate() {
                let child_layout = *self
                    .layout_nodes
                    .get(&child.id)
                    .ok_or_else(|| "missing KeepAlive branch layout node".to_owned())?;
                let display = if index == selected as usize {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                };
                display_changed |= layout.set_display(child_layout, display)?;
            }
            changed |= display_changed;
            if !display_changed
                && let Some(child) = node.children.get(selected as usize)
                && let Some(child_layout) = self.layout_nodes.get(&child.id).copied()
            {
                let branch_height = layout.layout(child_layout)?.size.height;
                if branch_height.is_finite() {
                    // Hidden branches stay retained for stable identity; only the
                    // selected branch should determine the row's height.
                    changed |= layout.set_fixed_height(keep_layout, branch_height)?;
                }
            }
        }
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
                .ok_or_else(|| "missing Responsive layout node".to_owned())?;
            let width = layout.layout(responsive_layout)?.size.width;
            let selected = crate::view::responsive_selected_child_index(
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
                node.children.len(),
                width,
            );
            let mut display_changed = false;
            for (index, child) in node.children.iter().enumerate() {
                let child_layout = *self
                    .layout_nodes
                    .get(&child.id)
                    .ok_or_else(|| "missing Responsive branch layout node".to_owned())?;
                let display = if index == selected {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                };
                display_changed |= layout.set_display(child_layout, display)?;
            }
            changed |= display_changed;
            if !display_changed
                && let Some(child) = node.children.get(selected)
                && let Some(child_layout) = self.layout_nodes.get(&child.id).copied()
            {
                let branch_height = layout.layout(child_layout)?.size.height;
                if branch_height.is_finite() {
                    // Inactive branches stay retained for stable identity; only
                    // the visible branch should determine the row's height.
                    changed |= layout.set_fixed_height(responsive_layout, branch_height)?;
                }
            }
        }
        let children: &[ViewNode] = if matches!(
            node.kind,
            ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
        ) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..node.children.len().min(1));
            &node.children[range]
        } else {
            &node.children
        };
        for child in children {
            changed |= self.finalize_responsive_branches(child, layout)?;
        }
        Ok(changed)
    }

    pub(crate) fn draw_pointer_drag_ghost(&mut self, scene: &mut Scene, viewport: Viewport) {
        let Some((source_width, source_height, current_x, current_y, payload)) =
            self.machines.drag.active_ref().map(|drag| {
                (
                    drag.source_width(),
                    drag.source_height(),
                    drag.current_x(),
                    drag.current_y(),
                    drag.payload().cloned().unwrap_or_default(),
                )
            })
        else {
            return;
        };

        let width = if source_width.is_finite() {
            source_width.clamp(144.0, 280.0)
        } else {
            200.0
        };
        let height = if source_height.is_finite() {
            source_height.clamp(40.0, 64.0)
        } else {
            48.0
        };
        let max_x = (viewport.width as f32 - width - 8.0).max(8.0);
        let max_y = (viewport.height as f32 - height - 8.0).max(8.0);
        let x = if current_x.is_finite() {
            (current_x as f32 + 14.0).clamp(8.0, max_x)
        } else {
            8.0
        };
        let y = if current_y.is_finite() {
            (current_y as f32 + 14.0).clamp(8.0, max_y)
        } else {
            8.0
        };
        let shadow = RoundedRect::new(
            f64::from(x + 2.0),
            f64::from(y + 4.0),
            f64::from(x + width + 2.0),
            f64::from(y + height + 4.0),
            9.0,
        );
        let card = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            9.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(0, 0, 0, 110),
            None,
            &shadow,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(35, 38, 45, 224),
            None,
            &card,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.5),
            Affine::IDENTITY,
            Color::from_rgba8(255, 255, 255, 150),
            None,
            &card,
        );
        self.draw_text(
            scene,
            &payload,
            x + 13.0,
            y + 7.0,
            (width - 26.0).max(1.0),
            (height - 14.0).max(1.0),
            self.theme.body_font_size,
            self.theme.text,
            Wrap::WordOrGlyph,
        );
    }
}
