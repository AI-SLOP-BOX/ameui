//! REQ-364 / REQ-432 / REQ-552 / REQ-562 — live-pipeline dispatch for the
//! headless paint adapters.
//!
//! The four adapters (`glass_paint`, `gpu_effect_paint`, `shape_effects_paint`,
//! `path_morph_paint`) already turn pure declarations into Vello scene ops, but
//! until this module they were only reachable from their own tests and the
//! offscreen measurement pins. This module is declared from `draw_pipeline`
//! and gives them a single renderer-facing entry point that runs on a real,
//! already-laid-out `ViewTree`.
//!
//! Design notes:
//! - [`ViewPaintEffect`] is the payload a host attaches to a node identity.
//!   It deliberately reuses the adapters' own spec types rather than inventing
//!   a parallel declaration model.
//! - [`ViewPaintEffect::adapter`] is a *pure* "which adapter would run" helper.
//!   It is the pin surface for headless tests: no GPU, no scene, no GUI needed.
//! - [`paint_effect`] is the single dispatch function that actually calls the
//!   adapters. The bounds-gated adapters (glass, GPU effect) and malformed
//!   paths fail closed to a no-op; path-morph / shape-effects paint from their
//!   own scene-space specs, so the caller skips zero-size targets.
//!
//! Declarative entry: [`collect_declarative_effects`] walks a built `ViewTree`
//! and turns every `ViewKind::PaintEffect` node into a `NodeEffect` targeted at
//! that node's structural identity. The normal draw path calls
//! [`WidgetRenderer::paint_declarative_effects`] automatically, so an `.ame`
//! screen paints its effects without any host code. Hosts can still attach
//! extra effects through `WidgetRenderer::draw_with_effects`.

use vello::{Scene, kurbo::Rect};

use crate::asset::AssetStore;
use crate::layout::LayoutTree;
use crate::path_morph::{PathMorph, TrimWindow};
use crate::state::{StateContext, ViewStateStore};
use crate::theme::Theme;
use crate::widgets::{
    ViewNode, ViewTree, WidgetRenderer,
    glass_paint::{self, GlassPaint},
    gpu_effect_paint::{self, GpuEffectKind},
    path_morph_paint::{self, MorphPaintStyle},
    shape_effects_paint::{self, ShapeEffects},
};

/// Which adapter a [`ViewPaintEffect`] dispatches to. This is a pure decision
/// result; the point is to pin the routing without running a renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectAdapter {
    /// `glass_paint::paint_glass` (liquid-glass refraction over a backdrop).
    Glass,
    /// `gpu_effect_paint::paint_gpu_effect` (shader / SDF / SDF liquid glass).
    GpuEffect,
    /// `shape_effects_paint::paint_shape_effects` (squircle / shadow / morph).
    ShapeEffects,
    /// `path_morph_paint::paint_path_morph` (trimmed morphed polyline).
    PathMorph,
    /// Animated sweeping border beam around a rounded rectangle.
    BorderBeam,
    /// Animated multi-blob aurora mesh background with pointer reaction.
    Aurora,
}

/// Self-contained path-morph paint request, kept separate from [`ShapeEffects`]
/// so a bare morph stroke can be attached to a node without drawing a base fill.
#[derive(Debug, Clone, PartialEq)]
pub struct PathMorphPaint {
    /// SVG path at `progress = 0`.
    pub from: String,
    /// SVG path at `progress = 1`.
    pub to: String,
    /// Morph interpolation factor in `0..=1`.
    pub progress: f32,
    /// Optional arc-length trim window; `None` draws the whole morphed path.
    pub trim: Option<TrimWindow>,
    /// Scene-space placement and stroke style.
    pub style: MorphPaintStyle,
}

impl PathMorphPaint {
    /// Build a whole-path morph with the default stroke style.
    pub fn new(from: impl Into<String>, to: impl Into<String>, progress: f32) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            progress,
            trim: None,
            style: MorphPaintStyle::default(),
        }
    }

    /// Attach a trim window (`Some(TrimWindow::full())` is equivalent to `None`).
    pub fn with_trim(mut self, trim: TrimWindow) -> Self {
        self.trim = Some(trim);
        self
    }

    /// Use a custom stroke style.
    pub fn with_style(mut self, style: MorphPaintStyle) -> Self {
        self.style = style;
        self
    }
}

/// Animated sweeping gradient border beam around a rounded rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderBeamPaint {
    pub color_from: [u8; 3],
    pub color_to: [u8; 3],
    pub duration_ms: u32,
    pub radius: f32,
    pub thickness: f32,
}

impl Default for BorderBeamPaint {
    fn default() -> Self {
        Self {
            color_from: [56, 189, 248],
            color_to: [168, 85, 247],
            duration_ms: 4_000,
            radius: 14.0,
            thickness: 2.0,
        }
    }
}

/// Animated multi-blob aurora mesh background with optional pointer attraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuroraPaint {
    pub primary: [u8; 3],
    pub secondary: [u8; 3],
    pub accent: [u8; 3],
    pub radius: f32,
    pub duration_ms: u32,
}

impl Default for AuroraPaint {
    fn default() -> Self {
        Self {
            primary: [56, 189, 248],
            secondary: [129, 140, 248],
            accent: [244, 114, 182],
            radius: 16.0,
            duration_ms: 9_000,
        }
    }
}

/// Renderer-facing effect payload attached to a node identity by the host.
#[derive(Debug, Clone)]
pub enum ViewPaintEffect {
    /// Refracted liquid glass over a recorded RGBA8 backdrop.
    LiquidGlass(GlassPaint),
    /// A lowered shader / SDF / SDF-liquid-glass declaration.
    GpuEffect(GpuEffectKind),
    /// The composed shape-effects spec (squircle, shadow, mask, morph).
    ShapeEffects(ShapeEffects),
    /// A standalone trimmed path-morph stroke.
    PathMorph(PathMorphPaint),
    /// Animated sweeping border beam.
    BorderBeam(BorderBeamPaint),
    /// Animated aurora mesh glow.
    Aurora(AuroraPaint),
}

impl ViewPaintEffect {
    /// Pure "which adapter would run" decision. Pinnable without any renderer.
    pub fn adapter(&self) -> EffectAdapter {
        match self {
            Self::LiquidGlass(_) => EffectAdapter::Glass,
            Self::GpuEffect(_) => EffectAdapter::GpuEffect,
            Self::ShapeEffects(_) => EffectAdapter::ShapeEffects,
            Self::PathMorph(_) => EffectAdapter::PathMorph,
            Self::BorderBeam(_) => EffectAdapter::BorderBeam,
            Self::Aurora(_) => EffectAdapter::Aurora,
        }
    }

    /// Short stable label for diagnostics and headless pins.
    pub fn kind_name(&self) -> &'static str {
        match self.adapter() {
            EffectAdapter::Glass => "liquid_glass",
            EffectAdapter::GpuEffect => "gpu_effect",
            EffectAdapter::ShapeEffects => "shape_effects",
            EffectAdapter::PathMorph => "path_morph",
            EffectAdapter::BorderBeam => "border_beam",
            EffectAdapter::Aurora => "aurora",
        }
    }
}

/// A single effect request: the node identity that carries it and the effect.
#[derive(Debug, Clone)]
pub struct NodeEffect {
    /// Structural identity of the node the effect is attached to.
    pub target: crate::view::NodePath,
    /// Effect to paint into that node's bounds.
    pub effect: ViewPaintEffect,
}

impl NodeEffect {
    /// Attach `effect` to `target`.
    pub fn new(target: crate::view::NodePath, effect: ViewPaintEffect) -> Self {
        Self { target, effect }
    }
}

/// Collect the paint-effect requests declared by a built view tree.
///
/// Every `ViewKind::PaintEffect` node contributes one request whose target is
/// the node's own structural identity (assigned by the builder), so the draw
/// path can resolve it to the node's absolute layout rect. The walk is pure:
/// no scene, renderer or GPU is involved.
pub fn collect_declarative_effects(tree: &crate::view::ViewTree) -> Vec<NodeEffect> {
    fn walk(node: &ViewNode, effects: &mut Vec<NodeEffect>) {
        if let crate::view::ViewKind::PaintEffect { spec } = &node.kind {
            effects.push(NodeEffect::new(
                node.identity.clone(),
                spec.to_view_paint_effect(),
            ));
        }
        for child in &node.children {
            walk(child, effects);
        }
    }
    let mut effects = Vec::new();
    walk(&tree.root, &mut effects);
    effects
}

/// Pure adapter decisions for the declarative effects of a built tree, in
/// document order. Pinnable without any renderer, scene or GUI.
pub fn declarative_effect_adapters(tree: &crate::view::ViewTree) -> Vec<EffectAdapter> {
    collect_declarative_effects(tree)
        .iter()
        .map(|request| request.effect.adapter())
        .collect()
}

/// Paint `effect` into `scene`, confined to `bounds`.
///
/// This is the *only* place the four adapters are called from the live paint
/// path. Each adapter keeps its own fail-closed behaviour, so a malformed spec
/// or an empty / non-finite rect emits no scene operations at all.
pub fn paint_effect(scene: &mut Scene, bounds: Rect, effect: &ViewPaintEffect) {
    paint_effect_at(scene, bounds, effect, 0.25, None);
}

fn paint_border_beam(
    scene: &mut Scene,
    bounds: Rect,
    spec: BorderBeamPaint,
    phase: f32,
    hovered: bool,
) {
    if bounds.width() <= 0.0
        || bounds.height() <= 0.0
        || !bounds.width().is_finite()
        || !bounds.height().is_finite()
    {
        return;
    }
    let max_r = (bounds.width().min(bounds.height()) * 0.5) as f32;
    let r = f64::from(spec.radius.clamp(0.0, max_r));
    let rect = vello::kurbo::RoundedRect::from_rect(bounds, r);
    let thickness = f64::from(spec.thickness.clamp(0.5, 16.0));

    // Subtle glass-like base hairline border.
    scene.stroke(
        &vello::kurbo::Stroke::new((thickness * 0.5).max(0.75)),
        vello::kurbo::Affine::IDENTITY,
        vello::peniko::Color::from_rgba8(255, 255, 255, if hovered { 54 } else { 34 }),
        None,
        &rect,
    );

    let cx = (bounds.x0 + bounds.x1) * 0.5;
    let cy = (bounds.y0 + bounds.y1) * 0.5;
    let start_angle = phase.rem_euclid(1.0) * std::f32::consts::TAU;
    let end_angle = start_angle + std::f32::consts::TAU;
    let [r0, g0, b0] = spec.color_from;
    let [r1, g1, b1] = spec.color_to;
    let (g0_a, g1_a) = if hovered {
        (132u8, 118u8)
    } else {
        (80u8, 72u8)
    };

    let glow = vello::peniko::Gradient::new_sweep((cx, cy), start_angle, end_angle).with_stops([
        (0.0, vello::peniko::Color::from_rgba8(r0, g0, b0, 0)),
        (0.14, vello::peniko::Color::from_rgba8(r0, g0, b0, g0_a)),
        (0.30, vello::peniko::Color::from_rgba8(r1, g1, b1, g1_a)),
        (0.45, vello::peniko::Color::from_rgba8(r1, g1, b1, 0)),
        (1.0, vello::peniko::Color::from_rgba8(r1, g1, b1, 0)),
    ]);
    scene.stroke(
        &vello::kurbo::Stroke::new(thickness * 2.4),
        vello::kurbo::Affine::IDENTITY,
        &glow,
        None,
        &rect,
    );

    let core = vello::peniko::Gradient::new_sweep((cx, cy), start_angle, end_angle).with_stops([
        (0.0, vello::peniko::Color::from_rgba8(r0, g0, b0, 0)),
        (0.12, vello::peniko::Color::from_rgba8(r0, g0, b0, 245)),
        (0.28, vello::peniko::Color::from_rgba8(r1, g1, b1, 245)),
        (0.40, vello::peniko::Color::from_rgba8(r1, g1, b1, 0)),
        (1.0, vello::peniko::Color::from_rgba8(r1, g1, b1, 0)),
    ]);
    scene.stroke(
        &vello::kurbo::Stroke::new(thickness),
        vello::kurbo::Affine::IDENTITY,
        &core,
        None,
        &rect,
    );
}

fn paint_aurora(
    scene: &mut Scene,
    bounds: Rect,
    spec: AuroraPaint,
    phase: f32,
    pointer_uv: Option<[f32; 2]>,
) {
    if bounds.width() <= 0.0
        || bounds.height() <= 0.0
        || !bounds.width().is_finite()
        || !bounds.height().is_finite()
    {
        return;
    }
    let max_r = (bounds.width().min(bounds.height()) * 0.5) as f32;
    let r = f64::from(spec.radius.clamp(0.0, max_r));
    let clip_rect = vello::kurbo::RoundedRect::from_rect(bounds, r);
    scene.push_clip_layer(
        vello::peniko::Fill::NonZero,
        vello::kurbo::Affine::IDENTITY,
        &clip_rect,
    );

    let w = bounds.width() as f32;
    let h = bounds.height() as f32;
    let theta = phase.rem_euclid(1.0) * std::f32::consts::TAU;
    let base_radius = w.max(h) * 0.65;

    let blobs = [
        (
            spec.primary,
            0.28 + 0.16 * theta.cos(),
            0.30 + 0.14 * theta.sin(),
            96u8,
        ),
        (
            spec.secondary,
            0.72 + 0.16 * (theta + 2.1).cos(),
            0.66 + 0.15 * (theta + 1.4).sin(),
            88u8,
        ),
        {
            let mut ax = 0.50 + 0.18 * (theta * 1.5 + 4.2).sin();
            let mut ay = 0.45 + 0.16 * (theta * 1.3 + 2.9).cos();
            if let Some([pu, pv]) = pointer_uv {
                ax = ax * 0.65 + pu.clamp(0.0, 1.0) * 0.35;
                ay = ay * 0.65 + pv.clamp(0.0, 1.0) * 0.35;
            }
            (spec.accent, ax, ay, 84u8)
        },
    ];

    for (rgb, u, v, alpha) in blobs {
        let bx = bounds.x0 as f32 + w * u;
        let by = bounds.y0 as f32 + h * v;
        let grad = vello::peniko::Gradient::new_radial((bx, by), base_radius).with_stops([
            (
                0.0,
                vello::peniko::Color::from_rgba8(rgb[0], rgb[1], rgb[2], alpha),
            ),
            (
                0.55,
                vello::peniko::Color::from_rgba8(rgb[0], rgb[1], rgb[2], alpha / 3),
            ),
            (
                1.0,
                vello::peniko::Color::from_rgba8(rgb[0], rgb[1], rgb[2], 0),
            ),
        ]);
        scene.fill(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            &grad,
            None,
            &clip_rect,
        );
    }
    scene.pop_layer();
    scene.stroke(
        &vello::kurbo::Stroke::new(1.0),
        vello::kurbo::Affine::IDENTITY,
        vello::peniko::Color::from_rgba8(255, 255, 255, 28),
        None,
        &clip_rect,
    );
}

fn paint_effect_at(
    scene: &mut Scene,
    bounds: Rect,
    effect: &ViewPaintEffect,
    phase: f32,
    pointer_uv: Option<[f32; 2]>,
) {
    paint_effect_at_with_gpu(scene, bounds, effect, phase, pointer_uv, None);
}

fn paint_effect_at_with_gpu(
    scene: &mut Scene,
    bounds: Rect,
    effect: &ViewPaintEffect,
    phase: f32,
    pointer_uv: Option<[f32; 2]>,
    gpu_shader: Option<&crate::core::shader_effect_gpu::GpuShaderHook>,
) {
    match effect {
        ViewPaintEffect::LiquidGlass(spec) => glass_paint::paint_glass(scene, spec, bounds),
        ViewPaintEffect::GpuEffect(kind) => gpu_effect_paint::paint_gpu_effect_with_gpu(
            scene,
            kind,
            bounds,
            gpu_shader,
            phase,
            pointer_uv.unwrap_or([0.5, 0.5]),
        ),
        ViewPaintEffect::ShapeEffects(spec) => {
            shape_effects_paint::paint_shape_effects(scene, bounds, spec)
        }
        ViewPaintEffect::PathMorph(spec) => {
            if let Ok(morph) = PathMorph::new(&spec.from, &spec.to, spec.progress) {
                let mut style = spec.style;
                style.origin = (bounds.x0, bounds.y0);
                path_morph_paint::paint_path_morph(scene, &morph, spec.trim.as_ref(), &style);
            }
        }
        ViewPaintEffect::BorderBeam(spec) => {
            paint_border_beam(scene, bounds, *spec, phase, pointer_uv.is_some())
        }
        ViewPaintEffect::Aurora(spec) => paint_aurora(scene, bounds, *spec, phase, pointer_uv),
    }
}

/// Crop physical RGBA8 backdrop sub-rectangles for each `LiquidGlass` node.
pub(crate) fn crop_liquid_glass_backdrops(
    raw: &[u8],
    full_w: u32,
    full_h: u32,
    regions: &[(crate::view::NodePath, Rect)],
    scale: f32,
) -> std::collections::HashMap<crate::view::NodePath, (Vec<u8>, u32, u32)> {
    let mut out = std::collections::HashMap::new();
    let needed = (full_w as usize)
        .saturating_mul(full_h as usize)
        .saturating_mul(4);
    if full_w == 0 || full_h == 0 || raw.len() < needed || !scale.is_finite() || scale <= 0.0 {
        return out;
    }
    let s = f64::from(scale);
    for (path, rect) in regions {
        let x0 = (rect.x0 * s).floor().max(0.0) as u32;
        let y0 = (rect.y0 * s).floor().max(0.0) as u32;
        let x1 = ((rect.x1 * s).ceil() as u32).min(full_w);
        let y1 = ((rect.y1 * s).ceil() as u32).min(full_h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let rw = x1 - x0;
        let rh = y1 - y0;
        let mut buf = vec![0u8; (rw as usize) * (rh as usize) * 4];
        for row in 0..rh {
            let src = ((y0 + row) as usize * full_w as usize + x0 as usize) * 4;
            let dst = (row as usize * rw as usize) * 4;
            let len = rw as usize * 4;
            buf[dst..dst + len].copy_from_slice(&raw[src..src + len]);
        }
        out.insert(path.clone(), (buf, rw, rh));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::{SdfExpr, SdfShape};

    fn stripes(width: u32, height: u32) -> Vec<u8> {
        let mut px = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                px[idx] = if (x / 4) % 2 == 0 { 230 } else { 40 };
                px[idx + 1] = (255 * y / height.max(1)) as u8;
                px[idx + 2] = 90;
                px[idx + 3] = 255;
            }
        }
        px
    }

    fn glass() -> ViewPaintEffect {
        ViewPaintEffect::LiquidGlass(GlassPaint::new(stripes(32, 32), 32, 32))
    }

    fn gpu() -> ViewPaintEffect {
        ViewPaintEffect::GpuEffect(GpuEffectKind::from_sdf_expr(&SdfExpr::shape(
            SdfShape::circle(0.0, 0.0, 0.6),
        )))
    }

    fn shape() -> ViewPaintEffect {
        ViewPaintEffect::ShapeEffects(ShapeEffects::default())
    }

    fn morph() -> ViewPaintEffect {
        ViewPaintEffect::PathMorph(PathMorphPaint::new(
            "M 0 0 L 24 0",
            "M 0 0 L 48 0 L 48 48",
            0.5,
        ))
    }

    /// PIN: the pure decision helper discriminates all four adapters and does
    /// not depend on scene state, bounds or any renderer.
    #[test]
    fn adapter_decision_is_pure_and_discriminating() {
        assert_eq!(glass().adapter(), EffectAdapter::Glass);
        assert_eq!(gpu().adapter(), EffectAdapter::GpuEffect);
        assert_eq!(shape().adapter(), EffectAdapter::ShapeEffects);
        assert_eq!(morph().adapter(), EffectAdapter::PathMorph);
        assert_eq!(glass().kind_name(), "liquid_glass");
        assert_eq!(morph().kind_name(), "path_morph");
    }

    /// PIN: `paint_effect` really calls each adapter — an effect drawn into a
    /// fresh scene adds at least one recorded draw operation.
    #[test]
    fn paint_effect_reaches_every_adapter() {
        let bounds = Rect::new(8.0, 8.0, 72.0, 72.0);
        for effect in [glass(), gpu(), shape(), morph()] {
            let name = effect.kind_name();
            let mut scene = Scene::new();
            assert_eq!(
                scene.encoding().draw_tags.len(),
                0,
                "fresh scene for {name}"
            );
            paint_effect(&mut scene, bounds, &effect);
            assert!(
                !scene.encoding().draw_tags.is_empty(),
                "{name} emitted no scene operations"
            );
        }
    }

    /// PIN: the bounds-gated adapters (glass, GPU effect) are a genuine no-op
    /// for an empty rect, so a hidden / zero-size target never gets a texture
    /// painted into it. Path-morph and shape-effects paint in scene space from
    /// their own specs, so their bounds are advisory rather than a gate.
    #[test]
    fn invalid_bounds_are_noops_for_bounds_gated_adapters() {
        let mut scene = Scene::new();
        paint_effect(&mut scene, Rect::ZERO, &glass());
        paint_effect(&mut scene, Rect::ZERO, &gpu());
        assert_eq!(scene.encoding().draw_tags.len(), 0);
    }
}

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
        for request in effects {
            if let Some((bounds, clips, transform)) =
                self.painted_effect_media_bounds.get(&request.target)
            {
                if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
                    continue;
                }
                for clip in clips {
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(
                        vello::peniko::Fill::NonZero,
                        vello::kurbo::Affine::IDENTITY,
                        &clip_rect,
                    );
                }
                if *transform == vello::kurbo::Affine::IDENTITY {
                    paint_effect(scene, *bounds, &request.effect);
                } else {
                    let mut sub = Scene::new();
                    paint_effect(&mut sub, *bounds, &request.effect);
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
            paint_effect(scene, bounds, &request.effect);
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
        let backdrop_res = self.draw(&mut backdrop_scene, tree, viewport, states, theme, scale_factor);
        self.set_backdrop_skip_pass(false);
        backdrop_res?;

        let backdrop_blur_count = self.take_backdrop_blur_bounds().len();
        let liquid_glass_bounds = self.collect_liquid_glass_bounds(tree);
        let boundary_count = liquid_glass_bounds.len() + backdrop_blur_count;

        self.invalidate_paint_cache();
        let mut foreground_scene = Scene::new();
        self.draw(&mut foreground_scene, tree, viewport, states, theme, scale_factor)?;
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
                    let uses_time = node
                        .uniforms
                        .iter()
                        .any(|u| matches!(u.source, crate::shader_effect::UniformSource::Builtin(crate::shader_effect::BuiltinUniform::Time)));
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
                        vello::kurbo::Affine::IDENTITY,
                        &clip_rect,
                    );
                }
            }
            if transform == vello::kurbo::Affine::IDENTITY {
                paint_effect_at_with_gpu(scene, bounds, &request.effect, phase, pointer_uv, self.gpu_shader_hook.as_deref());
            } else {
                let mut sub = Scene::new();
                paint_effect_at(&mut sub, bounds, &request.effect, phase, pointer_uv);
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

#[cfg(test)]
mod effect_pipeline_tests {
    use super::*;
    use crate::view::View;
    use vello::peniko::Color;

    fn sample_tree() -> ViewTree {
        View::Card(vec![View::Text("glass and morph".to_owned())])
            .build()
            .expect("tree builds")
            .tree
    }

    fn viewport() -> crate::app::Viewport {
        crate::app::Viewport {
            width: 480,
            height: 320,
        }
    }

    fn glass_effect() -> ViewPaintEffect {
        let mut px = vec![0u8; 32 * 32 * 4];
        for (i, byte) in px.iter_mut().enumerate() {
            *byte = if i % 4 == 3 { 255 } else { (i % 256) as u8 };
        }
        ViewPaintEffect::LiquidGlass(GlassPaint::new(px, 32, 32))
    }

    fn morph_effect() -> ViewPaintEffect {
        ViewPaintEffect::PathMorph(
            PathMorphPaint::new("M 0 0 L 24 0", "M 0 0 L 48 0 L 48 48", 0.5).with_style(
                MorphPaintStyle {
                    origin: (12.0, 12.0),
                    scale: 2.0,
                    stroke_width: 4.0,
                    color: Color::from_rgb8(255, 255, 255),
                },
            ),
        )
    }

    fn draws_with(effects: &[NodeEffect]) -> usize {
        let tree = sample_tree();
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_effects(
                &mut scene,
                &tree,
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                effects,
            )
            .expect("frame draws");
        scene.encoding().draw_tags.len()
    }

    /// PIN: a real view tree with no effects paints exactly like the ordinary
    /// draw path — the new entry point adds no scene operations by itself.
    #[test]
    fn empty_effect_list_matches_plain_draw() {
        let tree = sample_tree();
        let mut plain_renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut plain_states = context.view_state_store();
        let mut plain_scene = Scene::new();
        plain_renderer
            .draw(
                &mut plain_scene,
                &tree,
                viewport(),
                &mut plain_states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        assert_eq!(draws_with(&[]), plain_scene.encoding().draw_tags.len());
    }

    /// PIN: attaching a glass effect to a real Card routes through the glass
    /// adapter and adds its recorded image draw to the frame.
    #[test]
    fn glass_effect_reaches_the_adapter_from_a_real_view_tree() {
        let tree = sample_tree();
        let target = tree.root.identity.clone();
        let baseline = draws_with(&[]);
        let with_glass = draws_with(&[NodeEffect::new(target, glass_effect())]);
        assert!(
            with_glass > baseline,
            "glass adapter must add scene ops: baseline={baseline} glass={with_glass}"
        );
    }

    /// PIN: a path-morph effect attached to the Card's text child routes
    /// through `paint_path_morph` (a stroke draw op) on a real view tree.
    #[test]
    fn path_morph_effect_reaches_the_adapter_from_a_real_view_tree() {
        let tree = sample_tree();
        let target = tree.root.children[0].identity.clone();
        let baseline = draws_with(&[]);
        let with_morph = draws_with(&[NodeEffect::new(target, morph_effect())]);
        assert!(
            with_morph > baseline,
            "path-morph adapter must add scene ops: baseline={baseline} morph={with_morph}"
        );
    }

    /// PIN: the pure decision helper used by the dispatch agrees with the
    /// effect kind carried through the draw pipeline.
    #[test]
    fn dispatch_decision_matches_painted_effect() {
        assert_eq!(glass_effect().adapter(), EffectAdapter::Glass);
        assert_eq!(morph_effect().adapter(), EffectAdapter::PathMorph);
    }

    fn declarative_tree() -> ViewTree {
        View::paint_effect(
            crate::view::PaintEffectSpec::LiquidGlass {
                color: "#3366ff".to_owned(),
                gradient: None,
                radius: 16.0,
                blur_radius: 3,
                swell: 0.0,
                light_dir: None,
            },
            View::Text("glass panel".to_owned()),
        )
        .build()
        .expect("tree builds")
        .tree
    }

    /// PIN: a real View tree carrying the declarative kind yields a NodeEffect
    /// targeted at the wrapper's identity, and the pure decision helper names
    /// the adapter without running any renderer.
    #[test]
    fn declarative_kind_produces_a_targeted_effect_request() {
        let tree = declarative_tree();
        let effects = collect_declarative_effects(&tree);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].target, tree.root.identity);
        assert_eq!(effects[0].effect.adapter(), EffectAdapter::Glass);
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::Glass]
        );
    }

    /// PIN: the automatic draw hook paints the declarative effect even when
    /// the host passes no effects at all — the whole point of closing the
    /// declarative gap.
    #[test]
    fn declarative_effect_paints_without_host_effects() {
        let tree = declarative_tree();
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_effects(
                &mut scene,
                &tree,
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                &[],
            )
            .expect("frame draws");
        let mut plain_scene = Scene::new();
        let mut plain_states = context.view_state_store();
        renderer
            .draw(
                &mut plain_scene,
                &View::Text("glass panel".to_owned())
                    .build()
                    .expect("builds")
                    .tree,
                viewport(),
                &mut plain_states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        assert!(
            scene.encoding().draw_tags.len() > plain_scene.encoding().draw_tags.len(),
            "declarative glass must add scene ops without host effects"
        );
    }

    /// PIN: a real `.ame`-shaped `ViewKind::PaintEffect` carrying the new SDF
    /// spec is collected into a `GpuEffect` request and painted by the automatic
    /// declarative hook — no draw-pipeline change is required.
    #[test]
    fn declarative_gpu_effect_reaches_the_adapter_without_host_effects() {
        let tree = View::sdf_effect("circle(0, 0, 0.6)", View::Text("gpu".to_owned()))
            .build()
            .expect("tree builds")
            .tree;
        let effects = collect_declarative_effects(&tree);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].target, tree.root.identity);
        assert_eq!(effects[0].effect.adapter(), EffectAdapter::GpuEffect);
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::GpuEffect]
        );

        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_effects(
                &mut scene,
                &tree,
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                &[],
            )
            .expect("frame draws");
        let mut plain_scene = Scene::new();
        let mut plain_states = context.view_state_store();
        renderer
            .draw(
                &mut plain_scene,
                &View::Text("gpu".to_owned()).build().expect("builds").tree,
                viewport(),
                &mut plain_states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        assert!(
            scene.encoding().draw_tags.len() > plain_scene.encoding().draw_tags.len(),
            "declarative GPU effect must add scene ops without host effects"
        );
    }

    #[test]
    fn live_backdrop_capture_and_pointer_lighting_apply_to_glass() {
        let tree = View::Text("glass".to_owned())
            .with_liquid_glass("#3366ff")
            .build()
            .expect("tree builds")
            .tree;
        let target = tree.root.identity.clone();
        let raw = vec![240u8; 64 * 64 * 4];
        let regions = vec![(target.clone(), Rect::new(4.0, 4.0, 24.0, 20.0))];
        let cropped = crop_liquid_glass_backdrops(&raw, 64, 64, &regions, 2.0);
        let (buf, w, h) = cropped.get(&target).expect("cropped region");
        assert_eq!((*w, *h), (40, 32));
        assert_eq!(buf.len(), 40 * 32 * 4);

        let mut renderer = WidgetRenderer::new();
        renderer.set_liquid_glass_backdrops(cropped);
        renderer.pointer_position = Some((18.0, 14.0));
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_effects(
                &mut scene,
                &tree,
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                &[],
            )
            .expect("frame draws with live backdrop and pointer lighting");
        assert!(!scene.encoding().draw_tags.is_empty());
    }

    #[test]
    fn border_beam_and_aurora_paint_and_dispatch() {
        let beam = ViewPaintEffect::BorderBeam(BorderBeamPaint::default());
        let aurora = ViewPaintEffect::Aurora(AuroraPaint::default());
        assert_eq!(beam.adapter(), EffectAdapter::BorderBeam);
        assert_eq!(aurora.adapter(), EffectAdapter::Aurora);
        assert_eq!(beam.kind_name(), "border_beam");
        assert_eq!(aurora.kind_name(), "aurora");

        let bounds = Rect::new(10.0, 10.0, 180.0, 90.0);
        for effect in [beam, aurora] {
            let mut scene = Scene::new();
            paint_effect(&mut scene, bounds, &effect);
            assert!(!scene.encoding().draw_tags.is_empty());
        }

        let tree = View::Text("Neon".to_owned())
            .neon_glass_card("#38bdf8")
            .build()
            .expect("neon_glass_card builds")
            .tree;
        let adapters = declarative_effect_adapters(&tree);
        assert_eq!(
            adapters,
            vec![EffectAdapter::BorderBeam, EffectAdapter::Glass]
        );

        let mut renderer = WidgetRenderer::new();
        renderer.pointer_position = Some((20.0, 20.0));
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_effects(
                &mut scene,
                &tree,
                viewport(),
                &mut states,
                &Theme::dark(),
                1.0,
                &[],
            )
            .expect("neon glass card draws");
        assert!(!scene.encoding().draw_tags.is_empty());
    }
}
