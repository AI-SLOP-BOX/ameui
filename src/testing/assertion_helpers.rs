use super::*;

impl<A: App> UiTestHarness<A> {
    /// Render headless frames with an alpha-zero canvas (REQ-559 `record
    /// --transparent`). Cached snapshots from earlier opaque frames are
    /// invalidated so a later toggle takes effect immediately.
    pub fn set_transparent_background(&mut self, transparent: bool) {
        if self.transparent_background != transparent {
            self.transparent_background = transparent;
            self.snapshot_cache = None;
        }
    }

    /// Render the current view offscreen and return its physical-pixel RGBA
    /// snapshot. Requires a wgpu adapter; used by visual regression suites.
    pub fn capture_snapshot(&mut self) -> Result<image::RgbaImage, UiTestError> {
        let assets = self.app.asset_store();
        self.capture_snapshot_with_assets(&assets)
    }

    /// Capture a view using a caller-provided asset store (for app fixtures
    /// that include images, SVGs, or custom fonts).
    pub fn capture_snapshot_with_assets(
        &mut self,
        assets: &AssetStore,
    ) -> Result<image::RgbaImage, UiTestError> {
        use crate::core::engine::Engine;
        use vello::util::RenderContext;

        if let Some(cache) = &self.snapshot_cache
            && cache.viewport == self.viewport
            && cache.scale_factor == self.scale_factor
        {
            self.snapshot_cache_hits = self.snapshot_cache_hits.saturating_add(1);
            return Ok(cache.image.clone());
        }
        self.snapshot_cache = None;
        self.rebuild()?;
        self.renderer
            .set_max_content_width(self.app.content_max_width());

        let width = (self.viewport.width as f32 * self.scale_factor).ceil() as u32;
        let height = (self.viewport.height as f32 * self.scale_factor).ceil() as u32;
        if width == 0 || height == 0 {
            return Err(UiTestError::Render(
                "snapshot dimensions must be positive".into(),
            ));
        }
        let theme = self.visible_theme();
        // GPU canvas textures register in the engine at record time; build
        // the engine before recording so the App's draw_canvas can upload
        // into the same engine the snapshot will be rendered with. Mirrors
        // the native window's RuntimeCanvasDispatch path.
        let mut context = RenderContext::new();
        let device_id = pollster::block_on(context.device(None))
            .ok_or_else(|| UiTestError::Render("no wgpu adapter found".into()))?;
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        // Same GPU decoration path the native window installs, so headless
        // real-pixel frames exercise the production paint path too.
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        self.renderer
            .set_gpu_text_decoration(Some(std::sync::Arc::new(
                crate::core::text_decoration_gpu::GpuDecorationHook::new(device, queue),
            )));
        let mut engine =
            Engine::new(device).map_err(|error| UiTestError::Render(error.to_string()))?;
        let mut scene = vello::Scene::new();
        let mut record_ms = 0.0f64;
        {
            let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                self.scale_factor
            } else {
                1.0
            };
            // Backdrop-blur capture pass (REQ-273): like the native path,
            // paint behind the frosted panels first, render the scratch
            // scene offscreen, and register blurred panel images for the
            // real paint pass to composite. Runs before the main dispatch so
            // its borrows do not overlap the real paint pass below.
            let has_blur = crate::widgets::tree_contains_backdrop_blur(&self.tree);
            if has_blur {
                // Force a full capture paint; the unchanged-frame fast path
                // replays the cached scene and records no backdrop bounds.
                self.renderer.invalidate_paint_cache();
                let mut scratch = vello::Scene::new();
                self.renderer.set_backdrop_skip_pass(true);
                let mut capture_record_ms = 0.0;
                let capture_result = {
                    let mut canvas_capture = crate::app::CanvasContext::new(
                        device,
                        queue,
                        &mut engine,
                        &theme,
                        &self.app.font_data(),
                    );
                    let mut dispatch = crate::core::window::RuntimeCanvasDispatch {
                        app: &mut self.app,
                        context: &mut canvas_capture,
                        viewport: self.viewport,
                        tree: &self.tree,
                        record_ms: &mut capture_record_ms,
                    };
                    self.renderer.draw_with_assets_and_canvas(
                        &mut scratch,
                        &self.tree,
                        self.viewport,
                        &mut self.state,
                        &theme,
                        scale,
                        false,
                        assets,
                        &self.state_context,
                        &mut dispatch,
                    )
                };
                self.renderer.set_backdrop_skip_pass(false);
                let blur_bounds = self.renderer.take_backdrop_blur_bounds();
                if capture_result.is_ok() && !blur_bounds.is_empty() {
                    let mut physical = vello::Scene::new();
                    physical.append(&scratch, Some(vello::kurbo::Affine::scale(scale as f64)));
                    let physical_w = (self.viewport.width as f32 * scale).ceil().max(1.0) as u32;
                    let physical_h = (self.viewport.height as f32 * scale).ceil().max(1.0) as u32;
                    if let Ok(image) = crate::widgets::render_scene_offscreen(
                        device,
                        queue,
                        &mut engine,
                        &physical,
                        physical_w,
                        physical_h,
                        theme.background,
                    ) {
                        let images = crate::widgets::backdrop_blur::blur_panel_regions(
                            image.as_raw(),
                            physical_w,
                            physical_h,
                            &blur_bounds,
                            scale,
                        );
                        self.renderer.set_backdrop_blur_images(images);
                    }
                }
                // The scratch capture populated the cache without blur
                // panels; the composite pass must repaint, not replay.
                self.renderer.invalidate_paint_cache();
            }
            let mut canvas_context = crate::app::CanvasContext::new(
                device,
                queue,
                &mut engine,
                &theme,
                &self.app.font_data(),
            );
            let mut dispatch = crate::core::window::RuntimeCanvasDispatch {
                app: &mut self.app,
                context: &mut canvas_context,
                viewport: self.viewport,
                tree: &self.tree,
                record_ms: &mut record_ms,
            };
            self.renderer
                .draw_with_assets_and_canvas(
                    &mut scene,
                    &self.tree,
                    self.viewport,
                    &mut self.state,
                    &theme,
                    scale,
                    false,
                    assets,
                    &self.state_context,
                    &mut dispatch,
                )
                .map_err(UiTestError::Layout)?;
        }
        // The native window runtime records widgets in logical coordinates,
        // then scales the complete scene to physical pixels before Vello
        // renders it. Keep headless screenshots on the same path so geometry
        // probes and pixel analysis agree at HiDPI scale factors.
        let mut physical_scene = vello::Scene::new();
        physical_scene.append(
            &scene,
            Some(vello::kurbo::Affine::scale(f64::from(self.scale_factor))),
        );

        let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
            label: Some("Ame UI visual regression snapshot"),
            size: vello::wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba8Unorm,
            usage: vello::wgpu::TextureUsages::STORAGE_BINDING
                | vello::wgpu::TextureUsages::RENDER_ATTACHMENT
                | vello::wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
        engine
            .render_to_texture(
                device,
                queue,
                &physical_scene,
                &view,
                width,
                height,
                if self.transparent_background {
                    vello::peniko::Color::TRANSPARENT
                } else {
                    self.app.theme().background
                },
            )
            .map_err(|error| UiTestError::Render(error.to_string()))?;
        let image = read_snapshot_texture(device, queue, &texture, width, height)?;
        self.snapshot_renders = self.snapshot_renders.saturating_add(1);
        self.snapshot_cache = Some(SnapshotCacheEntry {
            image: image.clone(),
            viewport: self.viewport,
            scale_factor: self.scale_factor,
        });
        Ok(image)
    }

    /// Measure the contrast-weighted pixel center of a node and its painted
    /// descendants using the production renderer's offscreen snapshot.
    pub fn visual_mass_metrics(
        &mut self,
        id: ViewId,
    ) -> Result<VisualMassMeasurement, UiTestError> {
        self.visual_mass_metrics_many(&[id])?
            .into_iter()
            .next()
            .ok_or_else(|| UiTestError::Layout("visual-mass target was empty".into()))
    }

    /// Measure several nodes from one offscreen render.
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
                    background.to_u8_array(),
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
}
