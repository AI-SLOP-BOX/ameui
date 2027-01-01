use super::*;
use crate::wasm_time::Instant;

impl<A: App> UiTestHarness<A> {
    /// Produce machine-readable geometry and clipping diagnostics without a
    /// native window or GPU. Bounds are logical viewport coordinates.
    pub fn measurement_report(&mut self) -> Result<HeadlessMeasurementReport, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let painted = self
            .renderer
            .measured_paint_nodes()
            .into_iter()
            .map(|(id, bounds, label)| (id, (bounds, label)))
            .collect::<std::collections::HashMap<_, _>>();
        let visual_bounds = self
            .renderer
            .measured_visual_bounds()
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;

        let animation_now = self.renderer.animation_now();
        struct VisitCtx<'a, A: App> {
            harness: &'a UiTestHarness<A>,
            painted: &'a std::collections::HashMap<ViewId, ([f32; 4], String)>,
            focused_text: Option<&'a str>,
            visual_bounds: &'a std::collections::HashMap<ViewId, [f32; 4]>,
            animation_now: Instant,
        }

        fn visit<A: App>(
            ctx: &VisitCtx<'_, A>,
            node: &crate::view::ViewNode,
            inherited_animation: Option<crate::view::AnimationSpec>,
            inherited_progress: Option<AnimationProgress>,
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            output: &mut Vec<HeadlessNodeMeasurement>,
        ) {
            let VisitCtx {
                harness,
                painted,
                focused_text,
                visual_bounds,
                animation_now,
            } = *ctx;
            let kind = serde_json::to_value(&node.kind)
                .ok()
                .and_then(|value| {
                    value
                        .get("type")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "unknown".to_owned());
            let animation = match &node.kind {
                crate::view::ViewKind::Scale { animation, .. }
                | crate::view::ViewKind::Opacity { animation, .. }
                | crate::view::ViewKind::SplitPane { animation, .. } => animation.clone(),
                _ => None,
            };
            let animation_progress = harness
                .renderer
                .animation_progress(&node.identity, animation_now)
                .or(inherited_progress);
            let geometry = painted.get(&node.id).map(|(bounds, _)| {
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
            let adaptive_grid = geometry.and_then(|geometry| {
                let (min_item_width, max_item_width, max_columns, spacing, item_count) =
                    match &node.kind {
                        crate::view::ViewKind::AdaptiveGrid { spec } => (
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            node.children.len(),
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
            let next_bounds = geometry.map(|metrics| metrics.bounds);
            let next_alignment_reference = if is_alignment_container(&node.kind) {
                next_bounds.or(alignment_reference_bounds)
            } else {
                alignment_reference_bounds
            };
            output.push(HeadlessNodeMeasurement {
                id: node.id,
                identity: node.identity.clone(),
                kind,
                label: painted.get(&node.id).map(|(_, label)| label.clone()),
                accessibility_name: node
                    .accessibility
                    .as_ref()
                    .and_then(|properties| properties.name.clone()),
                geometry,
                visual_bounds: visual_bounds.get(&node.id).copied(),
                animation: animation.clone().or(inherited_animation.clone()),
                animation_progress,
                adaptive_grid,
                paint_centered: crate::widgets::is_table_cell_paint_centered(
                    &harness.renderer,
                    &node.identity,
                ),
                input_text: match &node.kind {
                    crate::view::ViewKind::TextField { value, .. }
                    | crate::view::ViewKind::TextArea { value, .. } => {
                        let is_focused =
                            harness.renderer.focused_text_field_identity() == Some(&node.identity);
                        let live = if is_focused {
                            focused_text.map_or_else(|| value.clone(), str::to_owned)
                        } else {
                            value.clone()
                        };
                        (!live.is_empty()).then_some(live)
                    }
                    _ => None,
                },
                text_baseline: geometry.and_then(|geometry| {
                    crate::widgets::baseline::text_baseline_from_kind(
                        &node.kind,
                        geometry.bounds[1],
                    )
                }),
            });
            if let crate::view::ViewKind::CommandPalette {
                commands,
                placeholder,
                ..
            } = &node.kind
                && let Some(parent_geo) = geometry
            {
                let (query_label, query_rect, rows) = crate::widgets::palette_visible_layout(
                    commands,
                    placeholder.as_deref(),
                    parent_geo.bounds,
                    "",
                    0,
                    &[],
                );
                let make_geo = |bounds: [f32; 4]| {
                    let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                    let pb = parent_geo.bounds;
                    LayoutMetrics {
                        bounds,
                        center,
                        parent_bounds: Some(pb),
                        parent_center_delta: Some([
                            center[0] - (pb[0] + pb[2] * 0.5),
                            center[1] - (pb[1] + pb[3] * 0.5),
                        ]),
                        alignment_reference_bounds,
                        alignment_center_delta: alignment_reference_bounds.map(|r| {
                            [
                                center[0] - (r[0] + r[2] * 0.5),
                                center[1] - (r[1] + r[3] * 0.5),
                            ]
                        }),
                    }
                };
                output.push(HeadlessNodeMeasurement {
                    id: node.id,
                    identity: node.identity.clone(),
                    kind: "command_palette_query".to_owned(),
                    label: Some(query_label.clone()),
                    accessibility_name: Some(query_label),
                    geometry: Some(make_geo(query_rect)),
                    visual_bounds: Some(query_rect),
                    animation: animation.clone().or(inherited_animation.clone()),
                    animation_progress,
                    adaptive_grid: None,
                    paint_centered: false,
                    input_text: None,
                    text_baseline: None,
                });
                for (entry, row_rect) in rows {
                    output.push(HeadlessNodeMeasurement {
                        id: node.id,
                        identity: node.identity.clone(),
                        kind: "command_palette_item".to_owned(),
                        label: Some(entry.label.clone()),
                        accessibility_name: Some(crate::widgets::palette_command_accessible_name(
                            entry,
                        )),
                        geometry: Some(make_geo(row_rect)),
                        visual_bounds: Some(row_rect),
                        animation: animation.clone().or(inherited_animation.clone()),
                        animation_progress,
                        adaptive_grid: None,
                        paint_centered: false,
                        input_text: None,
                        text_baseline: None,
                    });
                }
            }
            for child in &node.children {
                visit(
                    ctx,
                    child,
                    animation.clone().or(inherited_animation.clone()),
                    animation_progress,
                    next_bounds,
                    next_alignment_reference,
                    output,
                );
            }
        }

        let focused_text = self.renderer.focused_text_value();
        let mut nodes = Vec::new();
        let visit_ctx = VisitCtx {
            harness: self,
            painted: &painted,
            focused_text: focused_text.as_deref(),
            visual_bounds: &visual_bounds,
            animation_now,
        };
        visit(
            &visit_ctx,
            &self.tree.root,
            None,
            None,
            None,
            None,
            &mut nodes,
        );
        let overflows = self.layout_overflows();
        let paint_clips = self.paint_clips()?;
        let scale = self.scale_factor;
        let mut text_rasters = Vec::new();
        for node in &nodes {
            if matches!(
                node.kind.as_str(),
                "command_palette_query" | "command_palette_item"
            ) {
                continue;
            }
            let Some(geometry) = node.geometry else {
                continue;
            };
            let Some((painted_bounds, _)) = painted.get(&node.id) else {
                continue;
            };
            let tree_node = find_view_node(&self.tree.root, node.id);
            let Some(tree_node) = tree_node else {
                continue;
            };
            let Some(diagnostic) = self
                .renderer
                .diagnose_text_raster(tree_node, *painted_bounds)
            else {
                continue;
            };
            let parent_center_delta_px = geometry.parent_bounds.map(|parent| {
                let logical_center = [
                    geometry.bounds[0]
                        + diagnostic
                            .ink_centroid_px
                            .map_or(geometry.bounds[2] * 0.5, |center| center[0] / scale),
                    geometry.bounds[1]
                        + diagnostic
                            .ink_centroid_px
                            .map_or(geometry.bounds[3] * 0.5, |center| center[1] / scale),
                ];
                [
                    logical_center[0] - (parent[0] + parent[2] * 0.5),
                    logical_center[1] - (parent[1] + parent[3] * 0.5),
                ]
            });
            text_rasters.push(TextRasterMeasurement {
                node: node.id,
                raster_size: diagnostic.raster_size,
                ink_pixels: diagnostic.ink_pixels,
                clipped_pixels: diagnostic.clipped_pixels,
                missing_glyphs: diagnostic.missing_glyphs,
                clipped_bounds_px: diagnostic.clipped_bounds_px,
                ink_centroid_px: diagnostic.ink_centroid_px,
                ink_center_delta_px: diagnostic.ink_center_delta_px,
                parent_center_delta_px,
            });
        }
        let layout_quality = crate::layout_quality::analyze(&nodes);
        Ok(HeadlessMeasurementReport {
            viewport: [self.viewport.width, self.viewport.height],
            scale_factor: self.scale_factor,
            nodes,
            overflows,
            paint_clips,
            text_rasters,
            layout_quality,
        })
    }

    /// Serialize the current headless layout and paint diagnostics as JSON
    /// suitable for `amec verify-dump` (REQ-670).
    pub fn dump_layout_json(&mut self) -> Result<String, UiTestError> {
        let report = self.measurement_report()?;
        serde_json::to_string_pretty(&report).map_err(|error| {
            UiTestError::Layout(format!("failed to serialize layout dump: {error}"))
        })
    }
}
