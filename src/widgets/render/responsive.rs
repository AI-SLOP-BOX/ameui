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
            grid: Some(spec), ..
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
                1,
            )
            .map_or(1, |metrics| metrics.columns);
            changed |= layout.set_grid_columns(
                content_layout,
                columns,
                spec.min_item_width as f32,
                spec.max_item_width.map(|value| value as f32),
            )?;
        }
        if let ViewKind::KeepAlive { selected } = node.kind {
            let keep_layout = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing KeepAlive layout node".to_owned())?;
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
                changed |= layout.set_display(child_layout, display)?;
            }
            if let Some(child) = node.children.get(selected as usize)
                && let Some(child_layout) = self.layout_nodes.get(&child.id).copied()
            {
                let branch_height = layout.layout(child_layout)?.size.height;
                if branch_height.is_finite() && branch_height > 0.0 {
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
                changed |= layout.set_display(child_layout, display)?;
            }
            if let Some(child) = node.children.get(selected)
                && let Some(child_layout) = self.layout_nodes.get(&child.id).copied()
            {
                let branch_height = layout.layout(child_layout)?.size.height;
                if branch_height.is_finite() && branch_height > 0.0 {
                    // Inactive branches stay retained for stable identity; only
                    // the visible branch should determine the row's height.
                    changed |= layout.set_fixed_height(responsive_layout, branch_height)?;
                }
            }
        }
        for child in &node.children {
            changed |= self.finalize_responsive_branches(child, layout)?;
        }
        Ok(changed)
    }

    pub(crate) fn draw_pointer_drag_ghost(&mut self, scene: &mut Scene, viewport: Viewport) {
        let Some((source_width, source_height, current_x, current_y, payload)) = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| drag.active)
            .map(|drag| {
                (
                    drag.source_width,
                    drag.source_height,
                    drag.current_x,
                    drag.current_y,
                    drag.payload.clone(),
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
        let x = (current_x as f32 + 14.0).clamp(8.0, max_x);
        let y = (current_y as f32 + 14.0).clamp(8.0, max_y);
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
