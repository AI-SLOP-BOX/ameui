#[path = "node_paint/button.rs"]
mod button;
#[path = "node_paint/canvas.rs"]
mod canvas;
#[path = "node_paint/controls.rs"]
mod controls;
#[path = "node_paint/drop_preview.rs"]
mod drop_preview;
#[path = "node_paint/drop_target.rs"]
mod drop_target;
#[path = "node_paint/image.rs"]
mod image;
#[path = "node_paint/interaction_metadata.rs"]
mod interaction_metadata;
#[path = "node_paint/material.rs"]
mod material;
#[path = "node_paint/progress_slider.rs"]
mod progress_slider;
#[path = "node_paint/select.rs"]
mod select;
#[path = "node_paint/text_input.rs"]
mod text_input;

use super::*;
use interaction_metadata::StructuralPaintContext;

/// Draws the same outside-only focus outline for built-in controls. Expanding
/// the stroked path keeps translucent control fills from washing out the ring.
pub(super) fn paint_focus_ring(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f64,
    color: Color,
) {
    const STROKE_WIDTH: f64 = 2.0;
    let outset = STROKE_WIDTH * 0.5;
    let ring = RoundedRect::new(
        f64::from(x) - outset,
        f64::from(y) - outset,
        f64::from(x + width) + outset,
        f64::from(y + height) + outset,
        radius + outset,
    );
    scene.stroke(
        &vello::kurbo::Stroke::new(STROKE_WIDTH),
        Affine::IDENTITY,
        color,
        None,
        &ring,
    );
}

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_node_uncached(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        parent_x: f32,
        parent_y: f32,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        // Taffy reports each node's location relative to its parent. Convert
        // once here so paint coordinates and pointer hit regions share the
        // same viewport-space origin.
        let flattened_grid_each = self.flattened_grid_for_each_nodes.contains(&node.id);
        let x = parent_x
            + if flattened_grid_each {
                0.0
            } else {
                bounds.location.x
            };
        let y = parent_y
            + if flattened_grid_each {
                0.0
            } else {
                bounds.location.y
            };
        if let ViewKind::TableColumnTrack {
            index,
            header: true,
            ..
        } = &node.kind
            && let Some((table, column, _, _)) = self.table_column_tracks.get(&node.id)
            && column == index
            && self.should_record_interaction_metadata()
        {
            self.table_column_resize_bounds
                .push(super::TableColumnResizeBounds {
                    table: table.clone(),
                    column: *index,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    clips: self.active_clips.clone(),
                });
        }
        if let ViewKind::PortalAnchor { anchor_id } = &node.kind {
            let anchor_child = node
                .children
                .first()
                .ok_or_else(|| "portal anchor is missing its child".to_owned())?;
            let anchor_child_layout = layout.layout(self.layout_nodes[&anchor_child.id])?;
            let anchor_x = x + anchor_child_layout.location.x;
            let anchor_y = y + anchor_child_layout.location.y;
            let corners = [
                Point::new(f64::from(anchor_x), f64::from(anchor_y)),
                Point::new(
                    f64::from(anchor_x + anchor_child_layout.size.width),
                    f64::from(anchor_y),
                ),
                Point::new(
                    f64::from(anchor_x),
                    f64::from(anchor_y + anchor_child_layout.size.height),
                ),
                Point::new(
                    f64::from(anchor_x + anchor_child_layout.size.width),
                    f64::from(anchor_y + anchor_child_layout.size.height),
                ),
            ]
            .map(|point| self.paint_transform * point);
            let left = corners
                .iter()
                .map(|point| point.x)
                .fold(f64::INFINITY, f64::min) as f32;
            let top = corners
                .iter()
                .map(|point| point.y)
                .fold(f64::INFINITY, f64::min) as f32;
            let right = corners
                .iter()
                .map(|point| point.x)
                .fold(f64::NEG_INFINITY, f64::max) as f32;
            let bottom = corners
                .iter()
                .map(|point| point.y)
                .fold(f64::NEG_INFINITY, f64::max) as f32;
            let visible =
                self.active_clips
                    .iter()
                    .fold([left, top, right, bottom], |rect, clip| {
                        [
                            rect[0].max(clip.x),
                            rect[1].max(clip.y),
                            rect[2].min(clip.x + clip.width),
                            rect[3].min(clip.y + clip.height),
                        ]
                    });
            if visible[2] > visible[0] && visible[3] > visible[1] {
                self.portal_anchor_bounds.insert(
                    anchor_id.clone(),
                    [
                        visible[0],
                        visible[1],
                        visible[2] - visible[0],
                        visible[3] - visible[1],
                    ],
                );
            }
        }
        if self.inspector_enabled || self.accessibility_enabled {
            let transformed_corners = [
                Point::new(f64::from(x), f64::from(y)),
                Point::new(f64::from(x + bounds.size.width), f64::from(y)),
                Point::new(f64::from(x), f64::from(y + bounds.size.height)),
                Point::new(
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                ),
            ]
            .map(|point| self.paint_transform * point);
            let paint_left = transformed_corners
                .iter()
                .map(|point| point.x)
                .fold(f64::INFINITY, f64::min) as f32;
            let paint_top = transformed_corners
                .iter()
                .map(|point| point.y)
                .fold(f64::INFINITY, f64::min) as f32;
            let paint_right = transformed_corners
                .iter()
                .map(|point| point.x)
                .fold(f64::NEG_INFINITY, f64::max) as f32;
            let paint_bottom = transformed_corners
                .iter()
                .map(|point| point.y)
                .fold(f64::NEG_INFINITY, f64::max) as f32;
            let (clip_left, clip_top, clip_right, clip_bottom) = self.active_clips.iter().fold(
                (x, y, x + bounds.size.width, y + bounds.size.height),
                |rect, clip| {
                    (
                        rect.0.max(clip.x),
                        rect.1.max(clip.y),
                        rect.2.min(clip.x + clip.width),
                        rect.3.min(clip.y + clip.height),
                    )
                },
            );
            let clip_width = (clip_right - clip_left).max(0.0);
            let clip_height = (clip_bottom - clip_top).max(0.0);
            let inspector_ink_center = (self.inspector_enabled
                && (self.inspector_selected.as_ref() == Some(&node.identity)
                    || self.inspector_hovered.as_ref() == Some(&node.identity)))
            .then(|| self.inspector_ink_center(node, bounds.size.width, bounds.size.height, x, y))
            .flatten();
            self.inspector_nodes.push(super::InspectorNodeBounds {
                id: node.id,
                identity: node.identity.clone(),
                kind: inspector_kind_name(&node.kind),
                label: inspector_node_label(node),
                layout: inspector_layout_summary(
                    &node.kind,
                    bounds.size.width,
                    node.children
                        .iter()
                        .map(|child| {
                            if matches!(child.kind, ViewKind::ForEach) {
                                child.children.len()
                            } else {
                                1
                            }
                        })
                        .sum(),
                ),
                accessibility: node.accessibility.as_ref().and_then(|properties| {
                    let values = [
                        properties.role.map(|role| format!("role: {role:?}")),
                        properties.name.as_ref().map(|name| format!("name: {name}")),
                        properties
                            .description
                            .as_ref()
                            .map(|description| format!("description: {description}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                    (!values.is_empty()).then(|| values.join("  ·  "))
                }),
                depth: node.identity.segments.len().saturating_sub(1),
                x,
                y,
                width: bounds.size.width,
                height: bounds.size.height,
                paint_x: paint_left,
                paint_y: paint_top,
                paint_width: paint_right - paint_left,
                paint_height: paint_bottom - paint_top,
                ink_center: inspector_ink_center,
                clip_x: clip_left,
                clip_y: clip_top,
                clip_width,
                clip_height,
                is_clipped: clip_left > x
                    || clip_top > y
                    || clip_right < x + bounds.size.width
                    || clip_bottom < y + bounds.size.height,
                is_overflow: false,
                clips: self.active_clips.clone(),
            });
        }
        if let ViewKind::Material { spec } = &node.kind {
            material::paint_material(scene, spec, x, y, bounds.size.width, bounds.size.height);
        }
        if matches!(node.kind, ViewKind::TableColumnTrack { header: true, .. })
            && bounds.size.width > 0.0
        {
            let divider = Rect::new(
                f64::from(x + bounds.size.width - 0.5),
                f64::from(y),
                f64::from(x + bounds.size.width + 0.5),
                f64::from(y + bounds.size.height),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &divider,
            );
        }
        match &node.kind {
            ViewKind::Responsive {
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
            } => {
                let responsive_layout = *self
                    .layout_nodes
                    .get(&node.id)
                    .ok_or("missing Responsive layout node")?;
                let width = layout.layout(responsive_layout)?.size.width;
                let selected_index = crate::view::responsive_selected_child_index(
                    *breakpoint,
                    *regular_breakpoint,
                    *has_compact,
                    *has_regular,
                    node.children.len(),
                    width,
                );
                let child = node
                    .children
                    .get(selected_index)
                    .ok_or("Responsive selected a missing branch")?;
                self.paint_node(
                    scene,
                    layout,
                    child,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas_painter,
                )?;
            }
            ViewKind::Canvas { canvas_id } => {
                self.paint_canvas_node(
                    scene,
                    node,
                    canvas_id,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    canvas_painter,
                );
            }
            ViewKind::Overlay {
                dismiss_action_id: _,
                modal,
                escape_dismiss,
                focus_return,
            } => {
                let [base, foreground] = node.children.as_slice() else {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                };
                self.paint_node(
                    scene,
                    layout,
                    base,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas_painter,
                )?;
                let scrim = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                if *modal {
                    self.modal_overlay_active = true;
                    self.modal_interaction_scope = Some(foreground.identity.clone());
                    self.modal_overlay_identity = Some(node.identity.clone());
                    self.record_modal_focus_return(&node.identity, *focus_return);
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(0, 0, 0, 128),
                        None,
                        &scrim,
                    );
                }
                // Modal layers replace the base layer's hit targets and tab
                // order. Non-modal overlays keep the base interactive.
                if self.should_record_interaction_metadata() {
                    if *modal {
                        self.clear_modal_background_interactions();
                        self.modal_overlay_identity = Some(node.identity.clone());
                    }
                    let content = foreground.children.first().ok_or_else(|| {
                        "overlay foreground is missing its centered content".to_owned()
                    })?;
                    let content_node = *self.layout_nodes.get(&content.id).ok_or_else(|| {
                        format!("missing overlay content layout node for {:?}", content.id)
                    })?;
                    let content_bounds = layout.layout(content_node)?;
                    self.overlay_dismiss_bounds.push(OverlayDismissBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        content_x: x + content_bounds.location.x,
                        content_y: y + content_bounds.location.y,
                        content_width: content_bounds.size.width,
                        content_height: content_bounds.size.height,
                        modal: *modal,
                        escape_dismiss: *escape_dismiss,
                    });
                }
                self.paint_node(
                    scene,
                    layout,
                    foreground,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas_painter,
                )?;
            }
            ViewKind::HorizontalScrollView { id, .. } => {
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
                if self.should_record_interaction_metadata() {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        id: id.clone(),
                        motion,
                        sync_group: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .map(|membership| membership.group.clone()),
                        sync_proportional: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .is_some_and(|membership| membership.proportional),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: true,
                        inset: super::super::scroll::scrollbar_inset(theme),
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
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if let Some(scroll_bounds) = self
                    .scroll_bounds
                    .iter()
                    .rev()
                    .find(|scroll| scroll.identity == node.identity)
                    .cloned()
                {
                    self.paint_scrollbar_thumb(scene, &scroll_bounds, theme);
                }
            }
            ViewKind::ScrollView {
                follow_bottom,
                scroll_to,
                id,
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
                // The active layout tree is rebuilt or refreshed after both
                // viewport resizing and state-driven child changes, so derive
                // the range from this frame instead of retaining stale extent.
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
                    last_max_offset: max_offset,
                    last_command: scroll_to.or(current_motion.last_command),
                    animation_target: if reset_motion {
                        None
                    } else {
                        current_motion.animation_target
                    },
                    animation_started: if reset_motion {
                        None
                    } else {
                        current_motion.animation_started
                    },
                    animation_from: current_motion.animation_from,
                    animation_duration_ms: current_motion.animation_duration_ms,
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
                if self.should_record_interaction_metadata() {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        id: id.clone(),
                        motion,
                        sync_group: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .map(|membership| membership.group.clone()),
                        sync_proportional: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .is_some_and(|membership| membership.proportional),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        inset: super::super::scroll::scrollbar_inset(theme),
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
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if let Some(scroll_bounds) = self
                    .scroll_bounds
                    .iter()
                    .rev()
                    .find(|scroll| scroll.identity == node.identity)
                    .cloned()
                {
                    self.paint_scrollbar_thumb(scene, &scroll_bounds, theme);
                }
            }
            ViewKind::VirtualList {
                row_height,
                row_heights,
                total_count,
                grid,
                source_id,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = if let Some(spec) = grid {
                    let columns = adaptive_grid_column_count(
                        bounds.size.width,
                        spec.min_item_width,
                        spec.max_columns,
                        spec.spacing,
                        *total_count,
                    );
                    grid_content_height(
                        total_count.div_ceil(columns),
                        *row_height as f32,
                        spec.spacing as f32,
                    )
                } else {
                    let metrics = if let Some(row_heights) = row_heights {
                        crate::layout::VirtualListMetrics::new(row_heights)
                    } else {
                        crate::layout::VirtualListMetrics::uniform(*total_count, *row_height)
                    }
                    .ok_or_else(|| {
                        "virtual list row heights are outside the supported range".to_owned()
                    })?;
                    metrics.total_height() as f32
                };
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
                if self.should_record_interaction_metadata() {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        id: source_id.clone(),
                        motion,
                        sync_group: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .map(|membership| membership.group.clone()),
                        sync_proportional: self
                            .scroll_sync_map
                            .get(&node.identity)
                            .is_some_and(|membership| membership.proportional),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        inset: super::super::scroll::scrollbar_inset(theme),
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
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if let Some(scroll_bounds) = self
                    .scroll_bounds
                    .iter()
                    .rev()
                    .find(|scroll| scroll.identity == node.identity)
                    .cloned()
                {
                    self.paint_scrollbar_thumb(scene, &scroll_bounds, theme);
                }
            }
            ViewKind::SplitPane { axis, .. } => {
                let horizontal = *axis == StackAxis::Horizontal;
                let first = node
                    .children
                    .first()
                    .ok_or_else(|| "split pane is missing its first pane".to_owned())?;
                let first_bounds = layout.layout(self.layout_nodes[&first.id])?;
                if self.should_record_interaction_metadata()
                    && let ViewKind::SplitPane { ratio, .. } = &node.kind
                {
                    let extent = if *axis == StackAxis::Horizontal {
                        bounds.size.width
                    } else {
                        bounds.size.height
                    };
                    let first_extent = if *axis == StackAxis::Horizontal {
                        first_bounds.size.width
                    } else {
                        first_bounds.size.height
                    };
                    let actual_ratio = if extent.is_finite() && extent > 0.0 {
                        (first_extent / extent).clamp(0.0, 1.0)
                    } else {
                        *ratio
                    };
                    let min_first = node.children.first().map_or(0.0, |child| {
                        split_pane_minimum(child, horizontal, |node, horizontal| {
                            self.intrinsic_split_pane_minimum(node, horizontal)
                        })
                    });
                    let min_second = node.children.get(1).map_or(0.0, |child| {
                        split_pane_minimum(child, horizontal, |node, horizontal| {
                            self.intrinsic_split_pane_minimum(node, horizontal)
                        })
                    });
                    self.split_pane_bounds.push(super::SplitPaneBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        axis: *axis,
                        ratio: actual_ratio,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        min_first,
                        min_second,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: true,
                        is_drag_source: false,
                    });
                }
                for child in &node.children {
                    let child_bounds = layout.layout(self.layout_nodes[&child.id])?;
                    let clip = ClipBounds {
                        x: x + child_bounds.location.x,
                        y: y + child_bounds.location.y,
                        width: child_bounds.size.width,
                        height: child_bounds.size.height,
                    };
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    self.active_clips.push(clip);
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas_painter,
                    )?;
                    self.active_clips.pop();
                    scene.pop_layer();
                }
                let divider = if *axis == StackAxis::Horizontal {
                    Rect::new(
                        f64::from(x + first_bounds.location.x + first_bounds.size.width - 1.0),
                        f64::from(y),
                        f64::from(x + first_bounds.location.x + first_bounds.size.width + 1.0),
                        f64::from(y + bounds.size.height),
                    )
                } else {
                    Rect::new(
                        f64::from(x),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height - 1.0),
                        f64::from(x + bounds.size.width),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height + 1.0),
                    )
                };
                let divider_color = if self.focused_split_pane.as_ref() == Some(&node.identity) {
                    theme.accent
                } else {
                    theme.surface_border
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    divider_color,
                    None,
                    &divider,
                );
            }
            ViewKind::TextAlignment { alignment } => {
                let previous = self.active_text_alignment.replace(*alignment);
                let children_result = (|| {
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
                            y,
                            canvas_painter,
                        )?;
                    }
                    Ok::<(), String>(())
                })();
                self.active_text_alignment = previous;
                children_result?;
            }
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::ZStack
            | ViewKind::Positioned { .. }
            | ViewKind::Offset { .. }
            | ViewKind::PortalAnchor { .. }
            | ViewKind::Portal { .. }
            | ViewKind::Grid { .. }
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::GridSpan { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::ActionCard { .. }
            | ViewKind::ActionArea { .. }
            | ViewKind::Material { .. }
            | ViewKind::Spacer
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::AspectRatio { .. }
            | ViewKind::Grow { .. }
            | ViewKind::TableColumnTrack { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::IgnorePointer { .. }
            | ViewKind::Scale { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::FocusAction { .. }
            | ViewKind::SyncScroll { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::CursorRegion { .. }
            | ViewKind::NotificationToast { .. }
            | ViewKind::FocusScope { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => {
                self.paint_structural_interactions(StructuralPaintContext {
                    scene,
                    node,
                    states,
                    theme,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                })?;
                if matches!(
                    &node.kind,
                    ViewKind::Card | ViewKind::CardStyled { .. } | ViewKind::ActionCard { .. }
                ) {
                    if self.should_record_interaction_metadata() {
                        self.card_bounds.push(super::CardBounds {
                            identity: node.identity.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                        });
                    }
                    let (
                        surface_enabled,
                        border_enabled,
                        radius,
                        radius_left,
                        radius_right,
                        border_style,
                        elevation,
                    ) = match &node.kind {
                        ViewKind::CardStyled { style } => (
                            style.surface.unwrap_or(true),
                            style.border.unwrap_or(true),
                            style.radius.unwrap_or(theme.panel_radius as f32),
                            style.radius_left,
                            style.radius_right,
                            style
                                .border_style
                                .unwrap_or(crate::view::BorderStyle::Solid),
                            style.elevation.unwrap_or(0.0),
                        ),
                        _ => (
                            true,
                            true,
                            theme.panel_radius as f32,
                            None,
                            None,
                            crate::view::BorderStyle::Solid,
                            0.0,
                        ),
                    };
                    let radius = radius
                        .min(bounds.size.width.max(0.0) / 2.0)
                        .min(bounds.size.height.max(0.0) / 2.0);
                    let default_outer_radius = if matches!(node.kind, ViewKind::CardStyled { style } if style.radius.is_some())
                    {
                        radius
                    } else {
                        radius + 1.0
                    };
                    let side_radius = |value: Option<f32>| {
                        value
                            .unwrap_or(radius)
                            .min(bounds.size.width.max(0.0) / 2.0)
                            .min(bounds.size.height.max(0.0) / 2.0)
                    };
                    let left_outer = side_radius(radius_left);
                    let right_outer = side_radius(radius_right);
                    // Corner order is clockwise from top-left, matching kurbo's radii API.
                    let outer_radii = vello::kurbo::RoundedRectRadii::new(
                        f64::from(if radius_left.is_some() {
                            left_outer
                        } else {
                            default_outer_radius
                        }),
                        f64::from(if radius_right.is_some() {
                            right_outer
                        } else {
                            default_outer_radius
                        }),
                        f64::from(if radius_right.is_some() {
                            right_outer
                        } else {
                            default_outer_radius
                        }),
                        f64::from(if radius_left.is_some() {
                            left_outer
                        } else {
                            default_outer_radius
                        }),
                    );
                    let outer = RoundedRect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        outer_radii,
                    );
                    if elevation > 0.0 {
                        // Convert a small logical elevation token into a bounded
                        // Vello blur so shadows stay subtle and never dominate UI.
                        let strength = elevation.sqrt();
                        let shadow = Rect::new(
                            f64::from(x),
                            f64::from(y + strength * 0.45),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height + strength * 0.45),
                        );
                        scene.draw_blurred_rounded_rect(
                            Affine::IDENTITY,
                            shadow,
                            Color::from_rgba8(0, 0, 0, (strength * 18.0).clamp(0.0, 112.0) as u8),
                            f64::from((left_outer + right_outer) * 0.5),
                            f64::from((0.8 + strength * 1.5).clamp(1.0, 14.0)),
                        );
                    }
                    let inset = if border_enabled && surface_enabled {
                        1.0
                    } else {
                        0.0
                    };
                    let left_inner = (left_outer - inset).max(0.0);
                    let right_inner = (right_outer - inset).max(0.0);
                    let card_radii = vello::kurbo::RoundedRectRadii::new(
                        f64::from(if radius_left.is_some() {
                            left_inner
                        } else {
                            (radius - inset).max(0.0)
                        }),
                        f64::from(if radius_right.is_some() {
                            right_inner
                        } else {
                            (radius - inset).max(0.0)
                        }),
                        f64::from(if radius_right.is_some() {
                            right_inner
                        } else {
                            (radius - inset).max(0.0)
                        }),
                        f64::from(if radius_left.is_some() {
                            left_inner
                        } else {
                            (radius - inset).max(0.0)
                        }),
                    );
                    let card = RoundedRect::new(
                        f64::from(x + inset),
                        f64::from(y + inset),
                        f64::from(x + bounds.size.width - inset),
                        f64::from(y + bounds.size.height - inset),
                        card_radii,
                    );
                    if border_enabled && border_style == crate::view::BorderStyle::Solid {
                        if surface_enabled {
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.surface_border,
                                None,
                                &outer,
                            );
                        } else {
                            scene.stroke(
                                &vello::kurbo::Stroke::new(1.0),
                                Affine::IDENTITY,
                                theme.surface_border,
                                None,
                                &outer,
                            );
                        }
                    }
                    if surface_enabled {
                        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &card);
                    }
                    if border_enabled
                        && bounds.size.width > 1.0
                        && bounds.size.height > 1.0
                        && let crate::view::BorderStyle::Dashed { dash, gap } = border_style
                    {
                        // Use the renderer's native path stroker so dashed
                        // cards retain rounded corners without hand-built SVG.
                        let dashed_outline = vello::kurbo::RoundedRect::new(
                            f64::from(x + 0.5),
                            f64::from(y + 0.5),
                            f64::from(x + bounds.size.width - 0.5),
                            f64::from(y + bounds.size.height - 0.5),
                            vello::kurbo::RoundedRectRadii::new(
                                f64::from(if radius_left.is_some() {
                                    (left_outer - 0.5).max(0.0)
                                } else {
                                    (radius - 0.5).max(0.0)
                                }),
                                f64::from(if radius_right.is_some() {
                                    (right_outer - 0.5).max(0.0)
                                } else {
                                    (radius - 0.5).max(0.0)
                                }),
                                f64::from(if radius_right.is_some() {
                                    (right_outer - 0.5).max(0.0)
                                } else {
                                    (radius - 0.5).max(0.0)
                                }),
                                f64::from(if radius_left.is_some() {
                                    (left_outer - 0.5).max(0.0)
                                } else {
                                    (radius - 0.5).max(0.0)
                                }),
                            ),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(1.0)
                                .with_dashes(0.0, [f64::from(dash), f64::from(gap)]),
                            Affine::IDENTITY,
                            theme.surface_border,
                            None,
                            &dashed_outline,
                        );
                    }
                    let hover_alpha = self.sample_card_hover(&node.identity);
                    if hover_alpha > 0.0 && surface_enabled {
                        let accent = theme.accent.to_rgba8();
                        let selection = theme.selection.to_rgba8();
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgba8(
                                selection.r,
                                selection.g,
                                selection.b,
                                (f32::from(selection.a) * hover_alpha).round() as u8,
                            ),
                            None,
                            &card,
                        );
                        if border_enabled {
                            scene.stroke(
                                &vello::kurbo::Stroke::new(1.25),
                                Affine::IDENTITY,
                                Color::from_rgba8(
                                    accent.r,
                                    accent.g,
                                    accent.b,
                                    (170.0 * hover_alpha).round() as u8,
                                ),
                                None,
                                &outer,
                            );
                        }
                    }
                }
                // ActionArea deliberately paints no surface, but it is a
                // keyboard focus target. Draw its ring independently of hit
                // metadata recording so ignore_pointer wrappers stay visible.
                let is_focusable_area = matches!(
                    node.kind,
                    ViewKind::ActionCard { .. }
                        | ViewKind::ActionArea {
                            disabled: false,
                            ..
                        }
                );
                if is_focusable_area
                    && self.focused_button.as_ref() == Some(&node.identity)
                    && bounds.size.width > 0.0
                    && bounds.size.height > 0.0
                {
                    paint_focus_ring(
                        scene,
                        x,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        if matches!(node.kind, ViewKind::ActionCard { .. }) {
                            theme.panel_radius
                        } else {
                            theme.control_radius
                        },
                        theme.focus_ring,
                    );
                }
                let frame_clips = matches!(
                    node.kind,
                    ViewKind::Frame { width: Some(_), .. }
                        | ViewKind::Frame {
                            height: Some(_),
                            ..
                        }
                );
                let card_clips = matches!(
                    node.kind,
                    ViewKind::Card | ViewKind::CardStyled { .. } | ViewKind::ActionCard { .. }
                );
                let clip_bounds = (frame_clips || card_clips).then_some(ClipBounds {
                    x,
                    y,
                    width: bounds.size.width.max(0.0),
                    height: bounds.size.height.max(0.0),
                });
                if let Some(clip) = clip_bounds.filter(|clip| clip.width > 0.0 && clip.height > 0.0)
                {
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    if card_clips {
                        let rounded = RoundedRect::new(
                            f64::from(clip.x),
                            f64::from(clip.y),
                            f64::from(clip.x + clip.width),
                            f64::from(clip.y + clip.height),
                            theme.panel_radius,
                        );
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rounded);
                    } else {
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    }
                    // Paint and hit-test metadata must share the same parent
                    // boundary; always unwind the scene layer even if a child
                    // painter reports an error.
                    self.active_clips.push(clip);
                    let children_result = (|| {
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
                                y,
                                canvas_painter,
                            )?;
                        }
                        Ok::<(), String>(())
                    })();
                    self.active_clips.pop();
                    scene.pop_layer();
                    children_result?;
                } else {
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
                            y,
                            canvas_painter,
                        )?;
                    }
                }
                if matches!(node.kind, ViewKind::DragSource { .. })
                    && self.focused_drag_source.as_ref() == Some(&node.identity)
                {
                    let source_focus = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &source_focus,
                    );
                }
                if matches!(node.kind, ViewKind::DropTarget { .. }) {
                    self.paint_drop_target(
                        scene,
                        node,
                        drop_target::DropTargetPaintContext {
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            theme,
                        },
                    );
                }
            }
            ViewKind::Markdown { spans } => self.draw_markdown(
                scene,
                spans,
                x + 1.0,
                y,
                bounds.size.width,
                bounds.size.height,
                theme.typography.body_size as f32,
                theme,
                node.id,
                self.active_clips.clone(),
            ),
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::StyledText { text, .. } => {
                let (font_size, color) = match &node.kind {
                    ViewKind::Title(_) => (theme.typography.title_size as f32, theme.text),
                    ViewKind::Caption(_) => {
                        (theme.typography.caption_size as f32, theme.secondary_text)
                    }
                    ViewKind::TextSized { size, role, .. } => (
                        *size as f32,
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    ViewKind::StyledText { size, role, .. } => (
                        size.map_or_else(
                            || match role {
                                TextRole::Title => theme.typography.title_size as f32,
                                TextRole::Caption => theme.typography.caption_size as f32,
                                TextRole::Body | TextRole::Accent => {
                                    theme.typography.body_size as f32
                                }
                            },
                            |size| size as f32,
                        ),
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    _ => (theme.typography.body_size as f32, theme.text),
                };
                let ellipsized = self.ellipsis_text_nodes.contains(&node.id);
                let single_line = matches!(node.kind, ViewKind::SelectableText(_))
                    || self.single_line_text_nodes.contains(&node.id)
                    || ellipsized;
                let selectable = matches!(node.kind, ViewKind::SelectableText(_));
                if selectable {
                    let editor = states
                        .state_for(&node.identity, TextEditorState::default())
                        .map_err(|error| error.to_string())?;
                    editor.update(|state| state.synchronize_controlled_value(text));
                    let editor_value = editor.get();
                    let (start, end) = selection_range(&editor_value, text);
                    if self.focused_text_field.as_ref() == Some(&node.identity) && start < end {
                        let body_size = theme.typography.body_size as f32;
                        let left = self.measure_text(&text[..start], body_size).0;
                        let selected = self.measure_text(&text[start..end], body_size).0.max(1.0);
                        let rect = Rect::new(
                            f64::from(x + 1.0 + left),
                            f64::from(y + 2.0),
                            f64::from(x + 1.0 + left + selected),
                            f64::from(y + body_size * 1.375),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &rect,
                        );
                    }
                    if self.should_record_interaction_metadata() {
                        self.text_field_bounds.push(TextFieldBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            value: text.clone(),
                            password: false,
                            masked: false,
                            clear_button_bounds: None,
                            reveal_button_bounds: None,
                            multiline: false,
                            editable: false,
                            editor,
                            x: x - 11.0,
                            y,
                            width: bounds.size.width + 22.0,
                            height: bounds.size.height,
                            content_x: x + 1.0,
                            content_width: bounds.size.width,
                            ime_bounds: [x - 11.0, y, bounds.size.width + 22.0, bounds.size.height],
                            ime_transform: self.paint_transform,
                            clips: self.active_clips.clone(),
                        });
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: true,
                            is_slider: false,
                            is_split_pane: false,
                            is_drag_source: false,
                        });
                    }
                }
                if ellipsized {
                    self.draw_ellipsized_text(
                        scene,
                        text,
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                    );
                } else if let ViewKind::StyledText {
                    line_height,
                    letter_spacing,
                    ..
                } = &node.kind
                {
                    self.draw_text_with_metrics(
                        scene,
                        text,
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                        if single_line {
                            Wrap::None
                        } else {
                            Wrap::WordOrGlyph
                        },
                        *line_height,
                        *letter_spacing,
                    );
                } else {
                    self.draw_text(
                        scene,
                        text,
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                        if single_line {
                            Wrap::None
                        } else {
                            Wrap::WordOrGlyph
                        },
                    );
                }
            }
            ViewKind::ProgressBar { .. } | ViewKind::Spinner { .. } | ViewKind::Slider { .. } => {
                self.paint_progress_slider_node(
                    scene,
                    node,
                    progress_slider::ProgressSliderContext {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        theme,
                    },
                );
            }
            ViewKind::Select { .. } => {
                self.paint_select_node(
                    scene,
                    node,
                    select::SelectPaintContext {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        theme,
                    },
                );
            }
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                self.paint_image_node(
                    scene,
                    node,
                    image::ImagePaintContext {
                        x,
                        y,
                        theme,
                        assets,
                        state_context,
                    },
                )?;
            }
            ViewKind::Button { .. } => {
                self.paint_button_node(
                    scene,
                    node,
                    button::ButtonPaintContext {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        theme,
                        states,
                    },
                )?;
            }
            ViewKind::Checkbox { .. } | ViewKind::RadioButton { .. } | ViewKind::Switch { .. } => {
                self.paint_toggle_control(
                    scene,
                    node,
                    controls::TogglePaintContext {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        theme,
                        states,
                    },
                )?;
            }
            ViewKind::Divider {
                orientation,
                thickness,
            } => {
                let color = theme.surface_border;
                match orientation {
                    crate::view::StackAxis::Horizontal => {
                        let cy = y + bounds.size.height / 2.0;
                        let line = vello::kurbo::Line::new(
                            vello::kurbo::Point::new(f64::from(x), f64::from(cy)),
                            vello::kurbo::Point::new(
                                f64::from(x + bounds.size.width),
                                f64::from(cy),
                            ),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(f64::from(*thickness)),
                            Affine::IDENTITY,
                            color,
                            None,
                            &line,
                        );
                    }
                    crate::view::StackAxis::Vertical => {
                        let cx = x + bounds.size.width / 2.0;
                        let line = vello::kurbo::Line::new(
                            vello::kurbo::Point::new(f64::from(cx), f64::from(y)),
                            vello::kurbo::Point::new(
                                f64::from(cx),
                                f64::from(y + bounds.size.height),
                            ),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(f64::from(*thickness)),
                            Affine::IDENTITY,
                            color,
                            None,
                            &line,
                        );
                    }
                }
            }
            ViewKind::TextField { .. } | ViewKind::TextArea { .. } => {
                self.paint_text_input(
                    scene,
                    node,
                    text_input::TextInputPaintContext {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        theme,
                        states,
                    },
                )?;
            }
        }
        Ok(())
    }
}
