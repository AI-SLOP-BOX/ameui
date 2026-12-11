//! Serializable, DSL-friendly declaration of a renderer paint effect.
//!
//! The renderer-side adapters (`glass_paint`, `path_morph_paint`, ...) take
//! rich spec types that are deliberately *not* wire-friendly: a glass spec,
//! for example, owns a raw RGBA8 backdrop buffer. This module is the small,
//! serde-safe declaration layer a `View` / `.ame` screen can carry. At draw
//! time [`PaintEffectSpec::to_view_paint_effect`] turns it into the adapter's
//! own spec; nothing here touches a scene, a GPU or the filesystem.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::shader_effect::BuiltinUniform;
use crate::view::View;
use crate::widgets::effect_dispatch::{EffectAdapter, ViewPaintEffect};
use crate::widgets::gpu_effect_paint::GpuEffectKind;

#[path = "gpu_effect_spec.rs"]
mod gpu_effect_spec;

pub use gpu_effect_spec::{build_shader_spec, parse_sdf_expr};

/// Resolution of the procedurally generated glass backdrop. The backdrop is
/// derived entirely from the declared colors, so no raw bytes ever appear in
/// the serialized tree.
const BACKDROP_SIZE: u32 = 64;

fn default_radius() -> f32 {
    12.0
}

fn default_blur_radius() -> u32 {
    3
}

fn default_progress() -> f32 {
    0.5
}

fn default_stroke_width() -> f32 {
    2.0
}

fn default_swell() -> f32 {
    0.0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn default_beam_from() -> String {
    "#38bdf8".to_owned()
}

fn default_beam_to() -> String {
    "#a855f7".to_owned()
}

fn default_beam_duration() -> u32 {
    4_000
}

fn default_beam_thickness() -> f32 {
    2.0
}

fn default_aurora_primary() -> String {
    "#38bdf8".to_owned()
}

fn default_aurora_secondary() -> String {
    "#818cf8".to_owned()
}

fn default_aurora_accent() -> String {
    "#f472b6".to_owned()
}

fn default_aurora_duration() -> u32 {
    9_000
}

/// Parse `#RRGGBB` into RGB bytes. Invalid input degrades to a neutral panel
/// color instead of failing a paint frame.
pub(crate) fn parse_hex_rgb(text: &str) -> [u8; 3] {
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() == 6 {
        let channels = [0, 2, 4].map(|offset| u8::from_str_radix(&hex[offset..offset + 2], 16));
        if let [Ok(r), Ok(g), Ok(b)] = channels {
            return [r, g, b];
        }
    }
    [180, 200, 220]
}

/// A vertical RGBA8 gradient used as the glass backdrop. A missing `gradient`
/// color produces a flat backdrop; refraction / bezel math still runs on it.
fn glass_backdrop(base: [u8; 3], gradient: Option<[u8; 3]>) -> Vec<u8> {
    let mut pixels = vec![0u8; (BACKDROP_SIZE * BACKDROP_SIZE * 4) as usize];
    for y in 0..BACKDROP_SIZE {
        let t = y as f32 / (BACKDROP_SIZE - 1) as f32;
        for x in 0..BACKDROP_SIZE {
            let index = ((y * BACKDROP_SIZE + x) * 4) as usize;
            for channel in 0..3 {
                let from = base[channel] as f32;
                let to = gradient.map_or(base[channel], |color| color[channel]) as f32;
                pixels[index + channel] = (from + (to - from) * t).round() as u8;
            }
            pixels[index + 3] = 255;
        }
    }
    pixels
}

/// Serializable paint-effect payload carried by `ViewKind::PaintEffect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaintEffectSpec {
    /// Liquid glass over a procedural backdrop derived from the declared color
    /// (and optional gradient). `radius` is the corner rounding in backdrop
    /// pixels; `blur_radius` frosts the generated backdrop before refraction.
    LiquidGlass {
        /// `#RRGGBB` base color of the generated backdrop.
        color: String,
        /// Optional `#RRGGBB` bottom color for a vertical gradient.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gradient: Option<String>,
        /// Corner rounding, clamped to `0..=128`.
        #[serde(default = "default_radius")]
        radius: f32,
        /// Frosting blur in raster pixels, clamped to `0..=16`.
        #[serde(default = "default_blur_radius")]
        blur_radius: u32,
        /// Interactive spring lens swell (`0.0..=1.5`).
        #[serde(default = "default_swell", skip_serializing_if = "is_zero_f32")]
        swell: f32,
        /// Optional pointer/light direction in UV space for directional rim glint.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        light_dir: Option<[f32; 2]>,
    },
    /// A standalone morphed polyline stroke between two SVG paths.
    PathMorph {
        /// SVG path at `progress = 0`.
        from: String,
        /// SVG path at `progress = 1`.
        to: String,
        /// Morph interpolation factor, clamped to `0..=1`.
        #[serde(default = "default_progress")]
        progress: f32,
        /// Optional `#RRGGBB` stroke color.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// Stroke width in scene pixels, clamped to `0..=64`.
        #[serde(default = "default_stroke_width")]
        stroke_width: f32,
    },
    /// A declared SDF field rasterized by the GPU-effect adapter. `expr` is a
    /// compact expression such as `circle(0, 0, 0.6)` or
    /// `smooth_union(circle(-0.4, 0, 0.5), circle(0.4, 0, 0.5), 0.4)`.
    Sdf {
        /// Pure SDF expression, parsed by [`parse_sdf_expr`].
        expr: String,
    },
    /// SDF liquid glass: the SDF boundary drives the pure liquid-glass rim /
    /// refraction math inside the GPU-effect adapter (WGSL-style path).
    SdfGlass {
        /// Pure SDF expression defining the glass boundary.
        expr: String,
    },
    /// A declared WGSL shader lowered by `GpuEffectKind::from_shader_spec`.
    /// Uniforms are keyed by WGSL identifier; the raster adapter recognizes
    /// `u_tint`, `u_amp` and `u_center` (falling back to the first captured
    /// uniform of each shape).
    Shader {
        /// Raw WGSL source, preserved byte-for-byte through lowering.
        wgsl: String,
        /// Entry function declared in `wgsl` (usually `main`).
        entrypoint: String,
        /// Captured scalar uniforms, e.g. `u_amp: 0.9`.
        #[serde(default)]
        floats: BTreeMap<String, f32>,
        /// Captured vector uniforms (2..=4 components), e.g. `u_tint`.
        #[serde(default)]
        vectors: BTreeMap<String, Vec<f32>>,
        /// Renderer built-ins exposed under a WGSL name, e.g. `u_time: time`.
        #[serde(default)]
        builtins: BTreeMap<String, BuiltinUniform>,
    },
    /// Composed shape effects (squircle, alpha mask, inner shadow, trim) from
    /// the existing pure declaration string of `shape_effects_paint`.
    Shape {
        /// Compact declaration string parsed by `parse_shape_effects_view`.
        decl: String,
    },
    /// Animated dual-color gradient beam orbiting a rounded rectangle border.
    BorderBeam {
        #[serde(default = "default_beam_from")]
        color_from: String,
        #[serde(default = "default_beam_to")]
        color_to: String,
        #[serde(default = "default_beam_duration")]
        duration_ms: u32,
        #[serde(default = "default_radius")]
        radius: f32,
        #[serde(default = "default_beam_thickness")]
        thickness: f32,
    },
    /// Animated multi-blob aurora mesh background with pointer attraction.
    Aurora {
        #[serde(default = "default_aurora_primary")]
        primary: String,
        #[serde(default = "default_aurora_secondary")]
        secondary: String,
        #[serde(default = "default_aurora_accent")]
        accent: String,
        #[serde(default = "default_radius")]
        radius: f32,
        #[serde(default = "default_aurora_duration")]
        duration_ms: u32,
    },
}

/// Fail-closed GPU payload for a spec that fails lazy validation: a zero-size
/// box covers no pixels, so the adapter paints no visible texture. Declarations
/// that went through `validate()` (including every `.ame` lowering) never land
/// here — this only protects callers that build a spec programmatically.
fn inert_gpu_kind() -> GpuEffectKind {
    use crate::sdf::{SdfExpr, SdfShape};
    GpuEffectKind::from_sdf_expr(&SdfExpr::shape(SdfShape::box2d(0.0, 0.0, 0.0, 0.0)))
}

impl PaintEffectSpec {
    /// Validate ranges so a malformed declaration never reaches the renderer.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::LiquidGlass {
                radius,
                blur_radius,
                swell,
                light_dir,
                ..
            } => {
                if !radius.is_finite() || !(0.0..=128.0).contains(radius) {
                    return Err("paint effect glass radius must be in 0..=128".to_owned());
                }
                if *blur_radius > 16 {
                    return Err("paint effect glass blur_radius must be in 0..=16".to_owned());
                }
                if !swell.is_finite() || !(0.0..=1.5).contains(swell) {
                    return Err("paint effect glass swell must be in 0..=1.5".to_owned());
                }
                if let Some([lx, ly]) = light_dir
                    && (!lx.is_finite() || !ly.is_finite())
                {
                    return Err("paint effect glass light_dir must be finite".to_owned());
                }
                Ok(())
            }
            Self::PathMorph {
                from,
                to,
                progress,
                stroke_width,
                ..
            } => {
                if from.trim().is_empty() || to.trim().is_empty() {
                    return Err("path morph requires non-empty from/to paths".to_owned());
                }
                if !progress.is_finite() || !(0.0..=1.0).contains(progress) {
                    return Err("path morph progress must be in 0..=1".to_owned());
                }
                if !stroke_width.is_finite() || !(0.0..=64.0).contains(stroke_width) {
                    return Err("path morph stroke_width must be in 0..=64".to_owned());
                }
                Ok(())
            }
            Self::Sdf { .. } | Self::SdfGlass { .. } => self.gpu_effect_kind().map(|_| ()),
            Self::Shader { .. } => self.gpu_effect_kind().map(|_| ()),
            Self::Shape { decl } => {
                crate::widgets::shape_effects_paint::parse_shape_effects_view(decl)
                    .map(|_| ())
                    .map_err(|error| format!("shape effects: {error}"))
            }
            Self::BorderBeam {
                duration_ms,
                radius,
                thickness,
                ..
            } => {
                if !(100..=30_000).contains(duration_ms) {
                    return Err("border beam duration_ms must be in 100..=30000".to_owned());
                }
                if !radius.is_finite() || !(0.0..=128.0).contains(radius) {
                    return Err("border beam radius must be in 0..=128".to_owned());
                }
                if !thickness.is_finite() || !(0.5..=16.0).contains(thickness) {
                    return Err("border beam thickness must be in 0.5..=16".to_owned());
                }
                Ok(())
            }
            Self::Aurora {
                radius,
                duration_ms,
                ..
            } => {
                if !radius.is_finite() || !(0.0..=128.0).contains(radius) {
                    return Err("aurora radius must be in 0..=128".to_owned());
                }
                if !(500..=60_000).contains(duration_ms) {
                    return Err("aurora duration_ms must be in 500..=60000".to_owned());
                }
                Ok(())
            }
        }
    }

    /// Build the renderer-facing GPU payload for a GPU-backed variant. Bad
    /// declarations return the underlying SDF/shader diagnostic instead of a
    /// partially lowered effect. Non-GPU variants are rejected by design.
    pub fn gpu_effect_kind(&self) -> Result<GpuEffectKind, String> {
        match self {
            Self::Sdf { expr } => Ok(GpuEffectKind::from_sdf_expr(&parse_sdf_expr(expr)?)),
            Self::SdfGlass { expr } => Ok(GpuEffectKind::liquid_glass(parse_sdf_expr(expr)?)),
            Self::Shader {
                wgsl,
                entrypoint,
                floats,
                vectors,
                builtins,
            } => {
                let spec = build_shader_spec(wgsl, entrypoint, floats, vectors, builtins)?;
                GpuEffectKind::from_shader_spec(&spec)
            }
            _ => Err("paint effect is not GPU-backed".to_owned()),
        }
    }

    /// Pure "which adapter would run" decision, mirroring
    /// [`ViewPaintEffect::adapter`] without allocating a spec.
    pub fn effect_adapter(&self) -> EffectAdapter {
        match self {
            Self::LiquidGlass { .. } => EffectAdapter::Glass,
            Self::PathMorph { .. } => EffectAdapter::PathMorph,
            Self::Sdf { .. } | Self::SdfGlass { .. } | Self::Shader { .. } => {
                EffectAdapter::GpuEffect
            }
            Self::Shape { .. } => EffectAdapter::ShapeEffects,
            Self::BorderBeam { .. } => EffectAdapter::BorderBeam,
            Self::Aurora { .. } => EffectAdapter::Aurora,
        }
    }

    /// Build the renderer's own effect spec. Ranges are clamped defensively so
    /// a tree deserialized from older wire data still paints something sane.
    pub fn to_view_paint_effect(&self) -> ViewPaintEffect {
        use crate::widgets::effect_dispatch::PathMorphPaint;
        use crate::widgets::{glass_paint::GlassPaint, path_morph_paint::MorphPaintStyle};
        use vello::peniko::Color;

        match self {
            Self::LiquidGlass {
                color,
                gradient,
                radius,
                blur_radius,
                swell,
                light_dir,
            } => {
                let base = parse_hex_rgb(color);
                let end = gradient.as_deref().map(parse_hex_rgb);
                let mut spec =
                    GlassPaint::new(glass_backdrop(base, end), BACKDROP_SIZE, BACKDROP_SIZE);
                spec.surface.corner_radius =
                    (radius.clamp(0.0, 128.0) / BACKDROP_SIZE as f32).min(0.5);
                spec.blur_radius = (*blur_radius).min(16);
                spec.swell = if swell.is_finite() {
                    swell.clamp(0.0, 1.5)
                } else {
                    0.0
                };
                spec.light_dir = light_dir.filter(|[lx, ly]| lx.is_finite() && ly.is_finite());
                ViewPaintEffect::LiquidGlass(spec)
            }
            Self::PathMorph {
                from,
                to,
                progress,
                color,
                stroke_width,
            } => {
                let mut style = MorphPaintStyle::default();
                if let Some(color) = color {
                    let [r, g, b] = parse_hex_rgb(color);
                    style.color = Color::from_rgb8(r, g, b);
                }
                style.stroke_width = f64::from(stroke_width.clamp(0.0, 64.0));
                ViewPaintEffect::PathMorph(
                    PathMorphPaint::new(from.clone(), to.clone(), progress.clamp(0.0, 1.0))
                        .with_style(style),
                )
            }
            Self::Sdf { .. } | Self::SdfGlass { .. } | Self::Shader { .. } => {
                ViewPaintEffect::GpuEffect(
                    self.gpu_effect_kind().unwrap_or_else(|_| inert_gpu_kind()),
                )
            }
            Self::Shape { decl } => {
                use crate::widgets::shape_effects_paint::{ShapeEffects, parse_shape_effects_view};
                let spec = parse_shape_effects_view(decl)
                    .map(|view| view.lower())
                    .unwrap_or_else(|_| ShapeEffects::plain(Color::from_rgba8(0, 0, 0, 0)));
                ViewPaintEffect::ShapeEffects(spec)
            }
            Self::BorderBeam {
                color_from,
                color_to,
                duration_ms,
                radius,
                thickness,
            } => {
                use crate::widgets::effect_dispatch::BorderBeamPaint;
                ViewPaintEffect::BorderBeam(BorderBeamPaint {
                    color_from: parse_hex_rgb(color_from),
                    color_to: parse_hex_rgb(color_to),
                    duration_ms: (*duration_ms).clamp(100, 30_000),
                    radius: if radius.is_finite() {
                        radius.clamp(0.0, 128.0)
                    } else {
                        default_radius()
                    },
                    thickness: if thickness.is_finite() {
                        thickness.clamp(0.5, 16.0)
                    } else {
                        default_beam_thickness()
                    },
                })
            }
            Self::Aurora {
                primary,
                secondary,
                accent,
                radius,
                duration_ms,
            } => {
                use crate::widgets::effect_dispatch::AuroraPaint;
                ViewPaintEffect::Aurora(AuroraPaint {
                    primary: parse_hex_rgb(primary),
                    secondary: parse_hex_rgb(secondary),
                    accent: parse_hex_rgb(accent),
                    radius: if radius.is_finite() {
                        radius.clamp(0.0, 128.0)
                    } else {
                        default_radius()
                    },
                    duration_ms: (*duration_ms).clamp(500, 60_000),
                })
            }
        }
    }
}

impl View {
    /// Wrap `child` in a declarative paint effect node. The node's structural
    /// identity is assigned by the builder, so it can be targeted by a
    /// `NodePath` just like any other wrapper.
    pub fn paint_effect(spec: PaintEffectSpec, child: View) -> Self {
        Self::PaintEffect {
            spec,
            child: Box::new(child),
        }
    }

    /// Convenience constructor for a liquid-glass declaration.
    pub fn liquid_glass(color: impl Into<String>, child: View) -> Self {
        Self::paint_effect(
            PaintEffectSpec::LiquidGlass {
                color: color.into(),
                gradient: None,
                radius: default_radius(),
                blur_radius: default_blur_radius(),
                swell: 0.0,
                light_dir: None,
            },
            child,
        )
    }

    /// Fluent liquid-glass modifier with crisp directional rim specular.
    pub fn with_liquid_glass(self, color: impl Into<String>) -> Self {
        self.with_liquid_glass_lens(color, 0.0, Some([-0.7, -0.7]))
    }

    /// Fluent liquid-glass modifier with interactive lens `swell` (`0.0..=1.5`)
    /// and optional directional rim `light_dir`.
    pub fn with_liquid_glass_lens(
        self,
        color: impl Into<String>,
        swell: f32,
        light_dir: Option<[f32; 2]>,
    ) -> Self {
        Self::paint_effect(
            PaintEffectSpec::LiquidGlass {
                color: color.into(),
                gradient: None,
                radius: 14.0,
                blur_radius: 4,
                swell: if swell.is_finite() {
                    swell.clamp(0.0, 1.5)
                } else {
                    0.0
                },
                light_dir,
            },
            self,
        )
    }

    /// Fluent gooey twin-droplet SDF liquid-glass modifier (`smooth_union`).
    pub fn with_gooey_glass(self, smoothness: f32) -> Self {
        let k = if smoothness.is_finite() {
            smoothness.clamp(0.05, 0.8)
        } else {
            0.3
        };
        let expr = format!("smooth_union(circle(-0.28, 0, 0.45), circle(0.28, 0, 0.45), {k:.3})");
        Self::sdf_glass_effect(expr, self)
    }

    /// One-liner hero spotlight card: pointer lighting + 3D tilt + glow halo.
    pub fn spotlight_card(self) -> Self {
        self.pointer_lighting(true).tilt().glow()
    }

    /// One-liner flagship floating glass card: liquid glass + pointer lighting
    /// + 3D tilt + gentle float motion.
    pub fn hero_glass_card(self, color: impl Into<String>) -> Self {
        self.with_liquid_glass(color)
            .pointer_lighting(true)
            .tilt()
            .float()
    }

    /// One-liner tactile glass pill with swelled optics and pointer lighting.
    pub fn interactive_pill(self, color: impl Into<String>) -> Self {
        self.with_liquid_glass_lens(color, 0.35, Some([-0.7, -0.7]))
            .pointer_lighting(true)
    }

    /// Fluent animated sweeping border beam (Magic UI / Aceternity style).
    pub fn with_border_beam(self) -> Self {
        self.with_border_beam_colors(default_beam_from(), default_beam_to())
    }

    /// Fluent animated sweeping border beam with custom dual gradient colors.
    pub fn with_border_beam_colors(
        self,
        color_from: impl Into<String>,
        color_to: impl Into<String>,
    ) -> Self {
        Self::paint_effect(
            PaintEffectSpec::BorderBeam {
                color_from: color_from.into(),
                color_to: color_to.into(),
                duration_ms: default_beam_duration(),
                radius: 14.0,
                thickness: default_beam_thickness(),
            },
            self,
        )
    }

    /// Fluent animated aurora mesh background with pointer attraction.
    pub fn with_aurora(self) -> Self {
        self.with_aurora_colors(
            default_aurora_primary(),
            default_aurora_secondary(),
            default_aurora_accent(),
        )
    }

    /// Fluent animated aurora mesh background with custom three-stop palette.
    pub fn with_aurora_colors(
        self,
        primary: impl Into<String>,
        secondary: impl Into<String>,
        accent: impl Into<String>,
    ) -> Self {
        Self::paint_effect(
            PaintEffectSpec::Aurora {
                primary: primary.into(),
                secondary: secondary.into(),
                accent: accent.into(),
                radius: 16.0,
                duration_ms: default_aurora_duration(),
            },
            self,
        )
    }

    /// Flagship cyber-glass card: liquid glass + rotating border beam + pointer lighting + 3D tilt.
    pub fn neon_glass_card(self, color: impl Into<String>) -> Self {
        self.with_liquid_glass(color)
            .with_border_beam()
            .pointer_lighting(true)
            .tilt()
    }

    /// Flagship SaaS LP hero card: aurora mesh + pointer lighting + 3D tilt.
    pub fn aurora_hero(self) -> Self {
        self.with_aurora().pointer_lighting(true).tilt()
    }

    /// Glossy shimmering glass card: liquid glass + diagonal shimmer sweep + pointer lighting + 3D tilt.
    pub fn shimmer_glass_card(self, color: impl Into<String>) -> Self {
        self.with_liquid_glass(color)
            .shimmer()
            .pointer_lighting(true)
            .tilt()
    }

    /// Convenience constructor for a path-morph declaration.
    pub fn path_morph(
        from: impl Into<String>,
        to: impl Into<String>,
        progress: f32,
        child: View,
    ) -> Self {
        Self::paint_effect(
            PaintEffectSpec::PathMorph {
                from: from.into(),
                to: to.into(),
                progress,
                color: None,
                stroke_width: default_stroke_width(),
            },
            child,
        )
    }

    /// Convenience constructor for a declared SDF field painted by the GPU
    /// adapter. `expr` uses the compact SDF grammar (e.g. `circle(0, 0, 0.6)`).
    pub fn sdf_effect(expr: impl Into<String>, child: View) -> Self {
        Self::paint_effect(PaintEffectSpec::Sdf { expr: expr.into() }, child)
    }

    /// Convenience constructor for SDF liquid glass (WGSL-style GPU path).
    pub fn sdf_glass_effect(expr: impl Into<String>, child: View) -> Self {
        Self::paint_effect(PaintEffectSpec::SdfGlass { expr: expr.into() }, child)
    }

    /// Convenience constructor for a declared WGSL shader effect.
    pub fn shader_effect(
        wgsl: impl Into<String>,
        entrypoint: impl Into<String>,
        child: View,
    ) -> Self {
        Self::paint_effect(
            PaintEffectSpec::Shader {
                wgsl: wgsl.into(),
                entrypoint: entrypoint.into(),
                floats: BTreeMap::new(),
                vectors: BTreeMap::new(),
                builtins: BTreeMap::new(),
            },
            child,
        )
    }

    /// Convenience constructor for composed shape effects.
    pub fn shape_effects(decl: impl Into<String>, child: View) -> Self {
        Self::paint_effect(PaintEffectSpec::Shape { decl: decl.into() }, child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::effect_dispatch::declarative_effect_adapters;

    fn glass() -> PaintEffectSpec {
        PaintEffectSpec::LiquidGlass {
            color: "#3366ff".to_owned(),
            gradient: Some("#ffaa33".to_owned()),
            radius: 16.0,
            blur_radius: 4,
            swell: 0.0,
            light_dir: None,
        }
    }

    fn morph() -> PaintEffectSpec {
        PaintEffectSpec::PathMorph {
            from: "M 0 0 L 24 0".to_owned(),
            to: "M 0 0 L 48 0 L 48 48".to_owned(),
            progress: 0.5,
            color: Some("#ffffff".to_owned()),
            stroke_width: 3.0,
        }
    }

    const WGSL: &str = "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";

    fn sdf() -> PaintEffectSpec {
        PaintEffectSpec::Sdf {
            expr: "union(circle(-0.4, 0, 0.5), box(0.4, 0, 0.3, 0.3))".to_owned(),
        }
    }

    fn sdf_glass() -> PaintEffectSpec {
        PaintEffectSpec::SdfGlass {
            expr: "circle(0, 0, 0.7)".to_owned(),
        }
    }

    fn shader() -> PaintEffectSpec {
        let mut floats = BTreeMap::new();
        floats.insert("u_amp".to_owned(), 0.9);
        let mut vectors = BTreeMap::new();
        vectors.insert("u_tint".to_owned(), vec![0.2, 0.6, 1.0]);
        PaintEffectSpec::Shader {
            wgsl: WGSL.to_owned(),
            entrypoint: "main".to_owned(),
            floats,
            vectors,
            builtins: BTreeMap::new(),
        }
    }

    fn shape() -> PaintEffectSpec {
        PaintEffectSpec::Shape {
            decl: "corner_smoothing=0.8; alpha_mask=fade:10|edges:all".to_owned(),
        }
    }

    #[test]
    fn spec_is_serializable_and_round_trips() {
        for spec in [glass(), morph()] {
            let json = serde_json::to_string(&spec).expect("spec serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("spec deserializes");
            assert_eq!(spec, back);
        }
        let json = serde_json::to_string(&glass()).expect("serializes");
        assert!(json.contains("liquid_glass"), "wire kind: {json}");
    }

    #[test]
    fn spec_validates_ranges() {
        assert!(glass().validate().is_ok());
        assert!(morph().validate().is_ok());
        assert!(
            PaintEffectSpec::LiquidGlass {
                color: "#ffffff".to_owned(),
                gradient: None,
                radius: 200.0,
                blur_radius: 0,
                swell: 0.0,
                light_dir: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::PathMorph {
                from: String::new(),
                to: "M 0 0".to_owned(),
                progress: 0.5,
                color: None,
                stroke_width: 2.0,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn built_tree_exposes_a_pure_adapter_decision() {
        let tree = View::paint_effect(glass(), View::Text("glass".to_owned()))
            .build()
            .expect("tree builds")
            .tree;
        tree.validate().expect("tree validates");
        assert!(serde_json::to_string(&tree).is_ok(), "tree serializes");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::Glass]
        );

        let tree = View::paint_effect(morph(), View::Text("morph".to_owned()))
            .build()
            .expect("tree builds")
            .tree;
        tree.validate().expect("tree validates");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::PathMorph]
        );
    }

    /// PIN (new variants): every GPU / shape spec is serde-safe and round-trips
    /// through the internally tagged wire form without losing field values.
    #[test]
    fn gpu_and_shape_specs_round_trip() {
        for spec in [sdf(), sdf_glass(), shader(), shape()] {
            let json = serde_json::to_string(&spec).expect("spec serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("spec deserializes");
            assert_eq!(spec, back, "round trip for {json}");
        }
        assert!(
            serde_json::to_string(&sdf())
                .unwrap()
                .contains("\"kind\":\"sdf\"")
        );
        assert!(
            serde_json::to_string(&shader())
                .unwrap()
                .contains("\"kind\":\"shader\"")
        );
    }

    #[test]
    fn gpu_and_shape_specs_validate_honestly() {
        assert!(sdf().validate().is_ok());
        assert!(sdf_glass().validate().is_ok());
        assert!(shader().validate().is_ok());
        assert!(shape().validate().is_ok());
        assert!(
            PaintEffectSpec::Sdf {
                expr: "circle(0, 0)".to_owned()
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::SdfGlass {
                expr: "nope(0)".to_owned()
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::Shader {
                wgsl: "not wgsl".to_owned(),
                entrypoint: "main".to_owned(),
                floats: BTreeMap::new(),
                vectors: BTreeMap::new(),
                builtins: BTreeMap::new(),
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::Shape {
                decl: "unknown=1".to_owned()
            }
            .validate()
            .is_err()
        );
    }

    /// PIN: the pure adapter decision routes new variants to the GPU / shape
    /// adapters without allocating a renderer spec.
    #[test]
    fn gpu_and_shape_specs_expose_pure_adapter_decisions() {
        assert_eq!(sdf().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(sdf_glass().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(shader().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(shape().effect_adapter(), EffectAdapter::ShapeEffects);
    }

    /// PIN: the pure spec really builds the renderer's `GpuEffectKind` through
    /// `from_sdf_expr` / `liquid_glass` / `from_shader_spec`.
    #[test]
    fn gpu_specs_build_the_renderer_payload() {
        assert_eq!(sdf().gpu_effect_kind().unwrap().kind_name(), "sdf");
        assert_eq!(
            sdf_glass().gpu_effect_kind().unwrap().kind_name(),
            "liquid_glass"
        );
        assert_eq!(shader().gpu_effect_kind().unwrap().kind_name(), "shader");
        assert!(glass().gpu_effect_kind().is_err());

        let effect = sdf().to_view_paint_effect();
        assert_eq!(effect.adapter(), EffectAdapter::GpuEffect);
        assert_eq!(effect.kind_name(), "gpu_effect");
        assert_eq!(
            shader().to_view_paint_effect().adapter(),
            EffectAdapter::GpuEffect
        );
        assert_eq!(
            shape().to_view_paint_effect().adapter(),
            EffectAdapter::ShapeEffects
        );
    }

    /// PIN: malformed GPU specs fail closed to an inert effect rather than
    /// panicking or painting a stale texture.
    #[test]
    fn invalid_gpu_spec_fails_closed() {
        let bad = PaintEffectSpec::Sdf {
            expr: "circle(0, 0)".to_owned(),
        };
        let effect = bad.to_view_paint_effect();
        assert_eq!(effect.adapter(), EffectAdapter::GpuEffect);
        assert_eq!(effect.kind_name(), "gpu_effect");
    }

    /// PIN: a real built tree carrying the new specs produces declarative
    /// effect requests with the expected adapters, in document order.
    #[test]
    fn gpu_and_shape_specs_reach_the_declarative_collector() {
        let specs = [sdf(), sdf_glass(), shader(), shape()];
        let mut view = View::Text("leaf".to_owned());
        for spec in specs.iter().rev() {
            view = View::paint_effect(spec.clone(), view);
        }
        let tree = view.build().expect("tree builds").tree;
        tree.validate().expect("tree validates");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![
                EffectAdapter::GpuEffect,
                EffectAdapter::GpuEffect,
                EffectAdapter::GpuEffect,
                EffectAdapter::ShapeEffects,
            ]
        );
    }

    #[test]
    fn fluent_effect_presets_build_and_validate() {
        let hero = View::Text("Hero".to_owned()).hero_glass_card("#b8c8dc");
        assert!(hero.build().is_ok());

        let spot = View::Text("Spot".to_owned()).spotlight_card();
        assert!(spot.build().is_ok());

        let pill = View::Text("Pill".to_owned()).interactive_pill("#88ccff");
        let built = pill.build().expect("interactive pill builds");
        assert!(built.tree.validate().is_ok());

        let gooey = View::Text("Goo".to_owned()).with_gooey_glass(0.35);
        assert!(gooey.build().is_ok());

        let neon = View::Text("Neon".to_owned()).neon_glass_card("#38bdf8");
        assert!(neon.build().expect("neon builds").tree.validate().is_ok());

        let aurora = View::Text("Aurora".to_owned()).aurora_hero();
        assert!(
            aurora
                .build()
                .expect("aurora builds")
                .tree
                .validate()
                .is_ok()
        );

        let shimmer_glass = View::Text("Shimmer".to_owned()).shimmer_glass_card("#38bdf8");
        assert!(
            shimmer_glass
                .build()
                .expect("shimmer_glass builds")
                .tree
                .validate()
                .is_ok()
        );

        let beam = PaintEffectSpec::BorderBeam {
            color_from: "#38bdf8".to_owned(),
            color_to: "#a855f7".to_owned(),
            duration_ms: 4000,
            radius: 14.0,
            thickness: 2.0,
        };
        let mesh = PaintEffectSpec::Aurora {
            primary: "#38bdf8".to_owned(),
            secondary: "#818cf8".to_owned(),
            accent: "#f472b6".to_owned(),
            radius: 16.0,
            duration_ms: 9000,
        };
        for spec in [beam, mesh] {
            assert!(spec.validate().is_ok());
            let json = serde_json::to_string(&spec).expect("serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(spec, back);
        }
    }
}
