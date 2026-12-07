// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_horizontal_region(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        content_width: f32,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        let motion = states
            .state_for(&node.identity, ScrollMotion::default())
            .map_err(|error| error.to_string())?;
        let max_offset = (content_width - bounds.size.width).max(0.0);
        let current_motion = motion.get();
        let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
        let overscroll = if current_motion.overscroll.is_finite() { current_motion.overscroll } else { 0.0 };
        let paint_offset = current_offset + overscroll;
        if current_offset != current_motion.offset {
            motion.set(ScrollMotion {
                offset: current_offset,
                velocity: 0.0,
                ..current_motion
            });
        }
        let clip = ClipBounds {
            x,
            y,
            width: bounds.size.width,
            height: bounds.size.height,
        };
        if !self.preserve_interaction_metadata {
            self.scroll_bounds.push(ScrollBounds {
                identity: node.identity.clone(),
                motion,
                x,
                y,
                width: bounds.size.width,
                height: bounds.size.height,
                max_offset,
                horizontal: true,
                scrollbar: crate::view::ScrollbarVisibility::Auto,
                clips: self.active_clips.clone(),
                paint_transform: self.paint_transform,
            });
        }
        let clip_rect = Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + bounds.size.width),
            f64::from(y + bounds.size.height),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
        self.active_clips.push(clip);
        self.active_scroll_paths.push(node.identity.clone());
        for child in &node.children {
            self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x - paint_offset,
                y,
                canvas,
            )?;
        }
        self.active_scroll_paths.pop();
        self.active_clips.pop();
        scene.pop_layer();
        if max_offset > 0.0 && bounds.size.width > 32.0 {
            let track_width = bounds.size.width - 10.0;
            let thumb_width = (track_width * bounds.size.width / content_width)
                .clamp(18.0_f32.min(track_width), track_width);
            let thumb_left = x
                + 5.0
                + (track_width - thumb_width) * (current_offset / max_offset).clamp(0.0, 1.0);
            self.paint_horizontal_scrollbar(
                scene,
                theme,
                thumb_left,
                y + bounds.size.height - 2.0,
                thumb_width,
            );
        }
        Ok(true)
    }

    pub(super) fn paint_scroll_or_virtual_list(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::HorizontalVirtualList {
                item_width,
                variable_width,
                total_count,
                ..
            } => {
                // Variable width: sum of the measured row widths (default
                // estimate for unmeasured rows). Fixed width: a constant.
                let content_width = if *variable_width || item_width.is_none() {
                    let estimate = item_width.unwrap_or(128) as f32;
                    (0..*total_count)
                        .map(|index| {
                            self.virtual_item_widths
                                .get(&(node.identity.clone(), index))
                                .copied()
                                .unwrap_or(estimate)
                        })
                        .sum()
                } else {
                    (*total_count as f32) * (item_width.unwrap_or(128) as f32)
                };
                self.paint_horizontal_region(
                    scene,
                    layout,
                    node,
                    bounds,
                    content_width,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                )
            }
            ViewKind::HorizontalScrollView { scrollbar, .. } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_width = node
                    .children
                    .iter()
                    .map(|child| self.content_right(layout, child, x))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .fold(x, f32::max)
                    - x;
                let max_offset = (content_width - bounds.size.width).max(0.0);
                let mut current_motion = motion.get();
                if let Some((src_off, src_ext, proportional)) =
                    self.pending_sync_offsets.remove(&node.identity)
                {
                    let synced = crate::widgets::scroll_sync::sync_offset(
                        f64::from(src_off),
                        f64::from(src_ext),
                        f64::from(max_offset),
                        proportional,
                    ) as f32;
                    if (synced - current_motion.offset).abs() > 0.01 {
                        current_motion.offset = synced;
                        current_motion.velocity = 0.0;
                        motion.set(current_motion);
                    }
                }
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let overscroll = if current_motion.overscroll.is_finite() { current_motion.overscroll } else { 0.0 };
                let paint_offset = current_offset + overscroll;
                if current_offset != current_motion.offset {
                    motion.set(ScrollMotion {
                        offset: current_offset,
                        velocity: 0.0,
                        ..current_motion
                    });
                }
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: true,
                        scrollbar: *scrollbar,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x - paint_offset,
                        y,
                        canvas,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.width > 32.0 {
                    let track_width = bounds.size.width - 10.0;
                    let thumb_width = (track_width * bounds.size.width / content_width)
                        .clamp(18.0_f32.min(track_width), track_width);
                    let thumb_left = x
                        + 5.0
                        + (track_width - thumb_width)
                            * (current_offset / max_offset).clamp(0.0, 1.0);
                    self.paint_horizontal_scrollbar_with(
                        scene,
                        theme,
                        thumb_left,
                        y + bounds.size.height - 2.0,
                        thumb_width,
                        *scrollbar,
                    );
                }
                Ok(true)
            }
            ViewKind::ScrollView {
                follow_bottom,
                scroll_to,
                scrollbar,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = node
                    .children
                    .iter()
                    .map(|child| self.content_bottom(layout, child, y))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .fold(y, f32::max)
                    - y;
                let max_offset = (content_height - bounds.size.height).max(0.0);
                let current_motion = motion.get();
                let was_at_bottom = current_motion.offset + 1.0 >= current_motion.last_max_offset;
                let command_changed =
                    scroll_to.is_some_and(|command| current_motion.last_command != Some(command));
                let anchor_rows = self.collect_scroll_anchor_rows(layout, node);
                let requested_offset = if command_changed {
                    let command = scroll_to.unwrap_or_default();
                    if command == -1 {
                        max_offset
                    } else {
                        command as f32
                    }
                } else if *follow_bottom && was_at_bottom {
                    max_offset
                } else {
                    self.resolve_scroll_anchor_offset(
                        &node.identity,
                        &anchor_rows,
                        current_motion.offset,
                    )
                };
                let current_offset = finite_scroll_offset(requested_offset, max_offset);
                self.capture_scroll_anchor(&node.identity, &anchor_rows, current_offset);
                let reset_motion = command_changed || current_offset != current_motion.offset;
                let next_motion = ScrollMotion {
                    offset: current_offset,
                    velocity: if reset_motion {
                        0.0
                    } else {
                        current_motion.velocity
                    },
                    overscroll: if reset_motion {
                        0.0
                    } else {
                        current_motion.overscroll
                    },
                    spring_velocity: if reset_motion {
                        0.0
                    } else {
                        current_motion.spring_velocity
                    },
                    overscroll_held: !reset_motion && current_motion.overscroll_held,
                    restore_from: if reset_motion {
                        0.0
                    } else {
                        current_motion.restore_from
                    },
                    restore_elapsed_ms: if reset_motion {
                        0
                    } else {
                        current_motion.restore_elapsed_ms
                    },
                    snap_target: if reset_motion {
                        None
                    } else {
                        current_motion.snap_target
                    },
                    last_max_offset: max_offset,
                    last_command: scroll_to.or(current_motion.last_command),
                };
                if next_motion != current_motion {
                    motion.set(next_motion);
                }
                let paint_offset = current_offset + next_motion.overscroll;
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        scrollbar: *scrollbar,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y - paint_offset,
                        canvas,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.height > 32.0 {
                    let track_top = y + 5.0;
                    let track_height = bounds.size.height - 10.0;
                    let thumb_height = (track_height * bounds.size.height / content_height)
                        .clamp(18.0_f32.min(track_height), track_height);
                    let thumb_travel = (track_height - thumb_height).max(0.0);
                    let thumb_top =
                        track_top + thumb_travel * (current_offset / max_offset).clamp(0.0, 1.0);
                    self.paint_vertical_scrollbar_with(
                        scene,
                        theme,
                        x + bounds.size.width - 2.0,
                        thumb_top,
                        thumb_height,
                        *scrollbar,
                    );
                }
                Ok(true)
            }
            ViewKind::VirtualList {
                row_height,
                total_count,
                grid,
                variable_height,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let row_h = *row_height as f32;
                let content_height = if let Some(spec) = grid {
                    let cols = crate::layout::AdaptiveGridMetrics::resolve(
                        bounds.size.width.max(1.0),
                        spec.min_item_width,
                        spec.max_item_width,
                        spec.max_columns,
                        spec.spacing,
                        (*total_count).max(1),
                    )
                    .map_or(1, |m| m.columns)
                    .max(1);
                    let rows = (*total_count).div_ceil(cols);
                    if rows == 0 {
                        0.0
                    } else {
                        rows as f32 * row_h + (rows - 1) as f32 * spec.spacing as f32
                    }
                } else if *variable_height {
                    (0..*total_count)
                        .map(|idx| {
                            self.virtual_row_heights
                                .get(&(node.identity.clone(), idx))
                                .copied()
                                .unwrap_or(row_h)
                        })
                        .sum()
                } else {
                    *total_count as f32 * row_h
                };
                let max_offset = (content_height - bounds.size.height).max(0.0);
                let current_motion = motion.get();
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let overscroll = if current_motion.overscroll.is_finite() { current_motion.overscroll } else { 0.0 };
                let paint_offset = current_offset + overscroll;
                if current_offset != current_motion.offset {
                    motion.set(ScrollMotion {
                        offset: current_offset,
                        velocity: 0.0,
                        ..current_motion
                    });
                }
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        scrollbar: crate::view::ScrollbarVisibility::Auto,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                let range = self
                    .virtual_ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..0);
                let start = range.start.min(node.children.len());
                let end = range.end.clamp(start, node.children.len());
                for child in &node.children[start..end] {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y - paint_offset,
                        canvas,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.height > 32.0 {
                    let track_top = y + 5.0;
                    let track_height = bounds.size.height - 10.0;
                    let thumb_height = (track_height * bounds.size.height / content_height)
                        .clamp(18.0_f32.min(track_height), track_height);
                    let thumb_travel = (track_height - thumb_height).max(0.0);
                    let thumb_top =
                        track_top + thumb_travel * (current_offset / max_offset).clamp(0.0, 1.0);
                    self.paint_vertical_scrollbar(
                        scene,
                        theme,
                        x + bounds.size.width - 2.0,
                        thumb_top,
                        thumb_height,
                    );
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

pub(crate) fn scrollbar_paint_spec(idle_ms: Option<u64>, hovered: bool) -> (f32, f32, f32) {
    scrollbar_paint_spec_with(idle_ms, hovered, crate::view::ScrollbarVisibility::Auto)
}

pub(crate) fn scrollbar_paint_spec_with(
    idle_ms: Option<u64>,
    hovered: bool,
    visibility: crate::view::ScrollbarVisibility,
) -> (f32, f32, f32) {
    if visibility == crate::view::ScrollbarVisibility::Never {
        return (0.0, 0.0, 0.0);
    }
    let style = crate::oklch::ScrollbarStyle::default();
    let opacity = match visibility {
        crate::view::ScrollbarVisibility::Never => 0.0,
        crate::view::ScrollbarVisibility::Always => {
            if hovered { 0.9 } else { 0.55 }
        }
        crate::view::ScrollbarVisibility::Auto => {
            if hovered {
                crate::oklch::scrollbar_opacity_with(0, &style)
            } else if let Some(ms) = idle_ms {
                crate::oklch::scrollbar_opacity_with(ms, &style)
            } else {
                // Resting affordance for never-scrolled overflowing views (#113).
                0.28
            }
        }
    };
    let thickness = if hovered {
        style.thickness_when_hovered() * 0.5
    } else {
        (style.thickness * 0.3).max(3.0)
    };
    let radius = style.effective_radius().min(thickness * 0.5);
    (opacity, thickness, radius)
}

impl WidgetRenderer {
    fn scrollbar_idle_ms(&self) -> Option<u64> {
        self.last_scroll_event
            .map(|instant| instant.elapsed().as_millis() as u64)
    }

    fn paint_horizontal_scrollbar(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_left: f32,
        thumb_bottom: f32,
        thumb_width: f32,
    ) {
        self.paint_horizontal_scrollbar_with(
            scene,
            theme,
            thumb_left,
            thumb_bottom,
            thumb_width,
            crate::view::ScrollbarVisibility::Auto,
        );
    }

    fn paint_horizontal_scrollbar_with(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_left: f32,
        thumb_bottom: f32,
        thumb_width: f32,
        visibility: crate::view::ScrollbarVisibility,
    ) {
        let hovered = self.active_scrollbar.as_ref().is_some_and(|active| active.horizontal)
            || self.pointer_position.is_some_and(|(px, py)| {
            px >= f64::from(thumb_left - 4.0)
                && px <= f64::from(thumb_left + thumb_width + 4.0)
                && py >= f64::from(thumb_bottom - 14.0)
                && py <= f64::from(thumb_bottom + 4.0)
        });
        let (opacity, thickness, radius) =
            scrollbar_paint_spec_with(self.scrollbar_idle_ms(), hovered, visibility);
        if opacity <= 0.001 {
            return;
        }
        let thumb = RoundedRect::new(
            f64::from(thumb_left),
            f64::from(thumb_bottom - thickness),
            f64::from(thumb_left + thumb_width),
            f64::from(thumb_bottom),
            f64::from(radius),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.secondary_text.with_alpha((opacity * 0.55).min(1.0)),
            None,
            &thumb,
        );
    }

    fn paint_vertical_scrollbar(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_right: f32,
        thumb_top: f32,
        thumb_height: f32,
    ) {
        self.paint_vertical_scrollbar_with(
            scene,
            theme,
            thumb_right,
            thumb_top,
            thumb_height,
            crate::view::ScrollbarVisibility::Auto,
        );
    }

    fn paint_vertical_scrollbar_with(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_right: f32,
        thumb_top: f32,
        thumb_height: f32,
        visibility: crate::view::ScrollbarVisibility,
    ) {
        let hovered = self.active_scrollbar.as_ref().is_some_and(|active| !active.horizontal)
            || self.pointer_position.is_some_and(|(px, py)| {
            px >= f64::from(thumb_right - 14.0)
                && px <= f64::from(thumb_right + 4.0)
                && py >= f64::from(thumb_top - 4.0)
                && py <= f64::from(thumb_top + thumb_height + 4.0)
        });
        let (opacity, thickness, radius) =
            scrollbar_paint_spec_with(self.scrollbar_idle_ms(), hovered, visibility);
        if opacity <= 0.001 {
            return;
        }
        let thumb = RoundedRect::new(
            f64::from(thumb_right - thickness),
            f64::from(thumb_top),
            f64::from(thumb_right),
            f64::from(thumb_top + thumb_height),
            f64::from(radius),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.secondary_text.with_alpha((opacity * 0.55).min(1.0)),
            None,
            &thumb,
        );
    }

    fn collect_scroll_anchor_rows(
        &self,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
    ) -> Vec<crate::caret_scroll::AnchorRow> {
        let items: &[ViewNode] = if node.children.len() == 1 && !node.children[0].children.is_empty()
        {
            &node.children[0].children
        } else {
            &node.children
        };
        let mut boxes = Vec::with_capacity(items.len());
        for child in items {
            if let Some(&layout_node) = self.layout_nodes.get(&child.id)
                && let Ok(b) = layout.layout(layout_node)
            {
                boxes.push((format!("{:?}", child.identity), b.location.y, b.size.height));
            }
        }
        let mut rows = Vec::with_capacity(boxes.len());
        for i in 0..boxes.len() {
            let (ref key, y_start, height) = boxes[i];
            let span = if let Some((_, next_y, _)) = boxes.get(i + 1) {
                (*next_y - y_start).max(height).max(0.0)
            } else {
                height.max(0.0)
            };
            rows.push(crate::caret_scroll::AnchorRow::new(key.clone(), f64::from(span)));
        }
        rows
    }

    fn resolve_scroll_anchor_offset(
        &self,
        scroll_id: &crate::view::NodePath,
        rows: &[crate::caret_scroll::AnchorRow],
        current_offset: f32,
    ) -> f32 {
        if current_offset <= 0.0 || rows.is_empty() {
            return current_offset;
        }
        let Some((anchor, last_offset)) = self.scroll_anchors.get(scroll_id) else {
            return current_offset;
        };
        if (current_offset - *last_offset).abs() > 0.5 {
            return current_offset;
        }
        anchor
            .resolve(rows)
            .map(|resolved| resolved as f32)
            .unwrap_or(current_offset)
    }

    fn capture_scroll_anchor(
        &mut self,
        scroll_id: &crate::view::NodePath,
        rows: &[crate::caret_scroll::AnchorRow],
        current_offset: f32,
    ) {
        if rows.is_empty() {
            self.scroll_anchors.remove(scroll_id);
            return;
        }
        if let Some(anchor) = crate::caret_scroll::ScrollAnchor::capture(rows, f64::from(current_offset))
        {
            self.scroll_anchors
                .insert(scroll_id.clone(), (anchor, current_offset));
        }
    }
}

#[cfg(test)]
mod scroll_wiring_tests {
    use super::*;

    #[test]
    fn scrollbar_paint_spec_fades_on_idle_and_expands_on_hover() {
        let (active_op, active_w, _) = scrollbar_paint_spec(Some(0), false);
        let (mid_op, _, _) = scrollbar_paint_spec(Some(700), false);
        let (idle_op, _, _) = scrollbar_paint_spec(Some(2000), false);
        let (hover_op, hover_w, _) = scrollbar_paint_spec(Some(2000), true);

        assert!(active_op > mid_op && mid_op > idle_op);
        assert_eq!(idle_op, 0.0);
        assert_eq!(hover_op, active_op);
        assert!(hover_w > active_w);
    }

    #[test]
    fn scroll_anchor_preserves_offset_across_top_insertion() {
        let mut renderer = WidgetRenderer::new();
        let scroll_id = crate::view::NodePath::default();
        let before = vec![
            crate::caret_scroll::AnchorRow::new("row-1", 40.0),
            crate::caret_scroll::AnchorRow::new("row-2", 40.0),
            crate::caret_scroll::AnchorRow::new("row-3", 40.0),
        ];
        renderer.capture_scroll_anchor(&scroll_id, &before, 50.0);

        let after = vec![
            crate::caret_scroll::AnchorRow::new("row-0", 30.0),
            crate::caret_scroll::AnchorRow::new("row-1", 40.0),
            crate::caret_scroll::AnchorRow::new("row-2", 40.0),
            crate::caret_scroll::AnchorRow::new("row-3", 40.0),
        ];
        let resolved = renderer.resolve_scroll_anchor_offset(&scroll_id, &after, 50.0);
        assert!((resolved - 80.0).abs() < 0.01, "resolved = {resolved}");
    }
}
