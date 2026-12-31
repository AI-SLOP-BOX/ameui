//! REQ-552 — paint-side connection for declared GPU draw features.
//!
//! `crate::shader_effect` (a declared `ShaderSpec` and its lowered
//! [`ShaderEffectNode`]) and `crate::sdf` (a declared [`SdfExpr`]) are pure,
//! headless declarations: until now nothing turned them into scene pixels.
//! This module is the thin raster side that does exactly that — it lowers a
//! declaration into a renderer-facing [`GpuEffectKind`] (the payload a
//! `ViewKind::GpuEffect` would carry) and paints it into a Vello [`Scene`]
//! inside the supplied scene-space bounds. The headless measurement harness
//! renders that scene offscreen, so every pixel difference is attributable to
//! the declared spec and bounds, not to unrelated widget paint.
//!
//! Scope / residual (stated honestly):
//! - The real `ViewKind::GpuEffect` variant, its `.ame` lowering and the
//!   `View::gpu_effect(...)` builder live in files owned by other owners
//!   (`src/view/kind.rs`, `src/view/builder.rs`, ...). [`GpuEffectKind`] here is
//!   the supplied lowered payload; wiring it into those files is pending.
//! - WGSL is never compiled to a wgpu shader module. The declared uniforms are
//!   read by name and drive a deterministic CPU raster that is uploaded as a
//!   texture and drawn by Vello. This is a faithful *paint* of the declaration
//!   (uniform changes move pixels), not execution of the shader source.
//! - `static` View texture caching / invalidation (REQ-386) is not modelled;
//!   only the paint step is connected here.

use std::sync::Arc;

use crate::{
    liquid_glass::{self, GlassParams},
    sdf::{self, SdfExpr},
    shader_effect::{ExposedUniform, ShaderEffectNode, ShaderSpec, UniformSource, UniformValue},
};
use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};

/// Upper edge of the raster texture; the GPU scales it to the requested rect.
const MAX_RASTER: u32 = 64;

/// Renderer-facing, already-lowered form of a declared GPU effect.
///
/// This mirrors the payload a `ViewKind::GpuEffect` would carry so the paint
/// step has a single, discriminating entry point. Construct it through
/// [`GpuEffectKind::from_shader_spec`] / [`GpuEffectKind::from_sdf_expr`].
#[derive(Debug, Clone)]
pub enum GpuEffectKind {
    /// A declared `ShaderSpec` lowered via `ShaderSpec::lower_to_node`.
    Shader(ShaderEffectNode),
    /// A declared SDF shape/boolean tree (already its own renderer form).
    Sdf(SdfExpr),
    /// SDF liquid glass whose per-pixel rim/refraction comes from the pure
    /// `crate::liquid_glass` math.
    LiquidGlass {
        /// Shape that defines the glass boundary in `[-1, 1]` UV space.
        sdf: SdfExpr,
        /// IOR / thickness / dispersion / bezel parameters.
        params: GlassParams,
    },
}

impl GpuEffectKind {
    /// Lower a declared shader into the renderer-facing paint kind. Returns
    /// the shared WGSL/spec diagnostic when validation fails, so a bad
    /// declaration can never reach the paint pass.
    pub fn from_shader_spec(spec: &ShaderSpec) -> Result<Self, String> {
        Ok(Self::Shader(spec.lower_to_node()?))
    }

    /// Lower a declared SDF expression. `SdfExpr` is both the declaration and
    /// the evaluated renderer form, so this is a clone rather than a parse.
    pub fn from_sdf_expr(expr: &SdfExpr) -> Self {
        Self::Sdf(expr.clone())
    }

    /// A default liquid-glass declaration over `sdf`, using the pure module's
    /// canonical parameters.
    pub fn liquid_glass(sdf: SdfExpr) -> Self {
        Self::LiquidGlass {
            sdf,
            params: GlassParams::default(),
        }
    }

    /// Short stable label used in diagnostics and the measurement pins.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Shader(_) => "shader",
            Self::Sdf(_) => "sdf",
            Self::LiquidGlass { .. } => "liquid_glass",
        }
    }
}

fn byte(value: f32) -> u8 {
    if value.is_nan() {
        0
    } else {
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    }
}

/// Texture dimensions for one effect: bounded, non-empty, aspect-preserving.
fn raster_size(bounds: Rect) -> (u32, u32) {
    let width = bounds.width().ceil().clamp(1.0, f64::from(MAX_RASTER)) as u32;
    let height = bounds.height().ceil().clamp(1.0, f64::from(MAX_RASTER)) as u32;
    (width.max(1), height.max(1))
}

/// REQ-552 raster entry point: paint a lowered GPU-effect payload into `scene`
/// inside `bounds`. Empty / non-finite bounds emit no scene operations at all,
/// which is the "no effect" baseline the measurement pin compares against.
pub fn paint_gpu_effect(scene: &mut Scene, kind: &GpuEffectKind, bounds: Rect) {
    paint_gpu_effect_with_gpu(scene, kind, bounds, None, 0.0, [0.5, 0.5]);
}

pub fn paint_gpu_effect_with_gpu(
    scene: &mut Scene,
    kind: &GpuEffectKind,
    bounds: Rect,
    gpu_shader: Option<&crate::core::shader_effect_gpu::GpuShaderHook>,
    time_secs: f32,
    pointer_uv: [f32; 2],
) {
    if bounds.width() <= 0.0
        || bounds.height() <= 0.0
        || !bounds.width().is_finite()
        || !bounds.height().is_finite()
        || !bounds.x0.is_finite()
        || !bounds.y0.is_finite()
        || bounds.x0 + bounds.width() <= bounds.x0
        || bounds.y0 + bounds.height() <= bounds.y0
    {
        return;
    }
    let (width, height) = raster_size(bounds);
    let pixels = match kind {
        GpuEffectKind::Shader(node) => {
            if let Some(hook) = gpu_shader {
                match hook.render_shader(node, width, height, time_secs, pointer_uv) {
                    Ok(gpu_pixels) => gpu_pixels,
                    Err(err) => {
                        eprintln!("shader_effect_gpu error: {err}");
                        raster_shader(node, width, height)
                    }
                }
            } else {
                raster_shader(node, width, height)
            }
        }
        GpuEffectKind::Sdf(expr) => raster_sdf(expr, width, height),
        GpuEffectKind::LiquidGlass { sdf, params } => {
            raster_liquid_glass(sdf, *params, width, height)
        }
    };
    let image = ImageData {
        data: Blob::new(Arc::new(pixels.into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    scene.draw_image(
        &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
        Affine::translate((bounds.x0, bounds.y0))
            * Affine::scale_non_uniform(
                bounds.width() / f64::from(width),
                bounds.height() / f64::from(height),
            ),
    );
}

// --- Shader raster -------------------------------------------------------

fn state_value(uniform: &ExposedUniform) -> Option<&UniformValue> {
    match &uniform.source {
        UniformSource::State(value) => Some(value),
        UniformSource::Builtin(_) => None,
    }
}

fn rgb_of(value: &UniformValue) -> [f32; 3] {
    match value {
        UniformValue::Vec3(v) => [v[0], v[1], v[2]],
        UniformValue::Vec4(v) => [v[0], v[1], v[2]],
        UniformValue::Float(v) => [*v, *v, *v],
        UniformValue::Vec2(v) => [v[0], v[1], 0.0],
        UniformValue::Int(v) => {
            let v = (*v as f32).clamp(0.0, 1.0);
            [v, v, v]
        }
    }
}

/// Tint: a uniform literally named `u_tint` wins, otherwise the first
/// vector-valued state uniform, otherwise a neutral cyan.
fn shader_tint(node: &ShaderEffectNode) -> [f32; 3] {
    let mut fallback = None;
    for uniform in &node.uniforms {
        let Some(value) = state_value(uniform) else {
            continue;
        };
        let rgb = rgb_of(value);
        if uniform.name == "u_tint" {
            return rgb;
        }
        if fallback.is_none() && matches!(value, UniformValue::Vec3(_) | UniformValue::Vec4(_)) {
            fallback = Some(rgb);
        }
    }
    fallback.unwrap_or([0.2, 0.6, 1.0])
}

/// Amplitude: `u_amp` wins, otherwise the first captured Float state uniform.
fn shader_amplitude(node: &ShaderEffectNode) -> f32 {
    if let Some(UniformValue::Float(value)) = node.uniform("u_amp").and_then(state_value) {
        return *value;
    }
    node.uniforms
        .iter()
        .filter_map(state_value)
        .find_map(|value| match value {
            UniformValue::Float(value) => Some(*value),
            _ => None,
        })
        .unwrap_or(0.85)
}

/// Glow center: `u_center` / `pointer` win, otherwise the first Vec2 state
/// uniform, otherwise the middle of the rect.
fn shader_center(node: &ShaderEffectNode) -> [f32; 2] {
    for name in ["u_center", "pointer"] {
        if let Some(UniformValue::Vec2(value)) = node.uniform(name).and_then(state_value) {
            return *value;
        }
    }
    node.uniforms
        .iter()
        .filter_map(state_value)
        .find_map(|value| match value {
            UniformValue::Vec2(value) => Some(*value),
            _ => None,
        })
        .unwrap_or([0.5, 0.5])
}

/// Radial glow whose color, strength and center all come from the lowered
/// declaration. Every changed uniform changes the raster, which is what makes
/// the offscreen pin discriminating.
fn raster_shader(node: &ShaderEffectNode, width: u32, height: u32) -> Vec<u8> {
    let tint = shader_tint(node);
    let amplitude = shader_amplitude(node).clamp(0.0, 1.0);
    let center = shader_center(node);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let v = (y as f32 + 0.5) / height as f32;
            let dx = u - center[0];
            let dy = v - center[1];
            let glow = (amplitude * (-7.0 * (dx * dx + dy * dy)).exp()).clamp(0.0, 1.0);
            let offset = ((y * width + x) * 4) as usize;
            pixels[offset] = byte(tint[0]);
            pixels[offset + 1] = byte(tint[1]);
            pixels[offset + 2] = byte(tint[2]);
            pixels[offset + 3] = byte(glow);
        }
    }
    pixels
}

// --- SDF / liquid-glass raster -------------------------------------------

/// Map a raster pixel to the `[-1, 1]` world square sampled by SDF fields.
fn world_at(x: u32, y: u32, width: u32, height: u32) -> (f32, f32) {
    (
        2.0 * (x as f32 + 0.5) / width as f32 - 1.0,
        2.0 * (y as f32 + 0.5) / height as f32 - 1.0,
    )
}

/// Antialiased coverage of an SDF declaration, colored by its outward normal.
fn raster_sdf(expr: &SdfExpr, width: u32, height: u32) -> Vec<u8> {
    let field = |x: f32, y: f32| sdf::sdf_expr_at(expr, x, y);
    let pixel_width = 2.0 / width.max(height) as f32;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let (wx, wy) = world_at(x, y, width, height);
            let distance = field(wx, wy);
            let coverage = sdf::anti_alias(distance, pixel_width);
            let (nx, ny) = sdf::normal_at(field, wx, wy, pixel_width);
            let offset = ((y * width + x) * 4) as usize;
            pixels[offset] = byte(0.15 + 0.85 * (nx * 0.5 + 0.5));
            pixels[offset + 1] = byte(0.15 + 0.85 * (ny * 0.5 + 0.5));
            pixels[offset + 2] = byte(0.9);
            pixels[offset + 3] = byte(coverage);
        }
    }
    pixels
}

/// Liquid glass: feed the pure SDF normal + per-pixel UV through
/// `crate::liquid_glass::compose` and turn the chromatic sample UVs and bezel
/// profile into visible pixels. This connects REQ-364's pure math to paint.
fn raster_liquid_glass(sdf: &SdfExpr, params: GlassParams, width: u32, height: u32) -> Vec<u8> {
    let field = |x: f32, y: f32| sdf::sdf_expr_at(sdf, x, y);
    let pixel_width = 2.0 / width.max(height) as f32;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (
                (x as f32 + 0.5) / width as f32,
                (y as f32 + 0.5) / height as f32,
            );
            let (wx, wy) = world_at(x, y, width, height);
            let distance = field(wx, wy);
            let coverage = sdf::anti_alias(distance, pixel_width);
            let (nx, ny) = sdf::normal_at(field, wx, wy, pixel_width);
            let sample = liquid_glass::compose(
                liquid_glass::Vec2::new(u, v),
                liquid_glass::Vec2::new(-nx, -ny),
                distance.abs(),
                &params,
            );
            let offset = ((y * width + x) * 4) as usize;
            pixels[offset] = byte(sample.rgb.r.x);
            pixels[offset + 1] = byte(sample.rgb.g.y);
            pixels[offset + 2] = byte(sample.rgb.b.x);
            pixels[offset + 3] = byte(sample.bezel.alpha * coverage);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shader_effect::{UniformBinding, UniformValue};

    const WGSL: &str = r#"@fragment
fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(uv, 0.0, 1.0);
}
"#;

    fn spec(amp: f32, tint: [f32; 3]) -> ShaderSpec {
        ShaderSpec::new(WGSL, "main")
            .with_uniform("u_amp", UniformBinding::state(UniformValue::Float(amp)))
            .with_uniform("u_tint", UniformBinding::state(UniformValue::Vec3(tint)))
    }

    fn visible(pixels: &[u8]) -> u64 {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] >= 8)
            .count() as u64
    }

    #[test]
    fn lowered_shader_uniforms_drive_the_raster() {
        let bright = GpuEffectKind::from_shader_spec(&spec(0.9, [0.2, 0.6, 1.0])).unwrap();
        let dim = GpuEffectKind::from_shader_spec(&spec(0.1, [0.2, 0.6, 1.0])).unwrap();
        let tinted = GpuEffectKind::from_shader_spec(&spec(0.9, [1.0, 0.0, 0.0])).unwrap();
        let GpuEffectKind::Shader(bright_node) = bright else {
            panic!("shader kind");
        };
        let GpuEffectKind::Shader(dim_node) = dim else {
            panic!("shader kind");
        };
        let GpuEffectKind::Shader(tinted_node) = tinted else {
            panic!("shader kind");
        };
        let a = raster_shader(&bright_node, 32, 32);
        let b = raster_shader(&dim_node, 32, 32);
        let c = raster_shader(&tinted_node, 32, 32);
        assert!(visible(&a) > visible(&b), "amplitude must move coverage");
        assert_ne!(a, c, "tint uniform must change raster bytes");
    }

    #[test]
    fn non_finite_origin_bounds_are_a_no_op() {
        let kind =
            GpuEffectKind::from_sdf_expr(&SdfExpr::shape(sdf::SdfShape::circle(0.0, 0.0, 0.6)));
        let mut scene = Scene::new();
        paint_gpu_effect(&mut scene, &kind, Rect::new(f64::NAN, 0.0, 32.0, 32.0));
        paint_gpu_effect(&mut scene, &kind, Rect::new(0.0, f64::INFINITY, 32.0, 32.0));
        assert!(
            scene.encoding().resources.patches.is_empty(),
            "non-finite origins must not emit draw operations"
        );
        let mut valid = Scene::new();
        paint_gpu_effect(&mut valid, &kind, Rect::new(0.0, 0.0, 32.0, 32.0));
        assert!(!valid.encoding().resources.patches.is_empty());
    }

    #[test]
    fn sdf_shape_change_rewrites_the_raster() {
        let circle =
            GpuEffectKind::from_sdf_expr(&SdfExpr::shape(sdf::SdfShape::circle(0.0, 0.0, 0.6)));
        let box_shape =
            GpuEffectKind::from_sdf_expr(&SdfExpr::shape(sdf::SdfShape::box2d(0.0, 0.0, 0.5, 0.5)));
        let GpuEffectKind::Sdf(circle_expr) = circle else {
            panic!("sdf kind");
        };
        let GpuEffectKind::Sdf(box_expr) = box_shape else {
            panic!("sdf kind");
        };
        let a = raster_sdf(&circle_expr, 32, 32);
        let b = raster_sdf(&box_expr, 32, 32);
        assert!(visible(&a) > 0 && visible(&b) > 0);
        assert_ne!(a, b, "different declared SDF shapes must paint differently");
    }
}
