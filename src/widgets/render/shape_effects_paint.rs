//! REQ-562 — one Vello paint adapter composing the four shape effects
//! (squircle `corner_smoothing`, gradient `alpha_mask`, `inner_shadow`, and
//! path-morph `trim`) behind a single declarative spec.
//!
//! The pure algorithm slices already exist: `render/squircle.rs` (continuous
//! corner geometry), `render/inner_shadow.rs` (inset band schedule),
//! `alpha_mask.rs` + `render/mask_apply.rs` (recorded-buffer alpha ramp) and
//! `path_morph.rs` + `render/path_morph_paint.rs` (morph/trim raster). This
//! module is the thin composition layer plus a *pure DSL declaration model*:
//! [`ShapeEffectsView`] is the view-like declaration carrying the four
//! options, and [`ShapeEffectsView::lower`] turns it into the [`ShapeEffects`]
//! paint spec. Wiring this declaration into `lang::compile` / a real
//! `ViewKind` is out of scope and is recorded as residual.
//!
//! Keeping the raster step separate from the declaration makes the completion
//! pin discriminating: every per-pixel difference comes from an effect option,
//! never from unrelated widget paint.

use vello::Scene;
use vello::kurbo::{Affine, Rect, Stroke};
use vello::peniko::{Color, Fill};

use crate::alpha_mask::{MaskRect, edge};
use crate::path_morph::{PathMorph, TrimWindow};

use super::mask_apply::apply_alpha_mask_to_rgba;
use super::path_morph_paint::{MorphPaintStyle, paint_path_morph};
use super::render::inner_shadow::inner_shadow_bands;
use super::render::squircle::smooth_rounded_rect_path;

/// Concentric inset strokes used to synthesize the soft inner-shadow falloff.
const INNER_SHADOW_LAYERS: usize = 8;

// ---------------------------------------------------------------------------
// Paint spec (the lowered "options" consumed by the Vello adapter).
// ---------------------------------------------------------------------------

/// Inset-shadow options lowered from a declaration (REQ-449 band math).
#[derive(Debug, Clone, PartialEq)]
pub struct InnerShadowEffect {
    /// Shadow color; only its RGB and alpha are used.
    pub color: Color,
    /// Inward falloff distance in pixels.
    pub blur: f32,
    /// Directional offset `(x, y)` in pixels.
    pub offset: [f32; 2],
}

/// Gradient alpha-mask options (REQ-443 profile math). `edges` is a bitmask of
/// `crate::alpha_mask::edge` flags.
#[derive(Debug, Clone, PartialEq)]
pub struct AlphaMaskEffect {
    /// Gradient length in pixels measured inward from each flagged edge.
    pub fade: f32,
    /// Bitmask of the edges that fade.
    pub edges: u8,
}

/// Path-morph stroke options with a normalized trim window (REQ-432 math).
#[derive(Debug, Clone, PartialEq)]
pub struct PathMorphEffect {
    /// SVG path at `progress = 0`.
    pub from: String,
    /// SVG path at `progress = 1`.
    pub to: String,
    /// Morph interpolation factor in `0..=1`.
    pub progress: f32,
    /// Arc-length window to draw.
    pub trim: TrimWindow,
    /// Stroke width in scene pixels.
    pub stroke_width: f64,
    /// Stroke color.
    pub color: Color,
    /// Added to every mapped point, in scene pixels.
    pub origin: (f64, f64),
    /// Path units -> scene pixels.
    pub scale: f64,
}

/// Complete paint spec for one surface. Every `Option` is a no-op when `None`,
/// so [`ShapeEffects::plain`] paints an unstyled fill with square corners.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeEffects {
    /// Continuous-corner radius in pixels.
    pub corner_radius: f32,
    /// Squircle smoothing factor in `0..=1`.
    pub corner_smoothing: f32,
    /// Base fill color.
    pub fill: Color,
    /// Optional inset shadow band, painted just inside the border.
    pub inner_shadow: Option<InnerShadowEffect>,
    /// Optional recorded-buffer alpha mask.
    pub alpha_mask: Option<AlphaMaskEffect>,
    /// Optional trimmed path-morph stroke.
    pub path_morph: Option<PathMorphEffect>,
}

impl ShapeEffects {
    /// A plain surface: square corners and no shadow, mask, or morph.
    pub fn plain(fill: Color) -> Self {
        Self {
            corner_radius: 0.0,
            corner_smoothing: 0.0,
            fill,
            inner_shadow: None,
            alpha_mask: None,
            path_morph: None,
        }
    }
}

impl Default for ShapeEffects {
    fn default() -> Self {
        Self::plain(Color::from_rgb8(150, 150, 150))
    }
}

/// Paint every scene-level shape effect into `scene` over `rect`, in order:
/// base squircle fill, inset-shadow band, then the trimmed morph stroke.
///
/// The alpha mask cannot be expressed in the scene graph (the existing adapter
/// works on a recorded RGBA8 buffer), so apply it with
/// [`apply_shape_effects_alpha_mask`] after offscreen capture.
pub fn paint_shape_effects(scene: &mut Scene, rect: Rect, spec: &ShapeEffects) {
    let radius = f64::from(spec.corner_radius);
    let smoothing = spec.corner_smoothing;

    // 1. Base fill with continuous ("squircle") corners.
    let base = smooth_rounded_rect_path(rect.x0, rect.y0, rect.x1, rect.y1, radius, smoothing);
    scene.fill(Fill::NonZero, Affine::IDENTITY, spec.fill, None, &base);

    // 2. Inset shadow: concentric inset strokes composed from the pure band
    //    scheduler (REQ-449). Painted after the fill, inside the border.
    if let Some(shadow) = &spec.inner_shadow {
        let rgba = shadow.color.to_rgba8();
        for band in inner_shadow_bands(shadow.blur, shadow.offset, INNER_SHADOW_LAYERS) {
            if band.alpha <= 0.0 {
                continue;
            }
            let inner = Rect::new(
                rect.x0 + f64::from(band.left),
                rect.y0 + f64::from(band.top),
                rect.x1 - f64::from(band.right),
                rect.y1 - f64::from(band.bottom),
            );
            if !(inner.x0 < inner.x1 && inner.y0 < inner.y1) {
                continue;
            }
            let shrink = band.left.min(band.top).min(band.right).min(band.bottom);
            let path = smooth_rounded_rect_path(
                inner.x0,
                inner.y0,
                inner.x1,
                inner.y1,
                f64::from((spec.corner_radius - shrink).max(0.0)),
                smoothing,
            );
            let alpha = (f64::from(band.alpha) * f64::from(rgba.a))
                .round()
                .clamp(0.0, 255.0) as u8;
            scene.stroke(
                &Stroke::new(f64::from(band.width)),
                Affine::IDENTITY,
                Color::from_rgba8(rgba.r, rgba.g, rgba.b, alpha),
                None,
                &path,
            );
        }
    }

    // 3. Trimmed path morph (REQ-432): stroke the interpolated polyline. An
    //    invalid path simply contributes no ink rather than panicking.
    if let Some(morph) = &spec.path_morph
        && let Ok(path) = PathMorph::new(&morph.from, &morph.to, morph.progress)
    {
        let style = MorphPaintStyle {
            origin: morph.origin,
            scale: morph.scale,
            stroke_width: morph.stroke_width,
            color: morph.color,
        };
        paint_path_morph(scene, &path, Some(&morph.trim), &style);
    }
}

/// Apply the recorded alpha mask (REQ-443) to tightly packed RGBA8 offscreen
/// pixels. No-op when the spec carries no mask or the buffer is undersized.
pub fn apply_shape_effects_alpha_mask(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    spec: &ShapeEffects,
) {
    if let Some(mask) = &spec.alpha_mask {
        let rect = MaskRect::new(width, height, mask.fade, mask.edges);
        apply_alpha_mask_to_rgba(pixels, width, height, &rect);
    }
}

// ---------------------------------------------------------------------------
// Pure DSL declaration model.
// ---------------------------------------------------------------------------

/// Declaration of an alpha mask. `edges` is the bitmask produced by parsing
/// edge names (e.g. `all` or `top+left`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AlphaMaskDecl {
    /// Gradient length in pixels.
    pub fade: f32,
    /// Bitmask of `crate::alpha_mask::edge` flags.
    pub edges: u8,
}

/// Declaration of an inset shadow.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InnerShadowDecl {
    /// Hex color (`#RRGGBB` or `RRGGBB`).
    pub color: String,
    /// Inward falloff distance in pixels.
    pub blur: f32,
    /// Directional offset `(x, y)` in pixels.
    pub offset: [f32; 2],
}

/// Declaration of a trimmed path morph. Colors are hex strings so the
/// declaration stays free of renderer types.
#[derive(Debug, Clone, PartialEq)]
pub struct PathMorphDecl {
    /// SVG path at progress 0.
    pub from: String,
    /// SVG path at progress 1.
    pub to: String,
    /// Morph factor in `0..=1`.
    pub progress: f32,
    /// Trim window as `[start, end, offset]`.
    pub trim: [f32; 3],
    /// Stroke width in scene pixels.
    pub stroke_width: f64,
    /// Hex stroke color.
    pub color: String,
    /// Origin as `[x, y]` in scene pixels.
    pub origin: [f64; 2],
    /// Path units -> scene pixels.
    pub scale: f64,
}

impl Default for PathMorphDecl {
    fn default() -> Self {
        Self {
            from: String::new(),
            to: String::new(),
            progress: 0.0,
            trim: [0.0, 1.0, 0.0],
            stroke_width: 2.0,
            color: "ffffff".to_owned(),
            origin: [0.0, 0.0],
            scale: 1.0,
        }
    }
}

/// A view-like `.ame` declaration carrying the four shape effects. This is the
/// pure declaration model standing in for a full `ViewKind`; only the lowering
/// and raster path are wired here (parser/build integration is residual).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShapeEffectsView {
    /// Squircle corner smoothing factor.
    pub corner_smoothing: Option<f32>,
    /// Corner radius in pixels.
    pub corner_radius: Option<f32>,
    /// Base fill as a hex string.
    pub fill: Option<String>,
    /// Alpha-mask declaration, if any.
    pub alpha_mask: Option<AlphaMaskDecl>,
    /// Inner-shadow declaration, if any.
    pub inner_shadow: Option<InnerShadowDecl>,
    /// Path-morph declaration, if any.
    pub path_morph: Option<PathMorphDecl>,
}

impl ShapeEffectsView {
    /// Lower this declaration into the concrete paint spec. Missing fields use
    /// deterministic defaults; invalid colors fall back to neutral values.
    pub fn lower(&self) -> ShapeEffects {
        let fill = self
            .fill
            .as_deref()
            .and_then(parse_hex_color)
            .map(|[r, g, b]| Color::from_rgb8(r, g, b))
            .unwrap_or_else(|| Color::from_rgb8(150, 150, 150));
        let mut spec = ShapeEffects {
            corner_radius: self.corner_radius.unwrap_or(0.0),
            corner_smoothing: self.corner_smoothing.unwrap_or(0.0),
            fill,
            inner_shadow: None,
            alpha_mask: None,
            path_morph: None,
        };
        if let Some(decl) = &self.inner_shadow {
            let [r, g, b] = parse_hex_color(&decl.color).unwrap_or([0, 0, 0]);
            spec.inner_shadow = Some(InnerShadowEffect {
                color: Color::from_rgb8(r, g, b),
                blur: decl.blur,
                offset: decl.offset,
            });
        }
        if let Some(decl) = &self.alpha_mask {
            spec.alpha_mask = Some(AlphaMaskEffect {
                fade: decl.fade,
                edges: decl.edges,
            });
        }
        if let Some(decl) = &self.path_morph {
            let [r, g, b] = parse_hex_color(&decl.color).unwrap_or([255, 255, 255]);
            spec.path_morph = Some(PathMorphEffect {
                from: decl.from.clone(),
                to: decl.to.clone(),
                progress: decl.progress,
                trim: TrimWindow::new(decl.trim[0], decl.trim[1], decl.trim[2]),
                stroke_width: decl.stroke_width,
                color: Color::from_rgb8(r, g, b),
                origin: (decl.origin[0], decl.origin[1]),
                scale: decl.scale,
            });
        }
        spec
    }
}

/// Parse a compact shape-effects declaration string. Top-level directives are
/// separated by `;`, sub-fields by `|`, and tuples by `,`, e.g.:
///
/// `corner_smoothing=0.8; alpha_mask=fade:10|edges:all; \
///  path_morph=from:M 0 0 L 24 0|to:M 0 0 L 48 0|progress:0.5|trim:0,0.7,0`
///
/// Path strings contain spaces but no `|`, `,`, `;`, or `=`, so they survive
/// the split. Parser/language wiring into `lang::compile` remains residual.
pub fn parse_shape_effects_view(source: &str) -> Result<ShapeEffectsView, String> {
    let mut view = ShapeEffectsView::default();
    for directive in source.split(';') {
        let directive = directive.trim();
        if directive.is_empty() {
            continue;
        }
        let (key, value) = directive
            .split_once('=')
            .ok_or_else(|| format!("expected key=value in {directive:?}"))?;
        let (key, value) = (key.trim(), value.trim());
        match key {
            "corner_smoothing" => view.corner_smoothing = Some(parse_f32(value, key)?),
            "corner_radius" => view.corner_radius = Some(parse_f32(value, key)?),
            "fill" => view.fill = Some(value.to_owned()),
            "alpha_mask" => {
                let fields = sub_fields(value);
                let fade = get(&fields, "fade")
                    .map(|value| parse_f32(value, "fade"))
                    .transpose()?
                    .unwrap_or(0.0);
                let edges = get(&fields, "edges").map_or(edge::ALL, parse_edges);
                view.alpha_mask = Some(AlphaMaskDecl { fade, edges });
            }
            "inner_shadow" => {
                let fields = sub_fields(value);
                let color = get(&fields, "color").unwrap_or("000000").to_owned();
                let blur = get(&fields, "blur")
                    .map(|value| parse_f32(value, "blur"))
                    .transpose()?
                    .unwrap_or(0.0);
                let offset = get(&fields, "offset")
                    .map(|value| parse_numbers(value, "offset"))
                    .transpose()?
                    .unwrap_or([0.0, 0.0]);
                view.inner_shadow = Some(InnerShadowDecl {
                    color,
                    blur,
                    offset,
                });
            }
            "path_morph" => {
                let fields = sub_fields(value);
                let mut decl = PathMorphDecl::default();
                for (field, value) in &fields {
                    match *field {
                        "from" => decl.from = (*value).to_owned(),
                        "to" => decl.to = (*value).to_owned(),
                        "progress" => decl.progress = parse_f32(value, "progress")?,
                        "trim" => decl.trim = parse_numbers(value, "trim")?,
                        "width" => decl.stroke_width = parse_f64(value, "width")?,
                        "color" => decl.color = (*value).to_owned(),
                        "origin" => decl.origin = parse_numbers_f64(value, "origin")?,
                        "scale" => decl.scale = parse_f64(value, "scale")?,
                        _ => {}
                    }
                }
                view.path_morph = Some(decl);
            }
            other => return Err(format!("unknown shape effect directive {other:?}")),
        }
    }
    Ok(view)
}

/// Split a directive value into `(key, value)` sub-fields on `|`.
fn sub_fields(value: &str) -> Vec<(&str, &str)> {
    value
        .split('|')
        .filter_map(|part| {
            let (key, value) = part.split_once(':')?;
            Some((key.trim(), value.trim()))
        })
        .collect()
}

/// Look up a sub-field by key.
fn get<'a>(fields: &'a [(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(field, _)| *field == key)
        .map(|(_, value)| *value)
}

/// Parse an edge-name combination (`all`, or `top+left`, etc.).
fn parse_edges(value: &str) -> u8 {
    let mut bits = 0u8;
    for name in value.split('+') {
        match name.trim() {
            "top" => bits |= edge::TOP,
            "bottom" => bits |= edge::BOTTOM,
            "left" => bits |= edge::LEFT,
            "right" => bits |= edge::RIGHT,
            "all" => bits |= edge::ALL,
            _ => {}
        }
    }
    bits
}

/// Parse a `#RRGGBB` or `RRGGBB` color.
fn parse_hex_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}

fn parse_f32(value: &str, key: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .map_err(|_| format!("invalid number for {key}: {value:?}"))
}

fn parse_f64(value: &str, key: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .map_err(|_| format!("invalid number for {key}: {value:?}"))
}

/// Parse a comma-separated tuple of `N` `f32` values.
fn parse_numbers<const N: usize>(value: &str, key: &str) -> Result<[f32; N], String> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err(format!("{key} expects {N} numbers, got {value:?}"));
    }
    let mut out = [0.0f32; N];
    for (slot, part) in out.iter_mut().zip(parts) {
        *slot = parse_f32(part, key)?;
    }
    Ok(out)
}

/// Parse a comma-separated tuple of `N` `f64` values.
fn parse_numbers_f64<const N: usize>(value: &str, key: &str) -> Result<[f64; N], String> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err(format!("{key} expects {N} numbers, got {value:?}"));
    }
    let mut out = [0.0f64; N];
    for (slot, part) in out.iter_mut().zip(parts) {
        *slot = parse_f64(part, key)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-562): a `.ame`-style declaration lowers into every shape-effect
    /// option. Neutering `lower` (dropping any option) fails these assertions.
    #[test]
    fn declaration_lowers_into_all_shape_effect_options() {
        let source = "fill=#969696; corner_radius=28; corner_smoothing=0.8; \
                      alpha_mask=fade:10|edges:top+left; \
                      inner_shadow=color:#000000|blur:12|offset:1,2; \
                      path_morph=from:M 0 0 L 24 0|to:M 0 0 L 48 0 L 48 48|\
                      progress:0.5|trim:0,0.7,0|width:6|color:#ffffff|\
                      origin:40,100|scale:2";
        let spec = parse_shape_effects_view(source)
            .expect("declaration parses")
            .lower();

        assert_eq!(spec.corner_radius, 28.0);
        assert_eq!(spec.corner_smoothing, 0.8);
        let fill = spec.fill.to_rgba8();
        assert_eq!((fill.r, fill.g, fill.b, fill.a), (150, 150, 150, 255));

        let shadow = spec.inner_shadow.expect("inner shadow lowered");
        let shadow_rgba = shadow.color.to_rgba8();
        assert_eq!(
            (shadow_rgba.r, shadow_rgba.g, shadow_rgba.b, shadow_rgba.a),
            (0, 0, 0, 255)
        );
        assert_eq!((shadow.blur, shadow.offset), (12.0, [1.0, 2.0]));

        let mask = spec.alpha_mask.expect("alpha mask lowered");
        assert_eq!((mask.fade, mask.edges), (10.0, edge::TOP | edge::LEFT));

        let morph = spec.path_morph.expect("path morph lowered");
        assert_eq!(morph.from, "M 0 0 L 24 0");
        assert_eq!(morph.to, "M 0 0 L 48 0 L 48 48");
        assert_eq!(morph.progress, 0.5);
        assert_eq!(morph.trim, TrimWindow::new(0.0, 0.7, 0.0));
        assert_eq!(morph.stroke_width, 6.0);
        assert_eq!(morph.origin, (40.0, 100.0));
        assert_eq!(morph.scale, 2.0);
    }

    /// PIN (REQ-562): a plain declaration lowers to a spec with no options,
    /// and unknown directives are rejected rather than silently ignored.
    #[test]
    fn plain_declaration_has_no_options_and_parse_is_strict() {
        let plain = parse_shape_effects_view("fill=#888888")
            .expect("parses")
            .lower();
        assert_eq!(plain, ShapeEffects::plain(Color::from_rgb8(136, 136, 136)));
        assert!(plain.inner_shadow.is_none());
        assert!(plain.alpha_mask.is_none());
        assert!(plain.path_morph.is_none());

        assert!(parse_shape_effects_view("corner_radius=oops").is_err());
        assert!(parse_shape_effects_view("unknown_option=1").is_err());
    }
}
