use super::*;

#[path = "scrollbars.rs"]
mod scrollbars;
#[cfg(test)]
pub(crate) use scrollbars::scrollbar_paint_spec_with;

fn finite_overscroll(overscroll: f32) -> f32 {
    if overscroll.is_finite() {
        overscroll
    } else {
        0.0
    }
}

#[cfg(test)]
mod overscroll_tests {
    use super::finite_overscroll;

    #[test]
    fn non_finite_overscroll_is_ignored() {
        assert_eq!(finite_overscroll(12.0), 12.0);
        assert_eq!(finite_overscroll(-4.0), -4.0);
        assert_eq!(finite_overscroll(f32::NAN), 0.0);
        assert_eq!(finite_overscroll(f32::INFINITY), 0.0);
        assert_eq!(finite_overscroll(f32::NEG_INFINITY), 0.0);
    }
}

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
    #[allow(clippy::too_many_arguments)]
    fn paint_scroll_children(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        children: &[ViewNode],
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        motion: State<ScrollMotion>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        max_offset: f32,
        horizontal: bool,
        scrollbar: crate::view::ScrollbarVisibility,
        child_x: f32,
        child_y: f32,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        let clip = ClipBounds {
            x,
            y,
            width,
            height,
            paint_transform: self.paint_transform,
        };
        if let Some((decay_seconds, max_velocity)) = self.pending_scroll_fling.pop()
            && !self.preserve_interaction_metadata
        {
            self.scroll_fling_specs.insert(
                node.identity.clone(),
                super::feel::ScrollFlingSpec {
                    decay_seconds,
                    max_velocity,
                },
            );
        }
        if let Some((threshold, alignment)) = self.pending_scroll_snap.pop()
            && !self.preserve_interaction_metadata
        {
            let mut extents = Vec::new();
            for child in children {
                if let Some(layout_node) = self.layout_nodes.get(&child.id)
                    && let Ok(boxes) = layout.layout(*layout_node)
                {
                    extents.push(if horizontal {
                        (boxes.location.x, boxes.size.width)
                    } else {
                        (boxes.location.y, boxes.size.height)
                    });
                }
            }
            let spec = super::feel::ScrollSnapSpec {
                threshold,
                points: super::feel::child_snap_points(&extents, alignment),
                horizontal,
            };
            self.scroll_snap_specs.insert(node.identity.clone(), spec);
        }
        if !self.preserve_interaction_metadata {
            self.scroll_bounds.push(ScrollBounds {
                identity: node.identity.clone(),
                motion,
                x,
                y,
                width,
                height,
                max_offset,
                horizontal,
                scrollbar,
                clips: self.active_clips.clone(),
                paint_transform: self.paint_transform,
            });
        }
        let clip_rect = Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
        self.active_clips.push(clip);
        self.active_scroll_paths.push(node.identity.clone());
        let virtual_base = self.virtual_item_base.clone();
        let previous_current = self.current_virtual_item.clone();
        for (offset, child) in children.iter().enumerate() {
            if let Some((list, base)) = virtual_base.as_ref() {
                self.current_virtual_item =
                    Some((list.clone(), base.saturating_add(offset)));
            }
            let painted = self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                child_x,
                child_y,
                canvas,
            );
            painted?;
        }
        if virtual_base.is_some() {
            self.current_virtual_item = previous_current;
        }
        self.active_scroll_paths.pop();
        self.active_clips.pop();
        scene.pop_layer();
        Ok(())
    }

    fn paint_horizontal_region(&mut self, args: HorizontalRegionArgs<'_>) -> Result<bool, String> {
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
        let paint_offset = current_offset + finite_overscroll(current_motion.overscroll);
        if current_offset != current_motion.offset {
            motion.set(ScrollMotion {
                offset: current_offset,
                velocity: 0.0,
                ..current_motion
            });
        }
        let rtl = self.text_direction.is_rtl();
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let start = range.start.min(node.children.len());
        let end = range.end.clamp(start, node.children.len());
        let previous_virtual_base = self
            .virtual_item_base
            .replace((node.identity.clone(), start));
        let painted = self.paint_scroll_children(
            scene,
            layout,
            node,
            &node.children[start..end],
            states,
            theme,
            assets,
            state_context,
            motion,
            x,
            y,
            bounds.size.width,
            bounds.size.height,
            max_offset,
            true,
            scrollbar,
            if rtl {
                x + paint_offset
            } else {
                x - paint_offset
            },
            y,
            canvas,
        );
        self.virtual_item_base = previous_virtual_base;
        painted?;
        if max_offset > 0.0 && bounds.size.width > 32.0 {
            let track_width = bounds.size.width - 10.0;
            let thumb_width = (track_width * bounds.size.width / content_width)
                .clamp(18.0_f32.min(track_width), track_width);
            let ratio = (current_offset / max_offset).clamp(0.0, 1.0);
            let thumb_left =
                x + 5.0 + (track_width - thumb_width) * if rtl { 1.0 - ratio } else { ratio };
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
        args: ContainerPaintArgs<'_>,
    ) -> Result<bool, String> {
        let ContainerPaintArgs {
            scene,
            layout,
            node,
            bounds,
            x,
            y,
            states,
            theme,
            assets,
            state_context,
            canvas,
        } = args;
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
                    if self.virtual_item_widths.is_empty() {
                        (*total_count as f32) * estimate
                    } else {
                        let mut lookup_key = (node.identity.clone(), 0);
                        (0..*total_count)
                            .map(|index| {
                                lookup_key.1 = index;
                                self.virtual_item_widths
                                    .get(&lookup_key)
                                    .copied()
                                    .unwrap_or(estimate)
                            })
                            .sum()
                    }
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
                let (content_left, content_right) = node.children.iter().try_fold(
                    (f32::INFINITY, f32::NEG_INFINITY),
                    |(left, right), child| {
                        Ok::<_, String>((
                            left.min(self.content_left(layout, child, x)?),
                            right.max(self.content_right(layout, child, x)?),
                        ))
                    },
                )?;
                let content_width = if content_left.is_finite() && content_right.is_finite() {
                    (content_right - content_left).max(0.0)
                } else {
                    0.0
                };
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
                let paint_offset = current_offset + finite_overscroll(next_motion.overscroll);
                let rtl = self.text_direction.is_rtl();
                self.paint_scroll_children(
                    scene,
                    layout,
                    node,
                    &node.children,
                    states,
                    theme,
                    assets,
                    state_context,
                    motion,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    max_offset,
                    true,
                    *scrollbar,
                    if rtl {
                        x + paint_offset
                    } else {
                        x - paint_offset
                    },
                    y,
                    canvas,
                )?;
                if max_offset > 0.0 && bounds.size.width > 32.0 {
                    let track_width = bounds.size.width - 10.0;
                    let thumb_width = (track_width * bounds.size.width / content_width)
                        .clamp(18.0_f32.min(track_width), track_width);
                    let ratio = (current_offset / max_offset).clamp(0.0, 1.0);
                    let thumb_left = x
                        + 5.0
                        + (track_width - thumb_width) * if rtl { 1.0 - ratio } else { ratio };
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
                let paint_offset = current_offset + finite_overscroll(next_motion.overscroll);
                self.paint_scroll_children(
                    scene,
                    layout,
                    node,
                    &node.children,
                    states,
                    theme,
                    assets,
                    state_context,
                    motion,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    max_offset,
                    false,
                    *scrollbar,
                    x,
                    y - paint_offset,
                    canvas,
                )?;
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
                        self.vertical_scrollbar_edge_x(x, bounds.size.width),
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
                    if self.virtual_row_heights.is_empty() {
                        *total_count as f32 * row_h
                    } else {
                        let mut lookup_key = (node.identity.clone(), 0);
                        (0..*total_count)
                            .map(|idx| {
                                lookup_key.1 = idx;
                                self.virtual_row_heights
                                    .get(&lookup_key)
                                    .copied()
                                    .unwrap_or(row_h)
                            })
                            .sum()
                    }
                } else {
                    *total_count as f32 * row_h
                };
                let max_offset = (content_height - bounds.size.height).max(0.0);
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
                let paint_offset = current_offset + finite_overscroll(current_motion.overscroll);
                if current_offset != current_motion.offset {
                    motion.set(ScrollMotion {
                        offset: current_offset,
                        velocity: 0.0,
                        ..current_motion
                    });
                }
                let range = self
                    .virtual_ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..0);
                let start = range.start.min(node.children.len());
                let end = range.end.clamp(start, node.children.len());
                let previous_virtual_base = self
                    .virtual_item_base
                    .replace((node.identity.clone(), start));
                let painted = self.paint_scroll_children(
                    scene,
                    layout,
                    node,
                    &node.children[start..end],
                    states,
                    theme,
                    assets,
                    state_context,
                    motion,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    max_offset,
                    false,
                    *scrollbar,
                    x,
                    y - paint_offset,
                    canvas,
                );
                self.virtual_item_base = previous_virtual_base;
                painted?;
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
                        self.vertical_scrollbar_edge_x(x, bounds.size.width),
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
