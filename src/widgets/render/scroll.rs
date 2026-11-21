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
        let paint_offset = current_offset + current_motion.overscroll;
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
                clips: self.active_clips.clone(),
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
            let thumb = RoundedRect::new(
                f64::from(thumb_left),
                f64::from(y + bounds.size.height - 5.0),
                f64::from(thumb_left + thumb_width),
                f64::from(y + bounds.size.height - 2.0),
                1.5,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &thumb,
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
            ViewKind::HorizontalScrollView { .. } => {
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
                let current_motion = motion.get();
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let paint_offset = current_offset + current_motion.overscroll;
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
                        clips: self.active_clips.clone(),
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
                    let thumb = RoundedRect::new(
                        f64::from(thumb_left),
                        f64::from(y + bounds.size.height - 5.0),
                        f64::from(thumb_left + thumb_width),
                        f64::from(y + bounds.size.height - 2.0),
                        1.5,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
                Ok(true)
            }
            ViewKind::ScrollView {
                follow_bottom,
                scroll_to,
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
                        clips: self.active_clips.clone(),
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
                    let thumb = RoundedRect::new(
                        f64::from(x + bounds.size.width + 7.0),
                        f64::from(thumb_top),
                        f64::from(x + bounds.size.width + 10.0),
                        f64::from(thumb_top + thumb_height),
                        2.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
                Ok(true)
            }
            ViewKind::VirtualList {
                row_height,
                total_count,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = *total_count as f32 * *row_height as f32;
                let max_offset = (content_height - bounds.size.height).max(0.0);
                let current_motion = motion.get();
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let paint_offset = current_offset + current_motion.overscroll;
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
                        clips: self.active_clips.clone(),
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
                for child in &node.children[range] {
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
                    let thumb = RoundedRect::new(
                        f64::from(x + bounds.size.width + 7.0),
                        f64::from(thumb_top),
                        f64::from(x + bounds.size.width + 10.0),
                        f64::from(thumb_top + thumb_height),
                        2.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
