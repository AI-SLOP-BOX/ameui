use super::*;

// --- Renderer entry points -------------------------------------------------

/// Split scene outputs around RenderPass boundaries (`LiquidGlass`, `BackdropBlur`).
#[derive(Default)]
pub struct RenderPassSplit {
    /// Backdrop scene recorded with `backdrop_skip_pass = true`.
    pub backdrop_scene: Scene,
    /// Foreground + effect scene recorded with `backdrop_skip_pass = false`.
    pub foreground_scene: Scene,
    /// Logical layout bounds for `LiquidGlass` render-pass boundaries.
    pub liquid_glass_bounds: Vec<(crate::view::NodePath, Rect)>,
    /// Number of `BackdropBlur` render-pass boundaries recorded.
    pub backdrop_blur_count: usize,
}

impl WidgetRenderer {
    /// Paint the requested effects over an already-painted view tree.
    ///
    /// Call this after [`Self::draw`] (or any other draw entry point) with a
    /// `ViewTree` whose layout is still current. Each request's target is
    /// resolved to the node's absolute layout rect, then routed by
    /// [`ViewPaintEffect::adapter`] to the matching paint adapter. Requests
    /// whose target is not mounted (or has no layout this frame) are skipped,
    /// so this is always a safe no-op for trees with no effects.
    pub fn paint_effect_overlays(
        &self,
        scene: &mut Scene,
        tree: &ViewTree,
        effects: &[NodeEffect],
    ) {
        let elapsed_ms = self.effect_elapsed_ms();
        let pointer = self.pointer_position;
        for request in effects {
            if let Some((bounds, clips, transform)) =
                self.painted_effect_media_bounds.get(&request.target)
            {
                if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
                    continue;
                }
                let (phase, pointer_uv) = match &request.effect {
                    ViewPaintEffect::BorderBeam(beam) => {
                        let p = if self.reduced_motion || beam.duration_ms == 0 {
                            0.25
                        } else {
                            (elapsed_ms / beam.duration_ms as f32).rem_euclid(1.0)
                        };
                        let uv = pointer.and_then(|(px, py)| {
                            if bounds
                                .inflate(32.0, 32.0)
                                .contains(vello::kurbo::Point::new(px, py))
                            {
                                Some([
                                    ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                    ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                                ])
                            } else {
                                None
                            }
                        });
                        (p, uv)
                    }
                    ViewPaintEffect::GpuEffect(GpuEffectKind::Shader(node)) => {
                        let uses_time = node.uniforms.iter().any(|u| {
                            matches!(
                                u.source,
                                crate::shader_effect::UniformSource::Builtin(
                                    crate::shader_effect::BuiltinUniform::Time
                                )
                            )
                        });
                        let time_secs = if uses_time && !self.reduced_motion {
                            elapsed_ms / 1000.0
                        } else {
                            0.0
                        };
                        let uv = pointer.and_then(|(px, py)| {
                            if bounds.contains(vello::kurbo::Point::new(px, py)) {
                                Some([
                                    ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                    ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                                ])
                            } else {
                                None
                            }
                        });
                        (time_secs, uv)
                    }
                    _ => (0.25, None),
                };
                for clip in clips {
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(
                        vello::peniko::Fill::NonZero,
                        clip.paint_transform,
                        &clip_rect,
                    );
                }
                if *transform == vello::kurbo::Affine::IDENTITY {
                    paint_effect_at_with_gpu(
                        scene,
                        *bounds,
                        &request.effect,
                        phase,
                        pointer_uv,
                        self.gpu_shader_hook.as_deref(),
                    );
                } else {
                    let mut sub = Scene::new();
                    paint_effect_at_with_gpu(
                        &mut sub,
                        *bounds,
                        &request.effect,
                        phase,
                        pointer_uv,
                        self.gpu_shader_hook.as_deref(),
                    );
                    scene.append(&sub, Some(*transform));
                }
                for _ in clips {
                    scene.pop_layer();
                }
                continue;
            }
            let Some(bounds) = self.effect_bounds(tree, &request.target) else {
                continue;
            };
            if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
                continue;
            }
            let (phase, pointer_uv) = match &request.effect {
                ViewPaintEffect::BorderBeam(beam) => {
                    let p = if self.reduced_motion || beam.duration_ms == 0 {
                        0.25
                    } else {
                        (elapsed_ms / beam.duration_ms as f32).rem_euclid(1.0)
                    };
                    let uv = pointer.and_then(|(px, py)| {
                        if bounds
                            .inflate(32.0, 32.0)
                            .contains(vello::kurbo::Point::new(px, py))
                        {
                            Some([
                                ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                            ])
                        } else {
                            None
                        }
                    });
                    (p, uv)
                }
                ViewPaintEffect::GpuEffect(GpuEffectKind::Shader(node)) => {
                    let uses_time = node.uniforms.iter().any(|u| {
                        matches!(
                            u.source,
                            crate::shader_effect::UniformSource::Builtin(
                                crate::shader_effect::BuiltinUniform::Time
                            )
                        )
                    });
                    let time_secs = if uses_time && !self.reduced_motion {
                        elapsed_ms / 1000.0
                    } else {
                        0.0
                    };
                    let uv = pointer.and_then(|(px, py)| {
                        if bounds.contains(vello::kurbo::Point::new(px, py)) {
                            Some([
                                ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                            ])
                        } else {
                            None
                        }
                    });
                    (time_secs, uv)
                }
                _ => (0.25, None),
            };
            paint_effect_at_with_gpu(
                scene,
                bounds,
                &request.effect,
                phase,
                pointer_uv,
                self.gpu_shader_hook.as_deref(),
            );
        }
    }

    /// Splits a frame around RenderPass boundaries (`LiquidGlass` / `BackdropBlur`)
    /// into backdrop and foreground/effect scenes, updating `render_pass_boundaries`.
    pub fn split_render_pass_scenes(
        &mut self,
        tree: &ViewTree,
        viewport: crate::app::Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
    ) -> Result<RenderPassSplit, String> {
        self.invalidate_paint_cache();
        let mut backdrop_scene = Scene::new();
        self.set_backdrop_skip_pass(true);
        let backdrop_res = self.draw(
            &mut backdrop_scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
        );
        self.set_backdrop_skip_pass(false);
        backdrop_res?;

        let backdrop_blur_count = self.take_backdrop_blur_bounds().len();
        let liquid_glass_bounds = self.collect_liquid_glass_bounds(tree);
        let boundary_count = liquid_glass_bounds.len() + backdrop_blur_count;

        self.invalidate_paint_cache();
        let mut foreground_scene = Scene::new();
        self.draw(
            &mut foreground_scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
        )?;
        self.repaint_boundary_stats.render_pass_boundaries = boundary_count;

        Ok(RenderPassSplit {
            backdrop_scene,
            foreground_scene,
            liquid_glass_bounds,
            backdrop_blur_count,
        })
    }

    /// Store cropped RGBA8 live backdrop captures for `PaintEffectSpec::LiquidGlass`.
    pub(crate) fn set_liquid_glass_backdrops(
        &mut self,
        backdrops: std::collections::HashMap<crate::view::NodePath, (Vec<u8>, u32, u32)>,
    ) {
        self.liquid_glass_backdrops = backdrops;
    }

    /// Collect target node paths and logical layout rects for all
    /// `PaintEffectSpec::LiquidGlass` nodes in `tree`.
    pub(crate) fn collect_liquid_glass_bounds(
        &self,
        tree: &ViewTree,
    ) -> Vec<(crate::view::NodePath, Rect)> {
        let mut out = Vec::new();
        for effect in collect_declarative_effects(tree) {
            if matches!(effect.effect, ViewPaintEffect::LiquidGlass(_))
                && let Some(bounds) = self
                    .painted_effect_media_bounds
                    .get(&effect.target)
                    .map(|(rect, _, _)| *rect)
                    .or_else(|| self.effect_bounds(tree, &effect.target))
                && bounds.width() > 0.0
                && bounds.height() > 0.0
            {
                out.push((effect.target, bounds));
            }
        }
        out
    }

    fn effect_elapsed_ms(&self) -> f32 {
        static EFFECT_EPOCH: std::sync::OnceLock<crate::wasm_time::Instant> =
            std::sync::OnceLock::new();
        let epoch = *EFFECT_EPOCH.get_or_init(crate::wasm_time::Instant::now);
        self.animation_now()
            .saturating_duration_since(epoch)
            .as_secs_f32()
            * 1000.0
    }

    /// Paint background-layer declarative effects (`Aurora`, `LiquidGlass`)
    /// behind their child subtree so foreground text and controls remain crisp.
    pub(crate) fn paint_declarative_effect_background(
        &mut self,
        scene: &mut Scene,
        target: &crate::view::NodePath,
        spec: &crate::view::PaintEffectSpec,
        bounds: Rect,
    ) {
        if self.backdrop_skip_pass
            || bounds.width() <= 0.0
            || bounds.height() <= 0.0
            || !bounds.width().is_finite()
            || !bounds.height().is_finite()
        {
            return;
        }
        let now = self.animation_now();
        let pointer = self.pointer_position;
        match spec.to_view_paint_effect() {
            ViewPaintEffect::LiquidGlass(mut glass_spec) => {
                if let Some((pixels, w, h)) = self.liquid_glass_backdrops.get(target) {
                    glass_spec.backdrop = pixels.clone();
                    glass_spec.width = *w;
                    glass_spec.height = *h;
                }
                let mut target_swell = 0.0_f32;
                if let Some((px, py)) = pointer {
                    let near = bounds.inflate(48.0, 48.0);
                    if near.contains(vello::kurbo::Point::new(px, py)) {
                        let cx = (bounds.x0 + bounds.x1) * 0.5;
                        let cy = (bounds.y0 + bounds.y1) * 0.5;
                        let dx = (px - cx) as f32;
                        let dy = (py - cy) as f32;
                        let len = (dx * dx + dy * dy).sqrt();
                        if len > 1e-3 {
                            glass_spec.light_dir = Some([dx / len, dy / len]);
                        }
                        if bounds.contains(vello::kurbo::Point::new(px, py)) {
                            target_swell = 0.45;
                        } else {
                            target_swell = 0.15;
                        }
                    }
                }
                let (spring, last_step) = self
                    .glass_swell_springs
                    .entry(target.clone())
                    .or_insert_with(|| (crate::liquid_glass::GlassLensSpring::default(), now));
                if self.reduced_motion {
                    spring.value = target_swell;
                    spring.velocity = 0.0;
                    spring.target = target_swell;
                    *last_step = now;
                } else {
                    spring.target = target_swell;
                    let dt = now
                        .saturating_duration_since(*last_step)
                        .as_secs_f32()
                        .clamp(1.0 / 120.0, 0.05);
                    *last_step = now;
                    if !spring.is_settled() {
                        spring.step(dt);
                        self.followup_redraw_requested = true;
                    }
                }
                glass_spec.swell = (glass_spec.swell + spring.value.max(0.0)).clamp(0.0, 1.5);
                glass_paint::paint_glass(scene, &glass_spec, bounds);
            }
            ViewPaintEffect::Aurora(aurora) => {
                let elapsed_ms = self.effect_elapsed_ms();
                let phase = if self.reduced_motion || aurora.duration_ms == 0 {
                    0.25
                } else {
                    self.active_time_animations.set(true);
                    self.followup_redraw_requested = true;
                    (elapsed_ms / aurora.duration_ms as f32).rem_euclid(1.0)
                };
                let pointer_uv = pointer.and_then(|(px, py)| {
                    if bounds
                        .inflate(64.0, 64.0)
                        .contains(vello::kurbo::Point::new(px, py))
                    {
                        Some([
                            ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                            ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                        ])
                    } else {
                        None
                    }
                });
                paint_aurora(scene, bounds, aurora, phase, pointer_uv);
            }
            _ => {}
        }
    }

    /// Paint overlay `ViewKind::PaintEffect` declarations (`BorderBeam`,
    /// `PathMorph`, `ShapeEffects`, `GpuEffect`) on top of an already-painted
    /// view tree. Background effects (`Aurora`, `LiquidGlass`) paint before
    /// their children in `paint_node_uncached`.
    pub fn set_gpu_shader_hook(
        &mut self,
        hook: Option<std::sync::Arc<crate::core::shader_effect_gpu::GpuShaderHook>>,
    ) {
        self.gpu_shader_hook = hook;
    }

    pub fn has_gpu_shader_hook(&self) -> bool {
        self.gpu_shader_hook.is_some()
    }

    pub fn paint_declarative_effects(&mut self, scene: &mut Scene, tree: &ViewTree) {
        if self.backdrop_skip_pass {
            return;
        }
        let effects = collect_declarative_effects(tree);
        self.paint_declarative_effects_slice(scene, tree, &effects);
    }

    pub(crate) fn paint_declarative_effects_slice(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        effects: &[NodeEffect],
    ) {
        if self.backdrop_skip_pass {
            return;
        }
        if effects.is_empty() {
            self.glass_swell_springs.clear();
            return;
        }
        let elapsed_ms = self.effect_elapsed_ms();
        let pointer = self.pointer_position;
        let live_glass: std::collections::HashSet<_> = effects
            .iter()
            .filter(|request| matches!(request.effect, ViewPaintEffect::LiquidGlass(_)))
            .map(|request| request.target.clone())
            .collect();
        self.glass_swell_springs
            .retain(|path, _| live_glass.contains(path));

        for request in effects {
            if matches!(
                request.effect,
                ViewPaintEffect::LiquidGlass(_) | ViewPaintEffect::Aurora(_)
            ) {
                continue;
            }
            let entry = self
                .painted_effect_media_bounds
                .get(&request.target)
                .cloned();
            let (bounds, clips, transform) = if let Some((b, c, t)) = entry {
                (b, Some(c), t)
            } else if let Some(b) = self.effect_bounds(tree, &request.target) {
                (b, None, vello::kurbo::Affine::IDENTITY)
            } else {
                continue;
            };
            if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
                continue;
            }
            let (phase, pointer_uv) = match &request.effect {
                ViewPaintEffect::BorderBeam(beam) => {
                    let p = if self.reduced_motion || beam.duration_ms == 0 {
                        0.25
                    } else {
                        self.active_time_animations.set(true);
                        self.followup_redraw_requested = true;
                        (elapsed_ms / beam.duration_ms as f32).rem_euclid(1.0)
                    };
                    let uv = pointer.and_then(|(px, py)| {
                        if bounds
                            .inflate(32.0, 32.0)
                            .contains(vello::kurbo::Point::new(px, py))
                        {
                            Some([
                                ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                            ])
                        } else {
                            None
                        }
                    });
                    (p, uv)
                }
                ViewPaintEffect::GpuEffect(GpuEffectKind::Shader(node)) => {
                    let uses_time = node.uniforms.iter().any(|u| {
                        matches!(
                            u.source,
                            crate::shader_effect::UniformSource::Builtin(
                                crate::shader_effect::BuiltinUniform::Time
                            )
                        )
                    });
                    let time_secs = if uses_time && !self.reduced_motion {
                        self.active_time_animations.set(true);
                        self.followup_redraw_requested = true;
                        elapsed_ms / 1000.0
                    } else {
                        0.0
                    };
                    let uv = pointer.and_then(|(px, py)| {
                        if bounds.contains(vello::kurbo::Point::new(px, py)) {
                            Some([
                                ((px - bounds.x0) / bounds.width().max(1.0)) as f32,
                                ((py - bounds.y0) / bounds.height().max(1.0)) as f32,
                            ])
                        } else {
                            None
                        }
                    });
                    (time_secs, uv)
                }
                _ => (0.25, None),
            };
            if let Some(ref clips) = clips {
                for clip in clips {
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(
                        vello::peniko::Fill::NonZero,
                        clip.paint_transform,
                        &clip_rect,
                    );
                }
            }
            if transform == vello::kurbo::Affine::IDENTITY {
                paint_effect_at_with_gpu(
                    scene,
                    bounds,
                    &request.effect,
                    phase,
                    pointer_uv,
                    self.gpu_shader_hook.as_deref(),
                );
            } else {
                let mut sub = Scene::new();
                paint_effect_at_with_gpu(
                    &mut sub,
                    bounds,
                    &request.effect,
                    phase,
                    pointer_uv,
                    self.gpu_shader_hook.as_deref(),
                );
                scene.append(&sub, Some(transform));
            }
            if let Some(ref clips) = clips {
                for _ in clips {
                    scene.pop_layer();
                }
            }
        }
    }

    /// Full draw entry point that paints the view tree and then applies the
    /// requested effects on top in the same frame.
    ///
    /// The ordinary [`Self::draw`] path is untouched: when `effects` is empty
    /// this is byte-for-byte the same paint as [`Self::draw_with_assets`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_effects(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: crate::app::Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        effects: &[NodeEffect],
    ) -> Result<(), String> {
        self.draw_with_assets(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            false,
            &AssetStore::default(),
            &StateContext::default(),
        )?;
        self.paint_effect_overlays(scene, tree, effects);
        Ok(())
    }

    /// Absolute scene rect of the node with identity `target`, computed from
    /// the retained Taffy layout using the same parent-origin accumulation as
    /// `paint_node_uncached`. Returns `None` when the node is not mounted or
    /// carries no layout this frame.
    fn effect_bounds(&self, tree: &ViewTree, target: &crate::view::NodePath) -> Option<Rect> {
        let layout = &self.layout_tree;
        let shell = self.layout_shell?;
        let shell_box = layout.layout(shell).ok()?;
        let top_offset = if self.full_bleed { 0.0 } else { 28.0 };
        self.effect_bounds_walk(
            &tree.root,
            layout,
            shell_box.location.x,
            shell_box.location.y + top_offset,
            target,
        )
    }

    fn effect_bounds_walk(
        &self,
        node: &ViewNode,
        layout: &LayoutTree,
        parent_x: f32,
        parent_y: f32,
        target: &crate::view::NodePath,
    ) -> Option<Rect> {
        let layout_node = *self.layout_nodes.get(&node.id)?;
        let bounds = layout.layout(layout_node).ok()?;
        let x = parent_x + bounds.location.x;
        let y = parent_y + bounds.location.y;
        if &node.identity == target {
            return Some(Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + bounds.size.width),
                f64::from(y + bounds.size.height),
            ));
        }
        for child in &node.children {
            if let Some(rect) = self.effect_bounds_walk(child, layout, x, y, target) {
                return Some(rect);
            }
        }
        None
    }
}
