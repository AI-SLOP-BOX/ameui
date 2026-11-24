//! Serializable, DSL-friendly declaration of a renderer paint effect.
//!
//! The renderer-side adapters (`glass_paint`, `path_morph_paint`, ...) take
//! rich spec types that are deliberately *not* wire-friendly: a glass spec,
//! for example, owns a raw RGBA8 backdrop buffer. This module is the small,
//! serde-safe declaration layer a `View` / `.ame` screen can carry. At draw
//! time [`PaintEffectSpec::to_view_paint_effect`] turns it into the adapter's
//! own spec; nothing here touches a scene, a GPU or the filesystem.

use serde::{Deserialize, Serialize};

use crate::view::View;
use crate::widgets::effect_dispatch::{EffectAdapter, ViewPaintEffect};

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
}

impl PaintEffectSpec {
    /// Validate ranges so a malformed declaration never reaches the renderer.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::LiquidGlass {
                radius,
                blur_radius,
                ..
            } => {
                if !radius.is_finite() || !(0.0..=128.0).contains(radius) {
                    return Err("paint effect glass radius must be in 0..=128".to_owned());
                }
                if *blur_radius > 16 {
                    return Err("paint effect glass blur_radius must be in 0..=16".to_owned());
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
        }
    }

    /// Pure "which adapter would run" decision, mirroring
    /// [`ViewPaintEffect::adapter`] without allocating a spec.
    pub fn effect_adapter(&self) -> EffectAdapter {
        match self {
            Self::LiquidGlass { .. } => EffectAdapter::Glass,
            Self::PathMorph { .. } => EffectAdapter::PathMorph,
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
            } => {
                let base = parse_hex_rgb(color);
                let end = gradient.as_deref().map(parse_hex_rgb);
                let mut spec = GlassPaint::new(glass_backdrop(base, end), BACKDROP_SIZE, BACKDROP_SIZE);
                spec.surface.corner_radius = (radius.clamp(0.0, 128.0) / BACKDROP_SIZE as f32).min(0.5);
                spec.blur_radius = (*blur_radius).min(16);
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
            },
            child,
        )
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
        assert!(PaintEffectSpec::LiquidGlass {
            color: "#ffffff".to_owned(),
            gradient: None,
            radius: 200.0,
            blur_radius: 0,
        }
        .validate()
        .is_err());
        assert!(PaintEffectSpec::PathMorph {
            from: String::new(),
            to: "M 0 0".to_owned(),
            progress: 0.5,
            color: None,
            stroke_width: 2.0,
        }
        .validate()
        .is_err());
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
}
