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


mod renderer_passes;
pub use renderer_passes::RenderPassSplit;

#[cfg(test)]
mod renderer_tests;
