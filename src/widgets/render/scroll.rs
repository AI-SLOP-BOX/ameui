// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;

#[path = "scrollbars.rs"]
mod scrollbars;
#[cfg(test)]
pub(crate) use scrollbars::scrollbar_paint_spec_with;

struct HorizontalRegionArgs<'a> {
    scene: &'a mut Scene,
    layout: &'a crate::layout::LayoutTree,
    node: &'a ViewNode,
    bounds: &'a crate::layout::LayoutBox,
    content_width: f32,
    scrollbar: crate::view::ScrollbarVisibility,
    x: f32,
    y: f32,
    states: &'a mut ViewStateStore,
    theme: &'a Theme,
    assets: &'a AssetStore,
    state_context: &'a StateContext,
    canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    fn paint_horizontal_region(
        &mut self,
        args: HorizontalRegionArgs<'_>,
    ) -> Result<bool, String> {
        let HorizontalRegionArgs {
            scene,
            layout,
            node,
            bounds,
            content_width,
            scrollbar,
            x,
            y,
            states,
            theme,
            assets,
            state_context,
            canvas,
        } = args;
        let motion = states
            .state_for(&node.identity, ScrollMotion::default())
            .map_err(|error| error.to_string())?;
        let max_offset = (content_width - bounds.size.width).max(0.0);
        let current_motion = motion.get();
        let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
        let overscroll = if current_motion.overscroll.is_finite() {
            current_motion.overscroll
        } else {
            0.0
        };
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
                scrollbar,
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
            self.paint_horizontal_scrollbar_with(
                scene,
                theme,
                thumb_left,
                y + bounds.size.height - 2.0,
                thumb_width,
                scrollbar,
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
                scrollbar,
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
                self.paint_horizontal_region(HorizontalRegionArgs {
                    scene,
                    layout,
                    node,
                    bounds,
                    content_width,
                    scrollbar: *scrollbar,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })
            }
            ViewKind::HorizontalScrollView {
                scroll_to,
                scrollbar,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_width = node.children.iter().try_fold(x, |acc, child| {
                    Ok::<_, String>(acc.max(self.content_right(layout, child, x)?))
                })? - x;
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
                let command_changed =
                    scroll_to.is_some_and(|command| current_motion.last_command != Some(command));
                let requested_offset = if command_changed {
                    let command = scroll_to.unwrap_or_default();
                    if command == -1 {
                        max_offset
                    } else {
                        command as f32
                    }
                } else {
                    current_motion.offset
                };
                let current_offset = finite_scroll_offset(requested_offset, max_offset);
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
                    last_command: *scroll_to,
                };
                if next_motion != current_motion {
                    motion.set(next_motion);
                }
                let overscroll = if next_motion.overscroll.is_finite() {
                    next_motion.overscroll
                } else {
                    0.0
                };
                let paint_offset = current_offset + overscroll;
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
                let content_height = node.children.iter().try_fold(y, |acc, child| {
                    Ok::<_, String>(acc.max(self.content_bottom(layout, child, y)?))
                })? - y;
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
                    last_command: *scroll_to,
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
                scrollbar,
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
                let overscroll = if current_motion.overscroll.is_finite() {
                    current_motion.overscroll
                } else {
                    0.0
                };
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
            _ => Ok(false),
        }
    }
}
