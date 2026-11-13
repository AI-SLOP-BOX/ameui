//! Headless geometry, visual-mass, overflow, and clipping diagnostics.

use super::*;

impl<A: App> UiTestHarness<A> {
    /// Measure a node in logical layout coordinates and report its direct
    /// parent plus nearest enclosing layout container. This turns visual
    /// balance checks into repeatable assertions without opening a native
    /// window or inferring coordinates from screenshots. Scroll offsets are
    /// not applied; use `measurement_report` for painted viewport bounds.
    pub fn layout_metrics(&self, id: ViewId) -> Option<LayoutMetrics> {
        fn find<A: App>(
            harness: &UiTestHarness<A>,
            node: &crate::view::ViewNode,
            parent_origin: [f32; 2],
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            target: ViewId,
        ) -> Option<LayoutMetrics> {
            let local = harness.layout_bounds(node.id)?;
            let bounds = [
                parent_origin[0] + local[0],
                parent_origin[1] + local[1],
                local[2],
                local[3],
            ];
            if node.id == target {
                let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                let parent_center_delta = parent_bounds.map(|parent| {
                    [
                        center[0] - (parent[0] + parent[2] * 0.5),
                        center[1] - (parent[1] + parent[3] * 0.5),
                    ]
                });
                let alignment_center_delta = alignment_reference_bounds.map(|reference| {
                    [
                        center[0] - (reference[0] + reference[2] * 0.5),
                        center[1] - (reference[1] + reference[3] * 0.5),
                    ]
                });
                return Some(LayoutMetrics {
                    bounds,
                    center,
                    parent_bounds,
                    parent_center_delta,
                    alignment_reference_bounds,
                    alignment_center_delta,
                });
            }
            let child_alignment_reference = if is_alignment_container(&node.kind) {
                Some(bounds)
            } else {
                alignment_reference_bounds
            };
            node.children.iter().find_map(|child| {
                find(
                    harness,
                    child,
                    [bounds[0], bounds[1]],
                    Some(bounds),
                    child_alignment_reference,
                    target,
                )
            })
        }

        find(
            self,
            &self.tree.root,
            self.renderer.layout_origin()?,
            None,
            None,
            id,
        )
    }

    /// Produce machine-readable geometry and clipping diagnostics without a
    /// native window or GPU. Bounds are logical viewport coordinates.
    pub fn measurement_report(&mut self) -> Result<HeadlessMeasurementReport, UiTestError> {
        struct VisitContext<'a> {
            painted: &'a std::collections::HashMap<ViewId, ([f32; 4], String)>,
            visual_bounds: &'a std::collections::HashMap<ViewId, [f32; 4]>,
            renderer: &'a WidgetRenderer,
            now: std::time::Instant,
        }
        fn visit(
            node: &crate::view::ViewNode,
            context: &VisitContext<'_>,
            inherited_animation: Option<AnimationProgress>,
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            output: &mut Vec<HeadlessNodeMeasurement>,
        ) -> Result<(), UiTestError> {
            let kind = serde_json::to_value(&node.kind)
                .map_err(|error| UiTestError::Layout(error.to_string()))?
                .get("type")
                .and_then(|value| value.as_str())
                .unwrap_or("unknown")
                .to_owned();
            let animation_progress = context
                .renderer
                .animation_progress(&node.identity, context.now)
                .or(inherited_animation);
            let geometry = context.painted.get(&node.id).map(|(bounds, _)| {
                let bounds = *bounds;
                let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                LayoutMetrics {
                    bounds,
                    center,
                    parent_bounds,
                    parent_center_delta: parent_bounds.map(|parent| {
                        [
                            center[0] - (parent[0] + parent[2] * 0.5),
                            center[1] - (parent[1] + parent[3] * 0.5),
                        ]
                    }),
                    alignment_reference_bounds,
                    alignment_center_delta: alignment_reference_bounds.map(|reference| {
                        [
                            center[0] - (reference[0] + reference[2] * 0.5),
                            center[1] - (reference[1] + reference[3] * 0.5),
                        ]
                    }),
                }
            });
            let animation = match &node.kind {
                crate::view::ViewKind::Positioned { animation, .. }
                | crate::view::ViewKind::Offset { animation, .. }
                | crate::view::ViewKind::Scale { animation, .. }
                | crate::view::ViewKind::SplitPane { animation, .. }
                | crate::view::ViewKind::Opacity { animation, .. }
                | crate::view::ViewKind::Frame { animation, .. }
                | crate::view::ViewKind::RelativeFrame { animation, .. }
                | crate::view::ViewKind::Padding { animation, .. } => animation.clone(),
                _ => None,
            };
            let hover_action = match &node.kind {
                crate::view::ViewKind::HoverAction {
                    enter_action_id,
                    exit_action_id,
                    exit_delay_ms,
                    hover_group_id,
                } => Some(HoverActionMeasurement {
                    enter_action_id: enter_action_id.clone(),
                    exit_action_id: exit_action_id.clone(),
                    exit_delay_ms: *exit_delay_ms,
                    group_id: hover_group_id.clone(),
                }),
                _ => None,
            };
            let adaptive_grid = geometry.and_then(|geometry| {
                let (min_item_width, max_item_width, max_columns, spacing, item_count) =
                    match &node.kind {
                        crate::view::ViewKind::AdaptiveGrid {
                            min_item_width,
                            max_item_width,
                            max_columns,
                            spacing,
                        } => (
                            *min_item_width,
                            *max_item_width,
                            *max_columns,
                            *spacing,
                            node.children
                                .iter()
                                .map(|child| {
                                    if matches!(child.kind, crate::view::ViewKind::ForEach) {
                                        child.children.len()
                                    } else {
                                        1
                                    }
                                })
                                .sum(),
                        ),
                        crate::view::ViewKind::VirtualList {
                            grid: Some(spec),
                            total_count,
                            ..
                        } => (
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            *total_count,
                        ),
                        _ => return None,
                    };
                crate::layout::AdaptiveGridMetrics::resolve(
                    geometry.bounds[2],
                    min_item_width,
                    max_item_width,
                    max_columns,
                    spacing,
                    item_count,
                )
                .map(|metrics| AdaptiveGridMeasurement {
                    available_width: geometry.bounds[2],
                    columns: metrics.columns,
                    item_width: metrics.item_width,
                    used_width: metrics.used_width,
                    trailing_space: metrics.trailing_space,
                    exceeds_available_width: metrics.exceeds_available_width,
                })
            });
            output.push(HeadlessNodeMeasurement {
                id: node.id,
                identity: node.identity.clone(),
                kind,
                label: context
                    .painted
                    .get(&node.id)
                    .map(|(_, label)| label.clone()),
                accessibility_name: node
                    .accessibility
                    .as_ref()
                    .and_then(|properties| properties.name.clone()),
                geometry,
                visual_bounds: context.visual_bounds.get(&node.id).copied(),
                animation,
                animation_progress,
                hover_action,
                adaptive_grid,
            });
            let next_bounds = geometry.map(|metrics| metrics.bounds);
            let next_alignment_reference = if is_alignment_container(&node.kind) {
                next_bounds.or(alignment_reference_bounds)
            } else {
                alignment_reference_bounds
            };
            for child in &node.children {
                visit(
                    child,
                    context,
                    animation_progress,
                    next_bounds,
                    next_alignment_reference,
                    output,
                )?;
            }
            Ok(())
        }
        fn measure_text(
            renderer: &mut WidgetRenderer,
            node: &crate::view::ViewNode,
            painted: &std::collections::HashMap<ViewId, ([f32; 4], String)>,
            output: &mut Vec<TextRasterMeasurement>,
        ) {
            if let Some((bounds, _)) = painted.get(&node.id)
                && let Some(diagnostic) = renderer.diagnose_text_raster(node, *bounds)
            {
                output.push(TextRasterMeasurement {
                    node: node.id,
                    raster_size: diagnostic.raster_size,
                    ink_pixels: diagnostic.ink_pixels,
                    clipped_pixels: diagnostic.clipped_pixels,
                    clipped_bounds_px: diagnostic.clipped_bounds_px,
                    ink_centroid_px: diagnostic.ink_centroid_px,
                    ink_center_delta_px: diagnostic.ink_center_delta_px,
                    parent_center_delta_px: None,
                });
            }
            for child in &node.children {
                measure_text(renderer, child, painted, output);
            }
        }
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let painted = self
            .renderer
            .measured_paint_nodes()
            .into_iter()
            .map(|(id, bounds, label)| (id, (bounds, label)))
            .collect();
        let visual_bounds = self.renderer.measured_visual_bounds().into_iter().collect();
        let paint_clips = self
            .renderer
            .accessibility_clip_diagnostics()
            .into_iter()
            .map(|(node, bounds, visible_bounds)| PaintClip {
                node,
                bounds,
                visible_bounds,
            })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        let mut nodes = Vec::new();
        let animation_now = self.renderer.animation_now();
        let context = VisitContext {
            painted: &painted,
            visual_bounds: &visual_bounds,
            renderer: &self.renderer,
            now: animation_now,
        };
        visit(&self.tree.root, &context, None, None, None, &mut nodes)?;
        let mut text_rasters = Vec::new();
        measure_text(
            &mut self.renderer,
            &self.tree.root,
            &painted,
            &mut text_rasters,
        );
        for raster in &mut text_rasters {
            let Some(geometry) = nodes
                .iter()
                .find(|node| node.id == raster.node)
                .and_then(|node| node.geometry)
            else {
                continue;
            };
            let (Some(centroid), Some(parent)) = (raster.ink_centroid_px, geometry.parent_bounds)
            else {
                continue;
            };
            let logical_center = [
                geometry.bounds[0] + centroid[0] / self.scale_factor,
                geometry.bounds[1] + centroid[1] / self.scale_factor,
            ];
            raster.parent_center_delta_px = Some([
                (logical_center[0] - (parent[0] + parent[2] * 0.5)) * self.scale_factor,
                (logical_center[1] - (parent[1] + parent[3] * 0.5)) * self.scale_factor,
            ]);
        }
        let overflows = self.layout_overflows();
        Ok(HeadlessMeasurementReport {
            viewport: [self.viewport.width, self.viewport.height],
            scale_factor: self.scale_factor,
            nodes,
            overflows,
            paint_clips,
            text_rasters,
        })
    }

    /// Measure the contrast-weighted pixel center of a node and its painted
    /// descendants using the production renderer's offscreen snapshot. Unlike
    /// layout bounds or glyph-only diagnostics, this includes visible icon and
    /// surface pixels in the node's subtree. The analysis region includes
    /// presentation-transformed descendants, while center offsets remain
    /// relative to the node's untransformed layout slot.
    pub fn visual_mass_metrics(
        &mut self,
        id: ViewId,
    ) -> Result<VisualMassMeasurement, UiTestError> {
        self.visual_mass_metrics_many(&[id])?
            .into_iter()
            .next()
            .ok_or_else(|| UiTestError::Layout("visual-mass target was empty".into()))
    }

    /// Measure several nodes from one offscreen render. This is useful for
    /// comparing sibling controls without paying for another GPU readback for
    /// each node.
    pub fn visual_mass_metrics_many(
        &mut self,
        ids: &[ViewId],
    ) -> Result<Vec<VisualMassMeasurement>, UiTestError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        const MAX_SNAPSHOT_PIXELS: u64 = 16_777_216;
        let width = (self.viewport.width as f32 * self.scale_factor).ceil() as u64;
        let height = (self.viewport.height as f32 * self.scale_factor).ceil() as u64;
        if width.saturating_mul(height) > MAX_SNAPSHOT_PIXELS {
            return Err(UiTestError::Render(
                "visual-mass snapshot exceeds the 16-megapixel analysis budget".into(),
            ));
        }
        let snapshot = self.capture_snapshot()?;
        let report = self.measurement_report()?;
        let background = self.app.theme().background.to_rgba8();
        let visual_bounds_by_id = report
            .nodes
            .iter()
            .filter_map(|node| node.visual_bounds.map(|bounds| (node.id, bounds)))
            .collect::<std::collections::HashMap<_, _>>();
        ids.iter()
            .map(|id| {
                let node = report
                    .nodes
                    .iter()
                    .find(|node| node.id == *id)
                    .ok_or_else(|| {
                        UiTestError::Layout(format!("view node {id:?} was not measured"))
                    })?;
                let bounds = node
                    .geometry
                    .ok_or_else(|| {
                        UiTestError::Layout(format!("view node {id:?} has no painted bounds"))
                    })?
                    .bounds;
                let node_left = (bounds[0] * self.scale_factor).floor() as i64;
                let node_top = (bounds[1] * self.scale_factor).floor() as i64;
                let node_right = ((bounds[0] + bounds[2]) * self.scale_factor).ceil() as i64;
                let node_bottom = ((bounds[1] + bounds[3]) * self.scale_factor).ceil() as i64;
                fn find_subtree(
                    node: &crate::view::ViewNode,
                    id: ViewId,
                ) -> Option<&crate::view::ViewNode> {
                    if node.id == id {
                        return Some(node);
                    }
                    node.children
                        .iter()
                        .find_map(|child| find_subtree(child, id))
                }
                fn union_visual_bounds(
                    node: &crate::view::ViewNode,
                    bounds_by_id: &std::collections::HashMap<ViewId, [f32; 4]>,
                    union: &mut Option<[f32; 4]>,
                ) {
                    if let Some(bounds) = bounds_by_id.get(&node.id).copied() {
                        *union = Some(match *union {
                            Some(current) => {
                                let left = current[0].min(bounds[0]);
                                let top = current[1].min(bounds[1]);
                                let right = (current[0] + current[2]).max(bounds[0] + bounds[2]);
                                let bottom = (current[1] + current[3]).max(bounds[1] + bounds[3]);
                                [left, top, right - left, bottom - top]
                            }
                            None => bounds,
                        });
                    }
                    for child in &node.children {
                        union_visual_bounds(child, bounds_by_id, union);
                    }
                }
                let mut analysis_bounds = None;
                if let Some(subtree) = find_subtree(&self.tree.root, *id) {
                    union_visual_bounds(subtree, &visual_bounds_by_id, &mut analysis_bounds);
                }
                let analysis_bounds = analysis_bounds.unwrap_or(bounds);
                let left = (analysis_bounds[0] * self.scale_factor).floor() as i64;
                let top = (analysis_bounds[1] * self.scale_factor).floor() as i64;
                let right =
                    ((analysis_bounds[0] + analysis_bounds[2]) * self.scale_factor).ceil() as i64;
                let bottom =
                    ((analysis_bounds[1] + analysis_bounds[3]) * self.scale_factor).ceil() as i64;
                let (centroid_px, contrast_mass, contributing_pixels) = contrast_weighted_centroid(
                    &snapshot,
                    [left, top, right, bottom],
                    [background.r, background.g, background.b, background.a],
                );
                let center_delta_px = centroid_px.map(|center| {
                    [
                        center[0] - (node_left + node_right) as f32 * 0.5,
                        center[1] - (node_top + node_bottom) as f32 * 0.5,
                    ]
                });
                let alignment_reference_bounds_px = node
                    .geometry
                    .and_then(|metrics| metrics.alignment_reference_bounds)
                    .map(|reference| {
                        let reference_left = (reference[0] * self.scale_factor).floor() as i32;
                        let reference_top = (reference[1] * self.scale_factor).floor() as i32;
                        let reference_right =
                            ((reference[0] + reference[2]) * self.scale_factor).ceil() as i32;
                        let reference_bottom =
                            ((reference[1] + reference[3]) * self.scale_factor).ceil() as i32;
                        [
                            reference_left,
                            reference_top,
                            reference_right - reference_left,
                            reference_bottom - reference_top,
                        ]
                    });
                let alignment_center_delta_px =
                    centroid_px
                        .zip(alignment_reference_bounds_px)
                        .map(|(center, reference)| {
                            [
                                center[0] - (reference[0] + reference[2]) as f32 * 0.5,
                                center[1] - (reference[1] + reference[3]) as f32 * 0.5,
                            ]
                        });
                Ok(VisualMassMeasurement {
                    node: *id,
                    bounds_px: [
                        node_left as i32,
                        node_top as i32,
                        (node_right - node_left) as i32,
                        (node_bottom - node_top) as i32,
                    ],
                    centroid_px,
                    center_delta_px,
                    alignment_reference_bounds_px,
                    alignment_center_delta_px,
                    contrast_mass,
                    contributing_pixels,
                })
            })
            .collect()
    }

    /// Find direct-child geometry that exceeds its parent's computed box.
    /// Scroll-view content is excluded because extending beyond its viewport
    /// is the intended behavior there.
    pub fn layout_overflows(&self) -> Vec<LayoutOverflow> {
        fn visit<A: App>(
            harness: &UiTestHarness<A>,
            parent: &crate::view::ViewNode,
            output: &mut Vec<LayoutOverflow>,
        ) {
            let parent_bounds = harness.layout_bounds(parent.id);
            let scroll_parent = matches!(
                parent.kind,
                crate::view::ViewKind::ScrollView { .. }
                    | crate::view::ViewKind::HorizontalScrollView { .. }
            );
            for child in &parent.children {
                if !scroll_parent
                    && let (Some(parent_bounds), Some(child_bounds)) =
                        (parent_bounds, harness.layout_bounds(child.id))
                {
                    let overflow_x = (-child_bounds[0])
                        .max(child_bounds[0] + child_bounds[2] - parent_bounds[2])
                        .max(0.0);
                    let overflow_y = (-child_bounds[1])
                        .max(child_bounds[1] + child_bounds[3] - parent_bounds[3])
                        .max(0.0);
                    let horizontal = overflow_x > 1.0;
                    let vertical = overflow_y > 1.0;
                    if horizontal || vertical {
                        output.push(LayoutOverflow {
                            parent: parent.id,
                            node: child.id,
                            horizontal,
                            vertical,
                            overflow_x,
                            overflow_y,
                        });
                    }
                }
                visit(harness, child, output);
            }
        }
        let mut output = Vec::new();
        visit(self, &self.tree.root, &mut output);
        output
    }

    /// Report nodes whose layout rectangles are cut by an active paint clip.
    /// This is separate from [`Self::layout_overflows`]: a node can fit its
    /// parent and still be clipped by a scroll viewport or another clip layer.
    /// The visible bounds are the intersection of the node rectangle and all
    /// active clip rectangles; this does not measure glyph ink or transparent
    /// pixels inside a rendered image.
    pub fn paint_clips(&mut self) -> Result<Vec<PaintClip>, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let clips = self
            .renderer
            .accessibility_clip_diagnostics()
            .into_iter()
            .map(|(node, bounds, visible_bounds)| PaintClip {
                node,
                bounds,
                visible_bounds,
            })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        Ok(clips)
    }
}
